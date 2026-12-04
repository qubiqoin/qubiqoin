//! Who may talk to the daemon.
//!
//! As Bitcoin Core: HTTP Basic authentication with `rpcuser` and
//! `rpcpassword` from the configuration file, or, when no password is
//! configured, with the contents of a cookie file made at start
//! (`__cookie__:<64 hexadecimal characters>`) that only the owner of the
//! data directory can read.
//!
//! * Credentials are compared in constant time (both sides are hashed and
//!   the hashes compared without an early exit).
//! * A failed attempt is answered after a pause, and only a few failed
//!   attempts are in flight at once; more are refused immediately.
//! * A request with an `Origin` header (a page in a browser) is refused,
//!   and so is a `Host` that is not this computer (DNS rebinding). The
//!   daemon sends no CORS header, ever.

use qubiqoin_client::private_file::{PrivateFileError, write_private};
use qubiqoin_crypto::hash::tagged;
use qubiqoin_wallet_core::transfer::base64_decode;
use rand_core::RngCore;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use zeroize::Zeroizing;

/// The user name of cookie authentication.
pub const COOKIE_USER: &str = "__cookie__";
/// The cookie file inside the data directory.
pub const COOKIE_FILE: &str = ".cookie";
/// How long a failed attempt waits for its answer.
pub const FAILED_AUTH_DELAY: Duration = Duration::from_millis(250);
/// Failed attempts that may be waiting at once.
pub const MAX_FAILED_IN_FLIGHT: usize = 8;

const AUTH_TAG: &str = "Qubiqoin/walletd/auth/v1";

/// What a request's credentials came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthResult {
    Ok,
    /// Wrong or missing credentials: answer 401 after the pause.
    Denied,
    /// Too many failed attempts are waiting: answer 429 at once.
    Busy,
}

/// The accepted credentials. Holds only a hash of them.
pub struct Auth {
    expected: [u8; 32],
    failed_in_flight: AtomicUsize,
    cookie_path: Option<PathBuf>,
}

impl core::fmt::Debug for Auth {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Auth")
            .field("cookie", &self.cookie_path.is_some())
            .finish()
    }
}

/// Compares two hashes without an early exit.
fn constant_time_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    core::hint::black_box(diff) == 0
}

impl Auth {
    /// Authentication with a configured user and password.
    pub fn with_password(user: &str, password: &str) -> Self {
        let pair = Zeroizing::new(format!("{user}:{password}"));
        Self {
            expected: tagged(AUTH_TAG, pair.as_bytes()),
            failed_in_flight: AtomicUsize::new(0),
            cookie_path: None,
        }
    }

    /// Cookie authentication: writes a fresh cookie to `datadir/.cookie`,
    /// readable by its owner only. A cookie left over from a run that did
    /// not end in order is replaced.
    pub fn with_cookie(datadir: &Path) -> Result<Self, String> {
        let mut secret = Zeroizing::new([0u8; 32]);
        rand_core::OsRng
            .try_fill_bytes(secret.as_mut())
            .map_err(|_| "the operating system random number generator failed".to_string())?;
        let pair = Zeroizing::new(format!("{COOKIE_USER}:{}", hex::encode(secret.as_ref())));
        let path = datadir.join(COOKIE_FILE);
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove the old cookie file: {}", e.kind()))?;
        }
        write_private(&path, pair.as_bytes()).map_err(|e: PrivateFileError| {
            format!("cannot write the cookie file {}: {e}", path.display())
        })?;
        Ok(Self {
            expected: tagged(AUTH_TAG, pair.as_bytes()),
            failed_in_flight: AtomicUsize::new(0),
            cookie_path: Some(path),
        })
    }

    pub fn cookie_path(&self) -> Option<&Path> {
        self.cookie_path.as_deref()
    }

    /// Removes the cookie file (at shutdown).
    pub fn remove_cookie(&self) {
        if let Some(p) = &self.cookie_path {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Whether the value of an `Authorization` header carries the accepted
    /// credentials.
    pub fn accepts(&self, header: Option<&str>) -> bool {
        // A missing or malformed header is compared like a wrong one.
        let given: Zeroizing<Vec<u8>> = Zeroizing::new(
            header
                .and_then(|h| h.strip_prefix("Basic "))
                .and_then(|b| base64_decode(b.trim()).ok())
                .unwrap_or_default(),
        );
        constant_time_eq(&tagged(AUTH_TAG, &given), &self.expected)
    }

    /// Checks the credentials of one request. On [`AuthResult::Denied`] the
    /// caller must wait [`FAILED_AUTH_DELAY`] and then call
    /// [`Auth::failure_answered`].
    pub fn check(&self, header: Option<&str>) -> AuthResult {
        if self.accepts(header) {
            return AuthResult::Ok;
        }
        let waiting = self.failed_in_flight.fetch_add(1, Ordering::SeqCst);
        if waiting >= MAX_FAILED_IN_FLIGHT {
            self.failed_in_flight.fetch_sub(1, Ordering::SeqCst);
            return AuthResult::Busy;
        }
        AuthResult::Denied
    }

    pub fn failure_answered(&self) {
        self.failed_in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

fn strip_port(h: &str) -> &str {
    match h.rsplit_once(':') {
        Some((x, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => x,
        _ => h,
    }
}

/// Whether a `Host` header names this computer.
pub fn host_is_local(host: &str) -> bool {
    matches!(strip_port(host), "127.0.0.1" | "localhost" | "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_wallet_core::transfer::base64_encode;

    fn basic(user: &str, password: &str) -> String {
        format!(
            "Basic {}",
            base64_encode(format!("{user}:{password}").as_bytes())
        )
    }

    #[test]
    fn only_the_configured_pair_is_accepted() {
        let a = Auth::with_password("exchange", "TEST-rpc-password");
        assert!(a.accepts(Some(&basic("exchange", "TEST-rpc-password"))));
        for wrong in [
            None,
            Some(String::new()),
            Some("Basic".to_string()),
            Some("Basic !!!".to_string()),
            Some("Bearer abc".to_string()),
            Some(basic("exchange", "TEST-rpc-passwore")),
            Some(basic("exchange", "")),
            Some(basic("", "TEST-rpc-password")),
            Some(basic("exchange:TEST-rpc", "password")),
            Some(basic("Exchange", "TEST-rpc-password")),
        ] {
            assert!(!a.accepts(wrong.as_deref()), "{wrong:?}");
        }
        // The debug form says nothing about the credentials.
        assert!(!format!("{a:?}").contains("TEST"));
    }

    #[test]
    fn the_cookie_is_fresh_private_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let a = Auth::with_cookie(dir.path()).unwrap();
        let path = dir.path().join(COOKIE_FILE);
        let content = std::fs::read_to_string(&path).unwrap();
        let (user, secret) = content.split_once(':').unwrap();
        assert_eq!(user, COOKIE_USER);
        assert_eq!(secret.len(), 64);
        assert!(secret.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(qubiqoin_client::private_file::is_private(&path));
        assert!(a.accepts(Some(&format!(
            "Basic {}",
            base64_encode(content.as_bytes())
        ))));
        // A second start replaces the cookie; the old one stops working.
        let b = Auth::with_cookie(dir.path()).unwrap();
        let second = std::fs::read_to_string(&path).unwrap();
        assert_ne!(content, second);
        assert!(!b.accepts(Some(&format!(
            "Basic {}",
            base64_encode(content.as_bytes())
        ))));
        b.remove_cookie();
        assert!(!path.exists());
    }

    #[test]
    fn failed_attempts_are_bounded() {
        let a = Auth::with_password("u", "TEST-p");
        for _ in 0..MAX_FAILED_IN_FLIGHT {
            assert_eq!(a.check(None), AuthResult::Denied);
        }
        assert_eq!(a.check(None), AuthResult::Busy);
        // The right credentials are never refused for that.
        assert_eq!(a.check(Some(&basic("u", "TEST-p"))), AuthResult::Ok);
        a.failure_answered();
        assert_eq!(a.check(None), AuthResult::Denied);
    }

    #[test]
    fn only_this_computer_is_a_local_host() {
        for ok in ["127.0.0.1", "127.0.0.1:42335", "localhost:1", "[::1]:42335"] {
            assert!(host_is_local(ok), "{ok}");
        }
        for no in [
            "evil.example",
            "127.0.0.1.evil.example",
            "",
            "10.0.0.1:42335",
        ] {
            assert!(!host_is_local(no), "{no}");
        }
    }
}
