//! The secret key file: the 128-byte seed of a PQ-DUAL key, encrypted under a
//! passphrase.
//!
//! The seed is never written in the clear (audit finding QBQ-S-2). The file
//! is one line of lower-case hexadecimal that encodes these 224 bytes:
//!
//! ```text
//! offset  size  field
//!      0     8  magic        "QBQSKENC"
//!      8     1  format       1
//!      9     1  class        1 production, 2 TEST
//!     10     1  role         1 release key, 2 root key
//!     11     1  kdf          1 = Argon2id, version 0x13
//!     12     4  memory       u32 little-endian, KiB
//!     16     4  passes       u32 little-endian
//!     20     4  lanes        u32 little-endian
//!     24    32  salt         random
//!     56    24  nonce        random
//!     80   144  sealed       XChaCha20-Poly1305 of the seed: 128 bytes of
//!                            ciphertext, then the 16-byte tag
//! ```
//!
//! The encryption key is `Argon2id(passphrase, salt, memory, passes, lanes)`,
//! 32 bytes; the passphrase is used as the bytes that were typed, without any
//! normalisation. The associated data of the AEAD is bytes 0..80, so the
//! class, the role and the parameters cannot be changed without the
//! passphrase. The file does not say which key it holds: nothing in it is
//! derived from the key except the ciphertext.
//!
//! Class and role are for the operator's safety, not secrets: a TEST key file
//! may be unlocked without a terminal and has light parameters, and the tool
//! refuses to sign anything for mainnet with it; a root key file is refused
//! where a release key is needed and the reverse.

use anyhow::{Result, anyhow, bail, ensure};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use qubiqoin_crypto::pqdual::SEED_LEN;
use rand_core::{OsRng, RngCore as _};
use zeroize::Zeroizing;

pub const MAGIC: [u8; 8] = *b"QBQSKENC";
pub const FORMAT: u8 = 1;
const KDF_ARGON2ID: u8 = 1;
const SALT_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
/// Everything before the sealed seed; the associated data.
pub const HEADER_LEN: usize = 80;
/// The decoded file.
pub const FILE_LEN: usize = HEADER_LEN + SEED_LEN + TAG_LEN;
/// The file as text: hexadecimal digits, without the line end.
pub const TEXT_LEN: usize = 2 * FILE_LEN;

/// What a key file may be used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A real key. Its passphrase is typed on a terminal, nowhere else.
    Production,
    /// A TEST key: light key derivation, a passphrase that may come from
    /// standard input, never valid for mainnet.
    Test,
}

/// Which of the two keys a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Signs manifests.
    Release,
    /// Signs key records and nothing else.
    Root,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Release => "release",
            Role::Root => "root",
        }
    }
}

/// Argon2id cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// Memory in KiB.
    pub memory: u32,
    pub passes: u32,
    pub lanes: u32,
}

/// What a production key file is made with: 1 GiB, 3 passes, 4 lanes. One
/// guess at the passphrase costs an attacker that much memory for about as
/// long as it costs the owner (seconds), which is what makes a stolen file
/// with a good passphrase useless.
pub const PRODUCTION_COST: Cost = Cost {
    memory: 1 << 20,
    passes: 3,
    lanes: 4,
};
/// The least a production key file may have been made with. A file below
/// this is refused before any work is done, so that a file whose parameters
/// were lowered by someone is never trusted.
pub const PRODUCTION_FLOOR: Cost = Cost {
    memory: 1 << 18,
    passes: 3,
    lanes: 1,
};
/// What a TEST key file is made with: 8 MiB, one pass.
pub const TEST_COST: Cost = Cost {
    memory: 8 << 10,
    passes: 1,
    lanes: 1,
};
/// No file may ask for more than this (4 GiB, 16 passes, 16 lanes): a
/// crafted file must not be able to exhaust the machine.
const CEILING: Cost = Cost {
    memory: 1 << 22,
    passes: 16,
    lanes: 16,
};

impl Cost {
    fn acceptable(self, class: Class) -> bool {
        let floor = match class {
            Class::Production => PRODUCTION_FLOOR,
            Class::Test => Cost {
                memory: 8,
                passes: 1,
                lanes: 1,
            },
        };
        (floor.memory..=CEILING.memory).contains(&self.memory)
            && (floor.passes..=CEILING.passes).contains(&self.passes)
            && (floor.lanes..=CEILING.lanes).contains(&self.lanes)
            && self.memory >= 8 * self.lanes
    }
}

/// The readable part of a key file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub class: Class,
    pub role: Role,
    pub cost: Cost,
}

/// A parsed key file: the header, and the bytes needed to open it.
pub struct KeyFile {
    pub header: Header,
    bytes: Zeroizing<[u8; FILE_LEN]>,
}

/// Whether `text` is the old key file: the bare seed in hexadecimal.
pub fn looks_like_a_bare_seed(text: &str) -> bool {
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    text.len() == 2 * SEED_LEN && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn derive_key(passphrase: &str, salt: &[u8], cost: Cost) -> Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(cost.memory, cost.passes, cost.lanes, Some(32))
        .map_err(|e| anyhow!("key derivation parameters: {e}"))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, &mut *key)
        .map_err(|e| anyhow!("key derivation failed: {e}"))?;
    Ok(key)
}

/// Encrypts `seed` under `passphrase` and returns the text of the key file,
/// with its line end. Salt and nonce come from the operating system.
pub fn seal(
    seed: &[u8; SEED_LEN],
    passphrase: &str,
    class: Class,
    role: Role,
    cost: Cost,
) -> Result<Zeroizing<String>> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    OsRng
        .try_fill_bytes(&mut salt)
        .and_then(|()| OsRng.try_fill_bytes(&mut nonce))
        .map_err(|_| anyhow!("the operating system random number generator failed"))?;
    seal_with(seed, passphrase, class, role, cost, &salt, &nonce)
}

/// [`seal`] with a given salt and nonce.
fn seal_with(
    seed: &[u8; SEED_LEN],
    passphrase: &str,
    class: Class,
    role: Role,
    cost: Cost,
    salt: &[u8; SALT_LEN],
    nonce: &[u8; NONCE_LEN],
) -> Result<Zeroizing<String>> {
    ensure!(
        cost.acceptable(class),
        "key derivation parameters out of range"
    );
    let mut file = Zeroizing::new([0u8; FILE_LEN]);
    file[..8].copy_from_slice(&MAGIC);
    file[8] = FORMAT;
    file[9] = match class {
        Class::Production => 1,
        Class::Test => 2,
    };
    file[10] = match role {
        Role::Release => 1,
        Role::Root => 2,
    };
    file[11] = KDF_ARGON2ID;
    file[12..16].copy_from_slice(&cost.memory.to_le_bytes());
    file[16..20].copy_from_slice(&cost.passes.to_le_bytes());
    file[20..24].copy_from_slice(&cost.lanes.to_le_bytes());
    file[24..56].copy_from_slice(salt);
    file[56..80].copy_from_slice(nonce);
    let key = derive_key(passphrase, salt, cost)?;
    let sealed = XChaCha20Poly1305::new((&*key).into())
        .encrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: seed,
                aad: &file[..HEADER_LEN],
            },
        )
        .map_err(|_| anyhow!("encrypting the key failed"))?;
    ensure!(
        sealed.len() == SEED_LEN + TAG_LEN,
        "internal error: sealed key length"
    );
    file[HEADER_LEN..].copy_from_slice(&sealed);
    let mut text = Zeroizing::new(String::with_capacity(TEXT_LEN + 1));
    text.push_str(&hex::encode(&file[..]));
    text.push('\n');
    Ok(text)
}

impl KeyFile {
    /// Parses the text of a key file. Nothing secret is needed for this, and
    /// no error says anything about the content beyond its shape.
    pub fn parse(text: &str) -> Result<Self> {
        // A byte-order mark and a CRLF are what Windows tools add.
        let text = text.trim().trim_start_matches('\u{feff}').trim();
        if looks_like_a_bare_seed(text) {
            bail!(
                "this file holds a key that is not encrypted (the format this tool wrote before \
                 it encrypted key files). It is not read. A key that was ever stored like this \
                 must be treated as exposed: generate a new one"
            );
        }
        let mut bytes = Zeroizing::new([0u8; FILE_LEN]);
        ensure!(
            text.len() == TEXT_LEN
                && text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && hex::decode_to_slice(text, &mut *bytes).is_ok(),
            "not a secret key file of this tool"
        );
        ensure!(bytes[..8] == MAGIC, "not a secret key file of this tool");
        ensure!(
            bytes[8] == FORMAT,
            "secret key file format {} is not supported (this tool reads format {FORMAT})",
            bytes[8]
        );
        let class = match bytes[9] {
            1 => Class::Production,
            2 => Class::Test,
            other => bail!("secret key file: unknown class {other}"),
        };
        let role = match bytes[10] {
            1 => Role::Release,
            2 => Role::Root,
            other => bail!("secret key file: unknown role {other}"),
        };
        ensure!(
            bytes[11] == KDF_ARGON2ID,
            "secret key file: unknown key derivation {}",
            bytes[11]
        );
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4"));
        let cost = Cost {
            memory: u32_at(12),
            passes: u32_at(16),
            lanes: u32_at(20),
        };
        ensure!(
            cost.acceptable(class),
            "secret key file: its key derivation parameters ({} KiB, {} passes, {} lanes) are \
             outside what this tool accepts for such a key; the file is not trusted",
            cost.memory,
            cost.passes,
            cost.lanes
        );
        let header = Header { class, role, cost };
        Ok(Self { header, bytes })
    }

    /// Decrypts the seed. Fails for a wrong passphrase and for a file that
    /// was changed anywhere; the two cannot be told apart.
    pub fn open(&self, passphrase: &str) -> Result<Zeroizing<[u8; SEED_LEN]>> {
        let key = derive_key(passphrase, &self.bytes[24..56], self.header.cost)?;
        let plain = XChaCha20Poly1305::new((&*key).into())
            .decrypt(
                XNonce::from_slice(&self.bytes[56..80]),
                Payload {
                    msg: &self.bytes[HEADER_LEN..],
                    aad: &self.bytes[..HEADER_LEN],
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| anyhow!("wrong passphrase, or the secret key file is damaged"))?;
        let mut seed = Zeroizing::new([0u8; SEED_LEN]);
        ensure!(
            plain.len() == SEED_LEN,
            "wrong passphrase, or the secret key file is damaged"
        );
        seed.copy_from_slice(&plain);
        Ok(seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TEST ONLY. A public seed; not a secret.
    const TEST_ONLY_SEED: [u8; SEED_LEN] = [0x54; SEED_LEN];
    const TEST_ONLY_PASSPHRASE: &str = "TEST-ONLY passphrase, public";
    /// The key file of the public TEST seed (128 bytes of 0x54) under the
    /// public TEST passphrase, as a TEST root key, with a salt of 32 bytes of
    /// 0x07 and a nonce of 24 bytes of 0x09. The same vector is in
    /// docs/spec/releases-and-upgrades.md.
    const KNOWN_ANSWER_FILE: &str = concat!(
        "514251534b454e43010202010020000001000000010000000707070707070707",
        "0707070707070707070707070707070707070707070707070909090909090909",
        "09090909090909090909090909090909dbeeb3edfa2a5bebb59675ed5f91ee5c",
        "940b5d81c615599ce105c608d5954de4fcd33d47015e4b04298e168816e70ad4",
        "b4036958fcee96d6933d7a31a4a3a2acfc8d41ef5122ffabd0baee701a475376",
        "a23bb7b1baffb7bcd08661ffb1f5d2a6a2853aabf896e448cc89f8da8123f4cb",
        "4e58f6699983e930a48ed4520d20078e4371d7d481e16dd25d2bce3cb0b2cf9d",
    );

    fn test_file(role: Role) -> Zeroizing<String> {
        seal_with(
            &TEST_ONLY_SEED,
            TEST_ONLY_PASSPHRASE,
            Class::Test,
            role,
            TEST_COST,
            &[7; SALT_LEN],
            &[9; NONCE_LEN],
        )
        .unwrap()
    }

    #[test]
    fn the_layout_is_the_documented_one() {
        let text = test_file(Role::Root);
        assert_eq!(text.len(), 449);
        assert!(text.ends_with('\n'));
        let bytes = hex::decode(text.trim()).unwrap();
        assert_eq!(bytes.len(), 224);
        assert_eq!(&bytes[..8], b"QBQSKENC");
        assert_eq!(bytes[8..12], [1, 2, 2, 1]);
        assert_eq!(bytes[12..16], 8192u32.to_le_bytes());
        assert_eq!(bytes[16..20], 1u32.to_le_bytes());
        assert_eq!(bytes[20..24], 1u32.to_le_bytes());
        assert_eq!(bytes[24..56], [7; 32]);
        assert_eq!(bytes[56..80], [9; 24]);
        // Nothing in the file says which key it holds: the public fingerprint
        // is not in it.
        let public = qubiqoin_crypto::pqdual::SecretBundle::from_seed(&TEST_ONLY_SEED).public();
        let fingerprint = qubiqoin_update::digest::sha3_256(&public.to_bytes());
        assert!(
            !bytes
                .windows(8)
                .any(|w| fingerprint.windows(8).any(|f| f == w))
        );
        // The seed is nowhere in the file, in any encoding the old format used.
        assert!(!bytes.windows(8).any(|w| w == [0x54; 8]));
        assert!(!text.contains("5454545454545454"));
        // The same input gives the same file; another salt, another file.
        assert_eq!(*test_file(Role::Root), *text);
        assert_eq!(text.trim(), KNOWN_ANSWER_FILE);
        let other = seal_with(
            &TEST_ONLY_SEED,
            TEST_ONLY_PASSPHRASE,
            Class::Test,
            Role::Root,
            TEST_COST,
            &[8; SALT_LEN],
            &[9; NONCE_LEN],
        )
        .unwrap();
        assert_ne!(other[160..], text[160..]);
        // A known answer for a second implementation
        // (docs/spec/releases-and-upgrades.md, "The secret key file"): the
        // key Argon2id derives for this passphrase, salt and cost, and the
        // SHA3-256 of the whole file text.
        assert_eq!(
            hex::encode(*derive_key(TEST_ONLY_PASSPHRASE, &[7; SALT_LEN], TEST_COST).unwrap()),
            "c6d5e8a1a9c8ff430fac413b31e20807627c8a4fc09c678dccc98828c6076bd3"
        );
        assert_eq!(
            hex::encode(qubiqoin_update::digest::sha3_256(text.as_bytes())),
            "fce91d2483b41497ea80c440fa7db774a02c3b7737ae009e00a06372f0e1af30"
        );
    }

    #[test]
    fn it_opens_with_its_passphrase_and_with_nothing_else() {
        let text = test_file(Role::Release);
        let file = KeyFile::parse(&text).unwrap();
        assert_eq!(
            file.header,
            Header {
                class: Class::Test,
                role: Role::Release,
                cost: TEST_COST,
            }
        );
        assert_eq!(*file.open(TEST_ONLY_PASSPHRASE).unwrap(), TEST_ONLY_SEED);
        // As Windows tools write it: byte-order mark, CRLF.
        let windows = format!("\u{feff}{}\r\n", text.trim());
        assert_eq!(
            *KeyFile::parse(&windows)
                .unwrap()
                .open(TEST_ONLY_PASSPHRASE)
                .unwrap(),
            TEST_ONLY_SEED
        );
        for wrong in [
            "",
            "TEST-ONLY passphrase, public ",
            " TEST-ONLY passphrase, public",
            "test-only passphrase, public",
            "TEST-ONLY passphrase, publi",
        ] {
            let error = file.open(wrong).unwrap_err().to_string();
            assert_eq!(error, "wrong passphrase, or the secret key file is damaged");
        }
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        let text = test_file(Role::Release);
        let good = hex::decode(text.trim()).unwrap();
        // One bit in every byte of the file: the header (class, role, cost,
        // salt, nonce) is associated data, the rest is ciphertext and tag.
        for at in 0..good.len() {
            let mut bytes = good.clone();
            bytes[at] ^= 0x01;
            let opened =
                KeyFile::parse(&hex::encode(&bytes)).and_then(|f| f.open(TEST_ONLY_PASSPHRASE));
            assert!(opened.is_err(), "byte {at} was changed and the file opened");
        }
        // Role and class in particular: a root key file cannot be relabelled
        // as a release key file, nor a TEST file as a production file.
        let mut relabelled = good.clone();
        relabelled[10] = 2;
        let file = KeyFile::parse(&hex::encode(&relabelled)).unwrap();
        assert_eq!(file.header.role, Role::Root);
        assert!(file.open(TEST_ONLY_PASSPHRASE).is_err());
    }

    #[test]
    fn files_that_are_not_key_files_are_refused_by_their_shape() {
        let text = test_file(Role::Release);
        let good = hex::decode(text.trim()).unwrap();
        let with = |at: usize, value: u8| {
            let mut bytes = good.clone();
            bytes[at] = value;
            KeyFile::parse(&hex::encode(bytes))
                .err()
                .map(|e| e.to_string())
        };
        assert!(with(0, b'X').unwrap().contains("not a secret key file"));
        assert!(with(8, 2).unwrap().contains("format 2 is not supported"));
        assert!(with(9, 0).unwrap().contains("unknown class"));
        assert!(with(9, 3).unwrap().contains("unknown class"));
        assert!(with(10, 0).unwrap().contains("unknown role"));
        assert!(with(11, 2).unwrap().contains("unknown key derivation"));
        for bad in [
            String::new(),
            "xyz".to_string(),
            text.trim()[2..].to_string(),
            format!("{}00", text.trim()),
            text.trim().to_uppercase(),
            format!("{0}\n{0}", text.trim()),
        ] {
            assert!(KeyFile::parse(&bad).is_err(), "{}", bad.len());
        }
        // The old format: the bare seed. Refused, with an explanation that
        // does not repeat it.
        let bare = hex::encode(TEST_ONLY_SEED);
        assert!(looks_like_a_bare_seed(&bare));
        assert!(looks_like_a_bare_seed(&format!("\u{feff}{bare}\r\n")));
        assert!(!looks_like_a_bare_seed(&text));
        let error = KeyFile::parse(&bare).err().unwrap().to_string();
        assert!(error.contains("not encrypted"), "{error}");
        assert!(!error.contains("5454"), "{error}");
    }

    #[test]
    fn weak_or_absurd_parameters_are_refused_before_any_work() {
        let text = test_file(Role::Release);
        let good = hex::decode(text.trim()).unwrap();
        let with_cost = |class: u8, cost: Cost| {
            let mut bytes = good.clone();
            bytes[9] = class;
            bytes[12..16].copy_from_slice(&cost.memory.to_le_bytes());
            bytes[16..20].copy_from_slice(&cost.passes.to_le_bytes());
            bytes[20..24].copy_from_slice(&cost.lanes.to_le_bytes());
            KeyFile::parse(&hex::encode(bytes))
        };
        // A production file with the light TEST cost, or below the floor in
        // any one parameter: not trusted.
        let floor = PRODUCTION_FLOOR;
        for cost in [
            TEST_COST,
            Cost {
                memory: floor.memory - 1,
                ..PRODUCTION_COST
            },
            Cost {
                passes: floor.passes - 1,
                ..PRODUCTION_COST
            },
            Cost {
                lanes: 0,
                ..PRODUCTION_COST
            },
        ] {
            let error = with_cost(1, cost).err().unwrap().to_string();
            assert!(error.contains("not trusted"), "{cost:?}: {error}");
        }
        assert!(with_cost(1, PRODUCTION_COST).is_ok());
        assert!(with_cost(1, PRODUCTION_FLOOR).is_ok());
        // Above the ceiling, for either class: refused at once (a crafted
        // file that asks for terabytes must not be obeyed).
        let started = std::time::Instant::now();
        for class in [1, 2] {
            for cost in [
                Cost {
                    memory: u32::MAX,
                    ..PRODUCTION_COST
                },
                Cost {
                    passes: 17,
                    ..PRODUCTION_COST
                },
                Cost {
                    lanes: 17,
                    ..PRODUCTION_COST
                },
                Cost {
                    memory: 8,
                    passes: 1,
                    lanes: 2,
                },
            ] {
                assert!(with_cost(class, cost).is_err(), "{class} {cost:?}");
            }
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(PRODUCTION_COST.acceptable(Class::Production));
        assert!(!TEST_COST.acceptable(Class::Production));
        assert!(TEST_COST.acceptable(Class::Test));
        assert!(
            seal(
                &TEST_ONLY_SEED,
                TEST_ONLY_PASSPHRASE,
                Class::Production,
                Role::Release,
                TEST_COST
            )
            .is_err()
        );
    }

    /// The real cost of a production key file, once: 1 GiB and three passes.
    #[test]
    fn a_production_file_round_trips_at_the_production_cost() {
        let started = std::time::Instant::now();
        let text = seal(
            &TEST_ONLY_SEED,
            "TEST-ONLY passphrase: sixteen characters or more",
            Class::Production,
            Role::Root,
            PRODUCTION_COST,
        )
        .unwrap();
        let sealing = started.elapsed();
        let file = KeyFile::parse(&text).unwrap();
        assert_eq!(file.header.class, Class::Production);
        assert_eq!(file.header.role, Role::Root);
        assert_eq!(file.header.cost, PRODUCTION_COST);
        assert_eq!(
            *file
                .open("TEST-ONLY passphrase: sixteen characters or more")
                .unwrap(),
            TEST_ONLY_SEED
        );
        assert!(
            file.open("TEST-ONLY passphrase: sixteen characters or mor")
                .is_err()
        );
        // Random salt and nonce: two files of one key share nothing but the
        // header.
        let again = seal(
            &TEST_ONLY_SEED,
            "TEST-ONLY passphrase: sixteen characters or more",
            Class::Test,
            Role::Root,
            TEST_COST,
        )
        .unwrap();
        assert_ne!(again[48..112], text[48..112]);
        // The derivation is slow on purpose.
        assert!(
            sealing > std::time::Duration::from_millis(200),
            "{sealing:?}"
        );
    }
}
