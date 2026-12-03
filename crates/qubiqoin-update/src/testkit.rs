//! TEST-ONLY support: public test keys and an in-memory transport.
//!
//! This module exists only in test builds of this crate and in builds with
//! the `test-trust-root` feature. Nothing in it is, or may ever become, a
//! production key: the seeds below are public constants printed in this
//! source file, and anyone can sign with them. A build that trusts them
//! refuses mainnet.

use crate::transport::{Request, Response, Transport, TransportError};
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

/// What the in-memory transport answers for one URL.
#[derive(Clone, Debug)]
pub enum Route {
    /// 200 with this body.
    Body(Vec<u8>),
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
    body_bytes: Arc<AtomicU64>,
}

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
}

impl Transport for MemoryTransport {
    fn get(&self, request: &Request) -> Result<Response, TransportError> {
        let url = request.url.to_string();
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.clone());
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
        Ok(match route {
            Some(Route::Body(body)) => Response {
                status: 200,
                location: None,
                body: counted(Box::new(std::io::Cursor::new(body))),
            },
            Some(Route::Zeros(len)) => Response {
                status: 200,
                location: None,
                body: counted(Box::new(std::io::repeat(0).take(len))),
            },
            Some(Route::Redirect(location)) => Response {
                status: 302,
                location: Some(location),
                body: empty(),
            },
            Some(Route::Status(status)) => Response {
                status,
                location: None,
                body: empty(),
            },
            Some(Route::Unreachable) => {
                return Err(TransportError("connection refused (test)".to_string()));
            }
            None => Response {
                status: 404,
                location: None,
                body: empty(),
            },
        })
    }
}
