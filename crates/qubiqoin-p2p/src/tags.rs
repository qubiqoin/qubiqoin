//! Domain tags used by the peer-to-peer layer.
//!
//! None of these is a consensus tag. They are listed in `docs/spec/p2p.md`
//! and `docs/spec/node-records-and-network-map.md`. Every tag appears in this
//! file exactly once; the rest of the crate refers to the constants.

/// Session key derivation over both shared secrets and the transcript.
pub const KDF: &str = "Qubiqoin/p2p/X25519-MLKEM768/v2";
/// Initiator-to-responder frame key.
pub const KEY_I2R: &str = "Qubiqoin/p2p/i2r/v2";
/// Responder-to-initiator frame key.
pub const KEY_R2I: &str = "Qubiqoin/p2p/r2i/v2";
/// Public identifier of a session (not a key).
pub const SESSION_ID: &str = "Qubiqoin/p2p/session-id/v2";
/// Deterministic rekeying of one direction.
pub const REKEY: &str = "Qubiqoin/p2p/rekey/v1";
/// `node_id = H(NODE_ID, ML-DSA-87 public key)`. The same string is the
/// ML-DSA-87 context of node identity signatures (`qubiqoin-crypto`).
pub const NODE_ID: &str = qubiqoin_crypto::domains::NODE_ID_CTX;
/// Message signed by a node record.
pub const NODE_RECORD: &str = "Qubiqoin/node-record/v1";
/// Checksum of the peer book file.
pub const PEER_BOOK: &str = "Qubiqoin/p2p/peerbook/v1";
/// Checksum of the node identity key file.
pub const NODE_KEY_FILE: &str = "Qubiqoin/p2p/node-key-file/v1";
/// Name of a node in network-map observations.
pub const MAP_NODE: &str = "Qubiqoin/netmap/node/v1";
/// Name of a connected peer in the public peer list (keyed per process).
pub const MAP_PEER: &str = "Qubiqoin/netmap/peer/v1";
/// Identifier of a name-market payload for duplicate suppression.
pub const NAME_MARKET_ID: &str = "Qubiqoin/p2p/name-market-id/v1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_distinct_and_prefixed() {
        let all = [
            KDF,
            KEY_I2R,
            KEY_R2I,
            SESSION_ID,
            REKEY,
            NODE_ID,
            NODE_RECORD,
            PEER_BOOK,
            NODE_KEY_FILE,
            MAP_NODE,
            MAP_PEER,
            NAME_MARKET_ID,
        ];
        for (i, a) in all.iter().enumerate() {
            assert!(a.starts_with("Qubiqoin/"), "{a}");
            assert!(a.len() <= 255);
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(KDF, "Qubiqoin/p2p/X25519-MLKEM768/v2");
        assert_eq!(REKEY, "Qubiqoin/p2p/rekey/v1");
        assert_eq!(NODE_ID, "Qubiqoin/node-id/v1");
    }
}
