//! Audit of 2026-12-05 (second delta): the persisted update record and key
//! rotation, through the public API of a `test-trust-root` build:
//! `cargo test -p qubiqoin-update --features test-trust-root --test audit3_state`.
//!
//! The TEST trust root stands for a production build: release key = TEST
//! key (epoch 0), root key = TEST root key. The "attacker" key is the second
//! TEST key, which the root key never named in these tests.
#![cfg(feature = "test-trust-root")]

use qubiqoin_update::testkit::{
    MemoryTransport, Route, sign_key_record_with_test_only_root_key, sign_with_test_only_key,
    sign_with_test_only_other_key, test_only_other_public_key, test_only_public_key,
    test_only_recent_time,
};
use qubiqoin_update::{
    Asset, FileSequenceStore, KeyAction, KeyRecord, Manifest, Network, Platform, Rejection,
    SequenceStore, Source, StoredKey, Updater, Version, digest, public_key_text,
};
use std::path::Path;

const INSTALLER: &[u8] = b"TEST installer bytes of the attacker, not a program";
const MIRROR: &str = "https://updates.qubiqoin.org";

fn manifest(sequence: u64) -> Manifest {
    let d = digest::of_bytes(INSTALLER);
    Manifest {
        network: Network::Testnet,
        version: Version::parse("9.9.9").unwrap(),
        min_supported: Version::parse("9.9.9").unwrap(),
        sequence,
        created: test_only_recent_time(),
        lifetime: 30 * 86_400,
        mandatory: true,
        notes_url: "https://qubiqoin.org/releases/9.9.9".to_string(),
        assets: vec![Asset {
            platform: Platform::WindowsX64Setup,
            name: "QUBIQOIN-9.9.9-windows-x64-setup.exe".to_string(),
            length: d.length,
            sha256: d.sha256,
            sha3_256: d.sha3_256,
        }],
    }
}

/// Serves `manifest` on the mirror with the given detached signature.
fn serve(transport: &MemoryTransport, manifest: &Manifest, signature: Vec<u8>) {
    let bytes = manifest.encode().unwrap();
    transport.route(
        &format!("{MIRROR}/testnet/latest.manifest.sig"),
        Route::Body(signature),
    );
    transport.route(
        &format!("{MIRROR}/testnet/latest.manifest"),
        Route::Body(bytes),
    );
    transport.route(
        &format!("{MIRROR}/testnet/9.9.9/QUBIQOIN-9.9.9-windows-x64-setup.exe"),
        Route::Body(INSTALLER.to_vec()),
    );
}

/// What a process with write access to the wallet's data folder writes
/// into `update-state`: a record that names a release key and an epoch, and
/// a made-up hash of a key record that never existed.
fn plant(path: &Path, epoch: u64, key_hex: &str) {
    let text = format!(
        "qubiqoin-update-state 2\nkey-epoch {epoch}\nkey {key_hex}\nkey-record-sha3-256 {}\n\
         sequence 0\nmanifest-sha3-256 -\nnewest-created 0\nfirst-check 0\nlast-fresh 0\n\
         fresh-until 0\n",
        "11".repeat(32)
    );
    std::fs::write(path, text).unwrap();
}

fn check(updater: &Updater<&MemoryTransport, FileSequenceStore>) -> qubiqoin_update::CheckReport {
    updater
        .check_detailed(
            &Version::parse("1.0.0").unwrap(),
            Network::Testnet,
            Platform::WindowsX64Setup,
            &[Source::Mirror],
        )
        .unwrap()
}

/// QBQ-A3-2. The record stores the release key itself, not the root-signed
/// key record that introduced it, and nothing re-verifies it on load. A
/// record planted with an epoch above the build's makes every later check
/// verify manifests with the planted key: here a manifest signed by a key
/// the root key never named is accepted and its file downloaded.
#[test]
fn a_planted_update_record_cannot_name_a_release_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let attacker = public_key_text(&test_only_other_public_key());
    plant(&path, 1, attacker.trim());

    let transport = MemoryTransport::new();
    let m = manifest(1);
    serve(
        &transport,
        &m,
        sign_with_test_only_other_key(&m.encode().unwrap()),
    );
    let updater = Updater::new(&transport, FileSequenceStore::new(&path));
    let report = check(&updater);
    if let Some(release) = &report.release {
        let file = updater
            .download(release, &dir.path().join("updates"))
            .unwrap();
        panic!(
            "a manifest signed by a key the root key never named was accepted (version {}, \
             key epoch {}) and its file {} was downloaded and verified",
            release.version(),
            release.key_epoch(),
            file.path().display()
        );
    }
}

/// QBQ-A3-2, second half. Before the resolution this test documented the
/// mechanism: a planted epoch of u64::MAX could never be exceeded, the
/// project's genuine record was refused as "not newer" and the planted key
/// stayed in force. Resolution: an epoch and a key come only from a key
/// record that the compiled-in root key verifies, so the planted record is
/// dropped and reported, the genuine record applies, and the manifest the
/// genuine release key signed is accepted. (The assertions of the
/// mechanism were replaced by those of the fix; see the Resolution section
/// of docs/audit/2026-12-05-pre-launch-delta-2.md.)
#[test]
fn a_planted_maximal_epoch_is_dropped_and_the_genuine_key_record_applies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let attacker = public_key_text(&test_only_other_public_key());
    plant(&path, u64::MAX, attacker.trim());

    // The project answers with a genuine record at epoch 2 that names the
    // genuine release key, and a manifest signed by that key.
    let transport = MemoryTransport::new();
    let record = KeyRecord {
        epoch: 2,
        created: test_only_recent_time(),
        action: KeyAction::Replace(test_only_public_key()),
    }
    .encode()
    .unwrap();
    transport.route(
        &format!("{MIRROR}/qubiqoin-release-key.rotation.sig"),
        Route::Body(sign_key_record_with_test_only_root_key(&record)),
    );
    transport.route(
        &format!("{MIRROR}/qubiqoin-release-key.rotation"),
        Route::Body(record),
    );
    let m = manifest(1);
    serve(
        &transport,
        &m,
        sign_with_test_only_key(&m.encode().unwrap()),
    );

    let store = FileSequenceStore::new(&path);
    let updater = Updater::new(&transport, store.clone());
    let report = check(&updater);
    assert!(
        report
            .ignored_state
            .as_deref()
            .is_some_and(|why| why.contains("format 2")),
        "the planted key is reported: {:?}",
        report.ignored_state
    );
    assert_eq!(
        report.release.expect("the genuine release").version(),
        &Version::parse("9.9.9").unwrap()
    );
    let reasons: Vec<&Rejection> = report.rejections.iter().map(|r| &r.reason).collect();
    assert!(!reasons.contains(&&Rejection::BadSignature), "{reasons:?}");
    let stored = store.load_record().unwrap();
    assert_eq!(stored.key_epoch, 2);
    assert_eq!(
        stored.key,
        StoredKey::Replaced(test_only_public_key().to_bytes().to_vec())
    );
    assert!(stored.key_record.is_some(), "kept as the signed record");
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains(attacker.trim())
    );
}

/// Properties that hold (enabled): a key record cannot be replayed to roll
/// the key back, a record signed by the release key (what a malicious mirror
/// holding a stolen release key could produce) is refused, and a revocation
/// that is older than the replacement in force is ignored.
#[test]
fn rotation_records_move_forward_only_and_need_the_root_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("update-state");
    let transport = MemoryTransport::new();
    let updater = Updater::new(&transport, FileSequenceStore::new(&path));
    let store = FileSequenceStore::new(&path);
    let route_record = |bytes: Vec<u8>, sig: Vec<u8>| {
        transport.route(
            &format!("{MIRROR}/qubiqoin-release-key.rotation.sig"),
            Route::Body(sig),
        );
        transport.route(
            &format!("{MIRROR}/qubiqoin-release-key.rotation"),
            Route::Body(bytes),
        );
    };
    let m = manifest(1);
    serve(
        &transport,
        &m,
        sign_with_test_only_key(&m.encode().unwrap()),
    );

    // A record "signed" by the release key: refused, nothing stored.
    let forged = KeyRecord {
        epoch: 7,
        created: 0,
        action: KeyAction::Replace(test_only_other_public_key()),
    }
    .encode()
    .unwrap();
    route_record(forged.clone(), sign_with_test_only_key(&forged));
    let report = check(&updater);
    assert!(
        report
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::KeyRecordBadSignature)
    );
    assert_eq!(store.load_record().unwrap().key_epoch, 0);
    assert!(report.release.is_some(), "the genuine release still counts");

    // A genuine replacement at epoch 3, then a genuine but older revocation
    // at epoch 2 replayed by a mirror: the revocation is ignored.
    let replace = KeyRecord {
        epoch: 3,
        created: 0,
        action: KeyAction::Replace(test_only_other_public_key()),
    }
    .encode()
    .unwrap();
    route_record(
        replace.clone(),
        sign_key_record_with_test_only_root_key(&replace),
    );
    check(&updater);
    assert_eq!(store.load_record().unwrap().key_epoch, 3);
    let revoke = KeyRecord {
        epoch: 2,
        created: 0,
        action: KeyAction::Revoke,
    }
    .encode()
    .unwrap();
    route_record(
        revoke.clone(),
        sign_key_record_with_test_only_root_key(&revoke),
    );
    let report = check(&updater);
    assert!(report.rejections.iter().any(|r| matches!(
        r.reason,
        Rejection::KeyRecordNotNewer {
            offered: 2,
            current: 3
        }
    )));
    let stored = store.load_record().unwrap();
    assert_eq!(stored.key_epoch, 3);
    assert_eq!(
        stored.key,
        StoredKey::Replaced(test_only_other_public_key().to_bytes().to_vec())
    );
}
