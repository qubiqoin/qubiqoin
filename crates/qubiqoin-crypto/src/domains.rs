//! Registry of every QUBIQOIN domain tag.
//!
//! A domain tag is the ASCII string that separates one use of a hash or a
//! signature from every other use. Tags used by consensus are defined in
//! `docs/spec/consensus-v1.md`; each constant below names the section that
//! defines it. Code must take tags from this module instead of repeating the
//! string, so that a tag exists in exactly one place.
//!
//! Rules, enforced by the tests in this module:
//!
//! * every tag starts with `Qubiqoin/`;
//! * no two tags are equal;
//! * every `Qubiqoin/...` string that appears in the specification is listed.
//!
//! The one deliberate exception to the first rule is the KryptoHash epoch
//! seed tag `KryptoHash/v1/epoch-seed` (section 8.3). It is kept exactly as
//! upstream so the mining algorithm stays bit-identical, and it lives in the
//! `qubiqoin-pow` crate, not here. The internal domain strings of ML-DSA,
//! SLH-DSA, ML-KEM and SHA-3 are part of those standards and are not project
//! tags.

macro_rules! domain_tags {
    ($( $(#[$meta:meta])* $name:ident = $value:literal; )*) => {
        $( $(#[$meta])* pub const $name: &str = $value; )*

        /// Every tag of this registry as `(constant name, tag)`, in
        /// declaration order.
        pub const ALL: &[(&str, &str)] = &[ $( (stringify!($name), $name), )* ];
    };
}

domain_tags! {
    // ---- Consensus tags (docs/spec/consensus-v1.md) ----

    /// Section 2: `DOMAIN = HP(tag, chain_id, genesis_hash)`, binds signatures
    /// to one network and one genesis.
    NETWORK_DOMAIN = "Qubiqoin/domain/v1";

    /// Section 3.1: `key_id = H(tag, KeyBundle)`.
    KEY_BUNDLE = "Qubiqoin/keybundle/v1";

    /// Section 3.2: ML-DSA-87 context string of a PQ-DUAL-v1 participant
    /// authorization.
    PQDUAL_CTX_ML_DSA = "Qubiqoin/pqdual-v1/ml-dsa-87";

    /// Section 3.2: SLH-DSA-SHAKE-256s context string of a PQ-DUAL-v1
    /// participant authorization.
    PQDUAL_CTX_SLH_DSA = "Qubiqoin/pqdual-v1/slh-dsa-shake-256s";

    /// Section 4: `commitment = H(tag, Policy)`.
    POLICY = "Qubiqoin/policy/v1";

    /// Section 5: `txid = H(tag, Base)`.
    TXID = "Qubiqoin/txid/v1";

    /// Section 5: `wtxid = H(tag, Tx)`.
    WTXID = "Qubiqoin/wtxid/v1";

    /// Section 6.2: hash of all inputs' outpoints (not ANYONECANPAY).
    SIGHASH_PREVOUTS = "Qubiqoin/sighash/prevouts/v1";

    /// Section 6.2: hash of all spent outputs (not ANYONECANPAY).
    SIGHASH_SPENT = "Qubiqoin/sighash/spent/v1";

    /// Section 6.2: hash of all outputs (base flag ALL).
    SIGHASH_OUTPUTS = "Qubiqoin/sighash/outputs/v1";

    /// Section 6.2: hash of the output with the input's index (base flag SINGLE).
    SIGHASH_OUTPUT = "Qubiqoin/sighash/output/v1";

    /// Section 6.2: hash of the one spent output (ANYONECANPAY).
    SIGHASH_SPENT1 = "Qubiqoin/sighash/spent1/v1";

    /// Section 6.2: `M = H(tag, P)`, the signature hash.
    SIGHASH = "Qubiqoin/sighash/v1";

    /// Section 6.3: `A = HP(tag, M, key_id)`, the message both components sign.
    AUTH = "Qubiqoin/auth/v1";

    /// Section 8.1: `pow_hash = H(tag, Header without the final nonce)`.
    HEADER_POW = "Qubiqoin/header/pow";

    /// Section 8.1: `block_hash = H(tag, Header)`.
    BLOCK = "Qubiqoin/block";

    /// Section 8.2: header MMR leaf.
    MMR_LEAF = "Qubiqoin/mmr/leaf";

    /// Section 8.2: header MMR inner node.
    MMR_NODE = "Qubiqoin/mmr/node";

    /// Section 8.2: header MMR peak bagging.
    MMR_BAG = "Qubiqoin/mmr/bag";

    /// Section 8.2: header MMR root.
    MMR_ROOT = "Qubiqoin/mmr/root";

    /// Section 8.5: `tx_root` final hash, `HP(T, r, u64(leaf count))`.
    TX_ROOT = "Qubiqoin/txroot";

    /// Section 8.5: `tx_root` of a block without transactions, `H(T + "/empty", "")`.
    TX_ROOT_EMPTY = "Qubiqoin/txroot/empty";

    /// Section 8.5: `tx_root` inner node, `HP(T + "/node", l, r)`.
    TX_ROOT_NODE = "Qubiqoin/txroot/node";

    /// Section 8.5: `witness_root` final hash, `HP(T, r, u64(leaf count))`.
    WITNESS_ROOT = "Qubiqoin/witnessroot";

    /// Section 8.5: `witness_root` of a block without transactions.
    WITNESS_ROOT_EMPTY = "Qubiqoin/witnessroot/empty";

    /// Section 8.5: `witness_root` inner node.
    WITNESS_ROOT_NODE = "Qubiqoin/witnessroot/node";

    /// Section 8.5: `share_root = H(tag, u32(n_shares) || block_hash(share_0) || ..)`.
    SHARES = "Qubiqoin/shares";

    /// Section 8.5: `payout_digest = H(tag, u32(n) || (owner || value)*)`.
    PAYOUTS = "Qubiqoin/payouts";

    /// Sections 8.5 and 11: `filter_hash = H(tag, filter)`.
    FILTER = "Qubiqoin/filter/v1";

    /// Section 9.3: `commit_hash = HP(tag, name, salt, owner, target, committer)`,
    /// the pre-commitment of a name registration. The tag is the one of the
    /// earlier draft, which hashed three parts (name, salt, owner); a hash
    /// over five parts never equals one over three (decision 0003).
    QID_COMMIT = "Qubiqoin/qid/commit/v1";

    /// Section 10.1: reward outpoint id, `HP(tag, parent_hash, u64(height))`.
    PAYOUT = "Qubiqoin/payout/v1";

    /// Section 11: compact filter element for a name, `H(tag, name)`.
    QID_NAME = "Qubiqoin/qid/name/v1";

    /// Section 11: compact filter SipHash key, first 16 bytes of
    /// `HP(tag, prev, u64(height))`.
    FILTER_KEY = "Qubiqoin/filter/key/v1";

    /// Section 13: `genesis.prev = HP(tag, chain_id, message, anchor, ..)`.
    GENESIS = "Qubiqoin/genesis/v1";

    // ---- Tags that are not consensus ----

    /// Not consensus. Prefix of the SHAKE256 key derivation tag
    /// `Qubiqoin/KDF/{purpose}` used by `kdf::derive`.
    KDF_PREFIX = "Qubiqoin/KDF/";

    /// Not consensus. Shared-secret combiner of the hybrid X25519 +
    /// ML-KEM-1024 KEM (`kem`).
    HYBRID_KEM = "Qubiqoin/HybridKEM/X25519-MLKEM1024/v1";

    /// Not consensus. Short fingerprint shown when a hybrid KEM public key is
    /// formatted for debugging.
    HYBRID_KEM_FINGERPRINT = "Qubiqoin/HybridKEM/fingerprint/v1";

    /// Not consensus. ML-DSA-87 context string of a release signature
    /// (`pqdual::sign_release`).
    RELEASE_CTX_ML_DSA = "Qubiqoin/release/v1/ml-dsa-87";

    /// Not consensus. SLH-DSA-SHAKE-256s context string of a release signature
    /// (`pqdual::sign_release`).
    RELEASE_CTX_SLH_DSA = "Qubiqoin/release/v1/slh-dsa-shake-256s";

    /// Not consensus. ML-DSA-87 context string of a peer identity signature
    /// (`pqdual::NodeIdentityKey`). Never accepted as a spend or release
    /// authorization.
    NODE_ID_CTX = "Qubiqoin/node-id/v1";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const SPEC: &str = include_str!("../../../docs/spec/consensus-v1.md");
    const PREFIX: &str = "Qubiqoin/";

    #[test]
    fn tags_are_unique_and_prefixed() {
        let mut seen = BTreeSet::new();
        for (name, tag) in ALL {
            assert!(tag.starts_with(PREFIX), "{name} = {tag:?} lacks the prefix");
            assert!(tag.len() > PREFIX.len(), "{name} is only the prefix");
            assert!(
                tag.bytes().all(|b| b.is_ascii_graphic()),
                "{name} = {tag:?} is not printable ASCII"
            );
            // FIPS 204 / FIPS 205 context strings are at most 255 bytes, and
            // the tagged hashes encode the tag length as a u16.
            assert!(tag.len() <= 255, "{name} is too long");
            assert!(seen.insert(*tag), "{name} = {tag:?} is a duplicate");
        }
        assert_eq!(seen.len(), ALL.len());
        let names: BTreeSet<_> = ALL.iter().map(|(n, _)| *n).collect();
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn kryptohash_tag_is_not_in_this_registry() {
        assert!(ALL.iter().all(|(_, t)| !t.contains("KryptoHash")));
        // The specification does define it; it belongs to qubiqoin-pow.
        assert!(SPEC.contains("\"KryptoHash/v1/epoch-seed\""));
    }

    /// Every maximal run of tag characters that starts with `Qubiqoin/` in the
    /// specification text.
    fn tags_in_spec() -> BTreeSet<&'static str> {
        let mut out = BTreeSet::new();
        let mut rest = SPEC;
        while let Some(at) = rest.find(PREFIX) {
            let s = &rest[at..];
            let end = s
                .find(|c: char| !(c.is_ascii_alphanumeric() || "/-_".contains(c)))
                .unwrap_or(s.len());
            out.insert(&s[..end]);
            rest = &s[end..];
        }
        out
    }

    #[test]
    fn every_tag_in_the_specification_is_registered() {
        let registered: BTreeSet<&str> = ALL.iter().map(|(_, t)| *t).collect();
        let in_spec = tags_in_spec();
        assert!(in_spec.len() >= 27, "specification scan found too little");
        for tag in &in_spec {
            assert!(
                registered.contains(tag),
                "{tag:?} is in the specification but not in the registry"
            );
        }
        // The header MMR tags are written out in full in section 8.2.1.
        for tag in [MMR_LEAF, MMR_NODE, MMR_BAG, MMR_ROOT] {
            assert!(in_spec.contains(tag), "{tag:?} is missing from the spec");
        }
        // Tags the specification writes in a composed form
        // (`T + "/empty"`, `T + "/node"`).
        for tag in [
            TX_ROOT_EMPTY,
            TX_ROOT_NODE,
            WITNESS_ROOT_EMPTY,
            WITNESS_ROOT_NODE,
        ] {
            assert!(!in_spec.contains(tag), "{tag:?} is no longer composed");
        }
        assert!(SPEC.contains("`H(T + \"/empty\", \"\")`"));
        assert!(SPEC.contains("`HP(T + \"/node\", l, r)`"));
    }

    #[test]
    fn consensus_tags_have_the_specified_values() {
        // Spot checks against the literal text of the specification.
        for (tag, context) in [
            (
                KEY_BUNDLE,
                "key_id    = H(\"Qubiqoin/keybundle/v1\", KeyBundle)",
            ),
            (PQDUAL_CTX_ML_DSA, "ctx = \"Qubiqoin/pqdual-v1/ml-dsa-87\")"),
            (
                PQDUAL_CTX_SLH_DSA,
                "ctx = \"Qubiqoin/pqdual-v1/slh-dsa-shake-256s\")",
            ),
            (AUTH, "A = HP(\"Qubiqoin/auth/v1\", M, key_id)"),
            (SIGHASH, "M = H(\"Qubiqoin/sighash/v1\", P)"),
            (BLOCK, "block_hash = H(\"Qubiqoin/block\", Header)"),
        ] {
            assert!(context.contains(tag));
            assert!(SPEC.contains(context), "specification lacks {context:?}");
        }
    }
}
