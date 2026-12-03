// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `check` and `signed_sums`); see NOTICE.

//! Looking for a newer release.
//!
//! Order of work for every manifest a source offers
//! (`docs/spec/releases-and-upgrades.md`, "Verification order"):
//!
//! 1. fetch the manifest bytes and the signature bytes, each through a
//!    bounded reader;
//! 2. verify both signature components over the exact manifest bytes with the
//!    compiled-in release key. Until this has succeeded, not one byte of the
//!    manifest is interpreted;
//! 3. parse the manifest (format version, project identifier, canonical
//!    encoding);
//! 4. require the network of this wallet;
//! 5. require a version strictly newer than the running one;
//! 6. require a sequence number above everything accepted before;
//! 7. require an asset for this platform.
//!
//! Every source is asked every time, and the acceptable manifest with the
//! highest sequence number wins. A source that is down, slow, lying or stale
//! can therefore withhold only what no other source has.

use crate::digest;
use crate::fetch::{self, FetchError};
use crate::manifest::{Asset, MAX_MANIFEST_LEN, Manifest, ManifestError, Network, Platform};
use crate::source::{self, Source};
use crate::state::{Accepted, SequenceStore};
use crate::transport::Transport;
use crate::trust::TrustRoot;
use crate::version::Version;
use crate::{METADATA_TIMEOUT, UpdateError};
use qubiqoin_crypto::pqdual::RELEASE_SIG_LEN;

/// Why one manifest, or one whole source, was not used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    #[error("the source could not be read: {0}")]
    SourceUnavailable(FetchError),
    #[error("the source offers no manifest for this network")]
    NothingOffered,
    #[error("the manifest could not be fetched: {0}")]
    Manifest(FetchError),
    #[error("the signature could not be fetched: {0}")]
    Signature(FetchError),
    #[error("the signature is not {RELEASE_SIG_LEN} bytes long")]
    SignatureLength,
    #[error("the release key did not sign this manifest (both signature components are required)")]
    BadSignature,
    #[error("the manifest is not acceptable: {0}")]
    Malformed(ManifestError),
    #[error("the manifest is for {signed}, not for this wallet's network")]
    WrongNetwork { signed: Network },
    #[error("version {offered} is not newer than the running version")]
    NotNewer { offered: Version },
    #[error("version {offered} is a pre-release and this wallet runs a final release")]
    PrereleaseNotOffered { offered: Version },
    #[error("sequence {offered} is not above the highest accepted sequence {accepted}")]
    SequenceNotNewer { offered: u64, accepted: u64 },
    #[error("the release has no file for this platform")]
    NoAssetForPlatform,
}

/// A rejection and the source it concerns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRejection {
    pub source: Source,
    pub reason: Rejection,
}

/// A release whose manifest carries a valid signature of the release key and
/// that passed every acceptance rule for this wallet. It can only be obtained
/// from [`crate::Updater::check`].
#[derive(Clone, Debug)]
pub struct VerifiedRelease {
    pub(crate) manifest: Manifest,
    pub(crate) manifest_digest: [u8; 32],
    pub(crate) asset: Asset,
    pub(crate) sources: Vec<Source>,
    pub(crate) mandatory: bool,
}

impl VerifiedRelease {
    pub fn version(&self) -> &Version {
        &self.manifest.version
    }

    pub fn network(&self) -> Network {
        self.manifest.network
    }

    pub fn sequence(&self) -> u64 {
        self.manifest.sequence
    }

    /// Creation time of the manifest, Unix seconds (UTC), as signed.
    pub fn created(&self) -> u64 {
        self.manifest.created
    }

    /// Whether this release is mandatory for the wallet that asked: the
    /// manifest says so, or the running version is older than the manifest's
    /// minimum supported version.
    pub fn mandatory(&self) -> bool {
        self.mandatory
    }

    /// The oldest version the network still supports, as signed.
    pub fn min_supported(&self) -> &Version {
        &self.manifest.min_supported
    }

    /// The signed release notes URL.
    pub fn notes_url(&self) -> &str {
        &self.manifest.notes_url
    }

    /// The release page, built from the signed version.
    pub fn release_page(&self) -> String {
        source::release_page(&self.manifest.version)
    }

    /// The file for this wallet's platform.
    pub fn asset(&self) -> &Asset {
        &self.asset
    }

    /// The whole signed manifest.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// SHA3-256 of the signed manifest bytes.
    pub fn manifest_digest(&self) -> [u8; 32] {
        self.manifest_digest
    }
}

/// The result of a check with everything that was turned down on the way.
#[derive(Clone, Debug)]
pub struct CheckReport {
    /// The newest acceptable release, if there is one.
    pub release: Option<VerifiedRelease>,
    /// Every manifest and every source that was not used, with the reason.
    pub rejections: Vec<SourceRejection>,
    /// How many manifests carried a valid signature of the release key. Zero
    /// together with an empty `release` means the check learned nothing: the
    /// wallet should say "could not check", not "up to date".
    pub signed_manifests: usize,
}

/// What the caller of [`check`] is and runs.
pub(crate) struct Context<'a> {
    pub(crate) trust: Option<&'a TrustRoot>,
    pub(crate) transport: &'a dyn Transport,
    pub(crate) store: &'a dyn SequenceStore,
    pub(crate) current: &'a Version,
    pub(crate) network: Network,
    pub(crate) platform: Platform,
}

/// Whether `manifest` may be accepted given what was accepted before: a
/// strictly higher sequence number, or the very same manifest again.
fn sequence_acceptable(accepted: &Accepted, sequence: u64, manifest_digest: &[u8; 32]) -> bool {
    sequence > accepted.sequence
        || (sequence == accepted.sequence
            && accepted.manifest_digest.as_ref() == Some(manifest_digest))
}

/// Steps 1 to 7 for one offered manifest.
fn evaluate(
    cx: &Context<'_>,
    trust: &TrustRoot,
    accepted: &Accepted,
    source: Source,
    candidate: &source::Candidate,
    signed_manifests: &mut usize,
) -> Result<(Manifest, [u8; 32], Asset), Rejection> {
    let hosts = source.redirect_hosts();
    let manifest_bytes = fetch::fetch_bounded(
        cx.transport,
        &candidate.manifest,
        hosts,
        None,
        METADATA_TIMEOUT,
        MAX_MANIFEST_LEN as u64,
    )
    .map_err(Rejection::Manifest)?;
    let signature = fetch::fetch_bounded(
        cx.transport,
        &candidate.signature,
        hosts,
        None,
        METADATA_TIMEOUT,
        RELEASE_SIG_LEN as u64,
    )
    .map_err(Rejection::Signature)?;
    if signature.len() != RELEASE_SIG_LEN {
        return Err(Rejection::SignatureLength);
    }
    // Nothing of the manifest is looked at before this line.
    if !trust.verify(&manifest_bytes, &signature) {
        return Err(Rejection::BadSignature);
    }
    *signed_manifests += 1;
    let manifest = Manifest::parse(&manifest_bytes).map_err(Rejection::Malformed)?;
    if manifest.network != cx.network {
        return Err(Rejection::WrongNetwork {
            signed: manifest.network,
        });
    }
    if manifest.version <= *cx.current {
        return Err(Rejection::NotNewer {
            offered: manifest.version,
        });
    }
    if manifest.version.is_prerelease() && !cx.current.is_prerelease() {
        return Err(Rejection::PrereleaseNotOffered {
            offered: manifest.version,
        });
    }
    let manifest_digest = digest::sha3_256(&manifest_bytes);
    if !sequence_acceptable(accepted, manifest.sequence, &manifest_digest) {
        return Err(Rejection::SequenceNotNewer {
            offered: manifest.sequence,
            accepted: accepted.sequence,
        });
    }
    let asset = manifest
        .asset_for(cx.platform)
        .cloned()
        .ok_or(Rejection::NoAssetForPlatform)?;
    Ok((manifest, manifest_digest, asset))
}

pub(crate) fn check(cx: &Context<'_>, sources: &[Source]) -> Result<CheckReport, UpdateError> {
    let trust = cx.trust.ok_or(UpdateError::NoTrustRoot)?;
    if !trust.permits(cx.network) {
        return Err(UpdateError::TestTrustRootOnMainnet);
    }
    if sources.is_empty() {
        return Err(UpdateError::NoSources);
    }
    let accepted = cx.store.load()?;

    let mut rejections = Vec::new();
    let mut signed_manifests = 0;
    let mut best: Option<(Manifest, [u8; 32], Asset)> = None;
    for &source in sources {
        let candidates = match source.candidates(cx.transport, cx.network, METADATA_TIMEOUT) {
            Ok(candidates) if candidates.is_empty() => {
                rejections.push(SourceRejection {
                    source,
                    reason: Rejection::NothingOffered,
                });
                continue;
            }
            Ok(candidates) => candidates,
            Err(e) => {
                rejections.push(SourceRejection {
                    source,
                    reason: Rejection::SourceUnavailable(e),
                });
                continue;
            }
        };
        for candidate in &candidates {
            match evaluate(
                cx,
                trust,
                &accepted,
                source,
                candidate,
                &mut signed_manifests,
            ) {
                Ok(found) => {
                    // Highest sequence wins; the earlier source wins a tie.
                    let better = best.as_ref().is_none_or(|(current, _, _)| {
                        (found.0.sequence, &found.0.version) > (current.sequence, &current.version)
                    });
                    if better {
                        best = Some(found);
                    }
                }
                Err(reason) => rejections.push(SourceRejection { source, reason }),
            }
        }
    }

    let release = match best {
        None => None,
        Some((manifest, manifest_digest, asset)) => {
            if manifest.sequence > accepted.sequence {
                cx.store.store(&Accepted {
                    sequence: manifest.sequence,
                    manifest_digest: Some(manifest_digest),
                })?;
            }
            let mandatory = manifest.mandatory || *cx.current < manifest.min_supported;
            Some(VerifiedRelease {
                manifest,
                manifest_digest,
                asset,
                sources: sources.to_vec(),
                mandatory,
            })
        }
    };
    Ok(CheckReport {
        release,
        rejections,
        signed_manifests,
    })
}
