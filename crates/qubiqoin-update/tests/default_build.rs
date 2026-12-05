//! The public API of a build without the `test-trust-root` feature.
//!
//! Until the owner creates `release-keys/production.pub`, such a build has no
//! release key at all, and the only correct behaviour is to accept nothing.
#![cfg(not(feature = "test-trust-root"))]

use qubiqoin_update::{
    MemorySequenceStore, Network, Platform, Request, Response, Source, Transport, TransportError,
    TrustRootKind, UpdateError, Updater, Version,
};
use std::sync::Mutex;

/// A transport that would hand out an answer to anything, and remembers
/// whether it was asked.
#[derive(Default)]
struct Eager {
    requests: Mutex<Vec<String>>,
}

impl Transport for Eager {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        self.requests.lock().unwrap().push(request.url.to_string());
        Ok(Response {
            status: 200,
            location: None,
            etag: None,
            last_modified: None,
            body: Box::new(std::io::Cursor::new(vec![0x51; 4096])),
        })
    }
}

fn production_key_file_exists() -> bool {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../release-keys/production.pub")
        .is_file()
}

#[test]
fn the_test_key_is_not_in_a_default_build() {
    assert_ne!(qubiqoin_update::trust_root_kind(), TrustRootKind::TestOnly);
}

#[test]
fn without_a_release_key_nothing_is_accepted() {
    if production_key_file_exists() {
        // The owner has created the key: the build must carry it.
        assert_eq!(
            qubiqoin_update::trust_root_kind(),
            TrustRootKind::Production
        );
        assert!(qubiqoin_update::updates_available());
        assert!(qubiqoin_update::updates_available_on(Network::Mainnet));
        assert_eq!(qubiqoin_update::trust_root_fingerprint().unwrap().len(), 64);
        return;
    }
    assert_eq!(qubiqoin_update::trust_root_kind(), TrustRootKind::None);
    assert!(!qubiqoin_update::updates_available());
    assert_eq!(qubiqoin_update::trust_root_fingerprint(), None);

    let transport = Eager::default();
    let updater = Updater::new(&transport, MemorySequenceStore::default());
    let current = Version::parse("0.0.1").unwrap();
    for network in Network::ALL {
        assert!(!qubiqoin_update::updates_available_on(network));
        for platform in Platform::ALL {
            assert_eq!(
                updater
                    .check(&current, network, platform, &Source::defaults())
                    .unwrap_err(),
                UpdateError::NoTrustRoot
            );
            assert_eq!(
                updater
                    .check_detailed(&current, network, platform, &[Source::Mirror])
                    .unwrap_err(),
                UpdateError::NoTrustRoot
            );
        }
    }
    assert!(
        transport.requests.lock().unwrap().is_empty(),
        "a build without a release key must not even ask"
    );
}
