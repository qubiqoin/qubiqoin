//! TEST-ONLY support: public test keys, a settable clock and an in-memory
//! transport.
//!
//! This module exists only in test builds of this crate and in builds with
//! the `test-trust-root` feature. Nothing in it is, or may ever become, a
//! production key: the seeds below are public constants printed in this
//! source file, and anyone can sign with them. A build that trusts them
//! refuses mainnet.

use crate::clock::Clock;
use crate::manifest::{Asset, DEFAULT_LIFETIME, Manifest, Network, Platform};
use crate::transport::{Request, Response, Transport, TransportError};
use crate::version::Version;
use qubiqoin_crypto::pqdual::{self, KeyBundle, SecretBundle};
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const fn labelled_seed(label: &[u8]) -> [u8; pqdual::SEED_LEN] {
    let mut seed = [0u8; pqdual::SEED_LEN];
    let mut i = 0;
    while i < seed.len() {
        seed[i] = label[i % label.len()];
        i += 1;
    }
    seed
}

/// TEST ONLY. The public seed of the TEST release key. Not a secret.
pub const TEST_ONLY_RELEASE_SEED: [u8; pqdual::SEED_LEN] =
    labelled_seed(b"QUBIQOIN TEST-ONLY release key seed. Public, not a secret. ");

/// TEST ONLY. The public seed of a second, unrelated TEST key, for showing
/// that a signature by another key is refused. Not a secret.
pub const TEST_ONLY_OTHER_SEED: [u8; pqdual::SEED_LEN] =
    labelled_seed(b"QUBIQOIN TEST-ONLY second key seed. Public, not a secret. ");

/// TEST ONLY. The public seed of the TEST root key, which signs key records
/// (`crate::rotation`). Not a secret.
pub const TEST_ONLY_ROOT_SEED: [u8; pqdual::SEED_LEN] =
    labelled_seed(b"QUBIQOIN TEST-ONLY root key seed. Public, not a secret. ");

/// TEST ONLY. The secret half of the TEST release key.
pub fn test_only_secret_key() -> SecretBundle {
    SecretBundle::from_seed(&TEST_ONLY_RELEASE_SEED)
}

/// TEST ONLY. The public half of the TEST release key.
pub fn test_only_public_key() -> KeyBundle {
    static KEY: OnceLock<KeyBundle> = OnceLock::new();
    KEY.get_or_init(|| test_only_secret_key().public()).clone()
}

/// TEST ONLY. Signs `manifest` with the TEST release key. Takes a few seconds
/// (SLH-DSA-SHAKE-256s).
pub fn sign_with_test_only_key(manifest: &[u8]) -> Vec<u8> {
    pqdual::sign_release(&test_only_secret_key(), manifest)
}

/// TEST ONLY. The secret half of the second TEST key: the release key a TEST
/// key record rotates to.
pub fn test_only_other_secret_key() -> SecretBundle {
    SecretBundle::from_seed(&TEST_ONLY_OTHER_SEED)
}

/// TEST ONLY. The public half of the second TEST key.
pub fn test_only_other_public_key() -> KeyBundle {
    static KEY: OnceLock<KeyBundle> = OnceLock::new();
    KEY.get_or_init(|| test_only_other_secret_key().public())
        .clone()
}

/// TEST ONLY. Signs `manifest` with the second TEST key.
pub fn sign_with_test_only_other_key(manifest: &[u8]) -> Vec<u8> {
    pqdual::sign_release(&test_only_other_secret_key(), manifest)
}

/// TEST ONLY. The secret half of the TEST root key.
pub fn test_only_root_secret_key() -> SecretBundle {
    SecretBundle::from_seed(&TEST_ONLY_ROOT_SEED)
}

/// TEST ONLY. The public half of the TEST root key.
pub fn test_only_root_public_key() -> KeyBundle {
    static KEY: OnceLock<KeyBundle> = OnceLock::new();
    KEY.get_or_init(|| test_only_root_secret_key().public())
        .clone()
}

/// TEST ONLY. Signs the bytes of a key record with the TEST root key.
pub fn sign_key_record_with_test_only_root_key(record: &[u8]) -> Vec<u8> {
    pqdual::sign_release(&test_only_root_secret_key(), record)
}

/// TEST ONLY. A clock that tests set. `Updater::with_test_only_clock` puts it
/// in the place of the system clock; a production build has no such method.
#[derive(Clone, Debug)]
pub struct TestClock(Arc<AtomicU64>);

impl TestClock {
    /// A clock that shows `now` (Unix seconds) until it is set again.
    pub fn at(now: u64) -> Self {
        Self(Arc::new(AtomicU64::new(now)))
    }

    pub fn set(&self, now: u64) {
        self.0.store(now, Ordering::SeqCst);
    }

    pub fn advance(&self, seconds: u64) {
        self.0.fetch_add(seconds, Ordering::SeqCst);
    }

    pub fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

impl Clock for TestClock {
    fn now(&self) -> u64 {
        TestClock::now(self)
    }
}

/// TEST ONLY. An issue time one hour before the system clock, the same value
/// for the whole process, for tests that run the updater against the real
/// clock: a manifest issued then, with the default lifetime, is current.
pub fn test_only_recent_time() -> u64 {
    static RECENT: OnceLock<u64> = OnceLock::new();
    *RECENT.get_or_init(|| crate::clock::SystemClock.now().saturating_sub(3600))
}

/// TEST ONLY. A small valid testnet manifest (version 1.2.3, sequence 7,
/// issued 1800000000, one Linux package described by made-up hashes).
pub fn test_only_sample_manifest() -> Manifest {
    Manifest {
        network: Network::Testnet,
        version: Version::parse("1.2.3").expect("a valid version"),
        min_supported: Version::parse("1.0.0").expect("a valid version"),
        sequence: 7,
        created: 1_800_000_000,
        lifetime: DEFAULT_LIFETIME,
        mandatory: false,
        notes_url: "https://qubiqoin.org/releases/1.2.3".to_string(),
        assets: vec![Asset {
            platform: Platform::LinuxX64Deb,
            name: "qubiqoin_1.2.3_amd64.deb".to_string(),
            length: 1171,
            sha256: [0xab; 32],
            sha3_256: [0x54; 32],
        }],
    }
}

/// What the in-memory transport answers for one URL.
#[derive(Clone, Debug)]
pub enum Route {
    /// 200 with this body.
    Body(Vec<u8>),
    /// 200 with this body and this `ETag`; 304 with no body when the request
    /// carries `If-None-Match` with exactly this tag. Like a static file
    /// server.
    Tagged { body: Vec<u8>, etag: String },
    /// 200 with a body of this many zero bytes, produced as it is read and
    /// never held in memory. For proving that a reader stops at its limit.
    Zeros(u64),
    /// 302 to this `Location`.
    Redirect(String),
    /// This status with an empty body.
    Status(u16),
    /// A transport failure (no connection).
    Unreachable,
}

/// An in-memory [`Transport`]: a table from URL to [`Route`]. Unknown URLs
/// answer 404. Every request and every body byte handed out is counted.
#[derive(Clone, Debug, Default)]
pub struct MemoryTransport {
    routes: Arc<Mutex<HashMap<String, Route>>>,
    requests: Arc<Mutex<Vec<String>>>,
    validators: Arc<Mutex<Vec<UrlAndTag>>>,
    body_bytes: Arc<AtomicU64>,
}

/// A requested URL and the `If-None-Match` it carried.
pub type UrlAndTag = (String, Option<String>);

struct Counted<R> {
    inner: R,
    counter: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.counter.fetch_add(n as u64, Ordering::SeqCst);
        Ok(n)
    }
}

impl MemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the answer for `url` (exact text match).
    pub fn route(&self, url: &str, route: Route) {
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url.to_string(), route);
    }

    /// Removes the answer for `url`.
    pub fn remove(&self, url: &str) {
        self.routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(url);
    }

    /// Every URL requested so far, in order.
    pub fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Total body bytes read by callers so far.
    pub fn body_bytes_read(&self) -> u64 {
        self.body_bytes.load(Ordering::SeqCst)
    }

    /// Every URL requested so far with the `If-None-Match` it carried.
    pub fn requests_with_validators(&self) -> Vec<UrlAndTag> {
        self.validators
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Forgets the requests counted so far.
    pub fn clear_requests(&self) {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.validators
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

impl Transport for MemoryTransport {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        let url = request.url.to_string();
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.clone());
        self.validators
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((url.clone(), request.if_none_match.clone()));
        let route = self
            .routes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&url)
            .cloned();
        let counted = |inner: Box<dyn Read + Send>| -> Box<dyn Read + Send> {
            Box::new(Counted {
                inner,
                counter: self.body_bytes.clone(),
            })
        };
        let empty = || -> Box<dyn Read + Send> { Box::new(std::io::empty()) };
        let plain = |status: u16, location: Option<String>, body: Box<dyn Read + Send>| Response {
            status,
            location,
            etag: None,
            last_modified: None,
            body,
        };
        Ok(match route {
            Some(Route::Body(body)) => {
                plain(200, None, counted(Box::new(std::io::Cursor::new(body))))
            }
            Some(Route::Tagged { body, etag }) => {
                if request.if_none_match.as_deref() == Some(etag.as_str()) {
                    Response {
                        etag: Some(etag),
                        ..plain(304, None, empty())
                    }
                } else {
                    Response {
                        etag: Some(etag),
                        ..plain(200, None, counted(Box::new(std::io::Cursor::new(body))))
                    }
                }
            }
            Some(Route::Zeros(len)) => {
                plain(200, None, counted(Box::new(std::io::repeat(0).take(len))))
            }
            Some(Route::Redirect(location)) => plain(302, Some(location), empty()),
            Some(Route::Status(status)) => plain(status, None, empty()),
            Some(Route::Unreachable) => {
                return Err(TransportError("connection refused (test)".to_string()));
            }
            None => plain(404, None, empty()),
        })
    }
}
