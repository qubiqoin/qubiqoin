//! Audit of 2026-12-05 (second delta), QBQ-A3-3: a validly signed manifest
//! in a format this build cannot read.
//! `cargo test -p qubiqoin-update --features test-trust-root --test audit3_format`.
//!
//! The project will publish manifests in a newer format (format 4, the
//! staged rollout, was being added on 2026-12-05). A build that cannot read
//! that format must not take such a manifest as current release
//! information: `CheckReport::signed_manifests` is documented as "zero
//! together with an empty release means the check learned nothing", and the
//! desktop wallet shows "This is the newest release" for an empty release
//! with `signed_manifests > 0` (`apps/qubiqoin-wallet/src/update.rs`,
//! `state_of`).
#![cfg(feature = "test-trust-root")]

use qubiqoin_update::testkit::{MemoryTransport, Route, sign_with_test_only_key};
use qubiqoin_update::{
    Asset, ManifestError, MemorySequenceStore, Network, Platform, Rejection, Source, Updater,
    Version, digest,
};

/// A testnet manifest for 9.0.0 whose format field says `format`; every
/// other byte is a valid format-3 manifest. Signed by the TEST release key.
fn future_format_manifest(format: u16) -> (Vec<u8>, Vec<u8>) {
    let d = digest::of_bytes(b"x");
    let m = qubiqoin_update::Manifest {
        network: Network::Testnet,
        version: Version::parse("9.0.0").unwrap(),
        min_supported: Version::parse("0.0.1").unwrap(),
        sequence: 50,
        created: qubiqoin_update::testkit::test_only_recent_time(),
        lifetime: 30 * 86_400,
        mandatory: true,
        notes_url: "https://qubiqoin.org/releases/9.0.0".to_string(),
        assets: vec![Asset {
            platform: Platform::WindowsX64Setup,
            name: "QUBIQOIN-9.0.0-windows-x64-setup.exe".to_string(),
            length: d.length,
            sha256: d.sha256,
            sha3_256: d.sha3_256,
        }],
    };
    let mut bytes = m.encode().unwrap();
    bytes[8..10].copy_from_slice(&format.to_le_bytes());
    let sig = sign_with_test_only_key(&bytes);
    (bytes, sig)
}

#[test]
fn a_manifest_this_build_cannot_read_is_not_current_release_information() {
    let (bytes, sig) = future_format_manifest(0x0105);
    let transport = MemoryTransport::new();
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest.sig",
        Route::Body(sig),
    );
    transport.route(
        "https://updates.qubiqoin.org/testnet/latest.manifest",
        Route::Body(bytes),
    );
    let store = MemorySequenceStore::default();
    let updater = Updater::new(&transport, &store);
    let report = updater
        .check_detailed(
            &Version::parse("1.0.0").unwrap(),
            Network::Testnet,
            Platform::WindowsX64Setup,
            &[Source::Mirror],
        )
        .unwrap();
    assert!(report.release.is_none());
    assert!(
        report
            .rejections
            .iter()
            .any(|r| r.reason == Rejection::Malformed(ManifestError::UnsupportedFormat(0x0105))),
        "{:?}",
        report.rejections
    );
    assert_eq!(
        report.signed_manifests, 0,
        "a mandatory release 9.0.0 exists, but the report counts {} signed manifest(s) and no \
         release, which the wallet shows as 'This is the newest release'",
        report.signed_manifests
    );
}
