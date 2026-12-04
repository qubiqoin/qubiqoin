// Derived from Genoryn Krypton (krypton-wallet-core/src/file.rs); see NOTICE.

//! Encrypted containers: the wallet file and the recovery bundle.
//!
//! Argon2id key derivation, XChaCha20-Poly1305, every header byte
//! authenticated, key derivation parameters bounded before any work is done
//! on open, and atomic replacement on write (temporary file, flush to disk,
//! rename).
//!
//! ```text
//! file = header || ciphertext
//! header (magic + 81 bytes) =
//!     magic                 "qubiqoin-wallet" or "qubiqoin-recovery"
//!     version u32           1
//!     mode u8               1 = password (Argon2id), 2 = key from the master seed
//!     m_cost_kib u32, t_cost u32, p_cost u32      (all zero in mode 2)
//!     salt [32]
//!     nonce [24]
//!     ciphertext_len u64
//! ```
//!
//! The whole header is the associated data of the ciphertext, and the file
//! must end exactly where `ciphertext_len` says. Upstream stored the same
//! fields as JSON; a binary header is used here so that every byte of the
//! file is covered by a check.
//!
//! A wrong password and a damaged file give the same error
//! ([`WalletError::Unlock`]): the file does not say which.

use crate::domains;
use crate::error::{Result, WalletError};
use crate::keys::{MasterSeed, os_random};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_crypto::aead;
use qubiqoin_crypto::kdf::{Argon2Params, argon2id};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Magic of a wallet file.
pub const WALLET_MAGIC: &[u8] = b"qubiqoin-wallet";
/// Magic of a recovery bundle.
pub const RECOVERY_MAGIC: &[u8] = b"qubiqoin-recovery";
/// Format version of both containers.
pub const FORMAT_VERSION: u32 = 1;
/// Largest container this software reads.
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Bounds of the Argon2id parameters accepted on open and on create. A file
/// asking for more is not ours, and opening it would only freeze the
/// computer; a file asking for less than the floor is refused as well.
pub const KDF_MIN_M_KIB: u32 = 1024;
pub const KDF_MAX_M_KIB: u32 = 1024 * 1024;
pub const KDF_MAX_T: u32 = 16;
pub const KDF_MAX_P: u32 = 16;

const MODE_PASSWORD: u8 = 1;
const MODE_SEED: u8 = 2;
const SALT_LEN: usize = 32;
/// Header bytes after the magic.
const HEADER_TAIL: usize = 4 + 1 + 12 + SALT_LEN + aead::NONCE_LEN + 8;

fn file_err<T>(m: &str) -> Result<T> {
    Err(WalletError::File(m.to_string()))
}

/// Whether `p` is inside the accepted bounds.
pub fn kdf_in_bounds(p: &Argon2Params) -> bool {
    (KDF_MIN_M_KIB..=KDF_MAX_M_KIB).contains(&p.m_cost_kib)
        && (1..=KDF_MAX_T).contains(&p.t_cost)
        && (1..=KDF_MAX_P).contains(&p.p_cost)
}

/// The key of one container, kept in memory while a wallet is open so that
/// saving does not need the password again. Wiped on drop.
#[derive(Clone)]
pub struct FileKey {
    key: Zeroizing<[u8; 32]>,
    mode: u8,
    kdf: Argon2Params,
    salt: [u8; SALT_LEN],
}

impl core::fmt::Debug for FileKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "FileKey(<redacted>, mode {}, m_cost_kib {}, t_cost {}, p_cost {})",
            self.mode, self.kdf.m_cost_kib, self.kdf.t_cost, self.kdf.p_cost
        )
    }
}

struct Header {
    mode: u8,
    kdf: Argon2Params,
    salt: [u8; SALT_LEN],
    nonce: [u8; aead::NONCE_LEN],
    /// The header bytes: the associated data.
    aad_len: usize,
}

fn encode_header(
    magic: &[u8],
    mode: u8,
    kdf: &Argon2Params,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; aead::NONCE_LEN],
    ciphertext_len: u64,
) -> Vec<u8> {
    let mut w = Writer::with_capacity(magic.len() + HEADER_TAIL);
    w.raw(magic)
        .u32(FORMAT_VERSION)
        .u8(mode)
        .u32(kdf.m_cost_kib)
        .u32(kdf.t_cost)
        .u32(kdf.p_cost)
        .raw(salt)
        .raw(nonce)
        .u64(ciphertext_len);
    w.0
}

/// Parses and bounds the header. Does no cryptographic work.
fn parse_header(magic: &[u8], bytes: &[u8]) -> Result<Header> {
    let mut r = Reader::new(bytes);
    let short = |_| WalletError::File("truncated file".into());
    if r.take(magic.len()).map_err(short)? != magic {
        return file_err("not a file of this kind");
    }
    if r.u32().map_err(short)? != FORMAT_VERSION {
        return file_err("unsupported file version");
    }
    let mode = r.u8().map_err(short)?;
    let kdf = Argon2Params {
        m_cost_kib: r.u32().map_err(short)?,
        t_cost: r.u32().map_err(short)?,
        p_cost: r.u32().map_err(short)?,
    };
    let salt: [u8; SALT_LEN] = r.array().map_err(short)?;
    let nonce: [u8; aead::NONCE_LEN] = r.array().map_err(short)?;
    let ciphertext_len = r.u64().map_err(short)?;
    match mode {
        MODE_PASSWORD => {
            if !kdf_in_bounds(&kdf) {
                return file_err("key derivation parameters out of bounds");
            }
        }
        MODE_SEED => {
            if magic != RECOVERY_MAGIC {
                return file_err("unsupported key mode");
            }
            if kdf.m_cost_kib != 0 || kdf.t_cost != 0 || kdf.p_cost != 0 {
                return file_err("key derivation parameters out of bounds");
            }
        }
        _ => return file_err("unsupported key mode"),
    }
    if ciphertext_len != r.remaining() as u64 || r.remaining() < aead::TAG_LEN {
        return file_err("file length does not match its header");
    }
    Ok(Header {
        mode,
        kdf,
        salt,
        nonce,
        aad_len: r.position(),
    })
}

fn seed_key(master: &MasterSeed, salt: &[u8; SALT_LEN]) -> Zeroizing<[u8; 32]> {
    master.derive_secret(domains::RECOVERY_KEY, salt)
}

impl FileKey {
    /// A key for a new container protected by `password`. The parameters
    /// must be inside the bounds; wallets use [`Argon2Params::STRONG`].
    pub fn from_password(password: &str, kdf: Argon2Params) -> Result<Self> {
        if !kdf_in_bounds(&kdf) {
            return file_err("key derivation parameters out of bounds");
        }
        let mut salt = [0u8; SALT_LEN];
        os_random(&mut salt)?;
        let key = argon2id(password.as_bytes(), &salt, kdf)
            .map_err(|_| WalletError::File("key derivation failed".into()))?;
        Ok(Self {
            key,
            mode: MODE_PASSWORD,
            kdf,
            salt,
        })
    }

    /// A key for a recovery bundle that the holder of the recovery phrase
    /// (and passphrase) can open without any password.
    pub fn from_seed(master: &MasterSeed) -> Result<Self> {
        let mut salt = [0u8; SALT_LEN];
        os_random(&mut salt)?;
        Ok(Self {
            key: seed_key(master, &salt),
            mode: MODE_SEED,
            kdf: Argon2Params {
                m_cost_kib: 0,
                t_cost: 0,
                p_cost: 0,
            },
            salt,
        })
    }

    /// The parameters this key was derived with.
    pub fn kdf(&self) -> Argon2Params {
        self.kdf
    }

    /// Whether the password hashing is weaker than 64 MiB and two passes
    /// (test parameters, never a real wallet).
    pub fn is_weak(&self) -> bool {
        self.mode == MODE_PASSWORD && (self.kdf.m_cost_kib < 64 * 1024 || self.kdf.t_cost < 2)
    }

    /// Encrypts `plaintext` into a container with a fresh random nonce.
    pub fn seal(&self, magic: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; aead::NONCE_LEN];
        os_random(&mut nonce)?;
        let ciphertext_len = (plaintext.len() + aead::TAG_LEN) as u64;
        let mut out = encode_header(
            magic,
            self.mode,
            &self.kdf,
            &self.salt,
            &nonce,
            ciphertext_len,
        );
        let ciphertext = aead::seal(&self.key, &nonce, &out, plaintext);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    fn open_with(
        magic: &[u8],
        bytes: &[u8],
        key_for: impl FnOnce(&Header) -> Result<Zeroizing<[u8; 32]>>,
    ) -> Result<(Self, Zeroizing<Vec<u8>>)> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return file_err("file too large");
        }
        let header = parse_header(magic, bytes)?;
        let key = key_for(&header)?;
        let (aad, ciphertext) = bytes.split_at(header.aad_len);
        let plaintext = aead::open(&key, &header.nonce, aad, ciphertext)
            .map(Zeroizing::new)
            .map_err(|_| WalletError::Unlock)?;
        Ok((
            Self {
                key,
                mode: header.mode,
                kdf: header.kdf,
                salt: header.salt,
            },
            plaintext,
        ))
    }

    /// Opens a container protected by a password.
    pub fn open_with_password(
        magic: &[u8],
        bytes: &[u8],
        password: &str,
    ) -> Result<(Self, Zeroizing<Vec<u8>>)> {
        Self::open_with(magic, bytes, |h| {
            if h.mode != MODE_PASSWORD {
                return Err(WalletError::Unlock);
            }
            argon2id(password.as_bytes(), &h.salt, h.kdf).map_err(|_| WalletError::Unlock)
        })
    }

    /// Opens a recovery bundle that was encrypted for the master seed.
    pub fn open_with_seed(
        magic: &[u8],
        bytes: &[u8],
        master: &MasterSeed,
    ) -> Result<(Self, Zeroizing<Vec<u8>>)> {
        Self::open_with(magic, bytes, |h| {
            if h.mode != MODE_SEED {
                return Err(WalletError::Unlock);
            }
            Ok(seed_key(master, &h.salt))
        })
    }

    /// Whether `bytes` is a container that needs a password (as opposed to
    /// the master seed). Errors when it is no container of this kind.
    pub fn needs_password(magic: &[u8], bytes: &[u8]) -> Result<bool> {
        Ok(parse_header(magic, bytes)?.mode == MODE_PASSWORD)
    }

    /// Encrypts `plaintext` and replaces the file at `path` atomically.
    pub fn save(&self, magic: &[u8], path: &Path, plaintext: &[u8]) -> Result<()> {
        let bytes = self.seal(magic, plaintext)?;
        write_atomic(path, &bytes)
    }
}

/// Reads a container file, refusing anything larger than [`MAX_FILE_BYTES`].
pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let io = |e: std::io::Error| WalletError::File(format!("read: {}", e.kind()));
    let len = std::fs::metadata(path).map_err(io)?.len();
    if len > MAX_FILE_BYTES {
        return file_err("file too large");
    }
    std::fs::read(path).map_err(io)
}

/// Where a write is made to fail, for the tests of the atomic replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteFault {
    None,
    /// The process dies after writing half of the temporary file.
    #[cfg_attr(not(test), allow(dead_code))]
    AfterPartialWrite,
    /// The process dies after the temporary file is complete and on disk,
    /// before the rename.
    #[cfg_attr(not(test), allow(dead_code))]
    BeforeRename,
}

/// `path` with `.suffix` appended to its file name.
pub(crate) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(unix)]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

/// Makes the rename durable where the platform allows it.
#[cfg(unix)]
fn sync_parent(path: &Path) {
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        })
    {
        let _ = d.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) {}

/// Replaces `path` with `bytes` so that a reader, or the next start after a
/// crash, sees either the old file or the new one, never a partial write:
/// the bytes go to a temporary file in the same directory, that file is
/// flushed to disk, and it is then renamed over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_fault(path, bytes, WriteFault::None)
}

pub(crate) fn write_atomic_fault(path: &Path, bytes: &[u8], fault: WriteFault) -> Result<()> {
    let tmp = sibling(path, "tmp");
    let crashed = || std::io::Error::other("injected crash");
    let res = (|| -> std::io::Result<()> {
        let mut f = open_private(&tmp)?;
        if fault == WriteFault::AfterPartialWrite {
            f.write_all(bytes.get(..bytes.len() / 2).unwrap_or(bytes))?;
            return Err(crashed());
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if fault == WriteFault::BeforeRename {
            return Err(crashed());
        }
        std::fs::rename(&tmp, path)?;
        sync_parent(path);
        Ok(())
    })();
    match res {
        Ok(()) => Ok(()),
        Err(e) => {
            // A real crash leaves the temporary file behind; an ordinary
            // failure removes it.
            if fault == WriteFault::None {
                let _ = std::fs::remove_file(&tmp);
            }
            Err(WalletError::File(format!("write: {}", e.kind())))
        }
    }
}

/// Writes `bytes` to a new file at `path`, atomically, refusing to replace
/// an existing file (a backup must never overwrite something).
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.exists() {
        return file_err("the destination exists already");
    }
    write_atomic(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::test_phrase;

    const PW: &str = "TEST password: correct horse battery staple";
    const SECRET: &[u8] = b"TEST plaintext: twenty-four words and every note";

    fn sealed() -> (FileKey, Vec<u8>) {
        let key = FileKey::from_password(PW, Argon2Params::TEST).unwrap();
        let bytes = key.seal(WALLET_MAGIC, SECRET).unwrap();
        (key, bytes)
    }

    #[test]
    fn only_the_password_opens_the_file() {
        let (key, bytes) = sealed();
        assert!(bytes.starts_with(b"qubiqoin-wallet"));
        assert_eq!(
            bytes.len(),
            WALLET_MAGIC.len() + HEADER_TAIL + SECRET.len() + aead::TAG_LEN
        );
        assert!(
            !bytes.windows(8).any(|w| w == &SECRET[..8]),
            "plaintext in the file"
        );
        let (again, pt) = FileKey::open_with_password(WALLET_MAGIC, &bytes, PW).unwrap();
        assert_eq!(&pt[..], SECRET);
        assert_eq!(*again.key, *key.key);
        assert!(FileKey::needs_password(WALLET_MAGIC, &bytes).unwrap());
        for wrong in ["", "TEST password", &PW[..PW.len() - 1], &format!("{PW} ")] {
            assert_eq!(
                FileKey::open_with_password(WALLET_MAGIC, &bytes, wrong).unwrap_err(),
                WalletError::Unlock
            );
        }
        // The same plaintext sealed twice differs (fresh nonce) and a second
        // key for the same password differs (fresh salt).
        let second = key.seal(WALLET_MAGIC, SECRET).unwrap();
        assert_ne!(second, bytes);
        let other = FileKey::from_password(PW, Argon2Params::TEST).unwrap();
        assert_ne!(*other.key, *key.key);
        // Another magic is another kind of file.
        assert!(matches!(
            FileKey::open_with_password(RECOVERY_MAGIC, &bytes, PW),
            Err(WalletError::File(_))
        ));
    }

    #[test]
    fn a_wrong_password_and_a_damaged_file_look_the_same() {
        let (_, bytes) = sealed();
        let wrong = FileKey::open_with_password(WALLET_MAGIC, &bytes, "guess").unwrap_err();
        let mut damaged = bytes.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        let tampered = FileKey::open_with_password(WALLET_MAGIC, &damaged, PW).unwrap_err();
        assert_eq!(wrong, tampered);
        assert_eq!(wrong, WalletError::Unlock);
        assert_eq!(format!("{wrong}"), format!("{tampered}"));
        assert_eq!(format!("{wrong:?}"), format!("{tampered:?}"));
        // A changed salt, nonce or parameter also looks the same.
        // (The parameter byte changed is the low byte of the memory cost:
        // 1024 KiB becomes 1025 KiB, still inside the bounds.)
        let salt_at = WALLET_MAGIC.len() + 4 + 1 + 12;
        for at in [salt_at, salt_at + SALT_LEN, WALLET_MAGIC.len() + 4 + 1] {
            let mut d = bytes.clone();
            d[at] ^= 1;
            assert_eq!(
                FileKey::open_with_password(WALLET_MAGIC, &d, PW).unwrap_err(),
                WalletError::Unlock,
                "byte {at}"
            );
        }
    }

    #[test]
    fn tampering_with_any_byte_is_detected() {
        let (_, bytes) = sealed();
        let header_len = WALLET_MAGIC.len() + HEADER_TAIL;
        let mut unlock_errors = 0;
        for at in 0..bytes.len() {
            let mut d = bytes.clone();
            d[at] ^= 0x01;
            let err = FileKey::open_with_password(WALLET_MAGIC, &d, PW)
                .expect_err("a changed byte was accepted");
            match err {
                WalletError::Unlock => unlock_errors += 1,
                WalletError::File(_) => assert!(at < header_len, "byte {at}: {err}"),
                other => panic!("byte {at}: unexpected error {other}"),
            }
            // The ciphertext, salt and nonce are covered by the
            // authentication tag only.
            if at >= header_len {
                assert_eq!(err, WalletError::Unlock, "byte {at}");
            }
        }
        assert!(unlock_errors >= SECRET.len() + aead::TAG_LEN + SALT_LEN + aead::NONCE_LEN);
        // The high bit of every ciphertext byte as well.
        for at in header_len..bytes.len() {
            let mut d = bytes.clone();
            d[at] ^= 0x80;
            assert_eq!(
                FileKey::open_with_password(WALLET_MAGIC, &d, PW).unwrap_err(),
                WalletError::Unlock
            );
        }
        // Truncation at every length and trailing bytes.
        for cut in 0..bytes.len() {
            assert!(
                FileKey::open_with_password(WALLET_MAGIC, &bytes[..cut], PW).is_err(),
                "cut at {cut}"
            );
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(matches!(
            FileKey::open_with_password(WALLET_MAGIC, &long, PW),
            Err(WalletError::File(_))
        ));
    }

    /// A container with arbitrary header fields around a valid ciphertext
    /// length.
    fn forged(mode: u8, m: u32, t: u32, p: u32) -> Vec<u8> {
        let kdf = Argon2Params {
            m_cost_kib: m,
            t_cost: t,
            p_cost: p,
        };
        let mut out = encode_header(WALLET_MAGIC, mode, &kdf, &[7; 32], &[9; 24], 40);
        out.extend_from_slice(&[0u8; 40]);
        out
    }

    #[test]
    fn key_derivation_parameters_are_bounded_before_any_work() {
        let bounds = WalletError::File("key derivation parameters out of bounds".into());
        for (m, t, p) in [
            (0, 1, 1),
            (8, 1, 1),
            (KDF_MIN_M_KIB - 1, 1, 1),
            (KDF_MAX_M_KIB + 1, 1, 1),
            (u32::MAX, 1, 1),
            (1024, 0, 1),
            (1024, KDF_MAX_T + 1, 1),
            (1024, u32::MAX, 1),
            (1024, 1, 0),
            (1024, 1, KDF_MAX_P + 1),
            (u32::MAX, u32::MAX, u32::MAX),
        ] {
            let started = std::time::Instant::now();
            assert_eq!(
                FileKey::open_with_password(WALLET_MAGIC, &forged(MODE_PASSWORD, m, t, p), PW)
                    .unwrap_err(),
                bounds,
                "m {m} t {t} p {p}"
            );
            // Refused without running Argon2 (which would take minutes or
            // gigabytes for the large values).
            assert!(started.elapsed() < std::time::Duration::from_secs(2));
            let kdf = Argon2Params {
                m_cost_kib: m,
                t_cost: t,
                p_cost: p,
            };
            assert!(!kdf_in_bounds(&kdf));
            assert_eq!(FileKey::from_password(PW, kdf).unwrap_err(), bounds);
        }
        // Inside the bounds the header passes and the password is tried.
        assert_eq!(
            FileKey::open_with_password(WALLET_MAGIC, &forged(MODE_PASSWORD, 1024, 1, 1), PW)
                .unwrap_err(),
            WalletError::Unlock
        );
        assert!(kdf_in_bounds(&Argon2Params::STRONG));
        assert!(kdf_in_bounds(&Argon2Params::TEST));
        // Unknown modes, and the seed mode in a wallet file.
        for mode in [0u8, MODE_SEED, 3, 255] {
            assert!(matches!(
                FileKey::open_with_password(WALLET_MAGIC, &forged(mode, 1024, 1, 1), PW),
                Err(WalletError::File(_))
            ));
        }
        // Another version.
        let mut v2 = sealed().1;
        v2[WALLET_MAGIC.len()] = 2;
        assert_eq!(
            FileKey::open_with_password(WALLET_MAGIC, &v2, PW).unwrap_err(),
            WalletError::File("unsupported file version".into())
        );
        let (key, _) = sealed();
        assert!(key.is_weak(), "test parameters are flagged as weak");
    }

    #[test]
    fn seed_mode_opens_with_the_phrase_alone() {
        let master = test_phrase(20).master_seed("");
        let key = FileKey::from_seed(&master).unwrap();
        let bytes = key.seal(RECOVERY_MAGIC, SECRET).unwrap();
        assert!(!FileKey::needs_password(RECOVERY_MAGIC, &bytes).unwrap());
        let (_, pt) = FileKey::open_with_seed(RECOVERY_MAGIC, &bytes, &master).unwrap();
        assert_eq!(&pt[..], SECRET);
        // Another phrase, another passphrase, or a password do not open it.
        for other in [
            test_phrase(21).master_seed(""),
            test_phrase(20).master_seed("x"),
        ] {
            assert_eq!(
                FileKey::open_with_seed(RECOVERY_MAGIC, &bytes, &other).unwrap_err(),
                WalletError::Unlock
            );
        }
        assert_eq!(
            FileKey::open_with_password(RECOVERY_MAGIC, &bytes, PW).unwrap_err(),
            WalletError::Unlock
        );
        for at in 0..bytes.len() {
            let mut d = bytes.clone();
            d[at] ^= 0x04;
            assert!(FileKey::open_with_seed(RECOVERY_MAGIC, &d, &master).is_err());
        }
        // A password-protected bundle does not open with the seed.
        let pw_key = FileKey::from_password(PW, Argon2Params::TEST).unwrap();
        let pw_bytes = pw_key.seal(RECOVERY_MAGIC, SECRET).unwrap();
        assert_eq!(
            FileKey::open_with_seed(RECOVERY_MAGIC, &pw_bytes, &master).unwrap_err(),
            WalletError::Unlock
        );
    }

    #[test]
    fn an_interrupted_write_leaves_the_old_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.wallet");
        let key = FileKey::from_password(PW, Argon2Params::TEST).unwrap();
        key.save(WALLET_MAGIC, &path, b"old state").unwrap();
        let old = std::fs::read(&path).unwrap();
        let new = key
            .seal(WALLET_MAGIC, b"new state, longer than the old")
            .unwrap();

        for fault in [WriteFault::AfterPartialWrite, WriteFault::BeforeRename] {
            assert!(matches!(
                write_atomic_fault(&path, &new, fault),
                Err(WalletError::File(_))
            ));
            // The wallet file is byte for byte the old one and still opens.
            assert_eq!(std::fs::read(&path).unwrap(), old, "{fault:?}");
            let (_, pt) = FileKey::open_with_password(WALLET_MAGIC, &old, PW).unwrap();
            assert_eq!(&pt[..], b"old state");
            // The crash left its temporary file behind; it is not the wallet.
            let tmp = sibling(&path, "tmp");
            assert!(tmp.exists());
            if fault == WriteFault::AfterPartialWrite {
                assert_eq!(std::fs::read(&tmp).unwrap().len(), new.len() / 2);
                assert!(
                    FileKey::open_with_password(WALLET_MAGIC, &std::fs::read(&tmp).unwrap(), PW)
                        .is_err()
                );
            }
        }
        // The next save replaces the file and leaves no temporary behind.
        write_atomic(&path, &new).unwrap();
        let (_, pt) =
            FileKey::open_with_password(WALLET_MAGIC, &read_file(&path).unwrap(), PW).unwrap();
        assert_eq!(&pt[..], b"new state, longer than the old");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["w.wallet"]);
        // An ordinary failure (the temporary name is taken by a directory)
        // also keeps the old file.
        std::fs::create_dir(sibling(&path, "tmp")).unwrap();
        assert!(write_atomic(&path, &old).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), new);
    }

    #[test]
    fn a_backup_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.wallet");
        write_new(&path, b"first").unwrap();
        assert_eq!(
            write_new(&path, b"second").unwrap_err(),
            WalletError::File("the destination exists already".into())
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert!(matches!(
            read_file(&dir.path().join("missing")),
            Err(WalletError::File(_))
        ));
    }

    #[test]
    fn the_key_prints_nothing_secret() {
        let (key, _) = sealed();
        let rendered = format!("{key:?}");
        assert!(rendered.contains("redacted"));
        assert!(!rendered.contains(&hex::encode(&key.key[..4])));
        assert!(!rendered.contains(&hex::encode(&key.salt[..4])));
        assert!(!rendered.contains("correct horse"));
    }
}
