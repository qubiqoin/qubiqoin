// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `RELEASE_KEY_HEX` and `signed_sums`); see NOTICE.

//! The trust root: the one release public key this build accepts.
//!
//! There is no function, parameter, environment variable or configuration
//! file through which a caller can hand the updater a different key. The key
//! is whatever was compiled in:
//!
//! * the production key, if `release-keys/production.pub` existed at the
//!   repository root when this crate was built;
//! * nothing otherwise: [`updates_available`] is false and every check
//!   returns [`crate::UpdateError::NoTrustRoot`];
//! * with the `test-trust-root` feature, the public TEST key of
//!   [`crate::testkit`] instead of either. A test trust root refuses mainnet.

use crate::manifest::Network;
use qubiqoin_crypto::pqdual::{self, KeyBundle};

/// Which release key this build trusts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustRootKind {
    /// No key is compiled in. Nothing is ever accepted.
    None,
    /// The production release key.
    Production,
    /// The public TEST key. Never valid on mainnet.
    TestOnly,
}

/// A release public key together with what it may be used for.
#[derive(Clone, Debug)]
pub(crate) struct TrustRoot {
    key: KeyBundle,
    kind: TrustRootKind,
}

impl TrustRoot {
    /// The TEST trust root. Exists only in test builds.
    #[cfg(any(test, feature = "test-trust-root"))]
    pub(crate) fn test_only() -> Self {
        Self {
            key: crate::testkit::test_only_public_key(),
            kind: TrustRootKind::TestOnly,
        }
    }

    /// A trust root for an arbitrary key, marked TEST. Unit tests use it to
    /// show that a signature by one key is not accepted under another.
    #[cfg(test)]
    pub(crate) fn test_only_with_key(key: KeyBundle) -> Self {
        Self {
            key,
            kind: TrustRootKind::TestOnly,
        }
    }

    pub(crate) fn kind(&self) -> TrustRootKind {
        self.kind
    }

    /// Whether this trust root may be used for `network`. The TEST key is
    /// refused on mainnet, whatever else is true.
    pub(crate) fn permits(&self, network: Network) -> bool {
        !(self.kind == TrustRootKind::TestOnly && network == Network::Mainnet)
    }

    /// Both signature components over the exact manifest bytes.
    pub(crate) fn verify(&self, manifest: &[u8], signature: &[u8]) -> bool {
        verify_detached(&self.key, manifest, signature)
    }

    pub(crate) fn fingerprint(&self) -> String {
        fingerprint(&self.key)
    }
}

fn production() -> Option<TrustRoot> {
    #[cfg(qubiqoin_production_trust_root)]
    {
        static BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/production.bundle"));
        // A key that does not parse leaves the build without a trust root.
        KeyBundle::from_bytes(BUNDLE).ok().map(|key| TrustRoot {
            key,
            kind: TrustRootKind::Production,
        })
    }
    #[cfg(not(qubiqoin_production_trust_root))]
    {
        None
    }
}

/// The trust root compiled into this build, if any.
pub(crate) fn built_in() -> Option<TrustRoot> {
    #[cfg(feature = "test-trust-root")]
    {
        // The feature replaces the production key; it never adds to it.
        let _ = production;
        Some(TrustRoot::test_only())
    }
    #[cfg(not(feature = "test-trust-root"))]
    {
        production()
    }
}

/// Which release key this build trusts.
pub fn trust_root_kind() -> TrustRootKind {
    built_in().map_or(TrustRootKind::None, |t| t.kind())
}

/// Whether this build can accept any update at all. False when no release key
/// is compiled in.
pub fn updates_available() -> bool {
    built_in().is_some()
}

/// Whether this build can accept an update for `network`. False without a
/// release key, and false on mainnet for a build that carries the TEST key.
pub fn updates_available_on(network: Network) -> bool {
    built_in().is_some_and(|t| t.permits(network))
}

/// Fingerprint of the compiled-in release key, for display next to the
/// fingerprint the project publishes.
pub fn trust_root_fingerprint() -> Option<String> {
    built_in().map(|t| t.fingerprint())
}

/// The public fingerprint of a release key: SHA3-256 of the 2657-byte key
/// bundle, in lower-case hexadecimal.
pub fn fingerprint(key: &KeyBundle) -> String {
    hex::encode(crate::digest::sha3_256(&key.to_bytes()))
}

/// Verifies a detached release signature (`ml_sig || slh_sig`,
/// [`pqdual::RELEASE_SIG_LEN`] bytes) over `message` with an explicit key.
/// True only if the ML-DSA-87 **and** the SLH-DSA-SHAKE-256s component both
/// verify. This is a tool for `qubiqoin-release` and for tests; the updater
/// itself only ever uses the compiled-in key.
pub fn verify_detached(key: &KeyBundle, message: &[u8], signature: &[u8]) -> bool {
    signature.len() == pqdual::RELEASE_SIG_LEN && pqdual::verify_release(key, message, signature)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyFileError {
    #[error("public key file is not hexadecimal")]
    Hex,
    #[error("public key file is not a release key bundle")]
    Bundle,
}

/// Decodes the text of a public key file: the hexadecimal key bundle, with
/// surrounding whitespace and a byte-order mark ignored.
pub fn parse_public_key_text(text: &str) -> Result<KeyBundle, KeyFileError> {
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    let bytes = hex::decode(text).map_err(|_| KeyFileError::Hex)?;
    KeyBundle::from_bytes(&bytes).map_err(|_| KeyFileError::Bundle)
}

/// The text of a public key file for `key`.
pub fn public_key_text(key: &KeyBundle) -> String {
    let mut text = hex::encode(key.to_bytes());
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit;

    #[test]
    fn the_build_matches_the_key_file() {
        // If this fails after the production key was added, the build script
        // output is stale: run `cargo clean -p qubiqoin-update`.
        let key_file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../release-keys/production.pub");
        let embedded = production().is_some();
        assert_eq!(
            embedded,
            key_file.is_file(),
            "production key embedded: {embedded}, key file present: {}",
            key_file.is_file()
        );
        if let Some(root) = production() {
            assert_eq!(root.kind(), TrustRootKind::Production);
            assert!(root.permits(Network::Mainnet));
            let text = std::fs::read_to_string(&key_file).unwrap();
            assert_eq!(
                root.fingerprint(),
                fingerprint(&parse_public_key_text(&text).unwrap())
            );
            // The production key is never one of the public test keys.
            assert_ne!(
                root.fingerprint(),
                fingerprint(&testkit::test_only_public_key())
            );
        }
    }

    #[test]
    fn built_in_trust_root_follows_the_feature() {
        if cfg!(feature = "test-trust-root") {
            assert_eq!(trust_root_kind(), TrustRootKind::TestOnly);
            assert!(updates_available());
            assert!(!updates_available_on(Network::Mainnet));
            assert!(updates_available_on(Network::Testnet));
            assert!(updates_available_on(Network::Devnet));
            assert_eq!(
                trust_root_fingerprint().unwrap(),
                fingerprint(&testkit::test_only_public_key())
            );
        } else {
            assert_ne!(trust_root_kind(), TrustRootKind::TestOnly);
            assert_eq!(updates_available(), production().is_some());
            assert_eq!(trust_root_fingerprint().is_some(), production().is_some());
        }
    }

    #[test]
    fn the_test_key_is_refused_on_mainnet() {
        let root = TrustRoot::test_only();
        assert_eq!(root.kind(), TrustRootKind::TestOnly);
        assert!(!root.permits(Network::Mainnet));
        assert!(root.permits(Network::Testnet));
        assert!(root.permits(Network::Devnet));
    }

    #[test]
    fn public_key_text_round_trips() {
        let key = testkit::test_only_public_key();
        let text = public_key_text(&key);
        assert_eq!(text.len(), 2 * pqdual::KEY_BUNDLE_LEN + 1);
        assert_eq!(parse_public_key_text(&text).unwrap(), key);
        // Windows tools add a byte-order mark and CRLF.
        let windows = format!("\u{feff}{}\r\n", text.trim());
        assert_eq!(parse_public_key_text(&windows).unwrap(), key);
        assert_eq!(parse_public_key_text("xyz"), Err(KeyFileError::Hex));
        assert_eq!(parse_public_key_text(""), Err(KeyFileError::Bundle));
        assert_eq!(parse_public_key_text("00ff"), Err(KeyFileError::Bundle));
        let mut wrong_profile = hex::decode(text.trim()).unwrap();
        wrong_profile[0] = 2;
        assert_eq!(
            parse_public_key_text(&hex::encode(wrong_profile)),
            Err(KeyFileError::Bundle)
        );
        assert_eq!(fingerprint(&key).len(), 64);
        assert_eq!(
            fingerprint(&key),
            hex::encode(crate::digest::sha3_256(&key.to_bytes()))
        );
    }
}
