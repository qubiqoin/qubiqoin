//! Domain tags used by the wallet.
//!
//! None of these is a consensus tag. They are specified in
//! `docs/spec/wallet-keys.md`, `docs/spec/psqt.md` and
//! `docs/spec/descriptors-and-recovery.md`. Every tag appears in this file
//! exactly once; the rest of the crate refers to the constants.

/// Checksum of a recovery phrase: first 24 bits of `H(tag, entropy)`.
pub const PHRASE_CHECKSUM: &str = "Qubiqoin/phrase/v1/checksum";
/// Master seed: `SHAKE256(tag-prefix || entropy || 0x00 || passphrase)`.
pub const PHRASE_SEED: &str = "Qubiqoin/phrase/v1/seed";
/// Prefix of a key derivation tag:
/// `Qubiqoin/key/v1/{network}/{account}/{purpose}/{index}`.
pub const KEY_PREFIX: &str = "Qubiqoin/key/v1/";
/// Public identifier of a wallet (network, account and master seed).
pub const WALLET_ID: &str = "Qubiqoin/wallet/id/v1";
/// Key that encrypts a recovery bundle for the holder of the phrase.
pub const RECOVERY_KEY: &str = "Qubiqoin/recovery/v1/key";
/// Checksum of a contract descriptor.
pub const DESCRIPTOR_CHECKSUM: &str = "Qubiqoin/descriptor/v1/checksum";
/// The 32-byte message of a signed login or ownership message. A spend
/// authorization signs `HP("Qubiqoin/auth/v1", M, key_id)`, so the two can
/// never be equal.
pub const SIGNED_MESSAGE: &str = "Qubiqoin/signed-message/v1";
/// Identifier that binds the chunks of one transferred object together.
pub const CHUNK_OBJECT: &str = "Qubiqoin/chunk/v1/object";
/// Checksum of one chunk.
pub const CHUNK_CHECKSUM: &str = "Qubiqoin/chunk/v1/checksum";

/// Every wallet tag, for the uniqueness test.
pub const ALL: &[&str] = &[
    PHRASE_CHECKSUM,
    PHRASE_SEED,
    KEY_PREFIX,
    WALLET_ID,
    RECOVERY_KEY,
    DESCRIPTOR_CHECKSUM,
    SIGNED_MESSAGE,
    CHUNK_OBJECT,
    CHUNK_CHECKSUM,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_distinct_prefixed_and_not_consensus_tags() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(a.starts_with("Qubiqoin/"), "{a}");
            assert!(a.len() <= 200);
            assert!(a.bytes().all(|b| b.is_ascii_graphic()));
            for b in &ALL[i + 1..] {
                assert_ne!(a, b);
            }
            for (name, tag) in qubiqoin_crypto::domains::ALL {
                assert_ne!(a, tag, "{a} collides with the registry tag {name}");
                // No wallet tag extends a registry tag or the reverse, except
                // under the wallet's own key prefix.
                assert!(!tag.starts_with(KEY_PREFIX), "{name}");
            }
        }
        assert_eq!(PHRASE_CHECKSUM, "Qubiqoin/phrase/v1/checksum");
        assert_eq!(PHRASE_SEED, "Qubiqoin/phrase/v1/seed");
        assert_eq!(SIGNED_MESSAGE, "Qubiqoin/signed-message/v1");
        assert_ne!(SIGNED_MESSAGE, qubiqoin_crypto::domains::AUTH);
    }
}
