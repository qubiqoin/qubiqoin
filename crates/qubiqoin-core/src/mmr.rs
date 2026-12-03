// Derived from Genoryn Krypton (krypton-core/src/mmr.rs); see NOTICE.

//! Work-weighted Merkle Mountain Range over all block hashes.
//!
//! Every header commits to the MMR of all previous blocks, so a light client can
//! check any historical header against the tip with a logarithmic proof
//! (FlyClient-style sampling), however long the chain becomes.
//!
//! Unchanged from upstream apart from the tags (specification section 8.2).
//! Position arithmetic uses wrapping operations where upstream relied on
//! release-mode wrapping, so a proof that claims 2^63 or more leaves (which no
//! chain can have) is rejected without a panic in any build profile.

use crate::Hash32;
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged_parts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MmrNode {
    pub hash: Hash32,
    pub work: u128,
}

impl MmrNode {
    pub fn leaf(block_hash: &Hash32, difficulty: u128) -> Self {
        Self {
            hash: tagged_parts(domains::MMR_LEAF, &[block_hash, &difficulty.to_le_bytes()]),
            work: difficulty,
        }
    }
    pub fn parent(l: &Self, r: &Self) -> Self {
        let work = l.work.saturating_add(r.work);
        Self {
            hash: tagged_parts(domains::MMR_NODE, &[&l.hash, &r.hash, &work.to_le_bytes()]),
            work,
        }
    }
    pub fn to_bytes(&self) -> [u8; 48] {
        let mut b = [0u8; 48];
        b[..32].copy_from_slice(&self.hash);
        b[32..].copy_from_slice(&self.work.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() != 48 {
            return None;
        }
        Some(Self {
            hash: b.get(..32)?.try_into().ok()?,
            work: u128::from_le_bytes(b.get(32..48)?.try_into().ok()?),
        })
    }
}

pub trait MmrStore {
    fn mmr_get(&self, pos: u64) -> Option<MmrNode>;
}

pub fn node_count(leaves: u64) -> u64 {
    leaves
        .wrapping_mul(2)
        .wrapping_sub(leaves.count_ones() as u64)
}

pub fn leaf_pos(leaf: u64) -> u64 {
    leaf.wrapping_mul(2).wrapping_sub(leaf.count_ones() as u64)
}

/// Peaks of an MMR with `leaves` leaves: (position, height, first leaf), left to right.
pub fn peaks(leaves: u64) -> Vec<(u64, u32, u64)> {
    let mut v = Vec::new();
    let mut cum_nodes = 0u64;
    let mut first_leaf = 0u64;
    for h in (0..64u32).rev() {
        if leaves >> h & 1 == 1 {
            let size = 1u64.wrapping_shl(h + 1).wrapping_sub(1);
            v.push((cum_nodes.wrapping_add(size).wrapping_sub(1), h, first_leaf));
            cum_nodes = cum_nodes.wrapping_add(size);
            first_leaf += 1 << h;
        }
    }
    v
}

/// Appends a leaf to an MMR with `leaves` leaves; returns nodes to persist (position, node).
///
/// # Panics
///
/// Panics if the store lacks a node of the MMR it claims to hold (local
/// database corruption, never input from the network).
pub fn append(store: &impl MmrStore, leaves: u64, leaf: MmrNode) -> Vec<(u64, MmrNode)> {
    let mut out = Vec::new();
    let mut pos = node_count(leaves);
    out.push((pos, leaf));
    let mut node = leaf;
    let mut height = 0u32;
    // The new leaf merges with left siblings while the leaf count has trailing ones.
    let mut n = leaves;
    while n & 1 == 1 {
        let left_pos = pos + 1 - (1u64 << (height + 1));
        let left = out
            .iter()
            .find(|(p, _)| *p == left_pos)
            .map(|x| x.1)
            .or_else(|| store.mmr_get(left_pos))
            .expect("left sibling stored");
        node = MmrNode::parent(&left, &node);
        pos += 1;
        height += 1;
        out.push((pos, node));
        n >>= 1;
    }
    out
}

/// Root committing to all peaks, the leaf count and the total work.
///
/// # Panics
///
/// Panics if the store lacks a peak of the MMR it claims to hold (local
/// database corruption, never input from the network).
pub fn root(store: &impl MmrStore, leaves: u64) -> Hash32 {
    let ps: Vec<MmrNode> = peaks(leaves)
        .iter()
        .map(|(p, _, _)| store.mmr_get(*p).expect("peak stored"))
        .collect();
    root_from_peaks(&ps, leaves)
}

pub fn root_from_peaks(peaks: &[MmrNode], leaves: u64) -> Hash32 {
    let mut acc: Option<MmrNode> = None;
    for p in peaks.iter().rev() {
        acc = Some(match acc {
            None => *p,
            Some(a) => {
                let work = p.work.saturating_add(a.work);
                MmrNode {
                    hash: tagged_parts(domains::MMR_BAG, &[&p.hash, &a.hash, &work.to_le_bytes()]),
                    work,
                }
            }
        });
    }
    let (h, w) = acc.map(|a| (a.hash, a.work)).unwrap_or(([0; 32], 0));
    tagged_parts(
        domains::MMR_ROOT,
        &[&h, &w.to_le_bytes(), &leaves.to_le_bytes()],
    )
}

/// Inclusion proof of one leaf.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MmrProof {
    pub leaves: u64,
    pub leaf_index: u64,
    /// Sibling nodes from the leaf up to its peak.
    #[serde(with = "nodes_hex")]
    pub siblings: Vec<MmrNode>,
    /// All peaks, with the leaf's own peak replaced by a placeholder.
    #[serde(with = "nodes_hex")]
    pub peaks: Vec<MmrNode>,
    pub peak_index: u32,
}

pub fn prove(store: &impl MmrStore, leaves: u64, leaf_index: u64) -> Option<MmrProof> {
    if leaf_index >= leaves {
        return None;
    }
    let ps = peaks(leaves);
    let (pi, &(peak_pos, height, first)) = ps
        .iter()
        .enumerate()
        .find(|(_, (_, h, f))| leaf_index >= *f && leaf_index - *f < (1u64 << h))?;
    // Walk down from the peak, recording siblings.
    let mut siblings = Vec::new();
    let mut pos = peak_pos;
    let mut h = height;
    let mut start = first;
    while h > 0 {
        let right = pos.checked_sub(1)?;
        let left = pos.checked_sub(1u64 << h)?;
        let half = 1u64 << (h - 1);
        if leaf_index - start < half {
            siblings.push(store.mmr_get(right)?);
            pos = left;
        } else {
            siblings.push(store.mmr_get(left)?);
            pos = right;
            start += half;
        }
        h -= 1;
    }
    siblings.reverse();
    let mut peak_nodes = Vec::new();
    for (i, (p, _, _)) in ps.iter().enumerate() {
        peak_nodes.push(if i == pi {
            MmrNode {
                hash: [0; 32],
                work: 0,
            }
        } else {
            store.mmr_get(*p)?
        });
    }
    Some(MmrProof {
        leaves,
        leaf_index,
        siblings,
        peaks: peak_nodes,
        peak_index: pi as u32,
    })
}

/// The peak a proof claims to sit under, after checking the proof's shape:
/// (height of the peak, offset of the leaf below it).
fn proof_shape(proof: &MmrProof) -> Option<(u32, u64)> {
    let ps = peaks(proof.leaves);
    let &(_, height, first) = ps.get(proof.peak_index as usize)?;
    if proof.peaks.len() != ps.len()
        || proof.siblings.len() != height as usize
        || proof.leaf_index < first
        || proof.leaf_index - first >= (1u64 << height)
    {
        return None;
    }
    Some((height, proof.leaf_index - first))
}

/// Verifies that `leaf` is leaf `proof.leaf_index` of the MMR with root `root`.
pub fn verify(root: &Hash32, leaf: &MmrNode, proof: &MmrProof) -> bool {
    verify_work(root, leaf, proof).is_some()
}

/// Like [`verify`], and on success returns the work committed by the root: (work of all
/// leaves before this one, work of all leaves). Both are authenticated by the root, since
/// every node hashes the work beneath it.
pub fn verify_work(root: &Hash32, leaf: &MmrNode, proof: &MmrProof) -> Option<(u128, u128)> {
    let (_, offset) = proof_shape(proof)?;
    let mut node = *leaf;
    let mut before = 0u128;
    for (k, s) in proof.siblings.iter().enumerate() {
        node = if (offset >> k) & 1 == 0 {
            MmrNode::parent(&node, s)
        } else {
            before = before.saturating_add(s.work);
            MmrNode::parent(s, &node)
        };
    }
    let pi = proof.peak_index as usize;
    let mut all = proof.peaks.clone();
    *all.get_mut(pi)? = node;
    if root_from_peaks(&all, proof.leaves) != *root {
        return None;
    }
    // Work values come from whoever built the proof: summed without wrapping around.
    let add = |a: u128, p: &MmrNode| a.saturating_add(p.work);
    let left = proof.peaks.get(..pi)?.iter().fold(0u128, add);
    let right = proof.peaks.get(pi + 1..)?.iter().fold(0u128, add);
    Some((
        left.saturating_add(before),
        left.saturating_add(node.work).saturating_add(right),
    ))
}

mod nodes_hex {
    use super::MmrNode;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[MmrNode], s: S) -> Result<S::Ok, S::Error> {
        let strs: Vec<String> = v.iter().map(|n| hex::encode(n.to_bytes())).collect();
        serde::Serialize::serialize(&strs, s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MmrNode>, D::Error> {
        let strs = Vec::<String>::deserialize(d)?;
        strs.iter()
            .map(|s| {
                hex::decode(s)
                    .ok()
                    .and_then(|b| MmrNode::from_bytes(&b))
                    .ok_or_else(|| serde::de::Error::custom("bad mmr node"))
            })
            .collect()
    }
}

/// In-memory MMR (tests and light clients).
#[derive(Default, Clone)]
pub struct MemMmr {
    pub nodes: Vec<MmrNode>,
    pub leaves: u64,
}

impl MmrStore for MemMmr {
    fn mmr_get(&self, pos: u64) -> Option<MmrNode> {
        self.nodes.get(usize::try_from(pos).ok()?).copied()
    }
}

impl MemMmr {
    pub fn push(&mut self, leaf: MmrNode) {
        for (p, n) in append(self, self.leaves, leaf) {
            assert_eq!(p as usize, self.nodes.len());
            self.nodes.push(n);
        }
        self.leaves += 1;
    }
    /// Removes the last leaf (the inverse of [`MemMmr::push`]).
    pub fn pop(&mut self) {
        if self.leaves == 0 {
            return;
        }
        self.leaves -= 1;
        self.nodes.truncate(node_count(self.leaves) as usize);
    }
    pub fn root(&self) -> Hash32 {
        root(self, self.leaves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proofs_for_every_leaf_and_size() {
        let mut m = MemMmr::default();
        let empty = m.root();
        for i in 0..40u64 {
            m.push(MmrNode::leaf(&[i as u8; 32], 10 + i as u128));
            assert_eq!(m.nodes.len() as u64, node_count(m.leaves));
            let r = m.root();
            assert_ne!(r, empty);
            for j in 0..=i {
                let p = prove(&m, m.leaves, j).unwrap();
                let leaf = MmrNode::leaf(&[j as u8; 32], 10 + j as u128);
                assert!(verify(&r, &leaf, &p), "leaf {j} of {}", m.leaves);
                let wrong = MmrNode::leaf(&[j as u8; 32], 11 + j as u128);
                assert!(!verify(&r, &wrong, &p));
                // The work before leaf j and the total, both proven by the root.
                let before: u128 = (0..j as u128).map(|k| 10 + k).sum();
                let all: u128 = (0..=i as u128).map(|k| 10 + k).sum();
                assert_eq!(verify_work(&r, &leaf, &p), Some((before, all)));
                assert_eq!(verify_work(&r, &wrong, &p), None);
            }
        }
        let total: u128 = (0..40u128).map(|i| 10 + i).sum();
        let ps: Vec<_> = peaks(m.leaves)
            .iter()
            .map(|(p, _, _)| m.nodes[*p as usize])
            .collect();
        assert_eq!(ps.iter().map(|p| p.work).sum::<u128>(), total);
    }

    // ---- QUBIQOIN additions ----

    /// The construction written out by hand for three leaves, with the tags
    /// of specification section 8.2.
    #[test]
    fn construction_and_tags() {
        let leaf = |i: u8, d: u128| MmrNode {
            hash: tagged_parts("Qubiqoin/mmr/leaf", &[&[i; 32], &d.to_le_bytes()]),
            work: d,
        };
        let (a, b, c) = (leaf(1, 5), leaf(2, 7), leaf(3, 11));
        assert_eq!(MmrNode::leaf(&[1; 32], 5), a);
        let ab = MmrNode {
            hash: tagged_parts(
                "Qubiqoin/mmr/node",
                &[&a.hash, &b.hash, &12u128.to_le_bytes()],
            ),
            work: 12,
        };
        assert_eq!(MmrNode::parent(&a, &b), ab);
        let bag = tagged_parts(
            "Qubiqoin/mmr/bag",
            &[&ab.hash, &c.hash, &23u128.to_le_bytes()],
        );
        let want = tagged_parts(
            "Qubiqoin/mmr/root",
            &[&bag, &23u128.to_le_bytes(), &3u64.to_le_bytes()],
        );
        let mut m = MemMmr::default();
        m.push(a);
        m.push(b);
        m.push(c);
        assert_eq!(m.root(), want);
        // The empty MMR.
        assert_eq!(
            MemMmr::default().root(),
            tagged_parts(
                "Qubiqoin/mmr/root",
                &[&[0u8; 32], &0u128.to_le_bytes(), &0u64.to_le_bytes()]
            )
        );
        assert_eq!(root_from_peaks(&[], 0), MemMmr::default().root());
        // One leaf: the root commits to the leaf itself, its work and the count.
        let mut one = MemMmr::default();
        one.push(a);
        assert_eq!(
            one.root(),
            tagged_parts(
                "Qubiqoin/mmr/root",
                &[&a.hash, &5u128.to_le_bytes(), &1u64.to_le_bytes()]
            )
        );
    }

    #[test]
    fn pop_is_the_inverse_of_push() {
        let mut m = MemMmr::default();
        let mut roots = vec![m.root()];
        for i in 0..70u64 {
            m.push(MmrNode::leaf(&[i as u8; 32], 1 + i as u128));
            roots.push(m.root());
        }
        for i in (0..70usize).rev() {
            m.pop();
            assert_eq!(m.leaves, i as u64);
            assert_eq!(m.nodes.len() as u64, node_count(m.leaves));
            assert_eq!(m.root(), roots[i]);
        }
        m.pop();
        assert_eq!(m.leaves, 0);
    }

    /// Proofs come from untrusted servers: no shape may panic.
    #[test]
    fn malformed_proofs_are_rejected_without_panic() {
        let mut m = MemMmr::default();
        for i in 0..11u64 {
            m.push(MmrNode::leaf(&[i as u8; 32], 3));
        }
        let r = m.root();
        let leaf = MmrNode::leaf(&[4; 32], 3);
        let good = prove(&m, m.leaves, 4).unwrap();
        assert!(verify(&r, &leaf, &good));
        let node = MmrNode {
            hash: [9; 32],
            work: u128::MAX,
        };
        for leaves in [0, 1, 10, 12, 1 << 62, 1 << 63, u64::MAX - 1, u64::MAX] {
            for leaf_index in [0, 4, 11, 1 << 63, u64::MAX] {
                for peak_index in [0, 1, 2, 3, 63, 64, u32::MAX] {
                    for n in [0usize, 1, 3, 64, 65] {
                        let p = MmrProof {
                            leaves,
                            leaf_index,
                            siblings: vec![node; n],
                            peaks: vec![node; n],
                            peak_index,
                        };
                        assert!(!verify(&r, &leaf, &p));
                        assert_eq!(verify_work(&r, &leaf, &p), None);
                    }
                }
            }
        }
        let mut p = good.clone();
        p.leaf_index = 5;
        assert!(!verify(&r, &leaf, &p));
        let mut p = good.clone();
        p.siblings.pop();
        assert!(!verify(&r, &leaf, &p));
        let mut p = good.clone();
        p.peaks.push(node);
        assert!(!verify(&r, &leaf, &p));
        let mut p = good.clone();
        p.leaves += 1;
        assert!(!verify(&r, &leaf, &p));
        let mut p = good;
        p.siblings[0].work += 1;
        assert!(!verify(&r, &leaf, &p));
        assert!(prove(&m, m.leaves, 11).is_none());
        assert!(prove(&m, u64::MAX, 5).is_none());
        // Serialized proofs round-trip.
        let p = prove(&m, m.leaves, 9).unwrap();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<MmrProof>(&json).unwrap(), p);
        assert!(MmrNode::from_bytes(&[0; 47]).is_none());
        assert!(MmrNode::from_bytes(&[0; 49]).is_none());
    }
}
