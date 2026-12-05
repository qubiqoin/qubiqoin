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
//!   SLH-DSA-SHAKE-256s signature of the release key in force: the one
//!   compiled into this build ([`updates_available`]), or the one the
//!   compiled-in root key has put in its place with a key record
//!   ([`rotation`]); the signature is checked before anything in the manifest
//!   is interpreted;
//! * the manifest is for this project, this network, the wallet product and a
//!   channel this wallet follows (stable only, unless it runs a pre-release),
//!   in a format this build understands;
//! * no manifest with a higher sequence number has ever been seen by this
//!   installation under a valid signature ([`state`]);
//! * the manifest has not expired: the clock is before its issue time plus
//!   its lifetime;
//! * its version is strictly newer than the running one, compared as numbers;
//! * it has a file for this platform;
//! * its signed rollout has reached this installation ([`rollout`]); a
//!   halted rollout is never installed.
//!
//! When no current, unexpired manifest can be obtained for longer than
//! [`STALE_AFTER`], [`Updater::freshness`] says so, and the wallet must show
//! it: silence would let whoever controls the network path keep a wallet on
//! an old release.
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
//!     // The caller, not this crate, decides whether and when to run it. It
//!     // starts the file while it holds `held`, then drops it.
//!     let held = file.hold()?;
//!     drop(held);
//! }
//! if let Some(warning) = updater.freshness()?.warning() {
//!     eprintln!("{warning}");
//! }
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod check;
mod clock;
pub mod digest;
mod download;
mod fetch;
#[cfg(feature = "http")]
pub mod http;
pub mod manifest;
mod policy;
pub mod rollout;
pub mod rotation;
pub mod schedule;
mod source;
pub mod state;
#[cfg(any(test, feature = "test-trust-root"))]
pub mod testkit;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_keys;
pub mod transport;
mod trust;
pub mod url;
pub mod version;

pub use check::{
    CheckReport, Deferred, Freshness, FreshnessState, Rejection, SourceRejection, VerifiedRelease,
};
pub use clock::utc_text;
pub use download::{
    DownloadFailure, DownloadRejection, HeldFile, VerifiedFile, remove_old_downloads,
};
pub use fetch::{ConditionalCache, FetchError, MAX_REDIRECTS};
pub use manifest::{
    Asset, Channel, Manifest, ManifestDocument, ManifestError, NameError, Network, Platform,
    Product, Rollout, RolloutError, RolloutStep,
};
pub use policy::{Decision, UpdateNotice, UpdatePolicy};
pub use rotation::{KeyAction, KeyRecord, KeyRecordError};
pub use source::{
    GITHUB_API_HOST, GITHUB_ASSET_HOSTS, GITHUB_HOST, GITHUB_REPOSITORY, KEY_RECORD_NAME,
    MAX_CANDIDATES_PER_SOURCE, MAX_RELEASE_LIST_LEN, MIRROR_HOST, Source,
    key_record_signature_name, manifest_asset_name, release_page, signature_asset_name,
};
pub use state::{
    Accepted, FileSequenceStore, MemorySequenceStore, SequenceStore, SignedKeyRecord, StateError,
    StoredKey, UpdateRecord,
};
pub use transport::{Request, Response, Transport, TransportError};
pub use trust::{
    KeyFileError, TrustRootKind, fingerprint, parse_public_key_text, public_key_text,
    root_key_fingerprint, trust_root_epoch, trust_root_fingerprint, trust_root_kind,
    updates_available, updates_available_on, verify_detached,
};
pub use version::{Version, VersionError};

use std::path::Path;
use std::time::Duration;

/// Deadline for fetching one manifest, signature, key record or release
/// list, redirects included.
pub const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
/// Deadline for the download of one asset from one source, redirects
/// included.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long a wallet may go without verifying a current, unexpired manifest
/// before [`Updater::freshness`] reports [`FreshnessState::Stale`]: 7 days.
pub const STALE_AFTER: Duration = Duration::from_secs(7 * 86_400);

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
    /// The project's root key has revoked the release key and has not named
    /// a new one yet. Nothing is accepted until it does.
    #[error(
        "the release key was revoked by the project's root key (key epoch {epoch}); no update \
         is accepted until the root key names a new release key"
    )]
    ReleaseKeyRevoked { epoch: u64 },
    /// The update record was written by a later build (release key epoch
    /// `stored`) than the one that is running (`built_in`), and does not
    /// carry that later key. This build cannot verify anything current.
    #[error(
        "the update record belongs to a later build (release key epoch {stored}, this build \
         has epoch {built_in}); install the current release"
    )]
    NewerInstallationRecord { stored: u64, built_in: u64 },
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
    clock: Box<dyn clock::Clock>,
    cache: ConditionalCache,
    first_in_rollouts: bool,
}

impl<T: Transport, S: SequenceStore> Updater<T, S> {
    /// An updater that trusts the release key compiled into this build. If
    /// there is none, every check returns [`UpdateError::NoTrustRoot`].
    ///
    /// Keep one `Updater` for the life of the program: it remembers the
    /// `ETag` and `Last-Modified` of what each source sent last
    /// ([`ConditionalCache`]), so that a check that finds nothing new costs a
    /// few conditional requests.
    pub fn new(transport: T, store: S) -> Self {
        Self {
            trust: trust::built_in(),
            transport,
            store,
            clock: Box::new(clock::SystemClock),
            cache: ConditionalCache::new(),
            first_in_rollouts: false,
        }
    }

    /// Unit tests choose the trust root; nothing else can.
    #[cfg(test)]
    pub(crate) fn with_trust_root(trust: Option<trust::TrustRoot>, transport: T, store: S) -> Self {
        Self {
            trust,
            transport,
            store,
            clock: Box::new(clock::SystemClock),
            cache: ConditionalCache::new(),
            first_in_rollouts: false,
        }
    }

    /// Take every staged rollout at its first step, as if this installation
    /// were in bucket 0: for the project's own nodes, which should run a
    /// release before the others do. It changes when a verified release is
    /// installed, never what is verified; a halted rollout stays halted.
    pub fn first_in_rollouts(mut self, first: bool) -> Self {
        self.first_in_rollouts = first;
        self
    }

    /// The transport this updater sends its requests through.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// TEST ONLY. Replaces the system clock, so that tests of expiry and
    /// staleness do not depend on the day they run. This method exists only
    /// in test builds and in builds with the `test-trust-root` feature, which
    /// refuse mainnet; a production build always reads the system clock.
    #[cfg(any(test, feature = "test-trust-root"))]
    pub fn with_test_only_clock(mut self, clock: testkit::TestClock) -> Self {
        self.clock = Box::new(clock);
        self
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
    /// Every validly signed manifest of this network that a check sees raises
    /// the stored sequence number, whether or not the wallet can use it, so
    /// that an older manifest is never accepted afterwards.
    ///
    /// `Ok(None)` alone does not mean "up to date": see
    /// [`Updater::freshness`].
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
                clock: self.clock.as_ref(),
                current: current_version,
                network,
                platform,
                cache: &self.cache,
                first_in_rollouts: self.first_in_rollouts,
            },
            sources,
        )
    }

    /// How current this installation's release information is, from what the
    /// checks so far have stored and the clock. It makes no request.
    ///
    /// Call it after every check. While the state is
    /// [`FreshnessState::Stale`] the wallet must show [`Freshness::warning`]:
    /// it has not been able to obtain a current manifest for longer than
    /// [`STALE_AFTER`], or the newest one it has seen has expired, which is
    /// what a wallet sees when somebody keeps newer releases from it. Only
    /// [`FreshnessState::Fresh`] together with a check that returned no
    /// release means that the running version is the newest one.
    pub fn freshness(&self) -> Result<Freshness, UpdateError> {
        if self.trust.is_none() {
            return Err(UpdateError::NoTrustRoot);
        }
        let record = self.store.load_record()?;
        Ok(Freshness::of(&record, self.clock.now()))
    }

    /// Downloads the file of `release` for this platform into a new private
    /// directory under `dest_dir` and verifies it.
    ///
    /// Directories of earlier downloads in `dest_dir` are removed first
    /// ([`remove_old_downloads`]), so at most one copy is kept.
    ///
    /// The download is streamed and cut off one byte past the signed length.
    /// The result has exactly the signed length, SHA-256 and SHA3-256, was
    /// created by this call under exactly the signed file name, and has been
    /// read back from disk and hashed again. Nothing is executed. `dest_dir`
    /// must be a directory only the user can write to, for example inside
    /// the user's profile: on Unix the new directory is created with mode
    /// 0700, on Windows it inherits the access list of `dest_dir`. Start the
    /// file through [`VerifiedFile::hold`].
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
