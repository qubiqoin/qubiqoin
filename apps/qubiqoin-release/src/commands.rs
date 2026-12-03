// Derived from Genoryn Krypton (apps/krypton-release/src/main.rs); see NOTICE.

//! The subcommands. Each returns the text for standard output, or an error;
//! `main` turns an error into a non-zero exit status.
//!
//! Nothing here ever puts secret key material into an error message, a return
//! value or standard output.

use crate::cli::{Cli, Command};
use crate::secure_file::create_private;
use anyhow::{Context, Result, anyhow, bail, ensure};
use qubiqoin_crypto::pqdual::{self, RELEASE_SIG_LEN, SEED_LEN, SecretBundle};
use qubiqoin_update::manifest::{
    Asset, MAX_MANIFEST_LEN, Manifest, Network, PROJECT_ID, Platform, validate_asset_name,
};
use qubiqoin_update::{Version, digest, fingerprint, parse_public_key_text, public_key_text};
use rand_core::{OsRng, RngCore as _};
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Largest secret or public key file that is read: the text is 257 and 5315
/// bytes; anything much longer is not a key file.
const MAX_KEY_FILE_LEN: u64 = 16 * 1024;

pub fn run(cli: Cli) -> Result<String> {
    match cli.command {
        Command::Keygen {
            out_secret,
            out_public,
        } => keygen(&out_secret, &out_public),
        Command::Fingerprint { public } => fingerprint_of(&public),
        Command::Manifest {
            version,
            network,
            mandatory,
            notes_url,
            min_supported,
            sequence,
            created,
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
                assets: &assets,
            },
            &out,
        ),
        Command::Sign {
            secret,
            manifest,
            out,
        } => sign(&secret, &manifest, &out),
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
        Command::Sums { dir } => sums(&dir),
    }
}

fn exists(path: &Path) -> bool {
    // Also true for a dangling symbolic link.
    path.symlink_metadata().is_ok()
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

// ------------------------------------------------------------------ keygen

/// `keygen`: a new release key from 128 bytes of operating-system randomness.
/// The returned text is the public fingerprint and a newline, nothing else.
pub fn keygen(out_secret: &Path, out_public: &Path) -> Result<String> {
    ensure!(
        out_secret != out_public,
        "the secret and the public key need two different files"
    );
    for path in [out_secret, out_public] {
        ensure!(
            !exists(path),
            "{} exists; refusing to overwrite a key file",
            path.display()
        );
    }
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

    let mut secret_text = Zeroizing::new(String::with_capacity(2 * SEED_LEN + 1));
    for byte in seed.iter() {
        write!(secret_text, "{byte:02x}").expect("writing to a string");
    }
    secret_text.push('\n');

    // The file is created owner-only first; the key goes in afterwards.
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
    Ok(format!("{}\n", fingerprint(&public)))
}

fn read_public(path: &Path) -> Result<qubiqoin_crypto::pqdual::KeyBundle> {
    let bytes = read_bounded(path, MAX_KEY_FILE_LEN)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| anyhow!("{} is not a public key file", path.display()))?;
    parse_public_key_text(text).with_context(|| path.display().to_string())
}

/// `fingerprint`: SHA3-256 of the public key bundle, hexadecimal.
pub fn fingerprint_of(public: &Path) -> Result<String> {
    Ok(format!("{}\n", fingerprint(&read_public(public)?)))
}

/// Reads the 128-byte seed from a secret key file, or from standard input
/// when `source` is `-`.
fn read_seed(source: &str) -> Result<Zeroizing<[u8; SEED_LEN]>> {
    let mut text = Zeroizing::new(String::with_capacity(MAX_KEY_FILE_LEN as usize + 1));
    let read = if source == "-" {
        std::io::stdin()
            .lock()
            .take(MAX_KEY_FILE_LEN)
            .read_to_string(&mut text)
    } else {
        std::fs::File::open(source)
            .and_then(|file| file.take(MAX_KEY_FILE_LEN).read_to_string(&mut text))
    };
    // The error text names the source, never its content.
    read.map_err(|e| anyhow!("cannot read the secret key from {source}: {}", e.kind()))?;
    // A byte-order mark is not part of the key (Windows PowerShell adds one to pipes).
    let hex_text = text.trim().trim_start_matches('\u{feff}').trim();
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    ensure!(
        hex_text.len() == 2 * SEED_LEN && hex::decode_to_slice(hex_text, &mut *seed).is_ok(),
        "the secret key in {source} is not {SEED_LEN} bytes of hexadecimal"
    );
    Ok(seed)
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
    pub assets: &'a [String],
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

/// Builds the manifest for a request, hashing every file.
pub fn build_manifest(request: &ManifestRequest<'_>) -> Result<Manifest> {
    let version = Version::parse_tag(request.version).context("--version")?;
    let min_supported = Version::parse_tag(request.min_supported).context("--min-supported")?;
    let network: Network = request.network.parse().context("--network")?;
    ensure!(request.sequence >= 1, "--sequence must be at least 1");
    let created = match request.created {
        Some(created) => created,
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .context("the system clock is before 1970")?
            .as_secs(),
    };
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
        mandatory: request.mandatory,
        notes_url: request.notes_url.to_string(),
        assets,
    };
    manifest.validate()?;
    Ok(manifest)
}

/// A readable account of a manifest.
fn describe(manifest: &Manifest, bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut line = |name: &str, value: String| {
        writeln!(out, "  {name:<14}{value}").expect("writing to a string");
    };
    line("project", PROJECT_ID.to_string());
    line("network", manifest.network.to_string());
    line("version", manifest.version.to_string());
    line("sequence", manifest.sequence.to_string());
    line("mandatory", manifest.mandatory.to_string());
    line("min-supported", manifest.min_supported.to_string());
    line(
        "created",
        format!("{} (Unix seconds, UTC)", manifest.created),
    );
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

/// `manifest`: writes the canonical manifest bytes to `out`.
pub fn manifest(request: &ManifestRequest<'_>, out: &Path) -> Result<String> {
    ensure!(
        !exists(out),
        "{} exists; refusing to overwrite",
        out.display()
    );
    let manifest = build_manifest(request)?;
    let bytes = manifest.encode()?;
    // What was written must read back as what was meant.
    ensure!(
        Manifest::parse(&bytes).ok().as_ref() == Some(&manifest),
        "internal error: the manifest does not round-trip"
    );
    write_new(out, &bytes)?;
    Ok(format!(
        "wrote {}\n{}",
        out.display(),
        describe(&manifest, &bytes)
    ))
}

// --------------------------------------------------------- sign and verify

/// `sign`: both signature components over the exact bytes of the manifest
/// file, written as `ml_sig || slh_sig`.
pub fn sign(secret: &str, manifest_path: &Path, out: &Path) -> Result<String> {
    ensure!(
        !exists(out),
        "{} exists; refusing to overwrite",
        out.display()
    );
    let bytes = read_bounded(manifest_path, MAX_MANIFEST_LEN as u64)?;
    // The release key signs canonical manifests and nothing else.
    let manifest = Manifest::parse(&bytes).with_context(|| {
        format!(
            "{} is not a canonical manifest; refusing to sign it",
            manifest_path.display()
        )
    })?;
    let seed = read_seed(secret)?;
    let key = SecretBundle::from_seed(&seed);
    drop(seed);
    let public = key.public();
    let signature =
        pqdual::try_sign_release(&key, &bytes).map_err(|_| anyhow!("signing failed"))?;
    drop(key);
    ensure!(
        signature.len() == RELEASE_SIG_LEN
            && qubiqoin_update::verify_detached(&public, &bytes, &signature),
        "the fresh signature does not verify; nothing was written"
    );
    write_new(out, &signature)?;
    Ok(format!(
        "signed {}\n{}  {:<14}{}\n  {:<14}{} ({} bytes: ML-DSA-87 + SLH-DSA-SHAKE-256s)\n",
        manifest_path.display(),
        describe(&manifest, &bytes),
        "key",
        fingerprint(&public),
        "signature",
        out.display(),
        signature.len(),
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
    let manifest = Manifest::parse(&bytes).with_context(|| {
        format!(
            "INVALID: {} is signed but is not a canonical manifest",
            manifest_path.display()
        )
    })?;

    let mut out = format!(
        "OK: valid ML-DSA-87 + SLH-DSA-SHAKE-256s signature by key {key_fingerprint}\n{}",
        describe(&manifest, &bytes)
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
    Ok(out)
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

    /// TEST ONLY. A public seed for a throwaway key; not a secret.
    const TEST_ONLY_SEED: [u8; SEED_LEN] = [0x54; SEED_LEN];

    fn request<'a>(assets: &'a [String]) -> ManifestRequest<'a> {
        ManifestRequest {
            version: "1.2.3",
            network: "testnet",
            mandatory: false,
            notes_url: "https://qubiqoin.org/releases/1.2.3",
            min_supported: "1.0.0",
            sequence: 9,
            created: Some(1_800_000_000),
            assets,
        }
    }

    fn file(dir: &Path, name: &str, content: &[u8]) -> String {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.display().to_string()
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
        let m = build_manifest(&request(&assets)).unwrap();
        assert_eq!(m.network, Network::Testnet);
        assert_eq!(m.version, Version::parse("1.2.3").unwrap());
        assert_eq!(m.min_supported, Version::parse("1.0.0").unwrap());
        assert_eq!(
            (m.sequence, m.created, m.mandatory),
            (9, 1_800_000_000, false)
        );
        assert_eq!(m.assets.len(), 2);
        assert_eq!(m.assets[0].platform, Platform::WindowsX64Setup);
        assert_eq!(m.assets[0].name, "QUBIQOIN-1.2.3-windows-x64-setup.exe");
        assert_eq!(m.assets[0].length, 6);
        assert_eq!(m.assets[0].sha256, digest::of_bytes(b"setup!").sha256);
        assert_eq!(m.assets[0].sha3_256, digest::of_bytes(b"setup!").sha3_256);
        assert_eq!(m.assets[1].platform, Platform::HiveosX64);
        assert_eq!(m.assets[1].name, "miner-1.2.3.tgz");
        // The bytes are the canonical encoding and read back as the same manifest.
        let bytes = m.encode().unwrap();
        assert_eq!(Manifest::parse(&bytes).unwrap(), m);
        // A leading "v" is accepted on the command line and never stored.
        let mut with_v = request(&assets);
        with_v.version = "v1.2.3";
        with_v.min_supported = "v1.0.0";
        assert_eq!(build_manifest(&with_v).unwrap(), m);
        // Without --created the time is now.
        let mut now = request(&assets);
        now.created = None;
        assert!(build_manifest(&now).unwrap().created > 1_700_000_000);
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
        let m = build_manifest(&request(&assets)).unwrap();
        let platforms: Vec<Platform> = m.assets.iter().map(|a| a.platform).collect();
        assert_eq!(platforms, Platform::ALL);
        for asset in &m.assets {
            assert_eq!(asset.name, conventional_name(asset.platform, &version));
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
        // The version in the request must be the version in the file name.
        assert!(fails(&|r| r.version = "1.2.4"));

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
    fn seed_files_are_read_strictly_and_never_echoed() {
        let dir = tempfile::tempdir().unwrap();
        let hex_seed = hex::encode(TEST_ONLY_SEED);
        let good = file(
            dir.path(),
            "test-only.secret",
            format!("{hex_seed}\n").as_bytes(),
        );
        assert_eq!(*read_seed(&good).unwrap(), TEST_ONLY_SEED);
        // Windows PowerShell output: byte-order mark and CRLF.
        let bom = file(
            dir.path(),
            "bom.secret",
            format!("\u{feff}{hex_seed}\r\n").as_bytes(),
        );
        assert_eq!(*read_seed(&bom).unwrap(), TEST_ONLY_SEED);
        for (name, content) in [
            ("short.secret", hex_seed[2..].to_string()),
            ("long.secret", format!("{hex_seed}00")),
            ("nothex.secret", hex_seed.replacen("54", "zz", 1)),
            ("empty.secret", String::new()),
            ("two.secret", format!("{hex_seed}\n{hex_seed}\n")),
        ] {
            let path = file(dir.path(), name, content.as_bytes());
            let error = format!("{:#}", read_seed(&path).unwrap_err());
            assert!(
                !error.contains(&hex_seed[..16]),
                "{name}: the key leaked into {error}"
            );
            assert!(!error.contains("5454"), "{name}: {error}");
        }
        assert!(read_seed(&dir.path().join("missing.secret").display().to_string()).is_err());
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
