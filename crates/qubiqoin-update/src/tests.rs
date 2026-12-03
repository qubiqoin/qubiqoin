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
    Asset, MAX_MANIFEST_LEN, Manifest, ManifestError, NameError, Network, Platform,
};
use crate::policy::UpdatePolicy;
use crate::source::{Source, manifest_asset_name, signature_asset_name};
use crate::state::{Accepted, FileSequenceStore, MemorySequenceStore, SequenceStore};
use crate::testkit::{
    MemoryTransport, Route, TEST_ONLY_OTHER_SEED, TEST_ONLY_RELEASE_SEED, test_only_public_key,
};
use crate::trust::TrustRoot;
use crate::version::Version;
use crate::{UpdateError, Updater};
use qubiqoin_crypto::pqdual::{self, ML_SIG_LEN, RELEASE_SIG_LEN, SecretBundle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const GITHUB_LIST: &str = "https://api.github.com/repos/qubiqoin/qubiqoin/releases?per_page=5";
const WINDOWS: Platform = Platform::WindowsX64Setup;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// Signs `bytes` with the TEST key derived from `seed`, once per distinct input.
fn sign_with(seed: &'static [u8; pqdual::SEED_LEN], bytes: &[u8]) -> Vec<u8> {
    type Cache = Mutex<HashMap<(u8, Vec<u8>), Arc<OnceLock<Vec<u8>>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    // The two TEST seeds differ in byte 19 ("release" / "second ").
    let slot = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry((seed[19], bytes.to_vec()))
        .or_default()
        .clone();
    slot.get_or_init(|| pqdual::sign_release(&SecretBundle::from_seed(seed), bytes))
        .clone()
}

fn sign(bytes: &[u8]) -> Vec<u8> {
    sign_with(&TEST_ONLY_RELEASE_SEED, bytes)
}

fn asset_name(version: &str, platform: Platform) -> String {
    match platform {
        Platform::WindowsX64Setup => format!("QUBIQOIN-{version}-windows-x64-setup.exe"),
        Platform::WindowsX64Portable => format!("QUBIQOIN-{version}-windows-x64-portable.zip"),
        Platform::LinuxX64Deb => format!("qubiqoin_{version}_amd64.deb"),
        Platform::LinuxX64Tar => format!("qubiqoin-{version}-linux-x64.tar.gz"),
        Platform::HiveosX64 => format!("qubiqoin-{version}-hiveos-x64.tar.gz"),
    }
}

fn asset_bytes(version: &str, platform: Platform) -> Vec<u8> {
    format!("QUBIQOIN {version} for {platform}: test payload, not a program.\n")
        .repeat(300)
        .into_bytes()
}

fn asset(version: &str, platform: Platform) -> Asset {
    let d = digest::of_bytes(&asset_bytes(version, platform));
    Asset {
        platform,
        name: asset_name(version, platform),
        length: d.length,
        sha256: d.sha256,
        sha3_256: d.sha3_256,
    }
}

/// A testnet release with a Windows installer and a Linux archive.
fn manifest(version: &str, sequence: u64) -> Manifest {
    Manifest {
        network: Network::Testnet,
        version: v(version),
        min_supported: v("1.0.0"),
        sequence,
        created: 1_800_000_000 + sequence,
        mandatory: false,
        notes_url: format!("https://qubiqoin.org/releases/{version}"),
        assets: vec![
            asset(version, WINDOWS),
            asset(version, Platform::LinuxX64Tar),
        ],
    }
}

/// `(manifest bytes, signature by the TEST release key)`.
fn signed(m: &Manifest) -> (Vec<u8>, Vec<u8>) {
    let bytes = m.encode().unwrap();
    let signature = sign(&bytes);
    (bytes, signature)
}

/// The two releases most tests use: 1.1.0 (sequence 2) and 1.2.0 (sequence 3).
fn release_1_1() -> (Manifest, Vec<u8>, Vec<u8>) {
    let m = manifest("1.1.0", 2);
    let (bytes, signature) = signed(&m);
    (m, bytes, signature)
}

fn release_1_2() -> (Manifest, Vec<u8>, Vec<u8>) {
    let m = manifest("1.2.0", 3);
    let (bytes, signature) = signed(&m);
    (m, bytes, signature)
}

fn mirror_manifest_url(network: Network) -> String {
    format!("https://updates.qubiqoin.org/{network}/latest.manifest")
}

fn github_manifest_url(version: &str, network: Network) -> String {
    format!(
        "https://github.com/qubiqoin/qubiqoin/releases/download/v{version}/{}",
        manifest_asset_name(network)
    )
}

/// A network and a wallet's stored state.
struct World {
    transport: MemoryTransport,
    store: MemorySequenceStore,
}

impl World {
    fn new() -> Self {
        Self {
            transport: MemoryTransport::new(),
            store: MemorySequenceStore::default(),
        }
    }

    fn updater(&self) -> Updater<&MemoryTransport, &MemorySequenceStore> {
        Updater::with_trust_root(Some(TrustRoot::test_only()), &self.transport, &self.store)
    }

    fn mirror(&self, network: Network, manifest: &[u8], signature: &[u8]) {
        let url = mirror_manifest_url(network);
        self.transport.route(&url, Route::Body(manifest.to_vec()));
        self.transport
            .route(&format!("{url}.sig"), Route::Body(signature.to_vec()));
    }

    /// Publishes releases on GitHub, newest first: `(version, manifest, signature)`.
    fn github(&self, network: Network, releases: &[(&str, &[u8], &[u8])]) {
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
    fn assets(&self, source: Source, m: &Manifest) {
        for a in &m.assets {
            self.transport.route(
                &source.asset_url(m.network, &m.version, &a.name).to_string(),
                Route::Body(asset_bytes(&m.version.to_string(), a.platform)),
            );
        }
    }

    fn report(&self, current: &str) -> crate::CheckReport {
        self.updater()
            .check_detailed(&v(current), Network::Testnet, WINDOWS, &Source::defaults())
            .unwrap()
    }

    fn reasons(&self, current: &str) -> Vec<(Source, Rejection)> {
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
    fn mirror_reason(&self, current: &str) -> Rejection {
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
    let other_wallet = Updater::with_trust_root(
        Some(TrustRoot::test_only_with_key(other_key)),
        &world.transport,
        &world.store,
    );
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
    // the sequence, the mandatory flag, an asset name, an asset hash, the last byte.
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
        48,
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
    assert_eq!(world.store.load().unwrap(), Accepted::default());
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
    // A pre-release is older than its own final release.
    assert_eq!(
        world.mirror_reason("1.3.0"),
        Rejection::NotNewer {
            offered: v("1.3.0-rc.1")
        }
    );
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
    assert_eq!(
        transport.requests().len(),
        4,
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
        let trust = TrustRoot::test_only_with_key(test_only_public_key());
        let updater = Updater::with_trust_root(Some(trust), &world.transport, &world.store);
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
    assert_eq!(world.report("1.0.0").signed_manifests, 1);
}

#[test]
fn unsupported_manifest_format_rejected() {
    let (_, mut bytes, _) = release_1_1();
    bytes[8] = 2;
    let signature = sign(&bytes);
    let world = World::new();
    world.mirror(Network::Testnet, &bytes, &signature);
    assert_eq!(
        world.mirror_reason("1.0.0"),
        Rejection::Malformed(ManifestError::UnsupportedFormat(2))
    );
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
    // Refusing it did not use up the sequence number.
    assert_eq!(world.store.load().unwrap(), Accepted::default());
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
        assert_eq!(world.report("1.0.0").signed_manifests, 1);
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
    assert!(report.rejections.is_empty());
    // The other way round.
    let world = World::new();
    world.github(Network::Testnet, &[("1.2.0", &new_bytes, &new_signature)]);
    world.mirror(Network::Testnet, &old_bytes, &old_signature);
    assert_eq!(
        world.report("1.0.0").release.unwrap().version(),
        &v("1.2.0")
    );
    // The older one is older than the running version: it is turned down and
    // the newer one is still found.
    let world = World::new();
    world.github(Network::Testnet, &[("1.1.0", &old_bytes, &old_signature)]);
    world.mirror(Network::Testnet, &new_bytes, &new_signature);
    let report = world.report("1.1.0");
    assert_eq!(report.release.unwrap().version(), &v("1.2.0"));
    assert_eq!(
        report.rejections[0].reason,
        Rejection::NotNewer {
            offered: v("1.1.0")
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
    // A second download gets a different directory; nothing is overwritten.
    let second = world.updater().download(&release, &dest).unwrap();
    assert_ne!(second.path(), file.path());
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
    std::fs::write(file.path(), &want[..want.len() - 1]).unwrap();
    assert_eq!(file.reverify(), Err(UpdateError::ChangedOnDisk));
    std::fs::remove_file(file.path()).unwrap();
    assert!(matches!(file.reverify(), Err(UpdateError::Io(_))));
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
