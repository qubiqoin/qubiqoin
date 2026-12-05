// Derived from Genoryn Krypton (apps/krypton-wallet/src/update.rs, `RELEASE_KEY_HEX` and `signed_sums`); see NOTICE.

//! The trust root: the keys this build accepts.
//!
//! There is no function, parameter, environment variable or configuration
//! file through which a caller can hand the updater a different key. The keys
//! are whatever was compiled in:
//!
//! * the production keys, if `release-keys/production.pub` existed at the
//!   repository root when this crate was built: the **release key**, which
//!   signs manifests; `release-keys/root.pub`, the **root key**, whose only
//!   use is to replace or revoke the release key ([`crate::rotation`]); and,
//!   after a rotation, `release-keys/rotation.record` with its signature,
//!   which proves the epoch of the release key in the build;
//! * nothing otherwise: [`updates_available`] is false and every check
//!   returns [`crate::UpdateError::NoTrustRoot`];
//! * with the `test-trust-root` feature, the public TEST keys of
//!   [`crate::testkit`] instead of either. A test trust root refuses mainnet.

use crate::manifest::Network;
use crate::rotation::{KeyAction, KeyRecord};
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

/// The compiled-in keys together with what they may be used for.
#[derive(Clone, Debug)]
pub(crate) struct TrustRoot {
    /// The release key: verifies manifests.
    key: KeyBundle,
    /// The epoch of `key`: 0, or the epoch of the key record that introduced
    /// it. Key records at or below this epoch are ignored.
    epoch: u64,
    /// The root key: verifies key records. Without one, no key record is
    /// ever accepted and none is asked for.
    root: Option<KeyBundle>,
    kind: TrustRootKind,
}

impl TrustRoot {
    /// The TEST trust root. Exists only in test builds.
    #[cfg(any(test, feature = "test-trust-root"))]
    pub(crate) fn test_only() -> Self {
        Self {
            key: crate::testkit::test_only_public_key(),
            epoch: 0,
            root: Some(crate::testkit::test_only_root_public_key()),
            kind: TrustRootKind::TestOnly,
        }
    }

    /// A trust root for arbitrary keys, marked TEST. Unit tests use it to
    /// show that a signature by one key is not accepted under another, and to
    /// stand for a later build whose compiled-in key has a higher epoch.
    #[cfg(test)]
    pub(crate) fn test_only_with(key: KeyBundle, epoch: u64, root: Option<KeyBundle>) -> Self {
        Self {
            key,
            epoch,
            root,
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

    /// The compiled-in release key.
    pub(crate) fn release_key(&self) -> &KeyBundle {
        &self.key
    }

    /// The epoch of the compiled-in release key.
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The root key, if the build has one.
    pub(crate) fn root_key(&self) -> Option<&KeyBundle> {
        self.root.as_ref()
    }

    pub(crate) fn fingerprint(&self) -> String {
        fingerprint(&self.key)
    }
}

/// Puts a production trust root together from the files the build script
/// embedded. `None` whenever anything about them is not exactly right: a
/// build never trusts half of what it was given.
///
/// * `bundle`: the release key bundle;
/// * `root`: the root key bundle, or empty;
/// * `record`, `signature`: the newest key record and the root key's
///   signature over it, or both empty. A record must be a replacement that
///   names exactly `bundle`, and its signature must verify under `root`.
#[cfg_attr(not(any(test, qubiqoin_production_trust_root)), allow(dead_code))]
fn assemble(bundle: &[u8], root: &[u8], record: &[u8], signature: &[u8]) -> Option<TrustRoot> {
    let key = KeyBundle::from_bytes(bundle).ok()?;
    let root = match root {
        [] => None,
        bytes => Some(KeyBundle::from_bytes(bytes).ok()?),
    };
    // One key must never hold both roles: stealing it would defeat rotation.
    if root.as_ref() == Some(&key) {
        return None;
    }
    let epoch = match (record, signature) {
        ([], []) => 0,
        (record, signature) => {
            if !verify_detached(root.as_ref()?, record, signature) {
                return None;
            }
            let record = KeyRecord::parse(record).ok()?;
            match &record.action {
                KeyAction::Replace(named) if *named == key => record.epoch,
                _ => return None,
            }
        }
    };
    Some(TrustRoot {
        key,
        epoch,
        root,
        kind: TrustRootKind::Production,
    })
}

fn production() -> Option<TrustRoot> {
    #[cfg(qubiqoin_production_trust_root)]
    {
        static BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/production.bundle"));
        static ROOT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/root.bundle"));
        static RECORD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rotation.record"));
        static SIGNATURE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rotation.record.sig"));
        // Verifying the embedded key record costs two signature checks; once
        // per process is enough.
        static ROOT_OF_TRUST: std::sync::OnceLock<Option<TrustRoot>> = std::sync::OnceLock::new();
        ROOT_OF_TRUST
            .get_or_init(|| assemble(BUNDLE, ROOT, RECORD, SIGNATURE))
            .clone()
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
        // The feature replaces the production keys; it never adds to them.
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

/// Fingerprint of the compiled-in root key, for display next to the
/// fingerprint the project publishes. `None` when the build has no root key:
/// such a build can never follow a key rotation.
pub fn root_key_fingerprint() -> Option<String> {
    built_in().and_then(|t| t.root_key().map(fingerprint))
}

/// The epoch of the compiled-in release key: 0 for the first release key,
/// otherwise the epoch of the key record that introduced it.
pub fn trust_root_epoch() -> Option<u64> {
    built_in().map(|t| t.epoch())
}

/// The public fingerprint of a release key or root key: SHA3-256 of the
/// 2657-byte key bundle, in lower-case hexadecimal.
pub fn fingerprint(key: &KeyBundle) -> String {
    hex::encode(crate::digest::sha3_256(&key.to_bytes()))
}

/// Verifies a detached PQ-DUAL signature (`ml_sig || slh_sig`,
/// [`pqdual::RELEASE_SIG_LEN`] bytes) over `message` with an explicit key.
/// True only if the ML-DSA-87 **and** the SLH-DSA-SHAKE-256s component both
/// verify. This is a tool for `qubiqoin-release` and for tests; the updater
/// itself only ever uses the compiled-in keys and keys the compiled-in root
/// key has signed.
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

    fn repository_file(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../release-keys")
            .join(name)
    }

    #[test]
    fn the_build_matches_the_key_file() {
        // If this fails after a key file was added or changed, the build
        // script output is stale: run `cargo clean -p qubiqoin-update`.
        let key_file = repository_file("production.pub");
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
            // The production keys are never the public test keys.
            let test_keys = [
                fingerprint(&testkit::test_only_public_key()),
                fingerprint(&testkit::test_only_other_public_key()),
                fingerprint(&testkit::test_only_root_public_key()),
            ];
            assert!(!test_keys.contains(&root.fingerprint()));
            // The root key and the rotation record follow their files too.
            let root_file = repository_file("root.pub");
            assert_eq!(root.root_key().is_some(), root_file.is_file());
            if let Some(root_key) = root.root_key() {
                let text = std::fs::read_to_string(&root_file).unwrap();
                assert_eq!(
                    fingerprint(root_key),
                    fingerprint(&parse_public_key_text(&text).unwrap())
                );
                assert!(!test_keys.contains(&fingerprint(root_key)));
                assert_ne!(fingerprint(root_key), root.fingerprint());
            }
            assert_eq!(
                root.epoch() > 0,
                repository_file("rotation.record").is_file()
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
            assert_eq!(
                root_key_fingerprint().unwrap(),
                fingerprint(&testkit::test_only_root_public_key())
            );
            assert_eq!(trust_root_epoch(), Some(0));
        } else {
            assert_ne!(trust_root_kind(), TrustRootKind::TestOnly);
            assert_eq!(updates_available(), production().is_some());
            assert_eq!(trust_root_fingerprint().is_some(), production().is_some());
            assert_eq!(trust_root_epoch().is_some(), production().is_some());
        }
    }

    #[test]
    fn the_test_key_is_refused_on_mainnet() {
        let root = TrustRoot::test_only();
        assert_eq!(root.kind(), TrustRootKind::TestOnly);
        assert!(!root.permits(Network::Mainnet));
        assert!(root.permits(Network::Testnet));
        assert!(root.permits(Network::Devnet));
        assert_ne!(
            fingerprint(root.release_key()),
            fingerprint(root.root_key().unwrap())
        );
    }

    /// What a production build does with the files of `release-keys/`,
    /// shown with the public TEST keys standing in for them.
    #[test]
    fn a_production_trust_root_is_all_or_nothing() {
        let release = testkit::test_only_public_key().to_bytes();
        let next = testkit::test_only_other_public_key();
        let root = testkit::test_only_root_public_key().to_bytes();

        // Release key alone: epoch 0, no rotation possible.
        let alone = assemble(&release, &[], &[], &[]).unwrap();
        assert_eq!(alone.kind(), TrustRootKind::Production);
        assert_eq!((alone.epoch(), alone.root_key().is_some()), (0, false));
        assert!(alone.permits(Network::Mainnet));
        // With the root key.
        let both = assemble(&release, &root, &[], &[]).unwrap();
        assert_eq!((both.epoch(), both.root_key().is_some()), (0, true));
        // The same key in both roles, or a damaged key: nothing.
        assert!(assemble(&release, &release, &[], &[]).is_none());
        assert!(assemble(&release[1..], &root, &[], &[]).is_none());
        assert!(assemble(&release, &root[1..], &[], &[]).is_none());
        assert!(assemble(&[], &root, &[], &[]).is_none());

        // After a rotation the build carries the next key and the record
        // that introduced it.
        let record = KeyRecord {
            epoch: 4,
            created: 1_800_000_000,
            action: KeyAction::Replace(next.clone()),
        }
        .encode()
        .unwrap();
        let signature = testkit::sign_key_record_with_test_only_root_key(&record);
        let rotated = assemble(&next.to_bytes(), &root, &record, &signature).unwrap();
        assert_eq!(rotated.epoch(), 4);
        assert_eq!(rotated.release_key(), &next);
        // The record names another key than the one in the build.
        assert!(assemble(&release, &root, &record, &signature).is_none());
        // No root key to check it with, a missing or damaged signature, a
        // signature by the release key, a changed record.
        assert!(assemble(&next.to_bytes(), &[], &record, &signature).is_none());
        assert!(assemble(&next.to_bytes(), &root, &record, &[]).is_none());
        assert!(assemble(&next.to_bytes(), &root, &[], &signature).is_none());
        let mut damaged = signature.clone();
        damaged[100] ^= 1;
        assert!(assemble(&next.to_bytes(), &root, &record, &damaged).is_none());
        let by_release_key = testkit::sign_with_test_only_key(&record);
        assert!(assemble(&next.to_bytes(), &root, &record, &by_release_key).is_none());
        let mut changed = record.clone();
        changed[19] = 5;
        assert!(assemble(&next.to_bytes(), &root, &changed, &signature).is_none());
        // A revocation cannot be compiled in as the state of a release key.
        let revoke = KeyRecord {
            epoch: 5,
            created: 1_800_000_000,
            action: KeyAction::Revoke,
        }
        .encode()
        .unwrap();
        let revoke_signature = testkit::sign_key_record_with_test_only_root_key(&revoke);
        assert!(assemble(&next.to_bytes(), &root, &revoke, &revoke_signature).is_none());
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
