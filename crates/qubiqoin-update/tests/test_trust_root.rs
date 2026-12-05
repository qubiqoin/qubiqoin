//! The public API of a build with the `test-trust-root` feature:
//! `cargo test -p qubiqoin-update --features test-trust-root`.
//!
//! Such a build trusts the public TEST key of `testkit`. It must work on
//! testnet and devnet, and it must refuse mainnet whatever it is served.
#![cfg(feature = "test-trust-root")]

use qubiqoin_update::testkit::{
    MemoryTransport, Route, sign_with_test_only_key, test_only_recent_time,
};
use qubiqoin_update::{
    Accepted, Asset, FreshnessState, Manifest, MemorySequenceStore, Network, Platform,
    SequenceStore, Source, TrustRootKind, UpdateError, UpdatePolicy, Updater, Version, digest,
};

const INSTALLER: &[u8] = b"TEST installer bytes, not a program";

fn manifest(network: Network) -> Manifest {
    let d = digest::of_bytes(INSTALLER);
    Manifest {
        network,
        version: Version::parse("2.0.0").unwrap(),
        min_supported: Version::parse("1.5.0").unwrap(),
        sequence: 11,
        // These tests run against the system clock: issued an hour ago, for
        // 30 days.
        created: test_only_recent_time(),
        lifetime: 30 * 86_400,
        mandatory: false,
        notes_url: "https://qubiqoin.org/releases/2.0.0".to_string(),
        assets: vec![Asset {
            platform: Platform::WindowsX64Setup,
            name: "QUBIQOIN-2.0.0-windows-x64-setup.exe".to_string(),
            length: d.length,
            sha256: d.sha256,
            sha3_256: d.sha3_256,
        }],
    }
}

/// Publishes a TEST-signed release of `network` on the mirror.
fn publish(transport: &MemoryTransport, network: Network) {
    let bytes = manifest(network).encode().unwrap();
    let base = format!("https://updates.qubiqoin.org/{network}");
    transport.route(
        &format!("{base}/latest.manifest.sig"),
        Route::Body(sign_with_test_only_key(&bytes)),
    );
    transport.route(&format!("{base}/latest.manifest"), Route::Body(bytes));
    transport.route(
        &format!("{base}/2.0.0/QUBIQOIN-2.0.0-windows-x64-setup.exe"),
        Route::Body(INSTALLER.to_vec()),
    );
}

#[test]
fn the_feature_switches_to_the_test_key() {
    assert_eq!(qubiqoin_update::trust_root_kind(), TrustRootKind::TestOnly);
    assert!(qubiqoin_update::updates_available());
    assert!(qubiqoin_update::updates_available_on(Network::Testnet));
    assert!(qubiqoin_update::updates_available_on(Network::Devnet));
    assert!(!qubiqoin_update::updates_available_on(Network::Mainnet));
    assert_eq!(
        qubiqoin_update::trust_root_fingerprint().unwrap(),
        qubiqoin_update::fingerprint(&qubiqoin_update::testkit::test_only_public_key())
    );
    assert_eq!(
        qubiqoin_update::root_key_fingerprint().unwrap(),
        qubiqoin_update::fingerprint(&qubiqoin_update::testkit::test_only_root_public_key())
    );
    assert_eq!(qubiqoin_update::trust_root_epoch(), Some(0));
}

#[test]
fn a_test_signed_release_is_accepted_on_testnet_end_to_end() {
    let transport = MemoryTransport::new();
    publish(&transport, Network::Testnet);
    let store = MemorySequenceStore::default();
    let updater = Updater::new(&transport, &store);
    let current = Version::parse("1.0.0").unwrap();
    let release = updater
        .check(
            &current,
            Network::Testnet,
            Platform::WindowsX64Setup,
            &Source::defaults(),
        )
        .unwrap()
        .expect("the TEST-signed testnet release");
    assert_eq!(release.version(), &Version::parse("2.0.0").unwrap());
    // 1.0.0 is below the minimum supported 1.5.0.
    assert!(release.mandatory());
    let decision = UpdatePolicy::NotifyOnly.decide(Some(&release));
    assert!(!decision.install_automatically);
    assert!(decision.notice.unwrap().persistent);
    assert_eq!(store.load().unwrap().sequence, 11);

    let dir = tempfile::tempdir().unwrap();
    let file = updater.download(&release, dir.path()).unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), INSTALLER);
    file.reverify().unwrap();
    // The caller starts the file while it holds it.
    let held = file.hold().unwrap();
    assert_eq!(held.path(), file.path());
    drop(held);
    // The check saw a current manifest: the wallet's picture is fresh.
    let freshness = updater.freshness().unwrap();
    assert_eq!(freshness.state, FreshnessState::Fresh);
    assert_eq!(freshness.fresh_until, Some(release.expires()));
    assert_eq!(freshness.warning(), None);
}

/// The public API with a clock the test sets: an expired manifest is refused
/// and the wallet is told that its information is stale; the root key
/// replaces the release key and the wallet follows.
#[test]
fn expiry_and_key_rotation_through_the_public_api() {
    use qubiqoin_update::testkit::{
        TestClock, sign_key_record_with_test_only_root_key, sign_with_test_only_other_key,
        test_only_other_public_key,
    };
    use qubiqoin_update::{KeyAction, KeyRecord, Rejection, UpdateRecord};

    let transport = MemoryTransport::new();
    publish(&transport, Network::Testnet);
    let store = MemorySequenceStore::default();
    let m = manifest(Network::Testnet);
    let clock = TestClock::at(m.created + 3600);
    let updater = Updater::new(&transport, &store).with_test_only_clock(clock.clone());
    let current = Version::parse("1.0.0").unwrap();
    let check = || {
        updater.check_detailed(
            &current,
            Network::Testnet,
            Platform::WindowsX64Setup,
            &[Source::Mirror],
        )
    };
    assert!(check().unwrap().release.is_some());
    assert_eq!(updater.freshness().unwrap().state, FreshnessState::Fresh);

    // Thirty days later the same manifest is still all the source has.
    clock.set(m.expires());
    let report = check().unwrap();
    assert!(report.release.is_none());
    assert_eq!(report.signed_manifests, 1);
    assert_eq!(
        report.rejections[0].reason,
        Rejection::Expired {
            expired: m.expires()
        }
    );
    let stale = updater.freshness().unwrap();
    assert!(stale.is_stale());
    assert!(stale.warning().unwrap().contains("expired on"));

    // The root key replaces the release key; the next release is signed by
    // the next key and starts a new sequence line.
    let record = KeyRecord {
        epoch: 1,
        created: m.expires(),
        action: KeyAction::Replace(test_only_other_public_key()),
    }
    .encode()
    .unwrap();
    transport.route(
        "https://updates.qubiqoin.org/qubiqoin-release-key.rotation.sig",
        Route::Body(sign_key_record_with_test_only_root_key(&record)),
    );
    transport.route(
        "https://updates.qubiqoin.org/qubiqoin-release-key.rotation",
        Route::Body(record),
    );
    let next = Manifest {
        sequence: 1,
        created: m.expires() - 60,
        ..manifest(Network::Testnet)
    };
    let bytes = next.encode().unwrap();
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest.sig",
        Route::Body(sign_with_test_only_other_key(&bytes)),
    );
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest",
        Route::Body(bytes),
    );
    let release = check().unwrap().release.expect("signed by the next key");
    assert_eq!((release.sequence(), release.key_epoch()), (1, 1));
    assert_eq!(updater.freshness().unwrap().state, FreshnessState::Fresh);
    let stored: UpdateRecord = store.load_record().unwrap();
    assert_eq!((stored.key_epoch, stored.sequence), (1, 1));
    // The first key signs nothing this wallet accepts any more.
    publish(&transport, Network::Testnet);
    let report = check().unwrap();
    assert!(report.release.is_none());
    assert_eq!(report.rejections[0].reason, Rejection::BadSignature);
}

#[test]
fn a_build_with_the_test_key_refuses_mainnet() {
    let transport = MemoryTransport::new();
    // A mainnet manifest with a valid signature of the TEST key, served on
    // the mainnet path. A mainnet wallet built with this feature must not
    // take it, and must not even ask for it.
    publish(&transport, Network::Mainnet);
    let store = MemorySequenceStore::default();
    let updater = Updater::new(&transport, &store);
    let current = Version::parse("1.0.0").unwrap();
    for platform in Platform::ALL {
        assert_eq!(
            updater
                .check(&current, Network::Mainnet, platform, &Source::defaults())
                .unwrap_err(),
            UpdateError::TestTrustRootOnMainnet
        );
        assert_eq!(
            updater
                .check_detailed(&current, Network::Mainnet, platform, &[Source::Mirror])
                .unwrap_err(),
            UpdateError::TestTrustRootOnMainnet
        );
    }
    assert!(transport.requests().is_empty(), "no request was made");
    assert_eq!(store.load().unwrap(), Accepted::default());
    // The same manifest is not accepted by a testnet wallet either: it is for mainnet.
    let bytes = manifest(Network::Mainnet).encode().unwrap();
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest.sig",
        Route::Body(sign_with_test_only_key(&bytes)),
    );
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest",
        Route::Body(bytes),
    );
    assert!(
        updater
            .check(
                &current,
                Network::Testnet,
                Platform::WindowsX64Setup,
                &[Source::Mirror]
            )
            .unwrap()
            .is_none()
    );
}
