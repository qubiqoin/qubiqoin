//! Scenario tests of the whole updater against an in-memory network.
//!
//! Every manifest here is signed with a public TEST key (`testkit`). Signing
//! with SLH-DSA-SHAKE-256s takes seconds, so identical bytes are signed once
//! per test process.

use crate::check::{Rejection, VerifiedRelease};
use crate::digest;
use crate::download::DownloadRejection;
use crate::fetch::FetchError;
use crate::manifest::{
    Asset, DEFAULT_LIFETIME, MAX_MANIFEST_LEN, Manifest, ManifestError, NameError, Network,
    Platform,
};
use crate::policy::UpdatePolicy;
use crate::source::{Source, manifest_asset_name, signature_asset_name};
use crate::state::{Accepted, FileSequenceStore, MemorySequenceStore, SequenceStore};
use crate::testkit::{
    MemoryTransport, Route, TEST_ONLY_OTHER_SEED, TEST_ONLY_RELEASE_SEED, TestClock,
    test_only_public_key,
};
use crate::trust::TrustRoot;
use crate::version::Version;
use crate::{UpdateError, Updater};
use qubiqoin_crypto::pqdual::{self, ML_SIG_LEN, RELEASE_SIG_LEN, SecretBundle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) const GITHUB_LIST: &str =
    "https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5";
pub(crate) const WINDOWS: Platform = Platform::WindowsX64Setup;
/// Issue time of the manifest with sequence 0 in these tests.
pub(crate) const ISSUED: u64 = 1_800_000_000;
/// What the clock of a test wallet shows unless a test sets it: one day
/// after the manifests were issued, well inside their lifetime of 30 days.
pub(crate) const NOW: u64 = ISSUED + 86_400;

pub(crate) fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// Signs `bytes` with the TEST key derived from `seed`, once per distinct input.
pub(crate) fn sign_with(seed: &'static [u8; pqdual::SEED_LEN], bytes: &[u8]) -> Vec<u8> {
    type Cache = Mutex<HashMap<([u8; 2], Vec<u8>), Arc<OnceLock<Vec<u8>>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    // The TEST seeds differ in bytes 19 and 20 ("re" of release, "se" of
    // second, "ro" of root).
    let slot = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry(([seed[19], seed[20]], bytes.to_vec()))
        .or_default()
        .clone();
    slot.get_or_init(|| pqdual::sign_release(&SecretBundle::from_seed(seed), bytes))
        .clone()
}

pub(crate) fn sign(bytes: &[u8]) -> Vec<u8> {
    sign_with(&TEST_ONLY_RELEASE_SEED, bytes)
}

pub(crate) fn asset_name(version: &str, platform: Platform) -> String {
    match platform {
        Platform::WindowsX64Setup => format!("QUBIQOIN-{version}-windows-x64-setup.exe"),
        Platform::WindowsX64Portable => format!("QUBIQOIN-{version}-windows-x64-portable.zip"),
        Platform::LinuxX64Deb => format!("qubiqoin_{version}_amd64.deb"),
        Platform::LinuxX64Tar => format!("qubiqoin-{version}-linux-x64.tar.gz"),
        Platform::HiveosX64 => format!("qubiqoin-{version}-hiveos-x64.tar.gz"),
    }
}

pub(crate) fn asset_bytes(version: &str, platform: Platform) -> Vec<u8> {
    format!("QUBIQOIN {version} for {platform}: test payload, not a program.\n")
        .repeat(300)
        .into_bytes()
}

pub(crate) fn asset(version: &str, platform: Platform) -> Asset {
    let d = digest::of_bytes(&asset_bytes(version, platform));
    Asset {
        platform,
        name: asset_name(version, platform),
        length: d.length,
        sha256: d.sha256,
        sha3_256: d.sha3_256,
    }
}

/// A testnet release with a Windows installer and a Linux archive, issued
/// `sequence` seconds after [`ISSUED`] for 30 days.
pub(crate) fn manifest(version: &str, sequence: u64) -> Manifest {
    Manifest {
        network: Network::Testnet,
        version: v(version),
        min_supported: v("1.0.0"),
        sequence,
        created: ISSUED + sequence,
        lifetime: DEFAULT_LIFETIME,
        mandatory: false,
        notes_url: format!("https://qubiqoin.org/releases/{version}"),
        assets: vec![
            asset(version, WINDOWS),
            asset(version, Platform::LinuxX64Tar),
        ],
    }
}

/// `(manifest bytes, signature by the TEST release key)`.
pub(crate) fn signed(m: &Manifest) -> (Vec<u8>, Vec<u8>) {
    let bytes = m.encode().unwrap();
    let signature = sign(&bytes);
    (bytes, signature)
}

/// The two releases most tests use: 1.1.0 (sequence 2) and 1.2.0 (sequence 3).
pub(crate) fn release_1_1() -> (Manifest, Vec<u8>, Vec<u8>) {
    let m = manifest("1.1.0", 2);
    let (bytes, signature) = signed(&m);
    (m, bytes, signature)
}

pub(crate) fn release_1_2() -> (Manifest, Vec<u8>, Vec<u8>) {
    let m = manifest("1.2.0", 3);
    let (bytes, signature) = signed(&m);
    (m, bytes, signature)
}

pub(crate) fn mirror_manifest_url(network: Network) -> String {
    format!("https://updates.qubiqoin.org/{network}/latest.manifest")
}

pub(crate) fn github_manifest_url(version: &str, network: Network) -> String {
    format!(
        "https://github.com/qubiqoin/qubiqoin/releases/download/v{version}/{}",
        manifest_asset_name(network)
    )
}

/// A network, a wallet's stored state and its clock.
pub(crate) struct World {
    pub(crate) transport: MemoryTransport,
    pub(crate) store: MemorySequenceStore,
    pub(crate) clock: TestClock,
}

impl World {
    pub(crate) fn new() -> Self {
        Self {
            transport: MemoryTransport::new(),
            store: MemorySequenceStore::default(),
            clock: TestClock::at(NOW),
        }
    }

    pub(crate) fn updater(&self) -> Updater<&MemoryTransport, &MemorySequenceStore> {
        self.updater_trusting(TrustRoot::test_only())
    }

    /// A wallet of this world whose build has another trust root.
    pub(crate) fn updater_trusting(
        &self,
        trust: TrustRoot,
    ) -> Updater<&MemoryTransport, &MemorySequenceStore> {
        Updater::with_trust_root(Some(trust), &self.transport, &self.store)
            .with_test_only_clock(self.clock.clone())
    }

    pub(crate) fn mirror(&self, network: Network, manifest: &[u8], signature: &[u8]) {
        let url = mirror_manifest_url(network);
        self.transport.route(&url, Route::Body(manifest.to_vec()));
        self.transport
            .route(&format!("{url}.sig"), Route::Body(signature.to_vec()));
    }

    /// Publishes releases on GitHub, newest first: `(version, manifest, signature)`.
    pub(crate) fn github(&self, network: Network, releases: &[(&str, &[u8], &[u8])]) {
        let list: Vec<_> = releases
            .iter()
            .map(|(version, _, _)| {
                serde_json::json!({
                    "tag_name": format!("v{version}"),
                    "draft": false,
                    "assets": [
                        { "name": manifest_asset_name(network) },
                        { "name": signature_asset_name(network) },
                    ],
                })
            })
            .collect();
        self.transport.route(
            GITHUB_LIST,
            Route::Body(serde_json::Value::Array(list).to_string().into_bytes()),
        );
        for (version, manifest, signature) in releases {
            let url = github_manifest_url(version, network);
            self.transport.route(&url, Route::Body(manifest.to_vec()));
            self.transport
                .route(&format!("{url}.sig"), Route::Body(signature.to_vec()));
        }
    }

    /// Serves the true files of `m` from `source`.
    pub(crate) fn assets(&self, source: Source, m: &Manifest) {
        for a in &m.assets {
            self.transport.route(
                &source.asset_url(m.network, &m.version, &a.name).to_string(),
                Route::Body(asset_bytes(&m.version.to_string(), a.platform)),
            );
        }
    }

    pub(crate) fn report(&self, current: &str) -> crate::CheckReport {
        self.updater()
            .check_detailed(&v(current), Network::Testnet, WINDOWS, &Source::defaults())
            .unwrap()
    }

    pub(crate) fn reasons(&self, current: &str) -> Vec<(Source, Rejection)> {
        let report = self.report(current);
        assert!(report.release.is_none(), "nothing must be accepted");
        report
            .rejections
            .into_iter()
            .map(|r| (r.source, r.reason))
            .collect()
    }

    /// The single reason the mirror's manifest was turned down, with GitHub
    /// offering nothing.
    pub(crate) fn mirror_reason(&self, current: &str) -> Rejection {
        let reasons = self.reasons(current);
        assert_eq!(reasons.len(), 2, "{reasons:?}");
        assert_eq!(
            reasons[0],
            (
                Source::GitHubReleases,
                Rejection::SourceUnavailable(FetchError::Status(404))
            )
        );
        assert_eq!(reasons[1].0, Source::Mirror);
        reasons[1].1.clone()
    }
}

// ---------------------------------------------------------------- acceptance

#[test]
fn valid_release_accepted() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    let report = world.report("1.0.0");
    let release = report.release.expect("a valid newer release");
    assert_eq!(report.signed_manifests, 1);
    assert_eq!(release.version(), &v("1.1.0"));
    assert_eq!(release.network(), Network::Testnet);
    assert_eq!(release.sequence(), 2);
    assert_eq!(release.created(), 1_800_000_002);
    assert_eq!(
        release.expires(),
        1_800_000_002 + u64::from(DEFAULT_LIFETIME)
    );
    assert_eq!(release.key_epoch(), 0);
    assert!(!release.mandatory());
    assert_eq!(release.notes_url(), "https://qubiqoin.org/releases/1.1.0");
    assert_eq!(
        release.release_page(),
        "https://github.com/qubiqoin/qubiqoin/releases/tag/v1.1.0"
    );
    assert_eq!(release.asset(), &asset("1.1.0", WINDOWS));
    assert_eq!(release.manifest(), &m);
    assert_eq!(release.manifest_digest(), digest::sha3_256(&bytes));
    // `check` is the same answer without the report.
    let again = world
        .updater()
        .check(&v("1.0.0"), Network::Testnet, WINDOWS, &Source::defaults())
        .unwrap()
        .unwrap();
    assert_eq!(again.version(), &v("1.1.0"));
    // The other platform of the same release.
    let linux = world
        .updater()
        .check(
            &v("1.0.0"),
            Network::Testnet,
            Platform::LinuxX64Tar,
            &[Source::Mirror],
        )
        .unwrap()
        .unwrap();
    assert_eq!(linux.asset().name, "qubiqoin-1.1.0-linux-x64.tar.gz");
}

#[test]
fn valid_release_accepted_from_github_through_its_asset_host() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    world.github(Network::Testnet, &[("1.1.0", &bytes, &signature)]);
    // GitHub answers release downloads with a redirect to its asset host.
    let manifest_url = github_manifest_url("1.1.0", Network::Testnet);
    world.transport.route(
        &manifest_url,
        Route::Redirect("https://release-assets.githubusercontent.com/blob/1?sig=a%2Fb".into()),
    );
    world.transport.route(
        "https://release-assets.githubusercontent.com/blob/1?sig=a%2Fb",
        Route::Body(bytes.clone()),
    );
    let report = world.report("1.0.0");
    assert_eq!(report.release.unwrap().manifest(), &m);
    assert_eq!(
        report.rejections,
        [crate::SourceRejection {
            source: Source::Mirror,
            reason: Rejection::Manifest(FetchError::Status(404)),
        }]
    );
}

// ---------------------------------------------------------------- signatures

#[test]
fn signature_with_only_the_ml_dsa_component_valid_rejected() {
    let (_, bytes, good) = release_1_1();
    let (_, _, other) = release_1_2();
    // ML-DSA half over this manifest, SLH-DSA half a genuine signature of the
    // same key over another manifest.
    let grafted = [&good[..ML_SIG_LEN], &other[ML_SIG_LEN..]].concat();
    // ML-DSA half intact, one bit of the SLH-DSA half flipped.
    let mut flipped = good.clone();
    flipped[RELEASE_SIG_LEN - 1] ^= 1;
    // ML-DSA half intact, SLH-DSA half missing or zero.
    let mut zeroed = good.clone();
    zeroed[ML_SIG_LEN..].fill(0);
    for signature in [grafted, flipped, zeroed] {
        assert_eq!(signature.len(), RELEASE_SIG_LEN);
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
        assert_eq!(world.store.load().unwrap(), Accepted::default());
    }
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &good[..ML_SIG_LEN]);
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::SignatureLength);
}

#[test]
fn signature_with_only_the_slh_dsa_component_valid_rejected() {
    let (_, bytes, good) = release_1_1();
    let (_, _, other) = release_1_2();
    let grafted = [&other[..ML_SIG_LEN], &good[ML_SIG_LEN..]].concat();
    let mut flipped = good.clone();
    flipped[0] ^= 1;
    let mut zeroed = good.clone();
    zeroed[..ML_SIG_LEN].fill(0);
    for signature in [grafted, flipped, zeroed] {
        assert_eq!(signature.len(), RELEASE_SIG_LEN);
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
    }
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &good[ML_SIG_LEN..]);
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::SignatureLength);
    // The control: the untouched signature is accepted.
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &good);
    assert!(world.report("1.0.0").release.is_some());
}

#[test]
fn signature_by_a_different_key_rejected() {
    let (_, bytes, _) = release_1_1();
    let foreign = sign_with(&TEST_ONLY_OTHER_SEED, &bytes);
    // It is a perfectly valid signature, just not by the trusted key.
    let other_key = SecretBundle::from_seed(&TEST_ONLY_OTHER_SEED).public();
    assert!(crate::verify_detached(&other_key, &bytes, &foreign));
    assert!(!crate::verify_detached(
        &test_only_public_key(),
        &bytes,
        &foreign
    ));
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &foreign);
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
    // And the trusted key's signature is refused by a wallet that trusts the
    // other key.
    let (_, _, ours) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &ours);
    let other_wallet = world.updater_trusting(TrustRoot::test_only_with(other_key, 0, None));
    let report = other_wallet
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
        .unwrap();
    assert!(report.release.is_none());
    assert_eq!(report.rejections[0].reason, Rejection::BadSignature);
    assert_eq!(report.signed_manifests, 0);
}

#[test]
fn manifest_altered_by_one_byte_rejected() {
    let (_, bytes, signature) = release_1_1();
    // One bit in the magic, the format, the project, the network, the version,
    // the sequence, the issue time, the lifetime, the mandatory flag, an asset
    // name, an asset hash, the last byte.
    let name_at = bytes
        .windows(8)
        .position(|w| w == b"QUBIQOIN")
        .expect("asset name");
    for at in [
        0,
        8,
        11,
        19,
        21,
        32,
        40,
        48,
        52,
        name_at,
        bytes.len() - 40,
        bytes.len() - 1,
    ] {
        let mut altered = bytes.clone();
        altered[at] ^= 0x01;
        let world = World::new();
        world.mirror(Network::Testnet, &altered, &signature);
        assert_eq!(
            world.mirror_reason("1.0.0"),
            Rejection::BadSignature,
            "byte {at}"
        );
    }
    // One byte appended or removed.
    let mut longer = bytes.clone();
    longer.push(0);
    for altered in [longer, bytes[..bytes.len() - 1].to_vec()] {
        let world = World::new();
        world.mirror(Network::Testnet, &altered, &signature);
        assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
    }
}

#[test]
fn the_signature_is_checked_before_the_manifest_is_parsed() {
    // Bytes that are not a manifest at all, with a signature that does not
    // verify: the answer is "bad signature", never a parse error.
    for garbage in [&b"not a manifest"[..], b"", b"QBQMANIF", &[0xff; 300]] {
        let world = World::new();
        world.mirror(Network::Testnet, garbage, &vec![0u8; RELEASE_SIG_LEN]);
        assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);
        assert_eq!(world.report("1.0.0").signed_manifests, 0);
    }
}

// ------------------------------------------------------------ version rules

#[test]
fn older_version_rejected() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    for current in ["1.2.0", "1.1.1", "2.0.0", "1.10.0", "10.0.0"] {
        assert_eq!(
            world.mirror_reason(current),
            Rejection::NotNewer {
                offered: v("1.1.0")
            },
            "running {current}"
        );
    }
    assert_eq!(world.report("1.2.0").signed_manifests, 1);
    // It was seen under a valid signature, so it is remembered, although the
    // wallet has no use for it.
    assert_eq!(world.store.load().unwrap().sequence, 2);
}

#[test]
fn same_version_rejected() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.mirror_reason("1.1.0"),
        Rejection::NotNewer {
            offered: v("1.1.0")
        }
    );
    assert!(
        world
            .updater()
            .check(&v("1.1.0"), Network::Testnet, WINDOWS, &Source::defaults())
            .unwrap()
            .is_none()
    );
}

#[test]
fn versions_are_compared_as_numbers() {
    // 1.10.0 is newer than 1.9.0 although "1.10.0" < "1.9.0" as text.
    let world = World::new();
    let (bytes, signature) = signed(&manifest("1.10.0", 2));
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.report("1.9.0").release.unwrap().version(),
        &v("1.10.0")
    );
}

#[test]
fn prerelease_rules() {
    let world = World::new();
    let (bytes, signature) = signed(&manifest("1.3.0-rc.1", 4));
    world.mirror(Network::Testnet, &bytes, &signature);
    // A wallet on a final release is not offered a pre-release.
    assert_eq!(
        world.mirror_reason("1.2.0"),
        Rejection::PrereleaseNotOffered {
            offered: v("1.3.0-rc.1")
        }
    );
    // A wallet on the final release is not on the beta channel either.
    assert_eq!(
        world.mirror_reason("1.3.0"),
        Rejection::PrereleaseNotOffered {
            offered: v("1.3.0-rc.1")
        }
    );
    // To a wallet on the beta channel, a pre-release is not newer than
    // itself or a later pre-release.
    assert_eq!(
        world.mirror_reason("1.3.0-rc.1"),
        Rejection::NotNewer {
            offered: v("1.3.0-rc.1")
        }
    );
    assert_eq!(
        world.mirror_reason("1.3.0-rc.2"),
        Rejection::NotNewer {
            offered: v("1.3.0-rc.1")
        }
    );
    // A wallet that runs a pre-release is offered the next pre-release ...
    let release = world.report("1.3.0-beta.9").release.unwrap();
    assert_eq!(release.version(), &v("1.3.0-rc.1"));
    // ... and the final release.
    let world = World::new();
    let (bytes, signature) = signed(&manifest("1.10.0", 2));
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.report("1.10.0-rc.3").release.unwrap().version(),
        &v("1.10.0")
    );
}

// ----------------------------------------------------------- sequence rules

#[test]
fn lower_or_equal_sequence_rejected_even_with_a_higher_version_string() {
    let (_, bytes, signature) = release_1_2();
    assert_eq!(Manifest::parse(&bytes).unwrap().sequence, 3);
    for (accepted, digest) in [(3, [9u8; 32]), (4, [9u8; 32]), (u64::MAX, [9u8; 32])] {
        let world = World::new();
        world
            .store
            .store(&Accepted {
                sequence: accepted,
                manifest_digest: Some(digest),
            })
            .unwrap();
        world.mirror(Network::Testnet, &bytes, &signature);
        // 1.2.0 is far newer than the running 1.0.0, and still refused.
        assert_eq!(
            world.mirror_reason("1.0.0"),
            Rejection::SequenceNotNewer {
                offered: 3,
                accepted
            }
        );
        assert_eq!(world.store.load().unwrap().sequence, accepted);
    }
    // One below the offered sequence: accepted, and the record moves up.
    let world = World::new();
    world
        .store
        .store(&Accepted {
            sequence: 2,
            manifest_digest: Some([9; 32]),
        })
        .unwrap();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.0.0").release.is_some());
    assert_eq!(
        world.store.load().unwrap(),
        Accepted {
            sequence: 3,
            manifest_digest: Some(digest::sha3_256(&bytes)),
        }
    );
}

#[test]
fn an_accepted_release_is_offered_again_but_nothing_older_is() {
    let world = World::new();
    let (_, new_bytes, new_signature) = release_1_2();
    let (_, old_bytes, old_signature) = release_1_1();
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    assert_eq!(world.report("1.0.0").release.unwrap().sequence(), 3);
    // Not installed yet (say the download failed): the same release is still offered.
    assert_eq!(world.report("1.0.0").release.unwrap().sequence(), 3);
    assert_eq!(world.store.load().unwrap().sequence, 3);
    // Freeze, then replay: every source now serves the older release, which
    // is validly signed and newer than the running version.
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    world.github(Network::Testnet, &[("1.1.0", &old_bytes, &old_signature)]);
    let reasons = world.reasons("1.0.0");
    assert_eq!(reasons.len(), 2);
    for (_, reason) in reasons {
        assert_eq!(
            reason,
            Rejection::SequenceNotNewer {
                offered: 2,
                accepted: 3
            }
        );
    }
}

#[test]
fn the_sequence_record_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let transport = MemoryTransport::new();
    let world = World {
        transport: transport.clone(),
        store: MemorySequenceStore::default(),
        clock: TestClock::at(NOW),
    };
    let (_, new_bytes, new_signature) = release_1_2();
    let (_, old_bytes, old_signature) = release_1_1();
    let check = |current: &str| {
        // A new store and a new updater for every check, like a restarted wallet.
        Updater::with_trust_root(
            Some(TrustRoot::test_only()),
            &transport,
            FileSequenceStore::new(&path),
        )
        .with_test_only_clock(TestClock::at(NOW))
        .check_detailed(&v(current), Network::Testnet, WINDOWS, &[Source::Mirror])
    };
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    assert!(check("1.0.0").unwrap().release.is_some());
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    let report = check("1.0.0").unwrap();
    assert!(report.release.is_none());
    assert_eq!(
        report.rejections[0].reason,
        Rejection::SequenceNotNewer {
            offered: 2,
            accepted: 3
        }
    );
    // A damaged record stops updates instead of resetting the protection.
    std::fs::write(&path, "garbage").unwrap();
    assert!(matches!(check("1.0.0"), Err(UpdateError::State(_))));
    // Each check asked for the manifest, its signature and a key record.
    assert_eq!(
        transport.requests().len(),
        6,
        "no request after the state error"
    );
}

// ------------------------------------------------- project, network, format

#[test]
fn wrong_network_rejected() {
    let (_, bytes, signature) = release_1_1();
    // The testnet manifest, served where a devnet wallet and a mainnet wallet look.
    for network in [Network::Devnet, Network::Mainnet] {
        let world = World::new();
        world.mirror(network, &bytes, &signature);
        world.github(network, &[("1.1.0", &bytes, &signature)]);
        let trust = TrustRoot::test_only_with(test_only_public_key(), 0, None);
        let updater = world.updater_trusting(trust);
        if network == Network::Mainnet {
            // The TEST key is not even consulted for mainnet.
            assert_eq!(
                updater
                    .check(&v("1.0.0"), network, WINDOWS, &Source::defaults())
                    .unwrap_err(),
                UpdateError::TestTrustRootOnMainnet
            );
            continue;
        }
        let report = updater
            .check_detailed(&v("1.0.0"), network, WINDOWS, &Source::defaults())
            .unwrap();
        assert!(report.release.is_none());
        assert_eq!(report.signed_manifests, 2);
        assert_eq!(report.rejections.len(), 2);
        for rejection in report.rejections {
            assert_eq!(
                rejection.reason,
                Rejection::WrongNetwork {
                    signed: Network::Testnet
                }
            );
        }
        assert_eq!(world.store.load().unwrap(), Accepted::default());
    }
}

#[test]
fn wrong_project_id_rejected() {
    let (_, mut bytes, _) = release_1_1();
    assert_eq!(&bytes[11..19], b"qubiqoin");
    bytes[11..19].copy_from_slice(b"genoryn-");
    // Validly signed by the trusted key, and still not ours.
    let signature = sign(&bytes);
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Malformed(ManifestError::WrongProject)
    );
    // Signed but not a manifest of ours: no release information (QBQ-A3-3).
    let report = world.report("1.0.0");
    assert_eq!(report.signed_manifests, 0);
    assert_eq!(report.newer_format, None);
}

#[test]
fn unsupported_manifest_format_rejected() {
    let (_, mut bytes, _) = release_1_1();
    // A later format, the one that had no product and channel, and the one
    // that had no lifetime.
    for format in [5u8, 2, 1] {
        bytes[8] = format;
        let signature = sign(&bytes);
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        assert_eq!(
            world.mirror_reason("1.0.0"),
            Rejection::Malformed(ManifestError::UnsupportedFormat(format.into()))
        );
        assert_eq!(world.store.load().unwrap(), Accepted::default());
        // QBQ-A3-3: only a later format says that a newer release may exist
        // which this build cannot read; it is never release information.
        let report = world.report("1.0.0");
        assert_eq!(report.signed_manifests, 0);
        assert_eq!(
            report.newer_format,
            (format > 4).then_some(u16::from(format))
        );
    }
}

#[test]
fn asset_for_another_platform_not_offered() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    // The release has Windows and Linux archive files only.
    for platform in [
        Platform::HiveosX64,
        Platform::LinuxX64Deb,
        Platform::WindowsX64Portable,
    ] {
        let report = world
            .updater()
            .check_detailed(&v("1.0.0"), Network::Testnet, platform, &[Source::Mirror])
            .unwrap();
        assert!(report.release.is_none(), "{platform}");
        assert_eq!(report.rejections[0].reason, Rejection::NoAssetForPlatform);
    }
    // The manifest was seen and is remembered; the very same manifest stays
    // acceptable for a wallet it has a file for.
    assert_eq!(world.store.load().unwrap().sequence, 2);
    let release = world.report("1.0.0").release.unwrap();
    assert_eq!(release.asset().platform, WINDOWS);
}

#[test]
fn asset_name_with_path_components_rejected() {
    // Each of these is signed by the trusted key and must still be refused.
    for (bad, want) in [
        ("..\\QUBIQOIN-1.1.0-setup.exe", NameError::Character),
        ("../QUBIQOIN-1.1.0-setup.exe", NameError::Character),
        ("C:QUBIQOIN-1.1.0-setup.exe", NameError::Character),
        ("QUBIQOIN-1.1.0\0-setup.exe", NameError::Character),
    ] {
        let mut m = manifest("1.1.0", 2);
        m.assets[0].name = bad.to_string();
        assert!(m.encode().is_err());
        let bytes = m.encode_unchecked();
        let signature = sign(&bytes);
        let world = World::new();
        world.mirror(Network::Testnet, &bytes, &signature);
        assert_eq!(
            world.mirror_reason("1.0.0"),
            Rejection::Malformed(ManifestError::AssetName(bad.to_string(), want)),
            "{bad:?}"
        );
        // Signed but unreadable: no release information (QBQ-A3-3).
        assert_eq!(world.report("1.0.0").signed_manifests, 0);
        assert_eq!(world.store.load().unwrap(), Accepted::default());
    }
}

// ------------------------------------------------------------------ sources

#[test]
fn a_stale_source_does_not_hide_a_newer_release() {
    let (_, old_bytes, old_signature) = release_1_1();
    let (_, new_bytes, new_signature) = release_1_2();
    // GitHub (asked first) has the older valid release, the mirror the newer.
    let world = World::new();
    world.github(Network::Testnet, &[("1.1.0", &old_bytes, &old_signature)]);
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    let report = world.report("1.0.0");
    assert_eq!(report.release.unwrap().version(), &v("1.2.0"));
    assert_eq!(report.signed_manifests, 2);
    // The older one is superseded by what the same check saw.
    assert_eq!(
        report.rejections,
        [crate::SourceRejection {
            source: Source::GitHubReleases,
            reason: Rejection::SequenceNotNewer {
                offered: 2,
                accepted: 3
            },
        }]
    );
    // The other way round.
    let world = World::new();
    world.github(Network::Testnet, &[("1.2.0", &new_bytes, &new_signature)]);
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert_eq!(
        world.report("1.0.0").release.unwrap().version(),
        &v("1.2.0")
    );
    // The same for a wallet that already runs the older one.
    let world = World::new();
    world.github(Network::Testnet, &[("1.1.0", &old_bytes, &old_signature)]);
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    let report = world.report("1.1.0");
    assert_eq!(report.release.unwrap().version(), &v("1.2.0"));
    assert_eq!(
        report.rejections[0].reason,
        Rejection::SequenceNotNewer {
            offered: 2,
            accepted: 3
        }
    );
    // GitHub lists an older release first and the newer one second.
    let world = World::new();
    world.github(
        Network::Testnet,
        &[
            ("1.1.0", &old_bytes, &old_signature),
            ("1.2.0", &new_bytes, &new_signature),
        ],
    );
    assert_eq!(
        world.report("1.0.0").release.unwrap().version(),
        &v("1.2.0")
    );
}

#[test]
fn a_malicious_source_cannot_make_the_client_skip_a_valid_newer_release() {
    let (_, new_bytes, new_signature) = release_1_2();
    let (_, old_bytes, _) = release_1_1();
    let foreign = sign_with(&TEST_ONLY_OTHER_SEED, &old_bytes);
    let list = |tag: &str| {
        Route::Body(
            serde_json::json!([{
                "tag_name": tag,
                "draft": false,
                "assets": [
                    { "name": "qubiqoin-testnet.manifest" },
                    { "name": "qubiqoin-testnet.manifest.sig" },
                ],
            }])
            .to_string()
            .into_bytes(),
        )
    };
    let manifest_url = github_manifest_url("9.9.9", Network::Testnet);
    let signature_url = format!("{manifest_url}.sig");
    type Setup<'a> = Box<dyn Fn(&World) + 'a>;
    let attacks: Vec<(&str, Setup)> = vec![
        (
            "unreachable",
            Box::new(|w: &World| w.transport.route(GITHUB_LIST, Route::Unreachable)),
        ),
        (
            "server error",
            Box::new(|w: &World| w.transport.route(GITHUB_LIST, Route::Status(500))),
        ),
        (
            "not json",
            Box::new(|w: &World| {
                w.transport
                    .route(GITHUB_LIST, Route::Body(b"<html>".to_vec()))
            }),
        ),
        (
            "endless list",
            Box::new(|w: &World| w.transport.route(GITHUB_LIST, Route::Zeros(u64::MAX))),
        ),
        (
            "list redirects away",
            Box::new(|w: &World| {
                w.transport.route(
                    GITHUB_LIST,
                    Route::Redirect("https://evil.example/list".into()),
                )
            }),
        ),
        (
            "garbage manifest",
            Box::new(|w: &World| {
                w.transport.route(GITHUB_LIST, list("v9.9.9"));
                w.transport
                    .route(&manifest_url, Route::Body(vec![0x41; 500]));
                w.transport
                    .route(&signature_url, Route::Body(vec![0x42; RELEASE_SIG_LEN]));
            }),
        ),
        (
            "endless manifest",
            Box::new(|w: &World| {
                w.transport.route(GITHUB_LIST, list("v9.9.9"));
                w.transport.route(&manifest_url, Route::Zeros(u64::MAX));
            }),
        ),
        (
            "endless signature",
            Box::new(|w: &World| {
                w.transport.route(GITHUB_LIST, list("v9.9.9"));
                w.transport
                    .route(&manifest_url, Route::Body(old_bytes.clone()));
                w.transport.route(&signature_url, Route::Zeros(u64::MAX));
            }),
        ),
        (
            "signed by another key",
            Box::new(|w: &World| {
                w.transport.route(GITHUB_LIST, list("v9.9.9"));
                w.transport
                    .route(&manifest_url, Route::Body(old_bytes.clone()));
                w.transport
                    .route(&signature_url, Route::Body(foreign.clone()));
            }),
        ),
        (
            "signature of another release",
            Box::new(|w: &World| {
                w.transport.route(GITHUB_LIST, list("v9.9.9"));
                w.transport
                    .route(&manifest_url, Route::Body(old_bytes.clone()));
                w.transport
                    .route(&signature_url, Route::Body(new_signature.clone()));
            }),
        ),
        (
            "path in the tag",
            Box::new(|w: &World| w.transport.route(GITHUB_LIST, list("v9.9.9/../../x"))),
        ),
    ];
    for (name, attack) in attacks {
        let world = World::new();
        attack(&world);
        world.mirror(Network::Testnet, &new_bytes, &new_signature);
        let report = world.report("1.0.0");
        let release = report
            .release
            .unwrap_or_else(|| panic!("{name}: the mirror's release must be found"));
        assert_eq!(release.version(), &v("1.2.0"), "{name}");
        assert_eq!(
            report.rejections.len(),
            1,
            "{name}: {:?}",
            report.rejections
        );
        assert_eq!(
            report.rejections[0].source,
            Source::GitHubReleases,
            "{name}"
        );
        assert_eq!(report.signed_manifests, 1, "{name}");
        assert!(
            !world
                .transport
                .requests()
                .iter()
                .any(|u| u.contains("evil.example")),
            "{name}: nothing is fetched from a host that is not allowed"
        );
        // Reading stopped at the limits: the list, a manifest and a signature
        // together are bounded, whatever the attacker streams.
        assert!(
            world.transport.body_bytes_read() < (2 << 20) + 200_000,
            "{name}"
        );
    }
    // And the same with the roles exchanged: a hostile mirror, an honest GitHub.
    let world = World::new();
    world.github(Network::Testnet, &[("1.2.0", &new_bytes, &new_signature)]);
    world.transport.route(
        &mirror_manifest_url(Network::Testnet),
        Route::Zeros(u64::MAX),
    );
    assert_eq!(
        world.report("1.0.0").release.unwrap().version(),
        &v("1.2.0")
    );
}

#[test]
fn every_source_down_is_not_an_update_and_not_an_error() {
    let world = World::new();
    world.transport.route(GITHUB_LIST, Route::Unreachable);
    world
        .transport
        .route(&mirror_manifest_url(Network::Testnet), Route::Unreachable);
    let report = world.report("1.0.0");
    assert!(report.release.is_none());
    assert_eq!(report.signed_manifests, 0);
    assert_eq!(report.rejections.len(), 2);
    assert_eq!(
        world
            .updater()
            .check(&v("1.0.0"), Network::Testnet, WINDOWS, &[])
            .unwrap_err(),
        UpdateError::NoSources
    );
}

// ------------------------------------------------------------------- limits

#[test]
fn oversized_manifest_aborted_at_the_limit() {
    let world = World::new();
    let url = mirror_manifest_url(Network::Testnet);
    world.transport.route(&url, Route::Zeros(1 << 40));
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(FetchError::TooLarge {
            limit: MAX_MANIFEST_LEN as u64
        })
    );
    // Exactly one byte past the limit was read, and the signature was never requested.
    assert_eq!(
        world.transport.body_bytes_read(),
        MAX_MANIFEST_LEN as u64 + 1
    );
    assert!(!world.transport.requests().contains(&format!("{url}.sig")));

    // A manifest of exactly the limit is read in full (and then fails its signature).
    let world = World::new();
    world.mirror(
        Network::Testnet,
        &vec![0u8; MAX_MANIFEST_LEN],
        &vec![0u8; RELEASE_SIG_LEN],
    );
    assert_eq!(world.mirror_reason("1.0.0"), Rejection::BadSignature);

    // An oversized signature is cut off the same way.
    let world = World::new();
    let (_, bytes, _) = release_1_1();
    world.transport.route(&url, Route::Body(bytes.clone()));
    world
        .transport
        .route(&format!("{url}.sig"), Route::Zeros(1 << 40));
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Signature(FetchError::TooLarge {
            limit: RELEASE_SIG_LEN as u64
        })
    );
    assert_eq!(
        world.transport.body_bytes_read(),
        bytes.len() as u64 + RELEASE_SIG_LEN as u64 + 1
    );
}

fn accepted_release(world: &World) -> VerifiedRelease {
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    world.report("1.0.0").release.unwrap()
}

fn download_failures(error: UpdateError) -> Vec<(Source, DownloadRejection)> {
    match error {
        UpdateError::Download(failures) => {
            failures.into_iter().map(|f| (f.source, f.reason)).collect()
        }
        other => panic!("expected download failures, got {other:?}"),
    }
}

/// The download directory holds nothing after a refused download.
fn assert_empty(dir: &std::path::Path) {
    let left: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}

#[test]
fn oversized_download_aborted_at_the_limit() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    let signed_len = release.asset().length;
    for source in Source::defaults() {
        world.transport.route(
            &source
                .asset_url(m.network, &m.version, &release.asset().name)
                .to_string(),
            Route::Zeros(1 << 50),
        );
    }
    let before = world.transport.body_bytes_read();
    let dir = tempfile::tempdir().unwrap();
    let error = world.updater().download(&release, dir.path()).unwrap_err();
    assert_eq!(
        download_failures(error),
        [
            (
                Source::GitHubReleases,
                DownloadRejection::TooLong { signed: signed_len }
            ),
            (
                Source::Mirror,
                DownloadRejection::TooLong { signed: signed_len }
            ),
        ]
    );
    // One byte past the signed length per source, out of a petabyte offered.
    assert_eq!(
        world.transport.body_bytes_read() - before,
        2 * (signed_len + 1)
    );
    assert_empty(dir.path());
}

// ---------------------------------------------------------------- downloads

#[test]
fn download_verifies_and_returns_the_signed_file() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    world.assets(Source::Mirror, &m);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updates");
    let file = world.updater().download(&release, &dest).unwrap();
    let want = asset_bytes("1.1.0", WINDOWS);
    assert_eq!(std::fs::read(file.path()).unwrap(), want);
    assert_eq!(file.length(), want.len() as u64);
    assert_eq!(file.sha256(), digest::of_bytes(&want).sha256);
    assert_eq!(file.sha3_256(), digest::of_bytes(&want).sha3_256);
    assert_eq!(file.version(), &v("1.1.0"));
    // Exactly the signed name, inside a directory made for this download.
    assert_eq!(
        file.path().file_name().unwrap(),
        "QUBIQOIN-1.1.0-windows-x64-setup.exe"
    );
    let private = file.path().parent().unwrap();
    assert_eq!(private.parent().unwrap(), dest);
    let private_name = private.file_name().unwrap().to_str().unwrap();
    assert_eq!(private_name.len(), 32);
    assert!(private_name.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(std::fs::read_dir(private).unwrap().count(), 1);
    // The file is held open, verified through that handle, for the start.
    let held = file.hold().unwrap();
    assert_eq!(held.path(), file.path());
    assert_eq!(held.file().metadata().unwrap().len(), want.len() as u64);
    drop(held);
    // A second download gets a different directory, and the first download
    // is removed: one copy at most (audit finding QBQ-S-11).
    let second = world.updater().download(&release, &dest).unwrap();
    assert_ne!(second.path(), file.path());
    assert!(!file.path().exists() && !private.exists());
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);
    assert!(matches!(file.hold(), Err(UpdateError::Io(_))));
    let file = second;
    // GitHub answered 404 first; the mirror delivered.
    assert!(world.transport.requests().contains(
        &"https://github.com/qubiqoin/qubiqoin/releases/download/v1.1.0/QUBIQOIN-1.1.0-windows-x64-setup.exe"
            .to_string()
    ));

    // The file is hashed again on request, right before it would be run.
    file.reverify().unwrap();
    let mut tampered = want.clone();
    tampered[10] ^= 1;
    std::fs::write(file.path(), &tampered).unwrap();
    assert_eq!(file.reverify(), Err(UpdateError::ChangedOnDisk));
    assert!(matches!(file.hold(), Err(UpdateError::ChangedOnDisk)));
    std::fs::write(file.path(), &want[..want.len() - 1]).unwrap();
    assert_eq!(file.reverify(), Err(UpdateError::ChangedOnDisk));
    assert!(matches!(file.hold(), Err(UpdateError::ChangedOnDisk)));
    std::fs::remove_file(file.path()).unwrap();
    assert!(matches!(file.reverify(), Err(UpdateError::Io(_))));
    assert!(matches!(file.hold(), Err(UpdateError::Io(_))));
    // A directory in the place of the file is not a file.
    std::fs::create_dir(file.path()).unwrap();
    assert!(file.hold().is_err());
}

/// Between the last verification and the start of the installer the file
/// cannot change: while it is held, nobody can write to it, replace it,
/// delete it or move its directory away (audit finding QBQ-S-22). Windows
/// enforces this through the handle; elsewhere the directory mode does.
#[cfg(windows)]
#[test]
fn a_held_file_cannot_be_changed_until_it_is_released() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    world.assets(Source::Mirror, &m);
    let dir = tempfile::tempdir().unwrap();
    let file = world.updater().download(&release, dir.path()).unwrap();
    let want = asset_bytes("1.1.0", WINDOWS);
    let open_for_writing = || std::fs::OpenOptions::new().write(true).open(file.path());
    let held = file.hold().unwrap();
    assert!(open_for_writing().is_err(), "writable while held");
    assert!(std::fs::write(file.path(), b"other").is_err());
    assert!(std::fs::remove_file(file.path()).is_err());
    assert!(std::fs::rename(file.path(), file.path().with_extension("moved")).is_err());
    let private = file.path().parent().unwrap();
    assert!(
        std::fs::rename(private, private.with_extension("moved")).is_err(),
        "the directory could be moved away while the file was held"
    );
    // Reading it, which is what starting it needs, is still possible.
    assert_eq!(std::fs::read(held.path()).unwrap(), want);
    // A second hold on the same file works (both only read).
    drop(file.hold().unwrap());
    drop(held);
    // Released: the file is an ordinary file again.
    assert!(open_for_writing().is_ok());
    // Someone who is writing to the file keeps it from being held.
    let writer = open_for_writing().unwrap();
    assert!(matches!(file.hold(), Err(UpdateError::Io(_))));
    drop(writer);
    drop(file.hold().unwrap());
}

/// Audit finding QBQ-S-11: what `download` and `remove_old_downloads` take
/// away, and what they leave alone.
#[test]
fn earlier_downloads_are_removed_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updates");
    let old = dest.join("0123456789abcdef0123456789abcdef");
    let keep = dest.join("ffffffffffffffffffffffffffffffff");
    let outside = dir.path().join("outside");
    for d in [&old, &keep, &outside, &dest.join("not-a-download")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(old.join("QUBIQOIN-1.0.0-windows-x64-setup.exe"), b"old").unwrap();
    std::fs::write(outside.join("precious.txt"), b"mine").unwrap();
    std::fs::write(dest.join("note.txt"), b"mine").unwrap();
    // Names that only look similar: upper case, too short, a file.
    std::fs::create_dir_all(dest.join("ABCDEFABCDEFABCDEFABCDEFABCDEF12")).unwrap();
    std::fs::create_dir_all(dest.join("0123456789abcdef")).unwrap();
    std::fs::write(dest.join("abcdefabcdefabcdefabcdefabcdefab"), b"a file").unwrap();
    // A link with a download's name that leads out of the folder.
    let link = dest.join("11111111111111111111111111111111");
    #[cfg(windows)]
    {
        let cmd = std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32\\cmd.exe");
        let made = std::process::Command::new(cmd)
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();

    assert_eq!(crate::remove_old_downloads(&dest, Some(&keep)), 2);
    assert!(!old.exists(), "the earlier download is gone");
    assert!(keep.is_dir(), "the one to keep stays");
    assert!(
        std::fs::symlink_metadata(&link).is_err(),
        "the link is gone"
    );
    assert_eq!(
        std::fs::read(outside.join("precious.txt")).unwrap(),
        b"mine",
        "what the link pointed at was not touched"
    );
    let mut left: Vec<String> = std::fs::read_dir(&dest)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "0123456789abcdef",
            "ABCDEFABCDEFABCDEFABCDEFABCDEF12",
            "abcdefabcdefabcdefabcdefabcdefab",
            "ffffffffffffffffffffffffffffffff",
            "not-a-download",
            "note.txt",
        ]
    );
    // A folder that does not exist: nothing to do.
    assert_eq!(
        crate::remove_old_downloads(&dir.path().join("missing"), None),
        0
    );
}

#[test]
fn asset_with_wrong_length_rejected() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    let truth = asset_bytes("1.1.0", WINDOWS);
    let url = |source: Source| {
        source
            .asset_url(m.network, &m.version, &release.asset().name)
            .to_string()
    };
    let mut longer = truth.clone();
    longer.push(b'\n');
    world
        .transport
        .route(&url(Source::GitHubReleases), Route::Body(longer));
    world.transport.route(
        &url(Source::Mirror),
        Route::Body(truth[..truth.len() - 1].to_vec()),
    );
    let dir = tempfile::tempdir().unwrap();
    let error = world.updater().download(&release, dir.path()).unwrap_err();
    assert_eq!(
        download_failures(error),
        [
            (
                Source::GitHubReleases,
                DownloadRejection::TooLong {
                    signed: truth.len() as u64
                }
            ),
            (
                Source::Mirror,
                DownloadRejection::TooShort {
                    got: truth.len() as u64 - 1,
                    signed: truth.len() as u64
                }
            ),
        ]
    );
    assert_empty(dir.path());
    // An empty answer is too short as well.
    world
        .transport
        .route(&url(Source::Mirror), Route::Body(Vec::new()));
    world.transport.remove(&url(Source::GitHubReleases));
    let failures = download_failures(world.updater().download(&release, dir.path()).unwrap_err());
    assert_eq!(
        failures[1].1,
        DownloadRejection::TooShort {
            got: 0,
            signed: truth.len() as u64
        }
    );
}

#[test]
fn asset_with_wrong_sha256_rejected() {
    let world = World::new();
    let mut release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    // The server sends a file of the right length with one byte changed:
    // both hashes differ, SHA-256 is reported first.
    let mut altered = asset_bytes("1.1.0", WINDOWS);
    altered[0] ^= 1;
    world.transport.route(
        &Source::Mirror
            .asset_url(m.network, &m.version, &release.asset().name)
            .to_string(),
        Route::Body(altered),
    );
    let dir = tempfile::tempdir().unwrap();
    let failures = download_failures(world.updater().download(&release, dir.path()).unwrap_err());
    assert_eq!(
        failures[1],
        (Source::Mirror, DownloadRejection::Sha256Mismatch)
    );
    assert_empty(dir.path());
    // SHA-256 is checked on its own: the true file against a release record
    // whose SHA-256 alone is different.
    world.assets(Source::Mirror, &m);
    release.asset.sha256[31] ^= 1;
    let failures = download_failures(world.updater().download(&release, dir.path()).unwrap_err());
    assert_eq!(
        failures[1],
        (Source::Mirror, DownloadRejection::Sha256Mismatch)
    );
    assert_empty(dir.path());
}

#[test]
fn asset_with_wrong_sha3_256_rejected() {
    let world = World::new();
    let mut release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    world.assets(Source::Mirror, &m);
    world.assets(Source::GitHubReleases, &m);
    // Length and SHA-256 are right; only SHA3-256 differs. One matching hash
    // is not enough.
    release.asset.sha3_256[0] ^= 0x80;
    let dir = tempfile::tempdir().unwrap();
    let failures = download_failures(world.updater().download(&release, dir.path()).unwrap_err());
    assert_eq!(
        failures,
        [
            (Source::GitHubReleases, DownloadRejection::Sha3Mismatch),
            (Source::Mirror, DownloadRejection::Sha3Mismatch),
        ]
    );
    assert_empty(dir.path());
    // The control: with the true record the same servers are accepted.
    let release = accepted_release(&world);
    assert!(world.updater().download(&release, dir.path()).is_ok());
}

#[test]
fn a_bad_file_from_one_source_does_not_block_the_download() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    world.assets(Source::Mirror, &m);
    world.transport.route(
        &Source::GitHubReleases
            .asset_url(m.network, &m.version, &release.asset().name)
            .to_string(),
        Route::Body(b"MZ this is not the signed installer".to_vec()),
    );
    let dir = tempfile::tempdir().unwrap();
    let file = world.updater().download(&release, dir.path()).unwrap();
    assert_eq!(
        std::fs::read(file.path()).unwrap(),
        asset_bytes("1.1.0", WINDOWS)
    );
}

#[test]
fn download_refuses_a_name_with_path_components() {
    // A release can only be built by `check`, which refuses such names (see
    // `asset_name_with_path_components_rejected`). This forges one in memory
    // to show that `download` does not rely on that.
    let world = World::new();
    let good = accepted_release(&world);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("updates");
    for bad in [
        "..\\evil-1.1.0.exe",
        "../evil-1.1.0.exe",
        "sub/evil-1.1.0.exe",
        "sub\\evil-1.1.0.exe",
        "/evil-1.1.0.exe",
        "C:evil-1.1.0.exe",
        "C:\\evil-1.1.0.exe",
        "evil-1.1.0.exe\0",
        "evil\0-1.1.0.exe",
        "NUL",
        "nul.exe",
        "..",
        ".",
        "",
        "evil-1.1.0.exe:stream",
    ] {
        let mut release = good.clone();
        release.asset.name = bad.to_string();
        let before = world.transport.requests().len();
        let error = world.updater().download(&release, &dest).unwrap_err();
        assert!(
            matches!(error, UpdateError::AssetName(_)),
            "{bad:?}: {error:?}"
        );
        assert_eq!(
            world.transport.requests().len(),
            before,
            "{bad:?}: no request"
        );
        assert!(!dest.exists(), "{bad:?}: nothing is created");
    }
    assert!(!dir.path().join("evil-1.1.0.exe").exists());
    // A length outside the allowed range is refused the same way.
    let mut release = good.clone();
    release.asset.length = 0;
    assert_eq!(
        world.updater().download(&release, &dest),
        Err(UpdateError::AssetLength)
    );
    release.asset.length = crate::manifest::MAX_ASSET_LEN + 1;
    assert_eq!(
        world.updater().download(&release, &dest),
        Err(UpdateError::AssetLength)
    );
}

// ---------------------------------------------------------------- redirects

#[test]
fn redirect_to_another_host_refused_unless_on_the_allow_list() {
    let (_, bytes, signature) = release_1_1();
    let mirror_url = mirror_manifest_url(Network::Testnet);
    let refused = |from: &str, to: &str| FetchError::RedirectRefused {
        from: from.to_string(),
        to: to.to_string(),
    };

    // The mirror redirects to a host that serves a perfectly valid manifest.
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &signature);
    world.transport.route(
        &mirror_url,
        Route::Redirect("https://evil.example/latest.manifest".into()),
    );
    world.transport.route(
        "https://evil.example/latest.manifest",
        Route::Body(bytes.clone()),
    );
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(refused("updates.qubiqoin.org", "evil.example"))
    );
    assert!(
        !world
            .transport
            .requests()
            .iter()
            .any(|u| u.contains("evil.example"))
    );

    // The GitHub asset hosts are on the allow-list for GitHub only: the mirror
    // may not redirect there.
    world.transport.route(
        &mirror_url,
        Route::Redirect("https://objects.githubusercontent.com/x".into()),
    );
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(refused(
            "updates.qubiqoin.org",
            "objects.githubusercontent.com"
        ))
    );
    // A redirect that stays on the mirror is followed.
    world.transport.route(
        &mirror_url,
        Route::Redirect("/testnet/moved.manifest".into()),
    );
    world.transport.route(
        "https://updates.qubiqoin.org/testnet/moved.manifest",
        Route::Body(bytes.clone()),
    );
    assert!(world.report("1.0.0").release.is_some());
    // Same host, another port: not the same origin.
    world.transport.route(
        &mirror_url,
        Route::Redirect("https://updates.qubiqoin.org:8443/testnet/moved.manifest".into()),
    );
    assert!(matches!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(FetchError::RedirectRefused { .. })
    ));
    // Plain http, protocol-relative, relative, dot segments, no Location at all.
    for location in [
        "http://updates.qubiqoin.org/testnet/moved.manifest",
        "//evil.example/x",
        "moved.manifest",
        "/testnet/../../moved.manifest",
        "https://user@updates.qubiqoin.org/x",
    ] {
        world
            .transport
            .route(&mirror_url, Route::Redirect(location.into()));
        assert_eq!(
            world.mirror_reason("1.0.0"),
            Rejection::Manifest(FetchError::BadRedirect),
            "{location}"
        );
    }
    world.transport.route(&mirror_url, Route::Status(302));
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(FetchError::BadRedirect)
    );
    // A redirect loop ends.
    world.transport.route(
        &mirror_url,
        Route::Redirect("/testnet/latest.manifest".into()),
    );
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Manifest(FetchError::TooManyRedirects)
    );
    assert!(world.transport.requests().len() < 200);

    // GitHub: both asset hosts are followed; any other host is not, and
    // neither is an asset host on another port.
    for (target, ok) in [
        ("https://objects.githubusercontent.com/a/b?c=d", true),
        ("https://release-assets.githubusercontent.com/a/b", true),
        ("https://evil.example/a/b", false),
        ("https://githubusercontent.com/a/b", false),
        (
            "https://objects.githubusercontent.com.evil.example/a/b",
            false,
        ),
        ("https://objects.githubusercontent.com:8443/a/b", false),
    ] {
        let world = World::new();
        world.github(Network::Testnet, &[("1.1.0", &bytes, &signature)]);
        world.transport.route(
            &github_manifest_url("1.1.0", Network::Testnet),
            Route::Redirect(target.into()),
        );
        world.transport.route(target, Route::Body(bytes.clone()));
        let report = world.report("1.0.0");
        assert_eq!(report.release.is_some(), ok, "{target}");
        if !ok {
            assert!(matches!(
                report.rejections[0].reason,
                Rejection::Manifest(FetchError::RedirectRefused { .. })
            ));
            assert!(!world.transport.requests().contains(&target.to_string()));
        }
    }
}

#[test]
fn download_redirects_follow_the_same_allow_list() {
    let world = World::new();
    let release = accepted_release(&world);
    let (m, _, _) = release_1_1();
    let truth = asset_bytes("1.1.0", WINDOWS);
    let github = Source::GitHubReleases
        .asset_url(m.network, &m.version, &release.asset().name)
        .to_string();
    let mirror = Source::Mirror
        .asset_url(m.network, &m.version, &release.asset().name)
        .to_string();
    // Both sources redirect to a host that would serve the true file.
    world
        .transport
        .route("https://evil.example/file", Route::Body(truth.clone()));
    world
        .transport
        .route(&github, Route::Redirect("https://evil.example/file".into()));
    world
        .transport
        .route(&mirror, Route::Redirect("https://evil.example/file".into()));
    let dir = tempfile::tempdir().unwrap();
    let failures = download_failures(world.updater().download(&release, dir.path()).unwrap_err());
    assert_eq!(failures.len(), 2);
    for (_, reason) in &failures {
        assert!(matches!(
            reason,
            DownloadRejection::Fetch(FetchError::RedirectRefused { .. })
        ));
    }
    assert!(
        !world
            .transport
            .requests()
            .iter()
            .any(|u| u.contains("evil.example"))
    );
    // GitHub's own asset host is followed.
    world.transport.route(
        &github,
        Route::Redirect("https://release-assets.githubusercontent.com/file?x=1".into()),
    );
    world.transport.route(
        "https://release-assets.githubusercontent.com/file?x=1",
        Route::Body(truth.clone()),
    );
    let file = world.updater().download(&release, dir.path()).unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), truth);
}

// --------------------------------------------------------------- trust root

#[test]
fn with_no_trust_root_nothing_is_accepted() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    // A release that a wallet with the TEST trust root accepts ...
    world.mirror(Network::Testnet, &bytes, &signature);
    world.github(Network::Testnet, &[("1.1.0", &bytes, &signature)]);
    world.assets(Source::Mirror, &m);
    let release = world.report("1.0.0").release.unwrap();
    let requests = world.transport.requests().len();
    // ... is not even looked at without a trust root.
    let updater = Updater::with_trust_root(None, &world.transport, &world.store);
    for network in Network::ALL {
        for platform in Platform::ALL {
            assert_eq!(
                updater
                    .check(&v("0.0.1"), network, platform, &Source::defaults())
                    .unwrap_err(),
                UpdateError::NoTrustRoot
            );
            assert_eq!(
                updater
                    .check_detailed(&v("0.0.1"), network, platform, &[Source::Mirror])
                    .unwrap_err(),
                UpdateError::NoTrustRoot
            );
        }
    }
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        updater.download(&release, dir.path()),
        Err(UpdateError::NoTrustRoot)
    );
    assert_eq!(
        world.transport.requests().len(),
        requests,
        "no request was made"
    );
    assert_empty(dir.path());
}

#[test]
fn the_test_trust_root_refuses_mainnet() {
    // A mainnet manifest, validly signed with the TEST key, served everywhere.
    let mut m = manifest("1.1.0", 2);
    m.network = Network::Mainnet;
    let (bytes, signature) = signed(&m);
    let world = World::new();
    world.mirror(Network::Mainnet, &bytes, &signature);
    world.github(Network::Mainnet, &[("1.1.0", &bytes, &signature)]);
    world.assets(Source::Mirror, &m);
    let updater = world.updater();
    for platform in Platform::ALL {
        assert_eq!(
            updater
                .check(&v("1.0.0"), Network::Mainnet, platform, &Source::defaults())
                .unwrap_err(),
            UpdateError::TestTrustRootOnMainnet
        );
    }
    assert!(world.transport.requests().is_empty(), "no request was made");
    assert_eq!(world.store.load().unwrap(), Accepted::default());
    // A forged in-memory mainnet release is not downloaded either.
    let forged = VerifiedRelease {
        manifest_digest: digest::sha3_256(&bytes),
        asset: m.assets[0].clone(),
        sources: Source::defaults().to_vec(),
        mandatory: false,
        key_epoch: 0,
        rollout: crate::manifest::Rollout::immediate(m.created),
        manifest: m,
    };
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        updater.download(&forged, dir.path()),
        Err(UpdateError::TestTrustRootOnMainnet)
    );
    assert!(world.transport.requests().is_empty());
    assert_empty(dir.path());
    // The same key and the same code accept the same release on testnet.
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert!(world.report("1.0.0").release.is_some());
}

// ------------------------------------------------------------------- policy

#[test]
fn policy_reports_a_newer_release_even_with_automatic_updates_off() {
    assert_eq!(UpdatePolicy::default(), UpdatePolicy::Automatic);
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    world.mirror(Network::Testnet, &bytes, &signature);
    let optional = world.report("1.0.0").release.unwrap();
    assert!(!optional.mandatory());

    let automatic = UpdatePolicy::Automatic.decide(Some(&optional));
    assert!(automatic.install_automatically);
    assert!(automatic.newer_version_exists());
    let notice = automatic.notice.unwrap();
    assert_eq!(notice.version, v("1.1.0"));
    assert!(!notice.mandatory && !notice.persistent);
    assert_eq!(notice.notes_url, "https://qubiqoin.org/releases/1.1.0");
    assert_eq!(
        notice.release_page,
        "https://github.com/qubiqoin/qubiqoin/releases/tag/v1.1.0"
    );
    assert_eq!(notice.message(), "QUBIQOIN 1.1.0 is available.");

    let off = UpdatePolicy::NotifyOnly.decide(Some(&optional));
    assert!(!off.install_automatically);
    assert!(off.newer_version_exists());
    assert!(!off.notice.unwrap().persistent);

    // Mandatory because the manifest says so.
    let mut m = manifest("1.4.0", 5);
    m.mandatory = true;
    let (bytes, signature) = signed(&m);
    world.mirror(Network::Testnet, &bytes, &signature);
    let mandatory = world.report("1.0.0").release.unwrap();
    assert!(mandatory.mandatory());
    let off = UpdatePolicy::NotifyOnly.decide(Some(&mandatory));
    assert!(!off.install_automatically);
    let notice = off.notice.unwrap();
    assert!(notice.mandatory && notice.persistent);
    assert!(notice.message().contains("mandatory"));
    assert!(notice.message().contains("fall behind the network"));
    let on = UpdatePolicy::Automatic.decide(Some(&mandatory));
    assert!(on.install_automatically);
    let notice = on.notice.unwrap();
    assert!(notice.mandatory && !notice.persistent);

    // Nothing newer: nothing to do under either policy.
    for policy in [UpdatePolicy::Automatic, UpdatePolicy::NotifyOnly] {
        let none = policy.decide(None);
        assert!(!none.install_automatically && !none.newer_version_exists());
    }
}

#[test]
fn a_version_below_the_minimum_supported_makes_the_release_mandatory() {
    let world = World::new();
    let (m, bytes, signature) = release_1_1();
    assert!(!m.mandatory);
    assert_eq!(m.min_supported, v("1.0.0"));
    world.mirror(Network::Testnet, &bytes, &signature);
    // 0.9.0 is below the minimum supported 1.0.0: mandatory for that wallet.
    assert!(world.report("0.9.0").release.unwrap().mandatory());
    assert!(world.report("1.0.0-rc.1").release.unwrap().mandatory());
    // 1.0.0 and 1.0.5 are supported: optional.
    assert!(!world.report("1.0.0").release.unwrap().mandatory());
    assert!(!world.report("1.0.5").release.unwrap().mandatory());
}

// ------------------------------------------------------ conditional requests

#[test]
fn a_check_that_finds_nothing_new_sends_conditional_requests_and_verifies_again() {
    let world = World::new();
    let (_, bytes, signature) = release_1_1();
    let url = mirror_manifest_url(Network::Testnet);
    let sig_url = format!("{url}.sig");
    world.transport.route(
        &url,
        Route::Tagged {
            body: bytes.clone(),
            etag: "\"m2\"".into(),
        },
    );
    world.transport.route(
        &sig_url,
        Route::Tagged {
            body: signature.clone(),
            etag: "\"s2\"".into(),
        },
    );
    // One updater for the life of the program, as the wallet and node keep it.
    let updater = world.updater();
    let check = || {
        updater
            .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &[Source::Mirror])
            .unwrap()
    };
    let first = check();
    let digest = first.release.expect("the release").manifest_digest();
    let after_first = world.transport.body_bytes_read();
    world.transport.clear_requests();

    let second = check();
    assert_eq!(second.release.expect("again").manifest_digest(), digest);
    assert_eq!(second.signed_manifests, 1, "the kept bytes were verified");
    assert_eq!(
        world.transport.body_bytes_read(),
        after_first,
        "neither the manifest nor its signature was sent again"
    );
    let sent = world.transport.requests_with_validators();
    assert!(
        sent.contains(&(url.clone(), Some("\"m2\"".to_string()))),
        "{sent:?}"
    );
    assert!(
        sent.contains(&(sig_url.clone(), Some("\"s2\"".to_string()))),
        "{sent:?}"
    );

    // What changes at the source is fetched in full and judged in full.
    world.transport.route(
        &sig_url,
        Route::Tagged {
            body: vec![0u8; RELEASE_SIG_LEN],
            etag: "\"s3\"".into(),
        },
    );
    let third = check();
    assert!(third.release.is_none());
    assert!(
        third
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::BadSignature),
        "{:?}",
        third.rejections
    );
}

// ---------------------------------------------------------------- rollout

/// An installation identifier whose bucket for `version` lies in `range`.
fn id_in_bucket(version: &str, range: std::ops::Range<u16>) -> [u8; 32] {
    (0u32..)
        .map(|i| {
            let mut id = [0x5a; 32];
            id[..4].copy_from_slice(&i.to_le_bytes());
            id
        })
        .find(|id| range.contains(&crate::rollout::bucket(id, Network::Testnet, &v(version))))
        .unwrap()
}

/// A wallet of the default world, but with this installation identifier.
fn world_with_id(id: [u8; 32]) -> World {
    World {
        store: MemorySequenceStore::default().with_installation_id(id),
        ..World::new()
    }
}

/// `(document bytes, signature)` of `m` in format 4 with `rollout`.
fn signed_with_rollout(m: &Manifest, rollout: crate::manifest::Rollout) -> (Vec<u8>, Vec<u8>) {
    let bytes = crate::manifest::ManifestDocument::new(m.clone(), rollout)
        .encode()
        .unwrap();
    let signature = sign(&bytes);
    (bytes, signature)
}

/// QBQ-A2-1. A staged release reaches an installation when the signed
/// rollout has passed its bucket, not before; until then the check says when.
#[test]
fn a_staged_release_reaches_each_installation_at_its_step() {
    use crate::manifest::Rollout;
    let m = manifest("1.1.0", 2);
    let start = m.created;
    let (bytes, signature) = signed_with_rollout(&m, Rollout::standard(start, false));
    // Bucket 6000: 50 % comes after 8 hours, everybody after 12.
    let late = world_with_id(id_in_bucket("1.1.0", 6000..6100));
    late.clock.set(start + 60);
    late.mirror(Network::Testnet, &bytes, &signature);
    let report = late.report("1.0.0");
    assert!(report.release.is_none(), "not before its step");
    let deferred = report.deferred.expect("reported as deferred");
    assert_eq!(deferred.version, v("1.1.0"));
    assert_eq!(deferred.from, Some(start + 12 * 3600));
    assert!(!deferred.mandatory);
    assert!(
        report.rejections.iter().any(|r| r.reason
            == Rejection::NotYetInRollout {
                from: Some(start + 12 * 3600)
            }),
        "{:?}",
        report.rejections
    );
    assert_eq!(report.withdrawn, None);
    // What was seen counts: freshness and the sequence number, as for any
    // signed manifest.
    assert_eq!(late.store.load().unwrap().sequence, 2);
    assert_eq!(
        late.updater().freshness().unwrap().state,
        crate::FreshnessState::Fresh
    );
    late.clock.set(start + 12 * 3600 - 1);
    assert!(late.report("1.0.0").release.is_none());
    late.clock.set(start + 12 * 3600);
    let release = late.report("1.0.0").release.expect("its step has come");
    assert_eq!(release.rollout(), &Rollout::standard(start, false));
    // Bucket 50 is in the first 1 %: at once.
    let early = world_with_id(id_in_bucket("1.1.0", 0..100));
    early.clock.set(start);
    early.mirror(Network::Testnet, &bytes, &signature);
    assert!(early.report("1.0.0").release.is_some());
    // The project's own nodes take every rollout at its first step.
    let first = world_with_id(id_in_bucket("1.1.0", 9900..10_000));
    first.clock.set(start);
    first.mirror(Network::Testnet, &bytes, &signature);
    assert!(first.report("1.0.0").release.is_none());
    let updater = first.updater().first_in_rollouts(true);
    let report = updater
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &Source::defaults())
        .unwrap();
    assert!(report.release.is_some() && report.deferred.is_none());
    // A clock five years behind counts from the signed issue time: the
    // first 1 % installs, the rest waits for a re-issue.
    let behind = world_with_id(id_in_bucket("1.1.0", 0..100));
    behind.clock.set(start - 5 * 365 * 86_400);
    behind.mirror(Network::Testnet, &bytes, &signature);
    assert!(behind.report("1.0.0").release.is_some());
    let behind = world_with_id(id_in_bucket("1.1.0", 6000..6100));
    behind.clock.set(start - 5 * 365 * 86_400);
    behind.mirror(Network::Testnet, &bytes, &signature);
    assert!(behind.report("1.0.0").deferred.is_some());
    // A rollout that starts after the issue time: before it starts nobody
    // installs, not even the first.
    let (later, later_sig) = signed_with_rollout(&m, Rollout::standard(start + 3600, false));
    let before = world_with_id(id_in_bucket("1.1.0", 0..100));
    before.clock.set(start);
    before.mirror(Network::Testnet, &later, &later_sig);
    let report = before
        .updater()
        .first_in_rollouts(true)
        .check_detailed(&v("1.0.0"), Network::Testnet, WINDOWS, &Source::defaults())
        .unwrap();
    assert_eq!(report.deferred.map(|d| d.from), Some(Some(start + 3600)));
    before.clock.set(start + 3600);
    assert!(before.report("1.0.0").release.is_some());
}

/// QBQ-A2-1. A halt is a newer manifest of the same release with a halted
/// rollout. An installation that has not installed the release does not
/// install it; one that runs it keeps it and is told; the earlier manifest
/// cannot come back (rollback protection); a corrected release reaches
/// everybody again. A halted manifest is current release information.
#[test]
fn a_halted_rollout_installs_nowhere_and_keeps_what_runs() {
    use crate::manifest::Rollout;
    let staged = manifest("1.1.0", 2);
    let start = staged.created;
    let (staged_bytes, staged_sig) = signed_with_rollout(&staged, Rollout::standard(start, false));
    let halted = Manifest {
        sequence: 3,
        created: start + 1800,
        ..staged.clone()
    };
    let (halt_bytes, halt_sig) = signed_with_rollout(&halted, Rollout::Halted);
    let waiting = world_with_id(id_in_bucket("1.1.0", 9000..10_000));
    let took_it = world_with_id(id_in_bucket("1.1.0", 0..100));
    for w in [&waiting, &took_it] {
        w.clock.set(start + 600);
        w.mirror(Network::Testnet, &staged_bytes, &staged_sig);
    }
    assert!(waiting.report("1.0.0").deferred.is_some());
    assert!(took_it.report("1.0.0").release.is_some(), "installs 1.1.0");
    // The publisher halts 1.1.0.
    for w in [&waiting, &took_it] {
        w.clock.set(start + 3600);
        w.mirror(Network::Testnet, &halt_bytes, &halt_sig);
    }
    let report = waiting.report("1.0.0");
    assert!(report.release.is_none() && report.deferred.is_none());
    assert_eq!(report.withdrawn, Some(v("1.1.0")));
    assert!(report.rejections.iter().any(|r| r.reason
        == Rejection::Withdrawn {
            version: v("1.1.0")
        }));
    // At every later time, whatever the bucket.
    waiting.clock.set(start + 30 * 86_400 - 1);
    assert!(waiting.report("1.0.0").release.is_none());
    waiting.clock.set(start + 3600);
    let report = took_it.report("1.1.0");
    assert!(report.release.is_none());
    assert_eq!(
        report.withdrawn,
        Some(v("1.1.0")),
        "the one that runs it is told"
    );
    assert_eq!(
        took_it.updater().freshness().unwrap().state,
        crate::FreshnessState::Fresh,
        "a halt is current release information"
    );
    // A source that still serves the staged manifest cannot bring it back.
    waiting.mirror(Network::Testnet, &staged_bytes, &staged_sig);
    let report = waiting.report("1.0.0");
    assert!(report.release.is_none() && report.deferred.is_none());
    assert!(report.rejections.iter().any(|r| matches!(
        r.reason,
        Rejection::SequenceNotNewer {
            offered: 2,
            accepted: 3
        }
    )));
    // The corrected release, everybody at once if the publisher says so.
    let fixed = manifest("1.1.1", 4);
    let (fixed_bytes, fixed_sig) = signed_with_rollout(&fixed, Rollout::immediate(fixed.created));
    for (w, current) in [(&waiting, "1.0.0"), (&took_it, "1.1.0")] {
        w.clock.set(fixed.created);
        w.mirror(Network::Testnet, &fixed_bytes, &fixed_sig);
        let report = w.report(current);
        assert_eq!(report.release.expect("the fix").version(), &v("1.1.1"));
        assert_eq!(report.withdrawn, None);
    }
}

/// QBQ-A2-1. A rollout can be held at a share and resumed by later
/// manifests of the same release; the installations above the share wait,
/// and are told that the rollout, as published, does not reach them.
#[test]
fn a_rollout_held_at_a_share_waits_and_resumes() {
    use crate::manifest::{Rollout, RolloutStep};
    let m = manifest("1.1.0", 2);
    let start = m.created;
    let held = Rollout::Staged {
        start,
        steps: vec![RolloutStep {
            offset: 0,
            share: 2500,
        }],
    };
    let (bytes, signature) = signed_with_rollout(&m, held);
    let w = world_with_id(id_in_bucket("1.1.0", 5000..6000));
    w.clock.set(start + 86_400);
    w.mirror(Network::Testnet, &bytes, &signature);
    let report = w.report("1.0.0");
    assert_eq!(report.deferred.expect("deferred").from, None);
    assert!(
        report
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::NotYetInRollout { from: None })
    );
    // Resumed: the same release, the next sequence number, the same start.
    let resumed = Manifest {
        sequence: 3,
        created: start + 86_400,
        ..m.clone()
    };
    let (bytes, signature) = signed_with_rollout(&resumed, Rollout::standard(start, false));
    w.mirror(Network::Testnet, &bytes, &signature);
    assert!(w.report("1.0.0").release.is_some(), "12 hours have passed");
}
