//! Inclusion proofs for the Merkle tree of specification section 8.5.
//!
//! The tree, as `qubiqoin-core` builds it for `tx_root` and `witness_root`:
//!
//! * no leaves: `H(T + "/empty", "")`;
//! * otherwise pairs are combined left to right with `HP(T + "/node", l, r)`;
//!   an unpaired last node is **promoted unchanged, never duplicated**; this
//!   repeats until one node `r` is left; `root = HP(T, r, u64(leaf count))`.
//!
//! `T = "Qubiqoin/txroot"` over `txid`s gives `tx_root`; the same
//! construction with `T = "Qubiqoin/witnessroot"` over `wtxid`s gives
//! `witness_root`.
//!
//! A proof is the leaf count, the leaf index and the sibling hashes from the
//! leaf upwards. Because the root commits to the leaf count, the count and
//! the index fix the shape of the path completely: which levels have a
//! sibling (a promoted node has none) and on which side it sits. A proof
//! with a sibling too many or too few, or for an index outside the tree, is
//! rejected by its shape before any hash is compared, and an inner node can
//! not be passed off as a leaf (its path would be shorter than the shape
//! requires).
//!
//! This module has no upstream counterpart: upstream's shielded blocks
//! committed to outputs with a digest over the whole list.

use crate::error::{LightError, Result};
use qubiqoin_core::Hash32;
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};

/// Which of the two trees of a block a proof is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tree {
    /// `tx_root`: leaves are `txid`s.
    Transactions,
    /// `witness_root`: leaves are `wtxid`s.
    Witnesses,
}

impl Tree {
    /// (root tag, empty tag, node tag).
    fn tags(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Transactions => (
                domains::TX_ROOT,
                domains::TX_ROOT_EMPTY,
                domains::TX_ROOT_NODE,
            ),
            Self::Witnesses => (
                domains::WITNESS_ROOT,
                domains::WITNESS_ROOT_EMPTY,
                domains::WITNESS_ROOT_NODE,
            ),
        }
    }
}

/// The most leaves a tree of a valid block can have: a block is at most
/// 4 MiB and every transaction in it takes at least
/// `4 + MIN_TX_LEN` bytes. A proof that claims more is refused unread.
pub const MAX_LEAVES: u64 =
    (qubiqoin_core::params::MAX_BLOCK_BYTES / (4 + qubiqoin_core::tx::MIN_TX_LEN)) as u64;

/// The most siblings a proof can carry (a tree of [`MAX_LEAVES`] leaves is
/// less than 2^17 wide).
pub const MAX_SIBLINGS: usize = 17;

fn node(tree: Tree, l: &Hash32, r: &Hash32) -> Hash32 {
    tagged_parts(tree.tags().2, &[l, r])
}

fn finish(tree: Tree, top: &Hash32, leaves: u64) -> Hash32 {
    tagged_parts(tree.tags().0, &[top, &leaves.to_le_bytes()])
}

/// The root over `leaves`. Equal to `tx_root_from_ids` (and
/// `witness_root_from_ids`) of `qubiqoin-core`; the tests compare them.
pub fn root(tree: Tree, leaves: &[Hash32]) -> Hash32 {
    if leaves.is_empty() {
        return tagged(tree.tags().1, &[]);
    }
    let mut level: Vec<Hash32> = leaves.to_vec();
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|c| match c {
                [l, r] => node(tree, l, r),
                [single] => *single,
                _ => [0; 32],
            })
            .collect();
    }
    let top = level.first().copied().unwrap_or([0; 32]);
    finish(tree, &top, leaves.len() as u64)
}

/// Proof that one leaf is at one index of a tree with a given leaf count.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InclusionProof {
    /// Number of leaves of the tree (the root commits to it).
    pub leaf_count: u64,
    /// Index of the proven leaf, counted from zero.
    pub index: u64,
    /// Sibling hashes from the leaf level upwards. A level at which the path
    /// node is the unpaired last node has no entry.
    #[serde(with = "hashes_hex")]
    pub siblings: Vec<Hash32>,
}

/// Builds the proof for leaf `index` of the tree over `leaves`.
pub fn prove(tree: Tree, leaves: &[Hash32], index: usize) -> Option<InclusionProof> {
    if index >= leaves.len() {
        return None;
    }
    let mut siblings = Vec::new();
    let mut level: Vec<Hash32> = leaves.to_vec();
    let mut idx = index;
    while level.len() > 1 {
        if let Some(s) = level.get(idx ^ 1) {
            siblings.push(*s);
        }
        level = level
            .chunks(2)
            .map(|c| match c {
                [l, r] => node(tree, l, r),
                [single] => *single,
                _ => [0; 32],
            })
            .collect();
        idx /= 2;
    }
    Some(InclusionProof {
        leaf_count: leaves.len() as u64,
        index: index as u64,
        siblings,
    })
}

impl InclusionProof {
    /// The root this proof gives for `leaf`, or `None` when the proof does
    /// not have the shape its leaf count and index require.
    pub fn root_for(&self, tree: Tree, leaf: &Hash32) -> Option<Hash32> {
        if self.leaf_count == 0
            || self.leaf_count > MAX_LEAVES
            || self.index >= self.leaf_count
            || self.siblings.len() > MAX_SIBLINGS
        {
            return None;
        }
        let mut width = self.leaf_count;
        let mut idx = self.index;
        let mut acc = *leaf;
        let mut siblings = self.siblings.iter();
        while width > 1 {
            // The last node of a level with an odd number of nodes has no
            // sibling: it is promoted unchanged.
            let promoted = width % 2 == 1 && idx == width - 1;
            if !promoted {
                let s = siblings.next()?;
                acc = if idx.is_multiple_of(2) {
                    node(tree, &acc, s)
                } else {
                    node(tree, s, &acc)
                };
            }
            idx /= 2;
            width = width.div_ceil(2);
        }
        if siblings.next().is_some() {
            return None;
        }
        Some(finish(tree, &acc, self.leaf_count))
    }

    /// Whether `leaf` is leaf `self.index` of the tree with root `root`.
    pub fn verify(&self, tree: Tree, root: &Hash32, leaf: &Hash32) -> bool {
        self.root_for(tree, leaf).is_some_and(|r| r == *root)
    }

    /// `u64 leaf_count || u64 index || u8 n || Hash32[n]`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(17 + 32 * self.siblings.len());
        w.u64(self.leaf_count)
            .u64(self.index)
            .u8(self.siblings.len().min(u8::MAX as usize) as u8);
        for s in &self.siblings {
            w.raw(s);
        }
        w.0
    }

    /// Strict decoding: rejects truncation, trailing bytes and more than
    /// [`MAX_SIBLINGS`] siblings.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let bad = |_| LightError::invalid("malformed inclusion proof");
        let mut r = Reader::new(b);
        let leaf_count = r.u64().map_err(bad)?;
        let index = r.u64().map_err(bad)?;
        let n = r.u8().map_err(bad)? as usize;
        if n > MAX_SIBLINGS {
            return Err(LightError::invalid("inclusion proof has too many siblings"));
        }
        let mut siblings = Vec::with_capacity(n);
        for _ in 0..n {
            siblings.push(r.array().map_err(bad)?);
        }
        r.finish().map_err(bad)?;
        Ok(Self {
            leaf_count,
            index,
            siblings,
        })
    }
}

mod hashes_hex {
    use qubiqoin_core::Hash32;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[Hash32], s: S) -> Result<S::Ok, S::Error> {
        let strs: Vec<String> = v.iter().map(hex::encode).collect();
        serde::Serialize::serialize(&strs, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Hash32>, D::Error> {
        let strs = Vec::<String>::deserialize(d)?;
        if strs.len() > super::MAX_SIBLINGS {
            return Err(serde::de::Error::custom("too many siblings"));
        }
        strs.iter()
            .map(|s| {
                hex::decode(s)
                    .ok()
                    .and_then(|b| Hash32::try_from(b.as_slice()).ok())
                    .ok_or_else(|| serde::de::Error::custom("bad hash"))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::types::{tx_root_from_ids, witness_root_from_ids};

    fn leaves(n: usize) -> Vec<Hash32> {
        (0..n)
            .map(|i| tagged("test/leaf", &(i as u64).to_le_bytes()))
            .collect()
    }

    #[test]
    fn roots_equal_the_consensus_roots() {
        for n in 0..=40 {
            let l = leaves(n);
            assert_eq!(root(Tree::Transactions, &l), tx_root_from_ids(&l), "{n}");
            assert_eq!(root(Tree::Witnesses, &l), witness_root_from_ids(&l), "{n}");
        }
    }

    #[test]
    fn every_leaf_of_every_size_proves_against_the_consensus_root() {
        for n in 1..=40usize {
            let l = leaves(n);
            let tx_root = tx_root_from_ids(&l);
            let wit_root = witness_root_from_ids(&l);
            for i in 0..n {
                let p = prove(Tree::Transactions, &l, i).unwrap();
                assert!(p.verify(Tree::Transactions, &tx_root, &l[i]), "{i} of {n}");
                let w = prove(Tree::Witnesses, &l, i).unwrap();
                assert!(w.verify(Tree::Witnesses, &wit_root, &l[i]), "{i} of {n}");
                // The two trees have different roots over the same leaves:
                // a root of one never passes as a root of the other.
                assert!(!p.verify(Tree::Transactions, &wit_root, &l[i]));
                assert!(!w.verify(Tree::Witnesses, &tx_root, &l[i]));
                // Another leaf does not pass with this proof.
                assert!(!p.verify(Tree::Transactions, &tx_root, &[0xee; 32]));
                // Round trips.
                assert_eq!(InclusionProof::from_bytes(&p.to_bytes()).unwrap(), p);
                let json = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<InclusionProof>(&json).unwrap(), p);
            }
            assert!(prove(Tree::Transactions, &l, n).is_none());
        }
        assert!(prove(Tree::Transactions, &[], 0).is_none());
    }

    #[test]
    fn promoted_nodes_have_no_sibling() {
        // Five leaves: the fifth is promoted twice and joins at the top.
        let l = leaves(5);
        let p = prove(Tree::Transactions, &l, 4).unwrap();
        assert_eq!(p.siblings.len(), 1);
        let ab = node(Tree::Transactions, &l[0], &l[1]);
        let cd = node(Tree::Transactions, &l[2], &l[3]);
        assert_eq!(p.siblings[0], node(Tree::Transactions, &ab, &cd));
        // Three leaves: the third is promoted once.
        let l = leaves(3);
        let p = prove(Tree::Transactions, &l, 2).unwrap();
        assert_eq!(p.siblings, vec![node(Tree::Transactions, &l[0], &l[1])]);
        // One leaf: no siblings at all.
        let l = leaves(1);
        let p = prove(Tree::Transactions, &l, 0).unwrap();
        assert!(p.siblings.is_empty());
        assert!(p.verify(Tree::Transactions, &tx_root_from_ids(&l), &l[0]));
    }

    #[test]
    fn forged_proofs_are_rejected() {
        let l = leaves(11);
        let r = tx_root_from_ids(&l);
        let good = prove(Tree::Transactions, &l, 6).unwrap();
        assert!(good.verify(Tree::Transactions, &r, &l[6]));

        // An altered sibling.
        for k in 0..good.siblings.len() {
            let mut p = good.clone();
            p.siblings[k][0] ^= 1;
            assert!(!p.verify(Tree::Transactions, &r, &l[6]), "sibling {k}");
        }
        // Another index, another leaf count.
        for index in [0u64, 5, 7, 10, 11, u64::MAX] {
            let mut p = good.clone();
            p.index = index;
            assert!(!p.verify(Tree::Transactions, &r, &l[6]), "index {index}");
        }
        for count in [0u64, 7, 10, 12, 16, MAX_LEAVES + 1, u64::MAX] {
            let mut p = good.clone();
            p.leaf_count = count;
            assert!(!p.verify(Tree::Transactions, &r, &l[6]), "count {count}");
        }
        // One sibling too many, one too few, none.
        let mut p = good.clone();
        p.siblings.push([7; 32]);
        assert!(!p.verify(Tree::Transactions, &r, &l[6]));
        let mut p = good.clone();
        p.siblings.pop();
        assert!(!p.verify(Tree::Transactions, &r, &l[6]));
        let mut p = good.clone();
        p.siblings.clear();
        assert!(!p.verify(Tree::Transactions, &r, &l[6]));
        // A leaf that is not in the tree, with the proof of one that is.
        assert!(!good.verify(Tree::Transactions, &r, &l[5]));
        // The proof against the root of another tree.
        let other = tx_root_from_ids(&leaves(12));
        assert!(!good.verify(Tree::Transactions, &other, &l[6]));
    }

    /// The classic forgery against trees that do not commit to their shape:
    /// presenting an inner node as a leaf with a shorter path.
    #[test]
    fn an_inner_node_is_not_a_leaf() {
        let l = leaves(8);
        let r = tx_root_from_ids(&l);
        let inner = node(Tree::Transactions, &l[4], &l[5]);
        let full = prove(Tree::Transactions, &l, 4).unwrap();
        // The path of the inner node is the path of leaf 4 without its
        // first sibling.
        for (count, index) in [(8u64, 4u64), (8, 2), (4, 2)] {
            let p = InclusionProof {
                leaf_count: count,
                index,
                siblings: full.siblings[1..].to_vec(),
            };
            assert!(!p.verify(Tree::Transactions, &r, &inner), "{count} {index}");
        }
        // Duplicating the last leaf of an odd tree gives another root.
        let odd = leaves(7);
        let mut dup = odd.clone();
        dup.push(odd[6]);
        assert_ne!(tx_root_from_ids(&odd), tx_root_from_ids(&dup));
        let p = prove(Tree::Transactions, &dup, 7).unwrap();
        assert!(!p.verify(Tree::Transactions, &tx_root_from_ids(&odd), &odd[6]));
    }

    #[test]
    fn malformed_encodings_are_rejected_without_panic() {
        let l = leaves(9);
        let good = prove(Tree::Transactions, &l, 3).unwrap().to_bytes();
        for cut in 0..good.len() {
            assert!(InclusionProof::from_bytes(&good[..cut]).is_err(), "{cut}");
        }
        let mut long = good.clone();
        long.push(0);
        assert!(InclusionProof::from_bytes(&long).is_err());
        // A sibling count the input does not hold, and one above the bound.
        let mut b = good.clone();
        b[16] = 200;
        assert!(InclusionProof::from_bytes(&b).is_err());
        let mut b = vec![0u8; 17 + 32 * 18];
        b[16] = 18;
        assert!(InclusionProof::from_bytes(&b).is_err());
        assert!(
            serde_json::from_str::<InclusionProof>(
                r#"{"leaf_count":1,"index":0,"siblings":["zz"]}"#
            )
            .is_err()
        );
        let many: Vec<String> = (0..18).map(|_| "00".repeat(32)).collect();
        let json = format!(
            r#"{{"leaf_count":1,"index":0,"siblings":{}}}"#,
            serde_json::to_string(&many).unwrap()
        );
        assert!(serde_json::from_str::<InclusionProof>(&json).is_err());
        // Extreme shapes never panic.
        for leaf_count in [0u64, 1, 2, 3, MAX_LEAVES, MAX_LEAVES + 1, u64::MAX] {
            for index in [0u64, 1, 2, MAX_LEAVES - 1, u64::MAX] {
                for n in [0usize, 1, 16, 17, 18, 64] {
                    let p = InclusionProof {
                        leaf_count,
                        index,
                        siblings: vec![[9; 32]; n],
                    };
                    let _ = p.root_for(Tree::Transactions, &[1; 32]);
                }
            }
        }
    }
}
