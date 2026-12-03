// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs); see NOTICE.

//! Verified automatic updates for QUBIQOIN.
//!
//! Whoever can get a file accepted by this crate can run code on every
//! machine that updates automatically. The crate therefore accepts a file
//! only if all of the following hold, and it is written so that each of them
//! is checked in one obvious place:
//!
//! * a manifest names the file by exact name, length, SHA-256 and SHA3-256;
//! * the manifest bytes carry a valid ML-DSA-87 **and** a valid
//!   SLH-DSA-SHAKE-256s signature of the release key compiled into this build
//!   ([`updates_available`]); the signature is checked before anything in the
//!   manifest is interpreted;
//! * the manifest is for this project and this network, in a format this build
//!   understands;
//! * its version is strictly newer than the running one, compared as numbers;
//! * its sequence number is above every sequence number this installation has
//!   accepted before ([`state`]);
//! * it has a file for this platform.
//!
//! The normative description is `docs/spec/releases-and-upgrades.md`.
//!
//! Compared with upstream, which signed a `SHA256SUMS` file and found the
//! version in a GitHub tag: the version, network and sequence number are now
//! inside the signed bytes, every source is consulted instead of one, sizes
//! are bounded everywhere, redirects are checked hop by hop, and a missing
//! release key disables updates instead of being impossible.
//!
//! ```no_run
//! use qubiqoin_update::{FileSequenceStore, Network, Platform, Source, Updater, Version};
//!
//! # #[cfg(not(feature = "http"))]
//! # fn main() {}
//! # #[cfg(feature = "http")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let transport = qubiqoin_update::http::HttpTransport::new()?;
//! let store = FileSequenceStore::new("update-state");
//! let updater = Updater::new(transport, store);
//! let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
//! if let Some(release) = updater.check(
//!     &current,
//!     Network::Mainnet,
//!     Platform::WindowsX64Setup,
//!     &Source::defaults(),
//! )? {
//!     let file = updater.download(&release, std::path::Path::new("updates"))?;
//!     // The caller, not this crate, decides whether and when to run it.
//!     file.reverify()?;
//! }
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod check;
pub mod digest;
mod download;
mod fetch;
#[cfg(feature = "http")]
pub mod http;
pub mod manifest;
mod policy;
mod source;
pub mod state;
#[cfg(any(test, feature = "test-trust-root"))]
pub mod testkit;
#[cfg(test)]
mod tests;
pub mod transport;
mod trust;
pub mod url;
pub mod version;

pub use check::{CheckReport, Rejection, SourceRejection, VerifiedRelease};
pub use download::{DownloadFailure, DownloadRejection, VerifiedFile};
pub use fetch::{FetchError, MAX_REDIRECTS};
pub use manifest::{Asset, Manifest, ManifestError, NameError, Network, Platform};
pub use policy::{Decision, UpdateNotice, UpdatePolicy};
pub use source::{
    GITHUB_API_HOST, GITHUB_ASSET_HOSTS, GITHUB_HOST, GITHUB_REPOSITORY, MAX_CANDIDATES_PER_SOURCE,
    MAX_RELEASE_LIST_LEN, MIRROR_HOST, Source, manifest_asset_name, release_page,
    signature_asset_name,
};
pub use state::{Accepted, FileSequenceStore, MemorySequenceStore, SequenceStore, StateError};
pub use transport::{Request, Response, Transport, TransportError};
pub use trust::{
    KeyFileError, TrustRootKind, fingerprint, parse_public_key_text, public_key_text,
    trust_root_fingerprint, trust_root_kind, updates_available, updates_available_on,
    verify_detached,
};
pub use version::{Version, VersionError};

use std::path::Path;
use std::time::Duration;

/// Deadline for one request of a manifest, a signature or the release list.
pub const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
/// Deadline for the download of one asset.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// No release key is compiled into this build. Nothing is ever accepted.
    #[error("no release key is compiled into this build: updates are disabled")]
    NoTrustRoot,
    /// This build trusts the public TEST key, which is never valid on mainnet.
    #[error("this build trusts the TEST release key and refuses to update a mainnet wallet")]
    TestTrustRootOnMainnet,
    #[error("no update source was given")]
    NoSources,
    #[error(transparent)]
    State(#[from] StateError),
    #[error("release file name refused: {0}")]
    AssetName(NameError),
    #[error("release file length refused")]
    AssetLength,
    /// No source delivered a file that matches the signed manifest.
    #[error("no source delivered the signed file ({} tried)", .0.len())]
    Download(Vec<DownloadFailure>),
    #[error("the downloaded file changed on disk")]
    ChangedOnDisk,
    #[error("file error: {0}")]
    Io(String),
}

/// Checks for, and downloads, releases signed by the compiled-in release key.
///
/// There is deliberately no way to construct an `Updater` with a key chosen
/// by the caller.
pub struct Updater<T, S> {
    trust: Option<trust::TrustRoot>,
    transport: T,
    store: S,
}

impl<T: Transport, S: SequenceStore> Updater<T, S> {
    /// An updater that trusts the release key compiled into this build. If
    /// there is none, every check returns [`UpdateError::NoTrustRoot`].
    pub fn new(transport: T, store: S) -> Self {
        Self {
            trust: trust::built_in(),
            transport,
            store,
        }
    }

    /// Unit tests choose the trust root; nothing else can.
    #[cfg(test)]
    pub(crate) fn with_trust_root(trust: Option<trust::TrustRoot>, transport: T, store: S) -> Self {
        Self {
            trust,
            transport,
            store,
        }
    }

    /// Looks for a release newer than `current_version`.
    ///
    /// Every source in `sources` is asked, in order. `Ok(Some(_))` is the
    /// acceptable release with the highest sequence number; its manifest
    /// carries a valid signature of the release key and it passed every rule
    /// listed in the crate documentation. `Ok(None)` means no source offered
    /// an acceptable release, which includes sources that could not be
    /// reached; use [`Updater::check_detailed`] to tell the cases apart.
    ///
    /// An accepted release raises the stored sequence number, so that an older
    /// manifest is never accepted afterwards.
    pub fn check(
        &self,
        current_version: &Version,
        network: Network,
        platform: Platform,
        sources: &[Source],
    ) -> Result<Option<VerifiedRelease>, UpdateError> {
        self.check_detailed(current_version, network, platform, sources)
            .map(|report| report.release)
    }

    /// [`Updater::check`] together with the reason for everything that was
    /// turned down.
    pub fn check_detailed(
        &self,
        current_version: &Version,
        network: Network,
        platform: Platform,
        sources: &[Source],
    ) -> Result<CheckReport, UpdateError> {
        check::check(
            &check::Context {
                trust: self.trust.as_ref(),
                transport: &self.transport,
                store: &self.store,
                current: current_version,
                network,
                platform,
            },
            sources,
        )
    }

    /// Downloads the file of `release` for this platform into a new private
    /// directory under `dest_dir` and verifies it.
    ///
    /// The download is streamed and cut off one byte past the signed length.
    /// The result has exactly the signed length, SHA-256 and SHA3-256, was
    /// created by this call under exactly the signed file name, and has been
    /// read back from disk and hashed again. Nothing is executed. `dest_dir`
    /// should be a directory only the user can write to, for example inside
    /// the wallet's data directory.
    pub fn download(
        &self,
        release: &VerifiedRelease,
        dest_dir: &Path,
    ) -> Result<VerifiedFile, UpdateError> {
        // A release can only come from `check`, which already refused this
        // combination; the test is repeated because a wrong answer here would
        // be code execution.
        match &self.trust {
            None => return Err(UpdateError::NoTrustRoot),
            Some(trust) if !trust.permits(release.network()) => {
                return Err(UpdateError::TestTrustRootOnMainnet);
            }
            Some(_) => {}
        }
        download::download(&self.transport, release, dest_dir)
    }
}
