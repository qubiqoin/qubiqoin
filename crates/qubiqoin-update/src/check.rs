// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `check` and `signed_sums`); see NOTICE.

//! Looking for a newer release.
//!
//! Order of work for one check
//! (`docs/spec/releases-and-upgrades.md`, "Verification order"):
//!
//! 1. **Fetch.** Every source is asked for its manifests and their
//!    signatures, and for a key record and its signature, each through a
//!    bounded reader. Nothing fetched is interpreted yet.
//! 2. **Key records.** Each key record is verified with the compiled-in root
//!    key over its exact bytes, then parsed. The one with the highest epoch
//!    above the installation's epoch is stored and decides the release key
//!    from then on; a revocation ends the check.
//! 3. **Signatures.** Both signature components of each manifest are
//!    verified over its exact bytes with the release key in force. Until this
//!    has succeeded, not one byte of the manifest is interpreted.
//! 4. **Parse**: format version, project identifier, product, canonical
//!    encoding (which binds the channel to the version).
//! 5. **Network and channel**: the wallet's own network; the stable channel,
//!    or either channel for a wallet that runs a pre-release.
//! 6. **Sequence.** The highest sequence number among everything that passed
//!    steps 3 to 5, and everything stored, is the only one that can be
//!    accepted, and at the stored number only the stored manifest. Whatever
//!    is seen is stored, whether or not the wallet can use it.
//! 7. **Expiry**: the clock must be before `created + lifetime`.
//! 8. **Version**: strictly newer than the running one.
//! 9. **Platform**: a file for this wallet.
//! 10. **Rollout**: the signed rollout has reached this installation's
//!     bucket ([`crate::rollout`]). A release that passed steps 1 to 9 but
//!     not this one is reported as [`CheckReport::deferred`]; a halted
//!     rollout is refused before step 8 and reported as
//!     [`CheckReport::withdrawn`].
//!
//! Every source is asked every time. A source that is down, slow, lying or
//! stale can therefore withhold only what no other source has, and a
//! manifest that reaches step 7 unexpired tells the wallet that its picture
//! of the release line is current ([`Freshness`]).

use crate::clock::{Clock, utc_text};
use crate::digest;
use crate::fetch::{self, FetchError};
use crate::manifest::{
    Asset, MAX_MANIFEST_LEN, Manifest, ManifestDocument, ManifestError, Network, Platform,
    ROLLOUT_ALL, Rollout,
};
use crate::rotation::{KeyAction, KeyRecord, KeyRecordError, MAX_KEY_RECORD_LEN};
use crate::source::{self, Candidate, Source};
use crate::state::{SequenceStore, SignedKeyRecord, StoredKey, UpdateRecord};
use crate::transport::Transport;
use crate::trust::{TrustRoot, verify_detached};
use crate::version::Version;
use crate::{METADATA_TIMEOUT, STALE_AFTER, UpdateError};
use qubiqoin_crypto::pqdual::{KeyBundle, RELEASE_SIG_LEN};

/// Why one manifest, one key record, or one whole source, was not used.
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
    #[error(
        "sequence {offered} is not the highest sequence seen ({accepted}), or is another manifest with that number"
    )]
    SequenceNotNewer { offered: u64, accepted: u64 },
    #[error("the manifest expired on {}", utc_text(*.expired))]
    Expired {
        /// `created + lifetime` of the manifest, Unix seconds.
        expired: u64,
    },
    #[error("the release has no file for this platform")]
    NoAssetForPlatform,
    #[error("the key record could not be fetched: {0}")]
    KeyRecord(FetchError),
    #[error("the signature of the key record could not be fetched: {0}")]
    KeyRecordSignature(FetchError),
    #[error("the root key did not sign this key record (both signature components are required)")]
    KeyRecordBadSignature,
    #[error("the key record is not acceptable: {0}")]
    KeyRecordMalformed(KeyRecordError),
    #[error("key record epoch {offered} is not above this installation's epoch {current}")]
    KeyRecordNotNewer { offered: u64, current: u64 },
    #[error("the key record names the root key as the release key")]
    KeyRecordNamesRootKey,
    #[error("the publisher halted the rollout of version {version}")]
    Withdrawn { version: Version },
    #[error("{}", not_yet_text(.from))]
    NotYetInRollout {
        /// When this installation may install it, Unix seconds; `None`: not
        /// under the published rollout.
        from: Option<u64>,
    },
}

fn not_yet_text(from: &Option<u64>) -> String {
    match from {
        Some(t) => format!(
            "the staged rollout reaches this installation on {}",
            utc_text(*t)
        ),
        None => "the staged rollout, as published, does not reach this installation".to_string(),
    }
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
    pub(crate) key_epoch: u64,
    pub(crate) rollout: Rollout,
}

impl VerifiedRelease {
    /// The rollout it was admitted under: the signed one, or everybody at
    /// once for a format-3 manifest.
    pub fn rollout(&self) -> &Rollout {
        &self.rollout
    }

    pub fn version(&self) -> &Version {
        &self.manifest.version
    }

    pub fn network(&self) -> Network {
        self.manifest.network
    }

    pub fn sequence(&self) -> u64 {
        self.manifest.sequence
    }

    /// Issue time of the manifest, Unix seconds (UTC), as signed.
    pub fn created(&self) -> u64 {
        self.manifest.created
    }

    /// When the manifest stops being believed, Unix seconds (UTC): the signed
    /// issue time plus the signed lifetime. It was in the future when the
    /// release was checked.
    pub fn expires(&self) -> u64 {
        self.manifest.expires()
    }

    /// The epoch of the release key that signed the manifest: 0 for the
    /// first release key, higher after each key record.
    pub fn key_epoch(&self) -> u64 {
        self.key_epoch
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
    /// How many manifests carried a valid signature of the release key and
    /// could be read (a manifest of a newer format is counted in
    /// `newer_format` instead). Zero together with an empty `release` means
    /// the check learned nothing: the wallet should say "could not check",
    /// not "up to date".
    ///
    /// A number above zero does **not** mean the wallet is up to date: a
    /// validly signed manifest can be expired or superseded (it is then in
    /// `rejections`). Ask [`crate::Updater::freshness`] after the check; only
    /// [`FreshnessState::Fresh`] together with an empty `release` means "this
    /// is the newest release".
    pub signed_manifests: usize,
    /// A newer release that passed every rule but the rollout: this
    /// installation may not install it yet. Never installed automatically;
    /// a later check returns it in `release` once the rollout reaches it.
    pub deferred: Option<Deferred>,
    /// The newest manifest halts the rollout of this version. An
    /// installation that runs it keeps running it; one that does not, does
    /// not install it.
    pub withdrawn: Option<Version>,
    /// The highest format of a manifest that the release key signed and
    /// this build cannot read (above [`crate::manifest::FORMAT_VERSION`]):
    /// a newer release may exist that only a newer build can verify. The
    /// wallet must say so and never "this is the newest release"; the
    /// release is installed by hand.
    pub newer_format: Option<u16>,
    /// The key part of the stored update record was not used, and why: it
    /// named a key without a record the compiled-in root key verifies
    /// (QBQ-A3-2). The compiled-in keys applied.
    pub ignored_state: Option<String>,
}

/// What is known about a release this installation may not install yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deferred {
    pub version: Version,
    /// As [`VerifiedRelease::mandatory`].
    pub mandatory: bool,
    /// When the rollout reaches this installation, Unix seconds; `None`
    /// when it does not under the rollout as published (it is held at a
    /// share below this installation's bucket).
    pub from: Option<u64>,
    /// The release page, built from the signed version.
    pub release_page: String,
}

/// Whether the wallet's picture of the release line is current.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreshnessState {
    /// No check has delivered a current, unexpired manifest yet, and the
    /// first check was less than [`STALE_AFTER`] ago (or there has been none).
    /// The wallet says "could not check" or "not checked yet".
    Unknown,
    /// A current, unexpired manifest was verified within [`STALE_AFTER`], and
    /// it has not expired since.
    Fresh,
    /// The newest manifest this wallet has seen has expired (also on the
    /// first check, if that is all the sources offer), or no current manifest
    /// could be obtained for longer than [`STALE_AFTER`]. The wallet must show
    /// a warning: it may be kept from seeing a newer release.
    Stale,
}

/// What the installation knows about how current its release information is.
/// Read it with [`crate::Updater::freshness`] after every check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Freshness {
    pub state: FreshnessState,
    /// When a current, unexpired manifest was last verified (by the clock of
    /// this machine), Unix seconds.
    pub last_fresh: Option<u64>,
    /// When the newest manifest seen under a valid signature expires, Unix
    /// seconds. Once this has passed the state is [`FreshnessState::Stale`],
    /// also when no current manifest ever reached this wallet.
    pub fresh_until: Option<u64>,
    /// The time this answer is for: the clock of the machine, or the newest
    /// issue time ever seen in a signed manifest if that is later (a clock
    /// that was set back does not make old manifests current again).
    pub now: u64,
}

impl Freshness {
    pub(crate) fn of(record: &UpdateRecord, clock_now: u64) -> Self {
        let now = clock_now.max(record.newest_created);
        let stale_after = STALE_AFTER.as_secs();
        let state = if record.fresh_until > 0 && now >= record.fresh_until {
            FreshnessState::Stale
        } else if record.last_fresh > 0 {
            if now.saturating_sub(record.last_fresh) > stale_after {
                FreshnessState::Stale
            } else {
                FreshnessState::Fresh
            }
        } else if record.first_check > 0 && now.saturating_sub(record.first_check) > stale_after {
            FreshnessState::Stale
        } else {
            FreshnessState::Unknown
        };
        Self {
            state,
            last_fresh: (record.last_fresh > 0).then_some(record.last_fresh),
            fresh_until: (record.fresh_until > 0).then_some(record.fresh_until),
            now,
        }
    }

    /// Whether the wallet must warn the user.
    pub fn is_stale(&self) -> bool {
        self.state == FreshnessState::Stale
    }

    /// The warning to show while the state is [`FreshnessState::Stale`]: what
    /// is known, and what it can mean. `None` in the other states.
    pub fn warning(&self) -> Option<String> {
        if !self.is_stale() {
            return None;
        }
        let what = match (self.last_fresh, self.fresh_until) {
            (_, Some(until)) if self.now >= until => format!(
                "The newest release information this wallet has received expired on {}, and no \
                 update source has delivered current information since.",
                utc_text(until)
            ),
            (Some(last), _) => format!(
                "This wallet has not been able to confirm the newest release since {} ({} days).",
                utc_text(last),
                self.now.saturating_sub(last) / 86_400
            ),
            _ => format!(
                "This wallet has not been able to obtain signed release information for more \
                 than {} days.",
                STALE_AFTER.as_secs() / 86_400
            ),
        };
        Some(format!(
            "{what} It may be missing a newer release, including security fixes. Check the \
             internet connection and the date and time of this computer, and compare the \
             version of this wallet with the one on the project's website."
        ))
    }
}

/// What the caller of [`check`] is and runs.
pub(crate) struct Context<'a> {
    pub(crate) trust: Option<&'a TrustRoot>,
    pub(crate) transport: &'a dyn Transport,
    pub(crate) store: &'a dyn SequenceStore,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) current: &'a Version,
    pub(crate) network: Network,
    pub(crate) platform: Platform,
    pub(crate) cache: &'a fetch::ConditionalCache,
    /// Take every staged rollout at its first step (bucket 0): for the
    /// project's own nodes, which should run a release before others do.
    pub(crate) first_in_rollouts: bool,
}

/// A signed file as it came from a source: bytes that mean nothing yet.
struct Fetched {
    source: Source,
    bytes: Vec<u8>,
    signature: Vec<u8>,
}

/// A manifest that carries a valid signature of the release key in force, is
/// canonical and is for this wallet's network.
struct Signed {
    source: Source,
    manifest: Manifest,
    /// [`ManifestDocument::schedule`].
    rollout: Rollout,
    digest: [u8; 32],
}

/// The release key in force for an installation.
enum KeyInForce {
    Key(KeyBundle),
    Revoked,
}

fn reject(rejections: &mut Vec<SourceRejection>, source: Source, reason: Rejection) {
    rejections.push(SourceRejection { source, reason });
}

/// Whether a failed manifest fetch still says that the source is there. A
/// source that cannot be reached, redirects somewhere it may not, or sends
/// too much is not asked for anything else in this check.
fn source_answers(result: &Result<Vec<u8>, FetchError>) -> bool {
    matches!(result, Ok(_) | Err(FetchError::Status(_)))
}

/// Step 1 for one source: its manifests with their signatures, then its key
/// records with theirs. What goes wrong with a key record is listed apart
/// (`key_rejections`), after everything about manifests.
fn fetch_source(
    cx: &Context<'_>,
    source: Source,
    want_key_records: bool,
    manifests: &mut Vec<Fetched>,
    key_records: &mut Vec<Fetched>,
    rejections: &mut Vec<SourceRejection>,
    key_rejections: &mut Vec<SourceRejection>,
) {
    let hosts = source.redirect_hosts();
    let get = |url, limit: usize| {
        fetch::fetch_bounded_cached(
            cx.transport,
            url,
            hosts,
            None,
            METADATA_TIMEOUT,
            limit as u64,
            cx.cache,
        )
    };
    let offers = match source.offers(cx.transport, cx.network, METADATA_TIMEOUT, cx.cache) {
        Ok(offers) => offers,
        Err(e) => {
            reject(rejections, source, Rejection::SourceUnavailable(e));
            return;
        }
    };
    if offers.manifests.is_empty() {
        reject(rejections, source, Rejection::NothingOffered);
    }
    let mut answers = true;
    for Candidate {
        manifest,
        signature,
    } in &offers.manifests
    {
        let bytes = get(manifest, MAX_MANIFEST_LEN);
        answers &= source_answers(&bytes);
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(e) => {
                reject(rejections, source, Rejection::Manifest(e));
                continue;
            }
        };
        match get(signature, RELEASE_SIG_LEN) {
            Ok(signature) => manifests.push(Fetched {
                source,
                bytes,
                signature,
            }),
            Err(e) => reject(rejections, source, Rejection::Signature(e)),
        }
    }
    if !want_key_records || !answers {
        return;
    }
    for Candidate {
        manifest: record,
        signature,
    } in &offers.key_records
    {
        let bytes = match get(record, MAX_KEY_RECORD_LEN) {
            Ok(bytes) => bytes,
            // No key record at this source: the usual state, not a rejection.
            Err(FetchError::Status(404)) => continue,
            Err(e) => {
                reject(key_rejections, source, Rejection::KeyRecord(e));
                continue;
            }
        };
        match get(signature, RELEASE_SIG_LEN) {
            Ok(signature) => key_records.push(Fetched {
                source,
                bytes,
                signature,
            }),
            Err(e) => reject(key_rejections, source, Rejection::KeyRecordSignature(e)),
        }
    }
}

/// Step 2: the key record with the highest epoch above `release_epoch` that
/// the root key signed, with its hash. `in_force` is the hash of the record
/// that set the key in force, if a record did: sources keep serving the
/// newest record, and meeting it again is not worth a rejection.
fn newest_key_record(
    root: &KeyBundle,
    release_epoch: u64,
    in_force: Option<[u8; 32]>,
    fetched: Vec<Fetched>,
    rejections: &mut Vec<SourceRejection>,
) -> Option<(KeyRecord, SignedKeyRecord)> {
    let mut best: Option<(KeyRecord, SignedKeyRecord)> = None;
    for Fetched {
        source,
        bytes,
        signature,
    } in fetched
    {
        // Nothing of the record is looked at before this line.
        if !verify_detached(root, &bytes, &signature) {
            reject(rejections, source, Rejection::KeyRecordBadSignature);
            continue;
        }
        let record = match KeyRecord::parse(&bytes) {
            Ok(record) => record,
            Err(e) => {
                reject(rejections, source, Rejection::KeyRecordMalformed(e));
                continue;
            }
        };
        if record.release_key() == Some(root) {
            reject(rejections, source, Rejection::KeyRecordNamesRootKey);
            continue;
        }
        let record_digest = digest::sha3_256(&bytes);
        if record.epoch <= release_epoch {
            // The record of the epoch the installation is at: the one it
            // follows, or the one its build was made with.
            let known = record.epoch == release_epoch
                && in_force.is_none_or(|digest| digest == record_digest);
            if !known {
                reject(
                    rejections,
                    source,
                    Rejection::KeyRecordNotNewer {
                        offered: record.epoch,
                        current: release_epoch,
                    },
                );
            }
            continue;
        }
        // Highest epoch wins; the earlier source wins a tie.
        if best.as_ref().is_none_or(|(b, _)| record.epoch > b.epoch) {
            best = Some((
                record,
                SignedKeyRecord {
                    record: bytes,
                    signature,
                },
            ));
        }
    }
    best
}

/// Why the key record stored with the update record cannot be used: it is
/// verified like a fetched one, over its exact bytes with the compiled-in
/// root key, at every check. Nothing stored is trusted for being stored.
fn stored_key_record_fault(trust: &TrustRoot, record: &UpdateRecord) -> Option<String> {
    let signed = record.key_record.as_ref()?;
    let Some(root) = trust.root_key() else {
        return Some("this build has no root key that could verify it".to_string());
    };
    if !verify_detached(root, &signed.record, &signed.signature) {
        return Some("the root key did not sign it".to_string());
    }
    let parsed = match KeyRecord::parse(&signed.record) {
        Ok(parsed) => parsed,
        Err(e) => return Some(format!("it is not a key record: {e}")),
    };
    if parsed.release_key() == Some(root) {
        return Some("it names the root key as the release key".to_string());
    }
    if signed.states() != Some((record.key_epoch, record.key.clone())) {
        return Some("it does not state the stored epoch and key".to_string());
    }
    None
}

/// The key in force for `record`, given the compiled-in trust root. A stored
/// key counts only if its epoch is above the compiled-in one: a newer build
/// supersedes what an older build stored. A stored key other than the
/// built-in one has been verified by [`stored_key_record_fault`] in this
/// check, or comes from a key record verified in this check.
fn key_in_force(trust: &TrustRoot, record: &UpdateRecord) -> Result<KeyInForce, UpdateError> {
    if record.key_epoch <= trust.epoch() {
        return Ok(KeyInForce::Key(trust.release_key().clone()));
    }
    match &record.key {
        StoredKey::Replaced(bundle) => {
            KeyBundle::from_bytes(bundle)
                .map(KeyInForce::Key)
                .map_err(|_| {
                    UpdateError::State(crate::StateError::Corrupt(
                        "the stored release key".to_string(),
                    ))
                })
        }
        StoredKey::Revoked => Ok(KeyInForce::Revoked),
        // An epoch above the build's with the build's key: a record written
        // by a newer build, read by an older one that was put back. The
        // older build does not have that key and must not guess.
        StoredKey::BuiltIn => Err(UpdateError::NewerInstallationRecord {
            stored: record.key_epoch,
            built_in: trust.epoch(),
        }),
    }
}

pub(crate) fn check(cx: &Context<'_>, sources: &[Source]) -> Result<CheckReport, UpdateError> {
    let trust = cx.trust.ok_or(UpdateError::NoTrustRoot)?;
    if !trust.permits(cx.network) {
        return Err(UpdateError::TestTrustRootOnMainnet);
    }
    if sources.is_empty() {
        return Err(UpdateError::NoSources);
    }
    let mut stored = cx.store.load_record()?;
    // QBQ-A3-2: a stored key record that does not verify is dropped, with
    // the sequence line that belonged to it, and the compiled-in keys apply.
    let mut ignored_state = stored.ignored.clone();
    if stored.key_epoch > trust.epoch()
        && let Some(fault) = stored_key_record_fault(trust, &stored)
    {
        if let Some(digest) = stored.key_record_digest {
            cx.store.discard_key_record(digest)?;
        }
        stored = cx.store.load_record()?;
        if stored_key_record_fault(trust, &stored).is_some() {
            stored = stored.without_key_record("");
        }
        ignored_state = Some(format!(
            "the key record stored with the update record was not used: {fault}"
        ));
    }
    let mut record = stored.clone();
    // A build whose compiled-in key has a later epoch than the stored one
    // starts that epoch: its sequence numbers begin again.
    if record.key_epoch < trust.epoch() {
        record.key_epoch = trust.epoch();
        record.key = StoredKey::BuiltIn;
        record.key_record_digest = None;
        record.key_record = None;
        record.sequence = 0;
        record.manifest_digest = None;
    }
    let clock_now = cx.clock.now();
    if record.first_check == 0 {
        record.first_check = clock_now;
    }

    // Step 1: fetch everything; interpret nothing.
    let mut rejections = Vec::new();
    let mut key_rejections = Vec::new();
    let mut manifests = Vec::new();
    let mut key_records = Vec::new();
    for &source in sources {
        fetch_source(
            cx,
            source,
            trust.root_key().is_some(),
            &mut manifests,
            &mut key_records,
            &mut rejections,
            &mut key_rejections,
        );
    }

    // Step 2: key records. A new epoch is stored at once, so that it holds
    // even if nothing else in this check succeeds.
    if let Some(root) = trust.root_key()
        && let Some((key_record, signed)) = newest_key_record(
            root,
            record.key_epoch,
            record.key_record_digest,
            key_records,
            &mut key_rejections,
        )
    {
        record.key_epoch = key_record.epoch;
        record.key = match &key_record.action {
            KeyAction::Replace(key) => StoredKey::Replaced(key.to_bytes().to_vec()),
            KeyAction::Revoke => StoredKey::Revoked,
        };
        record.key_record_digest = Some(signed.digest());
        record.key_record = Some(signed);
        record.sequence = 0;
        record.manifest_digest = None;
        cx.store.store_record(&record)?;
    }
    let key = match key_in_force(trust, &record)? {
        KeyInForce::Key(key) => key,
        KeyInForce::Revoked => {
            if record != stored {
                cx.store.store_record(&record)?;
            }
            return Err(UpdateError::ReleaseKeyRevoked {
                epoch: record.key_epoch,
            });
        }
    };

    // Steps 3 to 5: signature, canonical form, network.
    let mut signed_manifests = 0;
    let mut newer_format = None;
    let mut signed: Vec<Signed> = Vec::new();
    for Fetched {
        source,
        bytes,
        signature,
    } in manifests
    {
        if signature.len() != RELEASE_SIG_LEN {
            reject(&mut rejections, source, Rejection::SignatureLength);
            continue;
        }
        // Nothing of the manifest is looked at before this line.
        if !verify_detached(&key, &bytes, &signature) {
            reject(&mut rejections, source, Rejection::BadSignature);
            continue;
        }
        let document = match ManifestDocument::parse(&bytes) {
            Ok(document) => document,
            Err(e) => {
                // QBQ-A3-3: signed, but in a format this build cannot read:
                // a newer release may exist, and this build cannot tell.
                if let ManifestError::UnsupportedFormat(format) = e
                    && format > crate::manifest::FORMAT_VERSION
                {
                    newer_format = newer_format.max(Some(format));
                }
                reject(&mut rejections, source, Rejection::Malformed(e));
                continue;
            }
        };
        // Signed and readable: release information.
        signed_manifests += 1;
        let rollout = document.schedule();
        let manifest = document.manifest;
        if manifest.network != cx.network {
            reject(
                &mut rejections,
                source,
                Rejection::WrongNetwork {
                    signed: manifest.network,
                },
            );
            continue;
        }
        // A beta manifest is not part of a stable wallet's release line: it
        // must neither offer it a pre-release nor withdraw a stable release.
        if !manifest.channel().followed_by(cx.current) {
            reject(
                &mut rejections,
                source,
                Rejection::PrereleaseNotOffered {
                    offered: manifest.version,
                },
            );
            continue;
        }
        signed.push(Signed {
            source,
            manifest,
            rollout,
            digest: digest::sha3_256(&bytes),
        });
    }

    // Step 6: whatever was seen under a valid signature is remembered, usable
    // or not. A release line only moves forward.
    for seen in &signed {
        if seen.manifest.sequence > record.sequence {
            record.sequence = seen.manifest.sequence;
            record.manifest_digest = Some(seen.digest);
        }
        // The issue time is a lower bound for the real time, but never one
        // that runs ahead of this machine's own clock.
        record.newest_created = record
            .newest_created
            .max(seen.manifest.created.min(clock_now));
    }
    // The expiry of the newest manifest seen. Once it has passed, the
    // wallet's picture of the release line is stale, also when no current
    // manifest ever reached it (a first check that only sees an old one).
    if let Some(newest) = signed.iter().find(|s| {
        s.manifest.sequence == record.sequence && Some(s.digest) == record.manifest_digest
    }) {
        record.fresh_until = newest.manifest.expires();
    }
    let now = clock_now.max(record.newest_created);

    let mut release = None;
    let mut deferred = None;
    let mut withdrawn = None;
    // An installation identifier that could not be read or made; reported
    // after the record is stored, so that what was seen is kept.
    let mut id_error = None;
    for Signed {
        source,
        manifest,
        rollout,
        digest,
    } in signed
    {
        if manifest.sequence != record.sequence || Some(digest) != record.manifest_digest {
            reject(
                &mut rejections,
                source,
                Rejection::SequenceNotNewer {
                    offered: manifest.sequence,
                    accepted: record.sequence,
                },
            );
            continue;
        }
        // Step 7.
        if now >= manifest.expires() {
            reject(
                &mut rejections,
                source,
                Rejection::Expired {
                    expired: manifest.expires(),
                },
            );
            continue;
        }
        // The newest statement of the release key, unexpired: the wallet's
        // picture of the release line is current as of now.
        record.last_fresh = now;
        record.fresh_until = manifest.expires();
        if release.is_some() || deferred.is_some() || withdrawn.is_some() {
            // The same manifest from a second source.
            continue;
        }
        // A halted rollout: nobody who does not run this version installs
        // it, and one who does learns that it was halted.
        if rollout.is_halted() {
            withdrawn = Some(manifest.version.clone());
            reject(
                &mut rejections,
                source,
                Rejection::Withdrawn {
                    version: manifest.version,
                },
            );
            continue;
        }
        // Step 8.
        if manifest.version <= *cx.current {
            reject(
                &mut rejections,
                source,
                Rejection::NotNewer {
                    offered: manifest.version,
                },
            );
            continue;
        }
        // Step 9.
        let Some(asset) = manifest.asset_for(cx.platform).cloned() else {
            reject(&mut rejections, source, Rejection::NoAssetForPlatform);
            continue;
        };
        let mandatory = manifest.mandatory || *cx.current < manifest.min_supported;
        // Step 10. The signed issue time is a lower bound of the real time,
        // so a clock that is behind cannot hold an installation back for
        // longer than the next re-issue. The identifier is read only for a
        // rollout that does not admit everybody yet.
        let now = now.max(manifest.created);
        let admitted = if rollout.share_at(now) >= ROLLOUT_ALL {
            Ok(())
        } else {
            let bucket = if cx.first_in_rollouts {
                Ok(0)
            } else {
                cx.store
                    .installation_id()
                    .map(|id| crate::rollout::bucket(&id, cx.network, &manifest.version))
            };
            match bucket {
                Ok(bucket) => match rollout.admits_from(bucket) {
                    Some(from) if now >= from => Ok(()),
                    from => Err(from),
                },
                Err(e) => {
                    id_error = Some(e);
                    Err(None)
                }
            }
        };
        if let Err(from) = admitted {
            reject(&mut rejections, source, Rejection::NotYetInRollout { from });
            deferred = Some(Deferred {
                release_page: source::release_page(&manifest.version),
                version: manifest.version,
                mandatory,
                from,
            });
            continue;
        }
        release = Some(VerifiedRelease {
            manifest,
            manifest_digest: digest,
            asset,
            sources: sources.to_vec(),
            mandatory,
            key_epoch: record.key_epoch,
            rollout,
        });
    }

    if record != stored {
        cx.store.store_record(&record)?;
    }
    if let Some(e) = id_error {
        return Err(UpdateError::State(e));
    }
    rejections.append(&mut key_rejections);
    Ok(CheckReport {
        release,
        rejections,
        signed_manifests,
        deferred,
        withdrawn,
        newer_format,
        ignored_state,
    })
}
