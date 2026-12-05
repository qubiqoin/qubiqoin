// Derived from Genoryn Krypton (apps/krypton-release/src/main.rs); see NOTICE.

//! The subcommands. Each returns the text for standard output, or an error;
//! `main` turns an error into a non-zero exit status. Warnings go to standard
//! error.
//!
//! Nothing here ever puts secret key material or a passphrase into an error
//! message, a return value, standard output or standard error.

use crate::cli::{Cli, Command, KeyRole};
use crate::keyfile::{self, Class, KeyFile, Role};
use crate::passphrase::Passphrases;
use crate::secure_file::create_private;
use crate::signlog::{Entry, SigningLog, Verdict};
use anyhow::{Context, Result, anyhow, bail, ensure};
use qubiqoin_crypto::pqdual::{self, KeyBundle, RELEASE_SIG_LEN, SEED_LEN, SecretBundle};
use qubiqoin_update::manifest::{
    Asset, MAX_MANIFEST_LEN, Manifest, ManifestDocument, Network, PROJECT_ID, Platform,
    ROLLOUT_ALL, Rollout, RolloutStep, offset_text, share_text, validate_asset_name,
};
use qubiqoin_update::rotation::MAX_KEY_RECORD_LEN;
use qubiqoin_update::{
    KeyAction, KeyRecord, Version, digest, fingerprint, parse_public_key_text, public_key_text,
    utc_text,
};
use rand_core::{OsRng, RngCore as _};
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Largest secret or public key file that is read: the text is 449 and 5315
/// bytes; anything much longer is not a key file.
const MAX_KEY_FILE_LEN: u64 = 16 * 1024;

pub fn run(cli: Cli, passphrases: &mut dyn Passphrases) -> Result<String> {
    match cli.command {
        Command::Keygen {
            out_secret,
            out_public,
            role,
            test_only,
        } => keygen(
            &out_secret,
            &out_public,
            match role {
                KeyRole::Release => Role::Release,
                KeyRole::Root => Role::Root,
            },
            if test_only {
                Class::Test
            } else {
                Class::Production
            },
            passphrases,
        ),
        Command::Fingerprint { public } => fingerprint_of(&public),
        Command::Manifest {
            version,
            network,
            mandatory,
            notes_url,
            min_supported,
            sequence,
            created,
            lifetime_days,
            rollout,
            rollout_start,
            halt,
            out,
            assets,
        } => manifest(
            &ManifestRequest {
                version: &version,
                network: &network,
                mandatory,
                notes_url: &notes_url,
                min_supported: &min_supported,
                sequence,
                created,
                lifetime_days,
                rollout: if halt {
                    RolloutRequest::Halt
                } else {
                    RolloutRequest::Steps {
                        text: &rollout,
                        start: rollout_start,
                    }
                },
                assets: &assets,
            },
            &out,
        ),
        Command::Sign {
            secret,
            manifest,
            out,
            log,
        } => sign(&secret, &manifest, &out, log.as_deref(), passphrases),
        Command::Verify {
            public,
            manifest,
            sig,
            asset,
            expect_fingerprint,
        } => verify(
            &public,
            &manifest,
            &sig,
            &asset,
            expect_fingerprint.as_deref(),
        ),
        Command::Rotate {
            root_secret,
            epoch,
            new_public,
            out,
            log,
            created,
        } => key_record(
            &root_secret,
            epoch,
            Some(&new_public),
            &out,
            log.as_deref(),
            created,
            passphrases,
        ),
        Command::Revoke {
            root_secret,
            epoch,
            out,
            log,
            created,
        } => key_record(
            &root_secret,
            epoch,
            None,
            &out,
            log.as_deref(),
            created,
            passphrases,
        ),
        Command::VerifyKeyRecord {
            root_public,
            record,
            sig,
            expect_fingerprint,
        } => verify_key_record(&root_public, &record, &sig, expect_fingerprint.as_deref()),
        Command::CheckKey { secret, public } => check_key(&secret, &public, passphrases),
        Command::Sums { dir } => sums(&dir),
    }
}

fn exists(path: &Path) -> bool {
    // Also true for a dangling symbolic link.
    path.symlink_metadata().is_ok()
}

fn now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .context("the system clock is before 1970")?
        .as_secs())
}

/// Reads a whole file of at most `max` bytes.
fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path).with_context(|| path.display().to_string())?;
    let mut data = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut data)
        .with_context(|| path.display().to_string())?;
    ensure!(
        data.len() as u64 <= max,
        "{} is larger than {max} bytes",
        path.display()
    );
    Ok(data)
}

/// Creates `path` with `data`. Never overwrites.
fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("{}: refusing to overwrite", path.display()))?;
    file.write_all(data)
        .and_then(|()| file.sync_all())
        .with_context(|| path.display().to_string())
}

/// `path` with `suffix` added to its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

// ------------------------------------------------------------- secret keys

/// A key that is ready to sign.
struct Unlocked {
    key: SecretBundle,
    public: KeyBundle,
}

/// Where a secret key comes from, examined without needing the secret: the
/// file's header, or the fact that it will be read from standard input.
enum SecretSource {
    Stdin,
    File { path: PathBuf, file: Box<KeyFile> },
}

impl SecretSource {
    /// Looks at `source` (a path, or `-`). Reads the key file's header; asks
    /// for nothing and decrypts nothing.
    fn examine(source: &str, role: Role) -> Result<Self> {
        if source == "-" {
            return Ok(SecretSource::Stdin);
        }
        let path = PathBuf::from(source);
        // The error names the file, never its content.
        let bytes = read_bounded(&path, MAX_KEY_FILE_LEN).map_err(|e| {
            anyhow!(
                "cannot read the secret key file {source}: {}",
                e.root_cause()
            )
        })?;
        let bytes = Zeroizing::new(bytes);
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| anyhow!("{source} is not a secret key file of this tool"))?;
        let file = KeyFile::parse(text).with_context(|| source.to_string())?;
        ensure!(
            file.header.role == role,
            "{source} holds a {} key; this command needs the {} key",
            file.header.role.as_str(),
            role.as_str()
        );
        Ok(SecretSource::File {
            path,
            file: Box::new(file),
        })
    }

    /// What kind of key file this is; `None` for a key from standard input.
    fn class(&self) -> Option<Class> {
        match self {
            SecretSource::Stdin => None,
            SecretSource::File { file, .. } => Some(file.header.class),
        }
    }

    /// The signing log of this key: the one named, or the one next to the
    /// key file. A key from standard input has no place of its own.
    fn log_path(&self, named: Option<&Path>) -> Result<PathBuf> {
        match (named, self) {
            (Some(path), _) => Ok(path.to_path_buf()),
            (None, SecretSource::File { path, .. }) => Ok(SigningLog::beside(path)),
            (None, SecretSource::Stdin) => bail!(
                "--log FILE is required when the key is read from standard input: the tool \
                 must know what this key has signed before"
            ),
        }
    }

    /// Asks for the passphrase (or reads the seed from standard input) and
    /// returns the key.
    fn unlock(self, role: Role, passphrases: &mut dyn Passphrases) -> Result<Unlocked> {
        let seed = match self {
            SecretSource::Stdin => read_seed_from_stdin()?,
            SecretSource::File { path, file } => {
                let what = format!("the {} key in {}", role.as_str(), path.display());
                let passphrase = passphrases.unlock(file.header.class, &what)?;
                file.open(&passphrase)
                    .with_context(|| path.display().to_string())?
            }
        };
        let key = SecretBundle::from_seed(&seed);
        drop(seed);
        let public = key.public();
        Ok(Unlocked { key, public })
    }
}

/// Reads the bare 128-byte seed, as hexadecimal, from standard input: the
/// way in for a key that is kept on an offline medium or device and is never
/// stored on this machine.
fn read_seed_from_stdin() -> Result<Zeroizing<[u8; SEED_LEN]>> {
    let mut text = Zeroizing::new(String::with_capacity(MAX_KEY_FILE_LEN as usize + 1));
    std::io::stdin()
        .lock()
        .take(MAX_KEY_FILE_LEN)
        .read_to_string(&mut text)
        .map_err(|e| {
            anyhow!(
                "cannot read the secret key from standard input: {}",
                e.kind()
            )
        })?;
    parse_seed(&text)
}

fn parse_seed(text: &str) -> Result<Zeroizing<[u8; SEED_LEN]>> {
    // A byte-order mark is not part of the key (Windows PowerShell adds one to pipes).
    let hex_text = text.trim().trim_start_matches('\u{feff}').trim();
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    ensure!(
        hex_text.len() == 2 * SEED_LEN && hex::decode_to_slice(hex_text, &mut *seed).is_ok(),
        "the secret key on standard input is not {SEED_LEN} bytes of hexadecimal"
    );
    Ok(seed)
}

/// A TEST key signs nothing that mainnet wallets would act on.
fn refuse_test_key_on_mainnet(class: Option<Class>, network: Network) -> Result<()> {
    ensure!(
        !(class == Some(Class::Test) && network == Network::Mainnet),
        "this is a TEST key (made with --test-only); it does not sign anything for mainnet"
    );
    Ok(())
}

/// Both signature components over `message`, checked before they are used.
fn sign_checked(key: &Unlocked, message: &[u8]) -> Result<Vec<u8>> {
    let signature =
        pqdual::try_sign_release(&key.key, message).map_err(|_| anyhow!("signing failed"))?;
    ensure!(
        signature.len() == RELEASE_SIG_LEN
            && qubiqoin_update::verify_detached(&key.public, message, &signature),
        "the fresh signature does not verify; nothing was written"
    );
    Ok(signature)
}

// ------------------------------------------------------------------ keygen

/// `keygen`: a new key from 128 bytes of operating-system randomness, written
/// encrypted under a passphrase. The returned text is the public fingerprint
/// and a newline, nothing else.
pub fn keygen(
    out_secret: &Path,
    out_public: &Path,
    role: Role,
    class: Class,
    passphrases: &mut dyn Passphrases,
) -> Result<String> {
    ensure!(
        out_secret != out_public,
        "the secret and the public key need two different files"
    );
    // Before anything is asked or generated: a key file is never replaced.
    for path in [out_secret, out_public] {
        ensure!(
            !exists(path),
            "{} exists; refusing to overwrite a key file",
            path.display()
        );
    }
    let passphrase = passphrases.choose(class, &format!("the new {} key", role.as_str()))?;

    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    OsRng
        .try_fill_bytes(&mut *seed)
        .map_err(|_| anyhow!("the operating system random number generator failed"))?;
    ensure!(
        seed.iter().any(|b| *b != 0),
        "the operating system random number generator returned only zeros"
    );
    let key = SecretBundle::from_seed(&seed);
    let public = key.public();

    // The key must work before anybody relies on it.
    let probe = b"qubiqoin-release keygen self-test";
    let signature = pqdual::try_sign_release(&key, probe)
        .map_err(|_| anyhow!("the new key failed its signing self-test"))?;
    ensure!(
        qubiqoin_update::verify_detached(&public, probe, &signature),
        "the new key failed its self-test; nothing was written"
    );
    drop(key);

    let cost = match class {
        Class::Production => keyfile::PRODUCTION_COST,
        Class::Test => keyfile::TEST_COST,
    };
    let secret_text = keyfile::seal(&seed, &passphrase, class, role, cost)?;
    // What will be written must open with the passphrase that was typed and
    // give back the key, before a single byte is on disk.
    let reopened = KeyFile::parse(&secret_text)
        .and_then(|file| file.open(&passphrase))
        .context("internal error: the new key file does not open")?;
    ensure!(
        *reopened == *seed,
        "internal error: the new key file holds another key"
    );
    drop(reopened);
    drop(seed);
    drop(passphrase);

    // The file is created owner-only first; the encrypted key goes in afterwards.
    let mut file = create_private(out_secret).with_context(|| {
        format!(
            "{}: cannot create the secret key file",
            out_secret.display()
        )
    })?;
    let written = file
        .write_all(secret_text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let written = written
        .with_context(|| out_secret.display().to_string())
        .and_then(|()| write_new(out_public, public_key_text(&public).as_bytes()));
    if let Err(e) = written {
        // Half a key pair is of no use; the unfinished secret is removed.
        let _ = std::fs::remove_file(out_secret);
        return Err(e);
    }
    if class == Class::Test {
        eprintln!(
            "qubiqoin-release: note: this is a TEST {} key. It never signs anything for \
             mainnet. Do not use it for anything users receive.",
            role.as_str()
        );
    }
    Ok(format!("{}\n", fingerprint(&public)))
}

fn read_public(path: &Path) -> Result<KeyBundle> {
    let bytes = read_bounded(path, MAX_KEY_FILE_LEN)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| anyhow!("{} is not a public key file", path.display()))?;
    parse_public_key_text(text).with_context(|| path.display().to_string())
}

/// `fingerprint`: SHA3-256 of the public key bundle, hexadecimal.
pub fn fingerprint_of(public: &Path) -> Result<String> {
    Ok(format!("{}\n", fingerprint(&read_public(public)?)))
}

/// `check-key`: opens a secret key file (or a backup copy of one) and says
/// whether it holds the secret half of `public`. Writes nothing.
pub fn check_key(
    secret: &Path,
    public: &Path,
    passphrases: &mut dyn Passphrases,
) -> Result<String> {
    let expected = read_public(public)?;
    let source = secret
        .to_str()
        .ok_or_else(|| anyhow!("{} is not a usable path", secret.display()))?;
    ensure!(
        source != "-",
        "check-key reads a secret key file, not standard input"
    );
    // Either role is fine here; the file says which it is.
    let examined = SecretSource::examine(source, Role::Release)
        .or_else(|_| SecretSource::examine(source, Role::Root))?;
    let SecretSource::File { file, .. } = &examined else {
        bail!("check-key reads a secret key file");
    };
    let header = file.header.clone();
    let unlocked = examined.unlock(header.role, passphrases)?;
    ensure!(
        unlocked.public == expected,
        "MISMATCH: {} opens with this passphrase, but the key in it ({}) is not the secret \
         half of {} ({})",
        secret.display(),
        fingerprint(&unlocked.public),
        public.display(),
        fingerprint(&expected)
    );
    sign_checked(&unlocked, b"qubiqoin-release check-key self-test")?;
    Ok(format!(
        "OK: {} opens with this passphrase and holds the secret half of the {}{} key {}\n\
         OK: the key signs and its signature verifies with {}\n",
        secret.display(),
        if header.class == Class::Test {
            "TEST "
        } else {
            ""
        },
        header.role.as_str(),
        fingerprint(&expected),
        public.display(),
    ))
}

// ---------------------------------------------------------------- manifest

/// What `manifest` is asked to build.
pub struct ManifestRequest<'a> {
    pub version: &'a str,
    pub network: &'a str,
    pub mandatory: bool,
    pub notes_url: &'a str,
    pub min_supported: &'a str,
    pub sequence: u64,
    pub created: Option<u64>,
    pub lifetime_days: u32,
    pub rollout: RolloutRequest<'a>,
    pub assets: &'a [String],
}

/// `--rollout` and `--rollout-start`, or `--halt`.
#[derive(Clone, Copy, Debug)]
pub enum RolloutRequest<'a> {
    Steps {
        /// `default`, `immediate`, or `OFFSET=PERCENT,...`.
        text: &'a str,
        /// Default: the issue time.
        start: Option<u64>,
    },
    Halt,
}

/// An offset of `--rollout`: digits and a unit `s`, `m`, `h` or `d`; `0`
/// alone needs none.
fn parse_offset(text: &str) -> Result<u32> {
    let text = text.trim();
    if text == "0" {
        return Ok(0);
    }
    let (digits, unit) = text.split_at(text.len().saturating_sub(1));
    let seconds: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => bail!("offset {text:?}: give a number with s, m, h or d, for example 30m or 6h"),
    };
    ensure!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "offset {text:?}: give a number with s, m, h or d, for example 30m or 6h"
    );
    let value: u64 = digits.parse().with_context(|| format!("offset {text:?}"))?;
    value
        .checked_mul(seconds)
        .and_then(|s| u32::try_from(s).ok())
        .ok_or_else(|| anyhow!("offset {text:?} is too large"))
}

/// A percentage of `--rollout` with at most two decimals (`1`, `0.5`,
/// `12.25`, `100`, with or without `%`), as installations per ten thousand.
fn parse_percent(text: &str) -> Result<u16> {
    let text = text.trim().trim_end_matches('%').trim();
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    ensure!(
        !whole.is_empty() && digits(whole) && part.len() <= 2 && digits(part),
        "share {text:?}: give a percentage with at most two decimals, for example 1, 0.5 or 100"
    );
    let whole: u32 = whole.parse().with_context(|| format!("share {text:?}"))?;
    let part: u32 = format!("{part:0<2}").parse().unwrap_or(0);
    let share = whole.saturating_mul(100).saturating_add(part);
    ensure!(
        (1..=u32::from(ROLLOUT_ALL)).contains(&share),
        "share {text:?}: between 0.01 and 100 percent"
    );
    Ok(share as u16)
}

/// The rollout a request asks for.
pub fn build_rollout(
    request: &RolloutRequest<'_>,
    created: u64,
    mandatory: bool,
) -> Result<Rollout> {
    let (text, start) = match request {
        RolloutRequest::Halt => return Ok(Rollout::Halted),
        RolloutRequest::Steps { text, start } => (text.trim(), start.unwrap_or(created)),
    };
    match text {
        "default" => return Ok(Rollout::standard(start, mandatory)),
        "immediate" => return Ok(Rollout::immediate(start)),
        _ => {}
    }
    let mut steps = Vec::new();
    for item in text.split(',') {
        let (offset, share) = item.split_once('=').ok_or_else(|| {
            anyhow!(
                "--rollout {text:?}: default, immediate, or steps OFFSET=PERCENT separated by \
                 commas, for example 0=1,1h=10,6h=100"
            )
        })?;
        steps.push(RolloutStep {
            offset: parse_offset(offset).context("--rollout")?,
            share: parse_percent(share).context("--rollout")?,
        });
    }
    Ok(Rollout::Staged { start, steps })
}

/// The file name a release file has by convention. A file with this name can
/// be given to `manifest` without naming its platform.
pub fn conventional_name(platform: Platform, version: &Version) -> String {
    match platform {
        Platform::WindowsX64Setup => format!("QUBIQOIN-{version}-windows-x64-setup.exe"),
        Platform::WindowsX64Portable => format!("QUBIQOIN-{version}-windows-x64-portable.zip"),
        Platform::LinuxX64Deb => format!("qubiqoin_{version}_amd64.deb"),
        Platform::LinuxX64Tar => format!("qubiqoin-{version}-linux-x64.tar.gz"),
        Platform::HiveosX64 => format!("qubiqoin-{version}-hiveos-x64.tar.gz"),
    }
}

fn file_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("{} has no usable file name", path.display()))
}

/// `PLATFORM=FILE`, or a file whose name is the conventional one.
fn resolve_asset(spec: &str, version: &Version) -> Result<(Platform, PathBuf)> {
    if let Some((platform, path)) = spec.split_once('=')
        && let Ok(platform) = platform.parse::<Platform>()
    {
        return Ok((platform, PathBuf::from(path)));
    }
    let path = PathBuf::from(spec);
    let name = file_name(&path)?;
    Platform::ALL
        .into_iter()
        .find(|p| conventional_name(*p, version) == name)
        .map(|p| (p, path.clone()))
        .ok_or_else(|| {
            anyhow!(
                "cannot tell the platform of {name}: give it as PLATFORM={spec}, or use the \
                 conventional file name (for example {})",
                conventional_name(Platform::WindowsX64Setup, version)
            )
        })
}

/// Builds the manifest for a request, hashing every file: format 4, with
/// the rollout asked for.
pub fn build_manifest(request: &ManifestRequest<'_>) -> Result<ManifestDocument> {
    let version = Version::parse_tag(request.version).context("--version")?;
    let min_supported = Version::parse_tag(request.min_supported).context("--min-supported")?;
    let network: Network = request.network.parse().context("--network")?;
    ensure!(request.sequence >= 1, "--sequence must be at least 1");
    let created = match request.created {
        Some(created) => created,
        None => now()?,
    };
    let lifetime = request
        .lifetime_days
        .checked_mul(86_400)
        .context("--lifetime-days")?;
    let mut assets = Vec::new();
    for spec in request.assets {
        let (platform, path) = resolve_asset(spec, &version)?;
        let name = file_name(&path)?.to_string();
        validate_asset_name(&name).with_context(|| format!("file name {name:?}"))?;
        ensure!(path.is_file(), "{} is not a file", path.display());
        let digests = digest::of_file(&path).with_context(|| path.display().to_string())?;
        assets.push(Asset {
            platform,
            name,
            length: digests.length,
            sha256: digests.sha256,
            sha3_256: digests.sha3_256,
        });
    }
    // Canonical order. Two files for one platform are caught by `encode`.
    assets.sort_by_key(|a| a.platform.id());
    let manifest = Manifest {
        network,
        version,
        min_supported,
        sequence: request.sequence,
        created,
        lifetime,
        mandatory: request.mandatory,
        notes_url: request.notes_url.to_string(),
        assets,
    };
    manifest.validate()?;
    let rollout = build_rollout(&request.rollout, created, request.mandatory)?;
    rollout
        .validate(manifest.expires())
        .map_err(|e| anyhow!("--rollout: {e}"))?;
    Ok(ManifestDocument::new(manifest, rollout))
}

/// A readable account of a manifest.
fn describe(document: &ManifestDocument, bytes: &[u8]) -> String {
    let manifest = &document.manifest;
    let mut out = String::new();
    let mut line = |name: &str, value: String| {
        writeln!(out, "  {name:<14}{value}").expect("writing to a string");
    };
    line("project", PROJECT_ID.to_string());
    line("network", manifest.network.to_string());
    line("product", manifest.product().to_string());
    line("channel", manifest.channel().to_string());
    line("version", manifest.version.to_string());
    line("sequence", manifest.sequence.to_string());
    line("mandatory", manifest.mandatory.to_string());
    line("min-supported", manifest.min_supported.to_string());
    line(
        "created",
        format!("{} ({})", manifest.created, utc_text(manifest.created)),
    );
    line(
        "expires",
        format!(
            "{} ({}), {} days after it was created",
            manifest.expires(),
            utc_text(manifest.expires()),
            manifest.lifetime / 86_400
        ),
    );
    line("format", document.format().to_string());
    match document.schedule() {
        Rollout::Halted => line(
            "rollout",
            format!(
                "halted: installations that do not run {} do not install it",
                manifest.version
            ),
        ),
        Rollout::Staged { start, steps } => {
            line(
                "rollout",
                format!(
                    "staged from {start} ({}){}",
                    utc_text(start),
                    if document.rollout.is_none() {
                        ", everybody at once (format 3)"
                    } else {
                        ""
                    }
                ),
            );
            for s in &steps {
                line(
                    "  step",
                    format!(
                        "{} at {} ({}), {} after the start",
                        share_text(s.share),
                        start.saturating_add(u64::from(s.offset)),
                        utc_text(start.saturating_add(u64::from(s.offset))),
                        offset_text(s.offset)
                    ),
                );
            }
        }
    }
    line("notes", manifest.notes_url.clone());
    for asset in &manifest.assets {
        line("asset", format!("{} ({})", asset.name, asset.platform));
        line("  length", format!("{} bytes", asset.length));
        line("  sha256", hex::encode(asset.sha256));
        line("  sha3-256", hex::encode(asset.sha3_256));
    }
    line(
        "manifest",
        format!(
            "{} bytes, sha3-256 {}",
            bytes.len(),
            hex::encode(digest::sha3_256(bytes))
        ),
    );
    out
}

/// What is odd about the times of a manifest, seen from this machine's
/// clock. Nothing here stops the tool: the operator may have a reason, and a
/// wrong clock on this machine must not block a release. It is said aloud.
fn time_warnings(document: &ManifestDocument, now: u64) -> Vec<String> {
    let manifest = &document.manifest;
    let mut warnings = Vec::new();
    let day = 86_400;
    if let Some(Rollout::Staged { start, .. }) = &document.rollout {
        if start.saturating_add(day) < manifest.created || *start > manifest.created + day {
            warnings.push(format!(
                "the rollout starts on {}, more than a day from the issue time {}: is \
                 --rollout-start what you meant?",
                utc_text(*start),
                utc_text(manifest.created)
            ));
        }
        match document.schedule().complete_at() {
            Some(done) if done > manifest.expires() => warnings.push(format!(
                "the rollout reaches everybody on {}, after the manifest expires on {}: re-issue \
                 it before then with the same --rollout-start",
                utc_text(done),
                utc_text(manifest.expires())
            )),
            Some(_) => {}
            None => warnings.push(format!(
                "the rollout is held at {}: the other installations do not install {} until a \
                 later manifest extends it",
                share_text(document.schedule().share_at(u64::MAX)),
                manifest.version
            )),
        }
    }
    if manifest.created > now.saturating_add(day) {
        warnings.push(format!(
            "the manifest is issued {} days in the future ({}); wallets will believe it until \
             {}. Is the clock of this machine right, and --created what you meant?",
            (manifest.created - now) / day,
            utc_text(manifest.created),
            utc_text(manifest.expires())
        ));
    } else if manifest.created.saturating_add(day) < now {
        warnings.push(format!(
            "the manifest was issued {} days ago ({}); part of its lifetime is already gone",
            (now - manifest.created) / day,
            utc_text(manifest.created)
        ));
    }
    if manifest.expires() <= now {
        warnings.push(format!(
            "the manifest expired on {}: every wallet refuses it",
            utc_text(manifest.expires())
        ));
    }
    warnings
}

fn warn(warnings: &[String]) {
    for warning in warnings {
        eprintln!("qubiqoin-release: warning: {warning}");
    }
}

/// `manifest`: writes the canonical manifest bytes to `out`.
pub fn manifest(request: &ManifestRequest<'_>, out: &Path) -> Result<String> {
    ensure!(
        !exists(out),
        "{} exists; refusing to overwrite",
        out.display()
    );
    let document = build_manifest(request)?;
    let bytes = document.encode()?;
    // What was written must read back as what was meant.
    ensure!(
        ManifestDocument::parse(&bytes).ok().as_ref() == Some(&document),
        "internal error: the manifest does not round-trip"
    );
    write_new(out, &bytes)?;
    warn(&time_warnings(&document, now()?));
    Ok(format!(
        "wrote {}\n{}",
        out.display(),
        describe(&document, &bytes)
    ))
}

// --------------------------------------------------------- sign and verify

/// `sign`: both signature components over the exact bytes of the manifest
/// file, written as `ml_sig || slh_sig`.
pub fn sign(
    secret: &str,
    manifest_path: &Path,
    out: &Path,
    log: Option<&Path>,
    passphrases: &mut dyn Passphrases,
) -> Result<String> {
    ensure!(
        !exists(out),
        "{} exists; refusing to overwrite",
        out.display()
    );
    let bytes = read_bounded(manifest_path, MAX_MANIFEST_LEN as u64)?;
    // The release key signs canonical manifests and nothing else.
    let document = ManifestDocument::parse(&bytes).with_context(|| {
        format!(
            "{} is not a canonical manifest; refusing to sign it",
            manifest_path.display()
        )
    })?;
    // Format 3 has no rollout: every installation would take it at once.
    ensure!(
        document.rollout.is_some(),
        "{} is a format-3 manifest, which every installation installs at once; refusing to sign \
         it. Make it again with `qubiqoin-release manifest` of this version (format 4, with a \
         rollout; --rollout immediate if everybody at once is really meant)",
        manifest_path.display()
    );
    let manifest = &document.manifest;
    // Everything that can be refused is refused before the key is touched.
    let source = SecretSource::examine(secret, Role::Release)?;
    refuse_test_key_on_mainnet(source.class(), manifest.network)?;
    let mut log = SigningLog::open(&source.log_path(log)?)?;
    let verdict = log.judge(Entry::of_manifest(manifest, &bytes))?;
    let mut warnings = time_warnings(&document, now()?);
    let dropped = log.dropped_platforms(manifest);
    if !dropped.is_empty() {
        warnings.push(format!(
            "the last manifest signed for {} had a file for {}, this one has none: wallets on \
             {} get nothing from it and, once they have seen it, nothing older either",
            manifest.network,
            dropped
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            if dropped.len() == 1 {
                "that platform"
            } else {
                "those platforms"
            }
        ));
    }

    let key = source.unlock(Role::Release, passphrases)?;
    let signature = sign_checked(&key, &bytes)?;
    let key_fingerprint = fingerprint(&key.public);
    drop(key);
    // The log first: a signature must never exist without its entry.
    if let Verdict::New(entry) = verdict {
        log.append(entry)?;
    }
    write_new(out, &signature)?;
    warn(&warnings);
    Ok(format!(
        "signed {}\n{}  {:<14}{}\n  {:<14}{} ({} bytes: ML-DSA-87 + SLH-DSA-SHAKE-256s)\n  {:<14}{}\n",
        manifest_path.display(),
        describe(&document, &bytes),
        "key",
        key_fingerprint,
        "signature",
        out.display(),
        signature.len(),
        "signing log",
        log.path().display(),
    ))
}

/// `verify`: the signature first, then the manifest, then each given file.
pub fn verify(
    public: &Path,
    manifest_path: &Path,
    signature_path: &Path,
    assets: &[PathBuf],
    expect_fingerprint: Option<&str>,
) -> Result<String> {
    let key = read_public(public)?;
    let key_fingerprint = fingerprint(&key);
    if let Some(expected) = expect_fingerprint {
        ensure!(
            expected.trim().eq_ignore_ascii_case(&key_fingerprint),
            "the public key has fingerprint {key_fingerprint}, not the expected one"
        );
    }
    let bytes = read_bounded(manifest_path, MAX_MANIFEST_LEN as u64)?;
    let signature = read_bounded(signature_path, RELEASE_SIG_LEN as u64)?;
    ensure!(
        signature.len() == RELEASE_SIG_LEN,
        "INVALID: {} is {} bytes, a release signature is {RELEASE_SIG_LEN}",
        signature_path.display(),
        signature.len()
    );
    // Both components, before anything in the manifest is believed.
    ensure!(
        qubiqoin_update::verify_detached(&key, &bytes, &signature),
        "INVALID signature: this key did not sign {} with both ML-DSA-87 and SLH-DSA-SHAKE-256s",
        manifest_path.display()
    );
    let document = ManifestDocument::parse(&bytes).with_context(|| {
        format!(
            "INVALID: {} is signed but is not a canonical manifest",
            manifest_path.display()
        )
    })?;
    let manifest = &document.manifest;

    let mut out = format!(
        "OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature by key {key_fingerprint}\n{}",
        describe(&document, &bytes)
    );
    for path in assets {
        let name = file_name(path)?;
        let asset = manifest
            .assets
            .iter()
            .find(|a| a.name == name)
            .ok_or_else(|| anyhow!("INVALID: {name} is not a file of this release"))?;
        let found = digest::of_file(path).with_context(|| path.display().to_string())?;
        ensure!(
            found.length == asset.length,
            "INVALID: {name} is {} bytes, the manifest says {}",
            found.length,
            asset.length
        );
        ensure!(
            found.sha256 == asset.sha256,
            "INVALID: SHA-256 of {name} does not match the manifest"
        );
        ensure!(
            found.sha3_256 == asset.sha3_256,
            "INVALID: SHA3-256 of {name} does not match the manifest"
        );
        writeln!(
            out,
            "OK: {name} ({}): name, length, SHA-256 and SHA3-256 match",
            asset.platform
        )
        .expect("writing to a string");
    }
    // The signature is what `verify` answers for. Whether wallets still
    // believe the manifest today is said as well, and does not fail the run:
    // an old release stays verifiable.
    for warning in time_warnings(&document, now()?) {
        writeln!(out, "NOTE: {warning}").expect("writing to a string");
    }
    Ok(out)
}

// -------------------------------------------------------------- key records

/// A readable account of a key record.
fn describe_key_record(record: &KeyRecord, bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut line = |name: &str, value: String| {
        writeln!(out, "  {name:<14}{value}").expect("writing to a string");
    };
    line("project", PROJECT_ID.to_string());
    line("epoch", record.epoch.to_string());
    line(
        "created",
        format!("{} ({})", record.created, utc_text(record.created)),
    );
    match &record.action {
        KeyAction::Replace(key) => {
            line("action", "replace the release key".to_string());
            line("release key", fingerprint(key));
        }
        KeyAction::Revoke => {
            line(
                "action",
                "revoke the release key; no update is accepted until a later record names one"
                    .to_string(),
            );
        }
    }
    line(
        "key record",
        format!(
            "{} bytes, sha3-256 {}",
            bytes.len(),
            hex::encode(digest::sha3_256(bytes))
        ),
    );
    out
}

/// `rotate` (with `new_public`) and `revoke` (without): a key record signed
/// by the root key, written to `out`, and its signature to `<out>.sig`.
pub fn key_record(
    root_secret: &str,
    epoch: u64,
    new_public: Option<&Path>,
    out: &Path,
    log: Option<&Path>,
    created: Option<u64>,
    passphrases: &mut dyn Passphrases,
) -> Result<String> {
    let signature_path = with_suffix(out, ".sig");
    for path in [out, signature_path.as_path()] {
        ensure!(
            !exists(path),
            "{} exists; refusing to overwrite",
            path.display()
        );
    }
    ensure!(epoch >= 1, "--epoch must be at least 1");
    let action = match new_public {
        Some(path) => KeyAction::Replace(read_public(path)?),
        None => KeyAction::Revoke,
    };
    let record = KeyRecord {
        epoch,
        created: match created {
            Some(created) => created,
            None => now()?,
        },
        action,
    };
    let bytes = record.encode()?;
    ensure!(
        KeyRecord::parse(&bytes).ok().as_ref() == Some(&record),
        "internal error: the key record does not round-trip"
    );

    let source = SecretSource::examine(root_secret, Role::Root)?;
    let mut log = SigningLog::open(&source.log_path(log)?)?;
    let verdict = log.judge(Entry::of_key_record(&record, &bytes))?;

    let key = source.unlock(Role::Root, passphrases)?;
    // One key must never hold both roles: stealing it would defeat rotation,
    // and wallets refuse such a record.
    ensure!(
        record.release_key() != Some(&key.public),
        "the new release key is the root key itself; the release key must be another key"
    );
    let signature = sign_checked(&key, &bytes)?;
    let root_fingerprint = fingerprint(&key.public);
    drop(key);
    if let Verdict::New(entry) = verdict {
        log.append(entry)?;
    }
    write_new(out, &bytes)?;
    if let Err(e) = write_new(&signature_path, &signature) {
        // A record without its signature is of no use.
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    Ok(format!(
        "signed key record {}\n{}  {:<14}{}\n  {:<14}{} ({} bytes: ML-DSA-87 + SLH-DSA-SHAKE-256s)\n  {:<14}{}\n",
        out.display(),
        describe_key_record(&record, &bytes),
        "root key",
        root_fingerprint,
        "signature",
        signature_path.display(),
        signature.len(),
        "signing log",
        log.path().display(),
    ))
}

/// `verify-key-record`: the root signature first, then the record.
pub fn verify_key_record(
    root_public: &Path,
    record_path: &Path,
    signature_path: &Path,
    expect_fingerprint: Option<&str>,
) -> Result<String> {
    let root = read_public(root_public)?;
    let root_fingerprint = fingerprint(&root);
    if let Some(expected) = expect_fingerprint {
        ensure!(
            expected.trim().eq_ignore_ascii_case(&root_fingerprint),
            "the root public key has fingerprint {root_fingerprint}, not the expected one"
        );
    }
    let bytes = read_bounded(record_path, MAX_KEY_RECORD_LEN as u64)?;
    let signature = read_bounded(signature_path, RELEASE_SIG_LEN as u64)?;
    ensure!(
        signature.len() == RELEASE_SIG_LEN,
        "INVALID: {} is {} bytes, a signature is {RELEASE_SIG_LEN}",
        signature_path.display(),
        signature.len()
    );
    ensure!(
        qubiqoin_update::verify_detached(&root, &bytes, &signature),
        "INVALID signature: this root key did not sign {} with both ML-DSA-87 and \
         SLH-DSA-SHAKE-256s",
        record_path.display()
    );
    let record = KeyRecord::parse(&bytes).with_context(|| {
        format!(
            "INVALID: {} is signed but is not a canonical key record",
            record_path.display()
        )
    })?;
    ensure!(
        record.release_key() != Some(&root),
        "INVALID: the key record names the root key itself as the release key"
    );
    Ok(format!(
        "OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature by root key {root_fingerprint}\n{}",
        describe_key_record(&record, &bytes)
    ))
}

// -------------------------------------------------------------------- sums

/// `sums`: `<dir>/SHA256SUMS` in the classic `sha256sum` format, one line per
/// file, sorted by name. This file is a convenience for people; it is not
/// signed and the updater never reads it.
pub fn sums(dir: &Path) -> Result<String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|n| anyhow!("file name {n:?} is not UTF-8"))?;
        ensure!(
            !name.contains(['\n', '\r']),
            "file name {name:?} cannot be listed"
        );
        if !name.starts_with("SHA256SUMS") {
            names.push(name);
        }
    }
    if names.is_empty() {
        bail!("{} has no files to list", dir.display());
    }
    names.sort();
    let mut out = String::new();
    for name in &names {
        let digests = digest::of_file(&dir.join(name)).with_context(|| name.clone())?;
        writeln!(out, "{}  {name}", hex::encode(digests.sha256)).expect("writing to a string");
    }
    let target = dir.join("SHA256SUMS");
    std::fs::write(&target, &out).with_context(|| target.display().to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passphrase::testing::Scripted;

    /// TEST ONLY. A public seed for a throwaway key; not a secret.
    const TEST_ONLY_SEED: [u8; SEED_LEN] = [0x54; SEED_LEN];
    /// TEST ONLY. Public passphrases for throwaway key files; not secrets.
    const TEST_ONLY_PASSPHRASE: &str = "TEST-ONLY passphrase one, public";
    const TEST_ONLY_ROOT_PASSPHRASE: &str = "TEST-ONLY passphrase two, public";

    fn request<'a>(assets: &'a [String]) -> ManifestRequest<'a> {
        ManifestRequest {
            version: "1.2.3",
            network: "testnet",
            mandatory: false,
            notes_url: "https://qubiqoin.org/releases/1.2.3",
            min_supported: "1.0.0",
            sequence: 9,
            created: Some(1_800_000_000),
            lifetime_days: 30,
            rollout: RolloutRequest::Steps {
                text: "default",
                start: None,
            },
            assets,
        }
    }

    fn file(dir: &Path, name: &str, content: &[u8]) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.display().to_string()
    }

    /// A manifest file for `network` with `sequence`, made by the tool.
    fn manifest_file(dir: &Path, name: &str, network: &str, sequence: u64) -> PathBuf {
        let assets = [format!(
            "linux-x64-deb={}",
            file(dir, &format!("{name}-1.2.3.deb"), name.as_bytes())
        )];
        let out = dir.join(format!("{name}.manifest"));
        let mut r = request(&assets);
        r.network = network;
        r.sequence = sequence;
        manifest(&r, &out).unwrap();
        out
    }

    /// A TEST key pair made by `keygen`: `(secret file, public file)`.
    fn test_key(dir: &Path, name: &str, role: Role, passphrase: &str) -> (PathBuf, PathBuf) {
        let secret = dir.join(format!("{name}.secret"));
        let public = dir.join(format!("{name}.pub"));
        keygen(
            &secret,
            &public,
            role,
            Class::Test,
            &mut Scripted::new(&[passphrase, passphrase]),
        )
        .unwrap();
        (secret, public)
    }

    #[test]
    fn manifest_is_built_from_files_in_canonical_order() {
        let dir = tempfile::tempdir().unwrap();
        // Given in the wrong order, one by convention and one explicitly.
        let assets = [
            format!(
                "hiveos-x64={}",
                file(dir.path(), "miner-1.2.3.tgz", b"hive")
            ),
            file(
                dir.path(),
                "QUBIQOIN-1.2.3-windows-x64-setup.exe",
                b"setup!",
            ),
        ];
        let doc = build_manifest(&request(&assets)).unwrap();
        let m = &doc.manifest;
        assert_eq!(m.network, Network::Testnet);
        assert_eq!(m.version, Version::parse("1.2.3").unwrap());
        assert_eq!(m.min_supported, Version::parse("1.0.0").unwrap());
        assert_eq!(
            (m.sequence, m.created, m.lifetime, m.mandatory),
            (9, 1_800_000_000, 2_592_000, false)
        );
        assert_eq!(m.expires(), 1_802_592_000);
        assert_eq!(m.assets.len(), 2);
        assert_eq!(m.assets[0].platform, Platform::WindowsX64Setup);
        assert_eq!(m.assets[0].name, "QUBIQOIN-1.2.3-windows-x64-setup.exe");
        assert_eq!(m.assets[0].length, 6);
        assert_eq!(m.assets[0].sha256, digest::of_bytes(b"setup!").sha256);
        assert_eq!(m.assets[0].sha3_256, digest::of_bytes(b"setup!").sha3_256);
        assert_eq!(m.assets[1].platform, Platform::HiveosX64);
        assert_eq!(m.assets[1].name, "miner-1.2.3.tgz");
        // The bytes are the canonical encoding, format 4 with the default
        // rollout from the issue time, and read back as the same document.
        assert_eq!(doc.rollout, Some(Rollout::standard(1_800_000_000, false)));
        let bytes = doc.encode().unwrap();
        assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 4);
        assert_eq!(ManifestDocument::parse(&bytes).unwrap(), doc);
        // A leading "v" is accepted on the command line and never stored.
        let mut with_v = request(&assets);
        with_v.version = "v1.2.3";
        with_v.min_supported = "v1.0.0";
        assert_eq!(build_manifest(&with_v).unwrap(), doc);
        // Without --created the time is now, and so is the rollout start.
        let mut now = request(&assets);
        now.created = None;
        let built = build_manifest(&now).unwrap();
        assert!(built.manifest.created > 1_700_000_000);
        assert_eq!(
            built.rollout,
            Some(Rollout::standard(built.manifest.created, false))
        );
        // The lifetime is what was asked for, within the limits of the format.
        for (days, ok) in [(1, true), (90, true), (0, false), (91, false)] {
            let mut r = request(&assets);
            r.lifetime_days = days;
            let built = build_manifest(&r);
            assert_eq!(built.is_ok(), ok, "{days}");
            if let Ok(built) = built {
                assert_eq!(built.manifest.lifetime, days * 86_400);
            }
        }
        // The description names both times in words, and the rollout.
        let text = describe(&doc, &bytes);
        assert!(text.contains("\n  format        4\n"), "{text}");
        assert!(
            text.contains("rollout       staged from 1800000000 (2027-01-15 08:00 UTC)\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "    step        1 % at 1800000000 (2027-01-15 08:00 UTC), 0 s after the start\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "    step        100 % at 1800043200 (2027-01-15 20:00 UTC), 12 h after the start\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("created       1800000000 (2027-01-15 08:00 UTC)"),
            "{text}"
        );
        assert!(
            text.contains("expires       1802592000 (2027-02-14 08:00 UTC), 30 days after"),
            "{text}"
        );
    }

    #[test]
    fn odd_times_are_said_aloud_and_stop_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let assets = [format!(
            "linux-x64-deb={}",
            file(dir.path(), "a-1.2.3.deb", b"x")
        )];
        let m = build_manifest(&request(&assets)).unwrap();
        let created = m.manifest.created;
        let day = 86_400;
        assert!(time_warnings(&m, created).is_empty());
        assert!(time_warnings(&m, created + day).is_empty());
        assert!(time_warnings(&m, created - day).is_empty());
        let future = time_warnings(&m, created - 40 * day);
        assert_eq!(future.len(), 1);
        assert!(future[0].contains("40 days in the future"), "{future:?}");
        let old = time_warnings(&m, created + 10 * day);
        assert_eq!(old.len(), 1);
        assert!(old[0].contains("issued 10 days ago"), "{old:?}");
        let expired = time_warnings(&m, m.manifest.expires());
        assert_eq!(expired.len(), 2);
        assert!(
            expired[1].contains("expired on 2027-02-14 08:00 UTC"),
            "{expired:?}"
        );
        // Rollouts that are odd: a start far from the issue time, one that
        // outlasts the manifest, and one that is held below everybody.
        for (text, start, want) in [
            (
                "default",
                Some(created + 2 * day),
                "more than a day from the issue time",
            ),
            ("0=1,40d=100", None, "after the manifest expires"),
            ("0=1,1h=25", None, "is held at 25 %"),
        ] {
            let mut r = request(&assets);
            r.rollout = RolloutRequest::Steps { text, start };
            let w = time_warnings(&build_manifest(&r).unwrap(), created);
            assert_eq!(w.len(), 1, "{w:?}");
            assert!(w[0].contains(want), "{w:?}");
        }
    }

    #[test]
    fn the_rollout_is_what_the_command_line_says() {
        let dir = tempfile::tempdir().unwrap();
        let assets = [format!(
            "linux-x64-deb={}",
            file(dir.path(), "a-1.2.3.deb", b"x")
        )];
        let built = |text: &'static str, start: Option<u64>, mandatory: bool| {
            let mut r = request(&assets);
            r.mandatory = mandatory;
            r.rollout = RolloutRequest::Steps { text, start };
            build_manifest(&r).map(|d| d.rollout.unwrap())
        };
        let c = 1_800_000_000;
        assert_eq!(
            built("default", None, false).unwrap(),
            Rollout::standard(c, false)
        );
        assert_eq!(
            built("default", None, true).unwrap(),
            Rollout::standard(c, true)
        );
        assert_eq!(
            built("immediate", None, true).unwrap(),
            Rollout::immediate(c)
        );
        assert_eq!(
            built("default", Some(c - 3600), false).unwrap(),
            Rollout::standard(c - 3600, false)
        );
        let step = |offset, share| RolloutStep { offset, share };
        assert_eq!(
            built("0=0.01, 90s=0.5 ,30m=12.25%,6h=50,2d=100", None, false).unwrap(),
            Rollout::Staged {
                start: c,
                steps: vec![
                    step(0, 1),
                    step(90, 50),
                    step(1800, 1225),
                    step(6 * 3600, 5000),
                    step(2 * 86_400, ROLLOUT_ALL)
                ]
            }
        );
        for bad in [
            "",
            "soon",
            "0=1,",
            "1=5",
            "0=0",
            "0=100.5",
            "0=101",
            "0=0.001",
            "0=-1",
            "1h=5,0=10",
            "0=10,1h=5",
            "0=10,0=20",
            "x1h=5",
            "0=1,91d=100",
            "0=1,99999999999d=100",
            "0=1,1h=2,2h=3,3h=4,4h=5,5h=6,6h=7,7h=8,8h=9",
        ] {
            assert!(built(bad, None, false).is_err(), "{bad:?}");
        }
        // A start after the expiry, and a halt.
        assert!(built("default", Some(c + 31 * 86_400), false).is_err());
        let mut r = request(&assets);
        r.rollout = RolloutRequest::Halt;
        let halted = build_manifest(&r).unwrap();
        assert_eq!(halted.rollout, Some(Rollout::Halted));
        let bytes = halted.encode().unwrap();
        assert!(describe(&halted, &bytes).contains(
            "rollout       halted: installations that do not run 1.2.3 do not install it"
        ));
        assert!(time_warnings(&halted, c).is_empty());
    }

    #[test]
    fn every_conventional_name_is_recognised() {
        let dir = tempfile::tempdir().unwrap();
        let version = Version::parse("1.2.3").unwrap();
        let assets: Vec<String> = Platform::ALL
            .into_iter()
            .rev()
            .map(|p| {
                let name = conventional_name(p, &version);
                validate_asset_name(&name).unwrap();
                file(dir.path(), &name, p.as_str().as_bytes())
            })
            .collect();
        let m = build_manifest(&request(&assets)).unwrap().manifest;
        let platforms: Vec<Platform> = m.assets.iter().map(|a| a.platform).collect();
        assert_eq!(platforms, Platform::ALL);
        for asset in &m.assets {
            assert_eq!(asset.name, conventional_name(asset.platform, &version));
        }
        // Pre-release versions have conventional names as well.
        let rc = Version::parse("1.3.0-rc.1").unwrap();
        for p in Platform::ALL {
            assert!(qubiqoin_update::manifest::name_carries_version(
                &conventional_name(p, &rc),
                "1.3.0-rc.1"
            ));
        }
    }

    #[test]
    fn manifest_requests_that_must_fail() {
        let dir = tempfile::tempdir().unwrap();
        let good = [file(
            dir.path(),
            "QUBIQOIN-1.2.3-windows-x64-setup.exe",
            b"x",
        )];
        let fails = |change: &dyn Fn(&mut ManifestRequest<'_>)| {
            let mut r = request(&good);
            change(&mut r);
            build_manifest(&r).is_err()
        };
        assert!(build_manifest(&request(&good)).is_ok());
        assert!(fails(&|r| r.version = "1.2"));
        assert!(fails(&|r| r.version = "01.2.3"));
        assert!(fails(&|r| r.version = "1.2.3+build"));
        assert!(fails(&|r| r.version = ""));
        assert!(fails(&|r| r.network = "Testnet"));
        assert!(fails(&|r| r.network = "main"));
        assert!(fails(&|r| r.sequence = 0));
        assert!(fails(&|r| r.min_supported = "1.2.4"));
        assert!(fails(&|r| r.min_supported = "x"));
        assert!(fails(&|r| r.notes_url = "http://qubiqoin.org/notes"));
        assert!(fails(&|r| r.notes_url = ""));
        assert!(fails(&|r| r.notes_url = "https://qubiqoin.org/a/../b"));
        assert!(fails(&|r| r.lifetime_days = 0));
        assert!(fails(&|r| r.lifetime_days = u32::MAX));
        // The version in the request must be the version in the file name.
        assert!(fails(&|r| r.version = "1.2.4"));
        // Audit finding QBQ-S-12: as a delimited part, not as a substring.
        assert!(fails(&|r| r.version = "2.3"));

        let bad_assets: Vec<Vec<String>> = vec![
            // No way to tell the platform.
            vec![file(dir.path(), "something-1.2.3.bin", b"x")],
            // Unknown platform word: the whole argument is taken as a path.
            vec![format!("macos={}", good[0])],
            // A name without the version.
            vec![format!(
                "windows-x64-setup={}",
                file(dir.path(), "setup.exe", b"x")
            )],
            // A name of another version that contains this one as text.
            vec![format!(
                "windows-x64-setup={}",
                file(dir.path(), "setup-11.2.3.exe", b"x")
            )],
            // A name with a character that is not allowed.
            vec![format!(
                "windows-x64-setup={}",
                file(dir.path(), "set up-1.2.3.exe", b"x")
            )],
            // Two files for one platform.
            vec![
                good[0].clone(),
                format!(
                    "windows-x64-setup={}",
                    file(dir.path(), "other-1.2.3.exe", b"y")
                ),
            ],
            // An empty file.
            vec![format!(
                "linux-x64-deb={}",
                file(dir.path(), "empty-1.2.3.deb", b"")
            )],
            // A missing file, and a directory.
            vec![format!(
                "linux-x64-deb={}",
                dir.path().join("missing-1.2.3.deb").display()
            )],
            vec![format!("linux-x64-deb={}", dir.path().display())],
        ];
        for assets in &bad_assets {
            assert!(build_manifest(&request(assets)).is_err(), "{assets:?}");
        }
    }

    #[test]
    fn a_seed_from_standard_input_is_read_strictly_and_never_echoed() {
        let hex_seed = hex::encode(TEST_ONLY_SEED);
        assert_eq!(
            *parse_seed(&format!("{hex_seed}\n")).unwrap(),
            TEST_ONLY_SEED
        );
        // Windows PowerShell output: byte-order mark and CRLF.
        assert_eq!(
            *parse_seed(&format!("\u{feff}{hex_seed}\r\n")).unwrap(),
            TEST_ONLY_SEED
        );
        for (name, content) in [
            ("short", hex_seed[2..].to_string()),
            ("long", format!("{hex_seed}00")),
            ("nothex", hex_seed.replacen("54", "zz", 1)),
            ("empty", String::new()),
            ("two", format!("{hex_seed}\n{hex_seed}\n")),
        ] {
            let error = format!("{:#}", parse_seed(&content).unwrap_err());
            assert!(
                !error.contains(&hex_seed[..16]),
                "{name}: the key leaked into {error}"
            );
            assert!(!error.contains("5454"), "{name}: {error}");
        }
    }

    /// Audit finding QBQ-S-2, with the real cost of a production key: the
    /// file `keygen` writes is not the seed, opens only with the passphrase
    /// that was typed twice, and signs.
    #[test]
    fn a_production_key_is_encrypted_under_the_typed_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("release.secret");
        let public = dir.path().join("release.pub");
        let passphrase = "TEST-ONLY: five random words here";
        let mut typed = Scripted::new(&[passphrase, passphrase]);
        let printed = keygen(
            &secret,
            &public,
            Role::Release,
            Class::Production,
            &mut typed,
        )
        .unwrap();
        // Asked twice, as a production key.
        assert_eq!(typed.asked.len(), 2);
        assert!(
            typed.asked.iter().all(|(class, what)| {
                *class == Class::Production && what == "the new release key"
            })
        );
        let key = read_public(&public).unwrap();
        assert_eq!(printed, format!("{}\n", fingerprint(&key)));

        let text = std::fs::read_to_string(&secret).unwrap();
        assert_eq!(text.len(), keyfile::TEXT_LEN + 1);
        assert!(!keyfile::looks_like_a_bare_seed(&text));
        let parsed = KeyFile::parse(&text).unwrap();
        assert_eq!(parsed.header.class, Class::Production);
        assert_eq!(parsed.header.role, Role::Release);
        assert_eq!(parsed.header.cost, keyfile::PRODUCTION_COST);
        // The passphrase is not in the file, and the file is not the key.
        assert!(!text.contains(passphrase));
        let seed = parsed.open(passphrase).unwrap();
        assert_eq!(SecretBundle::from_seed(&seed).public(), key);
        let file_bytes = hex::decode(text.trim()).unwrap();
        assert!(
            !file_bytes
                .windows(16)
                .any(|w| seed.windows(16).any(|s| s == w)),
            "a piece of the seed is in the file"
        );

        // It signs a mainnet manifest after the passphrase was asked once,
        // and nothing with a wrong one.
        let m = manifest_file(dir.path(), "main", "mainnet", 1);
        let source = secret.display().to_string();
        let wrong = sign(
            &source,
            &m,
            &dir.path().join("wrong.sig"),
            None,
            &mut Scripted::new(&["TEST-ONLY: five random words her"]),
        )
        .unwrap_err();
        let wrong = format!("{wrong:#}");
        assert!(wrong.contains("wrong passphrase"), "{wrong}");
        assert!(!wrong.contains("five random"), "{wrong}");
        assert!(!dir.path().join("wrong.sig").exists());
        assert!(
            !SigningLog::beside(&secret).exists(),
            "nothing was signed, nothing is logged"
        );
        let mut typed = Scripted::new(&[passphrase]);
        let out = dir.path().join("main.sig");
        let said = sign(&source, &m, &out, None, &mut typed).unwrap();
        assert_eq!(typed.asked.len(), 1);
        assert_eq!(typed.asked[0].0, Class::Production);
        assert!(
            typed.asked[0].1.starts_with("the release key in "),
            "{:?}",
            typed.asked
        );
        assert!(!said.contains(passphrase));
        assert!(
            verify(&public, &m, &out, &[], None)
                .unwrap()
                .starts_with("OK:")
        );
        // The backup check opens the file and compares the key.
        let checked = check_key(&secret, &public, &mut Scripted::new(&[passphrase])).unwrap();
        assert!(checked.starts_with("OK:"), "{checked}");
        assert!(checked.contains(&fingerprint(&key)), "{checked}");
        assert!(check_key(&secret, &public, &mut Scripted::new(&["no"])).is_err());
    }

    #[test]
    fn keygen_refuses_weak_or_mistyped_passphrases_and_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("release.secret");
        let public = dir.path().join("release.pub");
        let nothing_written = || !secret.exists() && !public.exists();
        // Too short for a production key.
        let error = keygen(
            &secret,
            &public,
            Role::Release,
            Class::Production,
            &mut Scripted::new(&["too short", "too short"]),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("at least 16 characters"), "{error}");
        assert!(!error.contains("too short"), "{error}");
        assert!(nothing_written());
        // Typed differently the second time.
        let error = keygen(
            &secret,
            &public,
            Role::Release,
            Class::Production,
            &mut Scripted::new(&[
                "TEST-ONLY passphrase A, public",
                "TEST-ONLY passphrase B, public",
            ]),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("not the same"), "{error}");
        assert!(nothing_written());
        // An existing file is refused before any passphrase is asked for.
        for existing in [&secret, &public] {
            std::fs::write(existing, b"keep").unwrap();
            let mut typed = Scripted::new(&["x", "x"]);
            let error = keygen(&secret, &public, Role::Release, Class::Test, &mut typed)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("refusing to overwrite a key file"),
                "{error}"
            );
            assert!(typed.asked.is_empty(), "asked before refusing");
            assert_eq!(std::fs::read(existing).unwrap(), b"keep");
            std::fs::remove_file(existing).unwrap();
        }
        assert!(nothing_written());
    }

    #[test]
    fn a_test_key_never_signs_for_mainnet_and_roles_are_not_exchanged() {
        let dir = tempfile::tempdir().unwrap();
        let (secret, public) = test_key(dir.path(), "release", Role::Release, TEST_ONLY_PASSPHRASE);
        let (root_secret, root_public) =
            test_key(dir.path(), "root", Role::Root, TEST_ONLY_ROOT_PASSPHRASE);
        let source = secret.display().to_string();
        let root_source = root_secret.display().to_string();
        let parsed = KeyFile::parse(&std::fs::read_to_string(&secret).unwrap()).unwrap();
        assert_eq!(parsed.header.class, Class::Test);
        assert_eq!(parsed.header.cost, keyfile::TEST_COST);

        // Mainnet: refused before the passphrase is asked for.
        let mainnet = manifest_file(dir.path(), "main", "mainnet", 1);
        let mut typed = Scripted::new(&[TEST_ONLY_PASSPHRASE]);
        let error = sign(
            &source,
            &mainnet,
            &dir.path().join("m.sig"),
            None,
            &mut typed,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("TEST key"), "{error}");
        assert!(typed.asked.is_empty());
        // Testnet and devnet: signed.
        for network in ["testnet", "devnet"] {
            let m = manifest_file(dir.path(), network, network, 1);
            let out = dir.path().join(format!("{network}.sig"));
            sign(
                &source,
                &m,
                &out,
                None,
                &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
            )
            .unwrap();
            verify(&public, &m, &out, &[], None).unwrap();
        }
        // The root key file where the release key is needed, and the reverse.
        let m = manifest_file(dir.path(), "second", "testnet", 2);
        let mut typed = Scripted::new(&[TEST_ONLY_ROOT_PASSPHRASE]);
        let error = sign(
            &root_source,
            &m,
            &dir.path().join("r.sig"),
            None,
            &mut typed,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("holds a root key; this command needs the release key"),
            "{error}"
        );
        assert!(typed.asked.is_empty());
        let mut typed = Scripted::new(&[TEST_ONLY_PASSPHRASE]);
        let error = key_record(
            &source,
            1,
            Some(&public),
            &dir.path().join("x.rotation"),
            None,
            None,
            &mut typed,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("holds a release key; this command needs the root key"),
            "{error}"
        );
        assert!(typed.asked.is_empty());
        assert!(!dir.path().join("x.rotation").exists());
        // The public key, a manifest, an old plain seed file: not key files.
        std::fs::write(dir.path().join("plain.secret"), hex::encode(TEST_ONLY_SEED)).unwrap();
        for not_a_key in [&public, &m, &dir.path().join("plain.secret"), &root_public] {
            let error = format!(
                "{:#}",
                sign(
                    &not_a_key.display().to_string(),
                    &m,
                    &dir.path().join("n.sig"),
                    None,
                    &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
                )
                .unwrap_err()
            );
            assert!(!error.contains("5454"), "{error}");
        }
        assert!(!dir.path().join("n.sig").exists());
        // check-key tells a release key from a root key and a key from another.
        let checked = check_key(
            &secret,
            &public,
            &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
        )
        .unwrap();
        assert!(checked.contains("TEST release key"), "{checked}");
        let checked = check_key(
            &root_secret,
            &root_public,
            &mut Scripted::new(&[TEST_ONLY_ROOT_PASSPHRASE]),
        )
        .unwrap();
        assert!(checked.contains("TEST root key"), "{checked}");
        let error = check_key(
            &secret,
            &root_public,
            &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
        )
        .unwrap_err()
        .to_string();
        assert!(error.starts_with("MISMATCH"), "{error}");
    }

    /// Audit finding QBQ-S-21, through the tool: the log next to the key.
    #[test]
    fn sign_keeps_the_signing_log_and_obeys_it() {
        let dir = tempfile::tempdir().unwrap();
        let (secret, _) = test_key(dir.path(), "release", Role::Release, TEST_ONLY_PASSPHRASE);
        let source = secret.display().to_string();
        let log_path = SigningLog::beside(&secret);
        let sign_it = |manifest: &Path, out: &str| {
            sign(
                &source,
                manifest,
                &dir.path().join(out),
                None,
                &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
            )
        };
        let seven = manifest_file(dir.path(), "seven", "testnet", 7);
        let said = sign_it(&seven, "seven.sig").unwrap();
        assert!(said.contains(&log_path.display().to_string()), "{said}");
        let log = std::fs::read_to_string(&log_path).unwrap();
        assert!(
            log.starts_with("qubiqoin-signing-log 1\nmanifest testnet 7 "),
            "{log}"
        );
        assert_eq!(log.lines().count(), 2);
        // Another manifest with the same number, and a lower one.
        for (name, sequence) in [("seven-again", 7), ("six", 6)] {
            let m = manifest_file(dir.path(), name, "testnet", sequence);
            let error = sign_it(&m, &format!("{name}.sig")).unwrap_err().to_string();
            assert!(error.contains("is not above 7"), "{error}");
            assert!(!dir.path().join(format!("{name}.sig")).exists());
        }
        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), log);
        // The same manifest once more (a lost signature file): signed, and
        // the log does not grow.
        sign_it(&seven, "seven-2.sig").unwrap();
        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), log);
        // The next number, and another network from 1.
        sign_it(
            &manifest_file(dir.path(), "eight", "testnet", 8),
            "eight.sig",
        )
        .unwrap();
        sign_it(&manifest_file(dir.path(), "dev", "devnet", 1), "dev.sig").unwrap();
        assert_eq!(
            std::fs::read_to_string(&log_path).unwrap().lines().count(),
            4
        );
        // A damaged log: nothing is signed.
        std::fs::write(&log_path, "garbage\n").unwrap();
        let error = sign_it(&manifest_file(dir.path(), "nine", "testnet", 9), "nine.sig")
            .unwrap_err()
            .to_string();
        assert!(error.contains("damaged"), "{error}");
        assert!(!dir.path().join("nine.sig").exists());
        // A log given by name is used instead.
        let elsewhere = dir.path().join("elsewhere.log.txt");
        sign(
            &source,
            &manifest_file(dir.path(), "three", "testnet", 3),
            &dir.path().join("three.sig"),
            Some(&elsewhere),
            &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
        )
        .unwrap();
        assert!(
            std::fs::read_to_string(&elsewhere)
                .unwrap()
                .contains("manifest testnet 3 ")
        );
    }

    /// Rotation and revocation with the tool: the root key signs, the record
    /// verifies against the root public key and against nothing else.
    #[test]
    fn the_root_key_replaces_and_revokes_the_release_key() {
        let dir = tempfile::tempdir().unwrap();
        let (release_secret, release_public) =
            test_key(dir.path(), "release", Role::Release, TEST_ONLY_PASSPHRASE);
        let (_, next_public) = test_key(dir.path(), "next", Role::Release, TEST_ONLY_PASSPHRASE);
        let (root_secret, root_public) =
            test_key(dir.path(), "root", Role::Root, TEST_ONLY_ROOT_PASSPHRASE);
        let root_source = root_secret.display().to_string();
        let root = || Scripted::new(&[TEST_ONLY_ROOT_PASSPHRASE]);

        let record = dir.path().join("qubiqoin-release-key.rotation");
        let signature = dir.path().join("qubiqoin-release-key.rotation.sig");
        let said = key_record(
            &root_source,
            1,
            Some(&next_public),
            &record,
            None,
            Some(1_800_000_000),
            &mut root(),
        )
        .unwrap();
        let next = read_public(&next_public).unwrap();
        assert!(said.contains("replace the release key"), "{said}");
        assert!(said.contains(&fingerprint(&next)), "{said}");
        assert!(said.contains(&signature.display().to_string()), "{said}");
        let bytes = std::fs::read(&record).unwrap();
        assert_eq!(bytes.len(), qubiqoin_update::rotation::REPLACE_LEN);
        assert_eq!(
            KeyRecord::parse(&bytes).unwrap(),
            KeyRecord {
                epoch: 1,
                created: 1_800_000_000,
                action: KeyAction::Replace(next.clone()),
            }
        );
        assert_eq!(
            std::fs::metadata(&signature).unwrap().len(),
            RELEASE_SIG_LEN as u64
        );
        // It verifies with the root public key, with the right fingerprint
        // expected, and with nothing else.
        let root_key = read_public(&root_public).unwrap();
        let verified = verify_key_record(
            &root_public,
            &record,
            &signature,
            Some(&fingerprint(&root_key)),
        )
        .unwrap();
        assert!(verified.starts_with("OK:"), "{verified}");
        assert!(verified.contains("epoch         1"), "{verified}");
        assert!(
            verify_key_record(&root_public, &record, &signature, Some(&"0".repeat(64))).is_err()
        );
        for other in [&release_public, &next_public] {
            let error = verify_key_record(other, &record, &signature, None)
                .unwrap_err()
                .to_string();
            assert!(error.contains("INVALID signature"), "{error}");
        }
        // A key record is not a manifest: `verify` refuses it even under the
        // key that signed it, and `sign` does not sign it.
        let error = format!(
            "{:#}",
            verify(&root_public, &record, &signature, &[], None).unwrap_err()
        );
        assert!(error.contains("not a canonical manifest"), "{error}");
        assert!(
            sign(
                &release_secret.display().to_string(),
                &record,
                &dir.path().join("no.sig"),
                None,
                &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
            )
            .is_err()
        );
        // And a manifest is not a key record.
        let m = manifest_file(dir.path(), "m", "testnet", 1);
        let m_sig = dir.path().join("m.sig");
        sign(
            &release_secret.display().to_string(),
            &m,
            &m_sig,
            None,
            &mut Scripted::new(&[TEST_ONLY_PASSPHRASE]),
        )
        .unwrap();
        let error = format!(
            "{:#}",
            verify_key_record(&release_public, &m, &m_sig, None).unwrap_err()
        );
        assert!(error.contains("not a canonical key record"), "{error}");

        // The epoch rule, from the root key's signing log.
        let again = dir.path().join("again.rotation");
        for epoch in [1, 0] {
            let error = key_record(
                &root_source,
                epoch,
                Some(&release_public),
                &again,
                None,
                Some(1_800_000_000),
                &mut root(),
            )
            .unwrap_err()
            .to_string();
            assert!(
                error.contains("is not above 1") || error.contains("at least 1"),
                "{error}"
            );
            assert!(!again.exists() && !with_suffix(&again, ".sig").exists());
        }
        // The root key cannot name itself.
        let error = key_record(
            &root_source,
            2,
            Some(&root_public),
            &again,
            None,
            None,
            &mut root(),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("the root key itself"), "{error}");
        assert!(!again.exists());
        // Existing output files are never overwritten.
        let error = key_record(&root_source, 2, None, &record, None, None, &mut root())
            .unwrap_err()
            .to_string();
        assert!(error.contains("refusing to overwrite"), "{error}");

        // Revocation: epoch 2, no key.
        let revocation = dir.path().join("revoke.rotation");
        let said = key_record(
            &root_source,
            2,
            None,
            &revocation,
            None,
            Some(1_800_000_500),
            &mut root(),
        )
        .unwrap();
        assert!(said.contains("revoke the release key"), "{said}");
        let bytes = std::fs::read(&revocation).unwrap();
        assert_eq!(bytes.len(), qubiqoin_update::rotation::REVOKE_LEN);
        assert_eq!(KeyRecord::parse(&bytes).unwrap().action, KeyAction::Revoke);
        verify_key_record(
            &root_public,
            &revocation,
            &with_suffix(&revocation, ".sig"),
            None,
        )
        .unwrap();
        let log = std::fs::read_to_string(SigningLog::beside(&root_secret)).unwrap();
        assert_eq!(log.lines().count(), 3, "{log}");
        assert!(log.contains("\nkey-record 1 "), "{log}");
        assert!(log.contains(" revoke -\n"), "{log}");
    }

    #[test]
    fn sums_lists_files_in_sha256sum_format() {
        let dir = tempfile::tempdir().unwrap();
        file(dir.path(), "b.bin", b"abc");
        file(dir.path(), "a.bin", b"");
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let want = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  a.bin\n\
                    ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  b.bin\n";
        assert_eq!(sums(dir.path()).unwrap(), want);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("SHA256SUMS")).unwrap(),
            want
        );
        // Running it again does not list its own output.
        file(dir.path(), "SHA256SUMS.sig", b"old");
        assert_eq!(sums(dir.path()).unwrap(), want);
        let empty = tempfile::tempdir().unwrap();
        assert!(sums(empty.path()).is_err());
        assert!(sums(&dir.path().join("missing")).is_err());
    }
}
