// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `download_verified`); see NOTICE.

//! Downloading the file of a verified release.
//!
//! The file is streamed into a new file inside a new directory with an
//! unpredictable name, so nothing can be planted at the path in advance
//! (upstream audit finding W-10). The stream is cut off one byte past the
//! signed length; the result must have exactly the signed length, SHA-256 and
//! SHA3-256. The file is then read back from disk and hashed again before it
//! is handed to the caller. This module never runs anything.

use crate::check::VerifiedRelease;
use crate::digest::{self, Digests, DualHasher};
use crate::fetch::{self, FetchError};
use crate::manifest::{Asset, MAX_ASSET_LEN, NameError, validate_asset_name};
use crate::source::Source;
use crate::transport::Transport;
use crate::version::Version;
use crate::{DOWNLOAD_TIMEOUT, UpdateError};
use rand_core::{OsRng, RngCore as _};
use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

/// Why the file from one source was not accepted.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DownloadRejection {
    #[error("{0}")]
    Fetch(FetchError),
    #[error("the download is longer than the signed length of {signed} bytes")]
    TooLong { signed: u64 },
    #[error("the download ended after {got} of {signed} signed bytes")]
    TooShort { got: u64, signed: u64 },
    #[error("SHA-256 does not match the signed manifest")]
    Sha256Mismatch,
    #[error("SHA3-256 does not match the signed manifest")]
    Sha3Mismatch,
    #[error("the file changed on disk after it was written")]
    ChangedOnDisk,
    #[error("file error: {0}")]
    Io(String),
}

/// A rejected download and the source it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadFailure {
    pub source: Source,
    pub reason: DownloadRejection,
}

/// A downloaded file whose length, SHA-256 and SHA3-256 equal the values in a
/// manifest signed by the release key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedFile {
    path: PathBuf,
    version: Version,
    expected: Digests,
}

impl VerifiedFile {
    /// Where the file is. Its directory was created for this download alone.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The release this file belongs to.
    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn length(&self) -> u64 {
        self.expected.length
    }

    pub fn sha256(&self) -> [u8; 32] {
        self.expected.sha256
    }

    pub fn sha3_256(&self) -> [u8; 32] {
        self.expected.sha3_256
    }

    /// Reads the file from disk again and compares it with the signed values.
    /// The caller runs this immediately before it starts the installer.
    pub fn reverify(&self) -> Result<(), UpdateError> {
        match digest::of_file(&self.path) {
            Ok(found) if found == self.expected => Ok(()),
            Ok(_) => Err(UpdateError::ChangedOnDisk),
            Err(e) => Err(UpdateError::Io(format!("{}: {e}", self.path.display()))),
        }
    }
}

fn io(e: std::io::Error) -> DownloadRejection {
    DownloadRejection::Io(e.to_string())
}

/// A new directory under `dest_dir` whose name is 128 random bits. It is
/// created, never reused: an existing path is an error.
fn private_dir(dest_dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let mut random = [0u8; 16];
    OsRng.fill_bytes(&mut random);
    let dir = dest_dir.join(hex::encode(random));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

/// Streams the asset from one source into `path`, which must not exist.
fn fetch_into(
    transport: &dyn Transport,
    source: Source,
    release: &VerifiedRelease,
    path: &Path,
) -> Result<(), DownloadRejection> {
    let asset = release.asset();
    let url = source.asset_url(release.network(), release.version(), &asset.name);
    let body = fetch::open(
        transport,
        &url,
        source.redirect_hosts(),
        None,
        DOWNLOAD_TIMEOUT,
    )
    .map_err(DownloadRejection::Fetch)?;
    // One byte more than signed is enough to know the download is too long.
    let mut body = body.take(asset.length + 1);

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(io)?;

    let mut hasher = DualHasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(DownloadRejection::Fetch(FetchError::Read(e.to_string()))),
        };
        total += n as u64;
        if total > asset.length {
            return Err(DownloadRejection::TooLong {
                signed: asset.length,
            });
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(io)?;
    }
    if total != asset.length {
        return Err(DownloadRejection::TooShort {
            got: total,
            signed: asset.length,
        });
    }
    let found = hasher.finish();
    if found.sha256 != asset.sha256 {
        return Err(DownloadRejection::Sha256Mismatch);
    }
    if found.sha3_256 != asset.sha3_256 {
        return Err(DownloadRejection::Sha3Mismatch);
    }
    file.sync_all().map_err(io)?;
    drop(file);

    // What is on disk now, not what went through memory.
    let on_disk = digest::of_file(path).map_err(io)?;
    if on_disk != expected(asset) {
        return Err(DownloadRejection::ChangedOnDisk);
    }
    Ok(())
}

fn expected(asset: &Asset) -> Digests {
    Digests {
        length: asset.length,
        sha256: asset.sha256,
        sha3_256: asset.sha3_256,
    }
}

/// The signed name once more, immediately before it becomes a path. A
/// [`VerifiedRelease`] can only hold a name that already passed this check;
/// repeating it here keeps the guarantee local to the code that touches the
/// file system.
fn checked_name(name: &str) -> Result<&str, NameError> {
    validate_asset_name(name)?;
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(only)), None) if only == std::ffi::OsStr::new(name) => Ok(name),
        _ => Err(NameError::Character),
    }
}

pub(crate) fn download(
    transport: &dyn Transport,
    release: &VerifiedRelease,
    dest_dir: &Path,
) -> Result<VerifiedFile, UpdateError> {
    let asset = release.asset();
    let name = checked_name(&asset.name).map_err(UpdateError::AssetName)?;
    if asset.length == 0 || asset.length > MAX_ASSET_LEN {
        return Err(UpdateError::AssetLength);
    }
    let dir = private_dir(dest_dir).map_err(|e| UpdateError::Io(e.to_string()))?;
    let path = dir.join(name);
    debug_assert_eq!(path.parent(), Some(dir.as_path()));

    let mut failures = Vec::new();
    for &source in &release.sources {
        match fetch_into(transport, source, release, &path) {
            Ok(()) => {
                return Ok(VerifiedFile {
                    path,
                    version: release.version().clone(),
                    expected: expected(asset),
                });
            }
            Err(reason) => {
                // A rejected file never stays on disk.
                let _ = std::fs::remove_file(&path);
                failures.push(DownloadFailure { source, reason });
            }
        }
    }
    let _ = std::fs::remove_dir(&dir);
    Err(UpdateError::Download(failures))
}
