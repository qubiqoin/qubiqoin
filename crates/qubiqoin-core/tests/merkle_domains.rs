//! Domain separation of every committed list and tree (specification
//! section 8.5, "Why these commitments are unambiguous", and section 8.2.1).
//!
//! The security audit of 2026-12-04 asked for a second look at inclusion
//! proofs over leaves that are not hashed under a leaf tag. The question for
//! each structure a header commits to (`tx_root`, `witness_root`,
//! `share_root`, `payout_digest`, the header MMR) is the same:
//!
//! 1. can an inner node be presented as a leaf, or a leaf as an inner node?
//! 2. can two different lists have one root, in particular a list and the
//!    same list with its last element repeated?
//!
//! The answer is no for all five, and these tests show why. No defect was
//! found; nothing in consensus changed because of this file.

use qubiqoin_core::mmr::{MemMmr, MmrNode};
use qubiqoin_core::reward::{Payout, payout_digest, share_root};
use qubiqoin_core::testutil::TestRng;
use qubiqoin_core::tx::{OutPoint, TX_VERSION, Transaction, TxOut};
use qubiqoin_core::types::{
    BlockHeader, HEADER_VERSION, tx_root, tx_root_from_ids, witness_root, witness_root_from_ids,
};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};
use std::collections::BTreeMap;

type RootFn = fn(&[Hash32]) -> Hash32;

/// The two trees: (root function, tag of the root, of the empty root, of an
/// inner node, of a leaf).
const TREES: [(RootFn, &str, &str, &str, &str); 2] = [
    (
        tx_root_from_ids,
        domains::TX_ROOT,
        domains::TX_ROOT_EMPTY,
        domains::TX_ROOT_NODE,
        domains::TXID,
    ),
    (
        witness_root_from_ids,
        domains::WITNESS_ROOT,
        domains::WITNESS_ROOT_EMPTY,
        domains::WITNESS_ROOT_NODE,
        domains::WTXID,
    ),
];

fn leaves(n: usize) -> Vec<Hash32> {
    (0..n)
        .map(|i| tagged("test/merkle/leaf", &(i as u64).to_le_bytes()))
        .collect()
}

/// The tree of section 8.5 as a structure: pairs are combined left to
/// right, an unpaired last node is promoted unchanged.
enum Node {
    Leaf(Hash32),
    Inner(Hash32, Box<Node>, Box<Node>),
}

impl Node {
    fn hash(&self) -> Hash32 {
        match self {
            Node::Leaf(h) | Node::Inner(h, ..) => *h,
        }
    }
}

fn build_tree(node_tag: &str, leaves: &[Hash32]) -> Option<Node> {
    let mut level: Vec<Node> = leaves.iter().map(|l| Node::Leaf(*l)).collect();
    while level.len() > 1 {
        let mut next = Vec::new();
        let mut it = level.into_iter();
        while let Some(l) = it.next() {
            match it.next() {
                Some(r) => {
                    let h = tagged_parts(node_tag, &[&l.hash(), &r.hash()]);
                    next.push(Node::Inner(h, Box::new(l), Box::new(r)));
                }
                None => next.push(l),
            }
        }
        level = next;
    }
    level.pop()
}

/// Every way to cut the tree: each list is the nodes of one frontier, left
/// to right. The last list is the leaves themselves; every other list
/// offers at least one inner node in the place of the leaves below it.
fn frontiers(n: &Node) -> Vec<Vec<Hash32>> {
    match n {
        Node::Leaf(h) => vec![vec![*h]],
        Node::Inner(h, l, r) => {
            let mut out = vec![vec![*h]];
            let (fl, fr) = (frontiers(l), frontiers(r));
            for a in &fl {
                for b in &fr {
                    let mut v = a.clone();
                    v.extend_from_slice(b);
                    out.push(v);
                }
            }
            out
        }
    }
}

// ---------------------------------------------------------------------------
// tx_root and witness_root
// ---------------------------------------------------------------------------

/// Leaf, inner node, root and empty root are four kinds of value with four
/// tags, and the two trees share none of them. `H` and `HP` put the length
/// of the tag in front of it, so one tag being the beginning of another
/// (`Qubiqoin/txroot` and `Qubiqoin/txroot/node`) separates as well as any
/// other difference.
#[test]
fn every_kind_of_value_in_the_trees_has_a_tag_of_its_own() {
    let mut tags = Vec::new();
    for (_, root, empty, node, leaf) in TREES {
        tags.extend([root, empty, node, leaf]);
        assert_eq!(empty, format!("{root}/empty"));
        assert_eq!(node, format!("{root}/node"));
    }
    for (i, a) in tags.iter().enumerate() {
        for b in &tags[..i] {
            assert_ne!(a, b);
        }
    }
    // The length prefix of the tag: moving bytes between tag and data, or
    // between two parts, changes the hash.
    assert_ne!(
        tagged("Qubiqoin/txroot", b"/node"),
        tagged("Qubiqoin/txroot/node", b"")
    );
    assert_ne!(
        tagged_parts("t", &[b"ab", b"c"]),
        tagged_parts("t", &[b"a", b"bc"])
    );
    assert_ne!(
        tagged_parts("t", &[b"abc"]),
        tagged_parts("t", &[b"abc", b""])
    );
    // Each tag is used with one of the two functions only, so that the two
    // framings never meet under one tag: the root and the inner node are
    // `HP`, the leaf and the empty root are `H`. Written out by hand:
    let (l, r) = ([1u8; 32], [2u8; 32]);
    for (root, root_tag, empty_tag, node_tag, _) in TREES {
        let node = tagged_parts(node_tag, &[&l, &r]);
        assert_eq!(root(&[]), tagged(empty_tag, b""));
        assert_eq!(
            root(&[l]),
            tagged_parts(root_tag, &[&l, &1u64.to_le_bytes()])
        );
        assert_eq!(
            root(&[l, r]),
            tagged_parts(root_tag, &[&node, &2u64.to_le_bytes()])
        );
    }
}

/// The shape Bitcoin's tree is known for: a transaction of exactly 64 bytes
/// reads like two 32-byte children. Here the leaf of a transaction is its
/// `txid`, a hash under the tag of transaction ids, and an inner node is a
/// hash under the tag of inner nodes, so such a transaction is not an inner
/// node over its two halves, in either tree, whichever way the halves are
/// framed.
#[test]
fn a_transaction_of_64_bytes_is_not_an_inner_node() {
    let tx = Transaction {
        version: TX_VERSION,
        inputs: vec![OutPoint {
            txid: [0x5a; 32],
            index: 7,
        }],
        outputs: vec![TxOut::Data {
            payload: vec![0xd7; 20],
        }],
        witnesses: Vec::new(),
    };
    let base = tx.base_bytes();
    assert_eq!(
        base.len(),
        64,
        "version, one input, one DATA output of 20 bytes"
    );
    let (l, r): (Hash32, Hash32) = (
        base[..32].try_into().unwrap(),
        base[32..].try_into().unwrap(),
    );
    assert_eq!(tx.txid(), tagged(domains::TXID, &base));
    for (root, _, _, node_tag, _) in TREES {
        let as_node = tagged_parts(node_tag, &[&l, &r]);
        assert_ne!(tx.txid(), as_node);
        assert_ne!(tx.txid(), tagged(node_tag, &base));
        assert_ne!(tx.wtxid(), as_node);
        // A block with this one transaction against a block with two
        // "transactions" whose ids are the halves.
        assert_ne!(root(&[tx.txid()]), root(&[l, r]));
        // And no inner node of any tree built over the two halves is the
        // id of the transaction.
        assert_ne!(root(&[as_node]), root(&[tx.txid()]));
    }
    assert_ne!(
        tx_root(std::slice::from_ref(&tx)),
        tx_root_from_ids(&[l, r])
    );
    assert_ne!(
        witness_root(std::slice::from_ref(&tx)),
        witness_root_from_ids(&[l, r])
    );
}

/// No list in which inner nodes stand for the leaves below them has the
/// root of the real list: for every tree of 1 to 20 leaves, every frontier
/// of the tree (every way to replace subtrees by their inner nodes) is
/// tried, and no two different lists of all those tried have one root. The
/// root commits to the leaf count, the count fixes the shape, and a list of
/// inner nodes has another count.
#[test]
fn no_list_of_inner_nodes_has_the_root_of_the_leaves() {
    for (root, _, _, node_tag, _) in TREES {
        let mut seen: BTreeMap<Hash32, Vec<Hash32>> = BTreeMap::new();
        let mut tried = 0usize;
        for n in 1..=20usize {
            let l = leaves(n);
            let tree = build_tree(node_tag, &l).unwrap();
            let cuts = frontiers(&tree);
            assert_eq!(cuts.last(), Some(&l), "the last frontier is the leaves");
            let real = root(&l);
            for cut in &cuts {
                let r = root(cut);
                if *cut != l {
                    assert_ne!(r, real, "{n} leaves: inner nodes passed as leaves");
                }
                if let Some(other) = seen.insert(r, cut.clone()) {
                    assert_eq!(&other, cut, "two lists with one root");
                }
                tried += 1;
            }
        }
        assert!(tried > 5_000, "only {tried} lists were tried");
    }
}

/// A proof verifier as section 8.5 requires it: the shape of the path
/// comes from the leaf count and the index.
fn shaped_root(
    tags: (&str, &str),
    count: u64,
    index: u64,
    leaf: &Hash32,
    path: &[Hash32],
) -> Option<Hash32> {
    if count == 0 || index >= count {
        return None;
    }
    let (mut width, mut idx, mut acc) = (count, index, *leaf);
    let mut path = path.iter();
    while width > 1 {
        let promoted = width % 2 == 1 && idx == width - 1;
        if !promoted {
            let s = path.next()?;
            acc = if idx % 2 == 0 {
                tagged_parts(tags.1, &[&acc, s])
            } else {
                tagged_parts(tags.1, &[s, &acc])
            };
        }
        idx /= 2;
        width = width.div_ceil(2);
    }
    if path.next().is_some() {
        return None;
    }
    Some(tagged_parts(tags.0, &[&acc, &count.to_le_bytes()]))
}

/// What the specification forbids: a verifier that takes the count for the
/// last hash but lets the prover say on which side each sibling sits, with
/// a path of any length.
fn unshaped_root(tags: (&str, &str), count: u64, leaf: &Hash32, path: &[(bool, Hash32)]) -> Hash32 {
    let mut acc = *leaf;
    for (acc_is_left, s) in path {
        acc = if *acc_is_left {
            tagged_parts(tags.1, &[&acc, s])
        } else {
            tagged_parts(tags.1, &[s, &acc])
        };
    }
    tagged_parts(tags.0, &[&acc, &count.to_le_bytes()])
}

/// The path of leaf `index`: (the leaf is the left child, sibling) from the
/// leaf upwards, and the nodes on the way (the leaf first, the top last).
fn path_of(node_tag: &str, leaves: &[Hash32], index: usize) -> (Vec<(bool, Hash32)>, Vec<Hash32>) {
    let (mut path, mut on_the_way) = (Vec::new(), vec![leaves[index]]);
    let (mut level, mut idx) = (leaves.to_vec(), index);
    while level.len() > 1 {
        if let Some(s) = level.get(idx ^ 1) {
            path.push((idx % 2 == 0, *s));
            let (l, r) = if idx % 2 == 0 {
                (level[idx], *s)
            } else {
                (*s, level[idx])
            };
            on_the_way.push(tagged_parts(node_tag, &[&l, &r]));
        }
        level = level
            .chunks(2)
            .map(|c| match c {
                [l, r] => tagged_parts(node_tag, &[l, r]),
                [single] => *single,
                _ => unreachable!(),
            })
            .collect();
        idx /= 2;
    }
    (path, on_the_way)
}

/// With the shape taken from the count, every leaf of every tree proves and
/// no inner node on its path does, at any index, with the rest of the path.
/// The verifier the specification forbids accepts each of those inner
/// nodes: the leaves carry no tag of their own, and it is the count that
/// protects a verifier which is shown a bare id.
#[test]
fn an_inner_node_proves_as_a_leaf_only_to_a_verifier_that_ignores_the_shape() {
    for (root, root_tag, _, node_tag, _) in TREES {
        let tags = (root_tag, node_tag);
        let (mut refused, mut fooled) = (0usize, 0usize);
        for n in 1..=33usize {
            let l = leaves(n);
            let real = root(&l);
            for i in 0..n {
                let (path, on_the_way) = path_of(node_tag, &l, i);
                let siblings: Vec<Hash32> = path.iter().map(|p| p.1).collect();
                assert_eq!(
                    shaped_root(tags, n as u64, i as u64, &l[i], &siblings),
                    Some(real),
                    "leaf {i} of {n}"
                );
                // Each inner node above the leaf, with the path that is left.
                for (k, inner) in on_the_way.iter().enumerate().skip(1) {
                    for index in 0..n as u64 {
                        assert_ne!(
                            shaped_root(tags, n as u64, index, inner, &siblings[k..]),
                            Some(real),
                            "inner node {k} above leaf {i} of {n} as leaf {index}"
                        );
                        refused += 1;
                    }
                    assert_eq!(unshaped_root(tags, n as u64, inner, &path[k..]), real);
                    fooled += 1;
                }
                // Another count never gives the root, whatever the path.
                for count in [n as u64 - 1, n as u64 + 1, 2 * n as u64] {
                    assert_ne!(
                        shaped_root(tags, count, i as u64, &l[i], &siblings),
                        Some(real)
                    );
                    assert_ne!(unshaped_root(tags, count, &l[i], &path), real);
                }
            }
        }
        assert!(refused > 10_000 && fooled > 1_000, "{refused} {fooled}");
    }
}

// ---------------------------------------------------------------------------
// The last element repeated, in every committed list
// ---------------------------------------------------------------------------

fn header(i: u64) -> BlockHeader {
    let mut h = qubiqoin_core::types::genesis_block(&Network::Devnet.params()).header;
    h.version = HEADER_VERSION;
    h.height = 1 + i / 7;
    h.nonce = i;
    h.miner = tagged("test/merkle/miner", &i.to_le_bytes());
    h
}

/// A list and the same list with its last element repeated never have one
/// commitment, in the two trees (an unpaired node is promoted, not
/// duplicated), in `share_root`, in `payout_digest` and in the header MMR.
#[test]
fn a_repeated_last_element_gives_another_commitment_everywhere() {
    let mut mmr = MemMmr::default();
    let mut mmr_roots = vec![mmr.root()];
    for n in 1..=40usize {
        let l = leaves(n);
        let mut dup = l.clone();
        dup.push(l[n - 1]);
        for (root, ..) in TREES {
            assert_ne!(root(&l), root(&dup), "{n} leaves");
            // Nor does repeating it twice, or repeating the last pair.
            let mut twice = dup.clone();
            twice.push(l[n - 1]);
            assert_ne!(root(&l), root(&twice));
            assert_ne!(root(&dup), root(&twice));
            if n >= 2 {
                let mut pair = l.clone();
                pair.extend_from_slice(&l[n - 2..]);
                assert_ne!(root(&l), root(&pair));
            }
        }

        let shares: Vec<BlockHeader> = (0..n as u64).map(header).collect();
        let mut dup_shares = shares.clone();
        dup_shares.push(shares[n - 1].clone());
        assert_ne!(share_root(&shares), share_root(&dup_shares));

        let payouts: Vec<Payout> = l
            .iter()
            .enumerate()
            .map(|(i, owner)| Payout {
                owner: *owner,
                value: 1 + i as u64,
            })
            .collect();
        let mut dup_payouts = payouts.clone();
        dup_payouts.push(payouts[n - 1]);
        assert_ne!(payout_digest(&payouts), payout_digest(&dup_payouts));

        // The MMR over n blocks, and over the same blocks with the last
        // one appended again.
        mmr.push(MmrNode::leaf(&l[n - 1], 100 + n as u128));
        let mut again = mmr.clone();
        again.push(MmrNode::leaf(&l[n - 1], 100 + n as u128));
        assert_ne!(mmr.root(), again.root());
        assert!(!mmr_roots.contains(&mmr.root()), "an MMR root came twice");
        mmr_roots.push(mmr.root());
    }
}

// ---------------------------------------------------------------------------
// share_root and payout_digest: flat lists
// ---------------------------------------------------------------------------

/// `share_root` and `payout_digest` are one hash over a count and elements
/// of a fixed size. There are no inner nodes. Another list has another
/// count or other bytes: the test recomputes both by hand and tries lists
/// whose bytes are close to each other.
#[test]
fn share_root_and_payout_digest_are_hashes_of_an_injective_encoding() {
    let shares: Vec<BlockHeader> = (0..5).map(header).collect();
    let mut bytes = 5u32.to_le_bytes().to_vec();
    for s in &shares {
        bytes.extend_from_slice(&s.hash());
    }
    assert_eq!(share_root(&shares), tagged(domains::SHARES, &bytes));
    assert_eq!(bytes.len(), 4 + 5 * 32);

    let payouts: Vec<Payout> = (0..5u64)
        .map(|i| Payout {
            owner: tagged("test/merkle/owner", &i.to_le_bytes()),
            value: 1_000 + i,
        })
        .collect();
    let mut bytes = 5u32.to_le_bytes().to_vec();
    for p in &payouts {
        bytes.extend_from_slice(&p.owner);
        bytes.extend_from_slice(&p.value.to_le_bytes());
    }
    assert_eq!(payout_digest(&payouts), tagged(domains::PAYOUTS, &bytes));
    assert_eq!(bytes.len(), 4 + 5 * 40);

    // The two digests have different tags: the same bytes under the other
    // tag are another value.
    assert_ne!(
        tagged(domains::SHARES, &bytes),
        tagged(domains::PAYOUTS, &bytes)
    );
    assert_ne!(share_root(&[]), payout_digest(&[]));

    // Every list of 0 to 6 of these elements, in the given order or with
    // two neighbours exchanged, has a digest of its own.
    let mut seen: BTreeMap<Hash32, Vec<Hash32>> = BTreeMap::new();
    let mut check = |digest: Hash32, list: Vec<Hash32>| {
        if let Some(other) = seen.insert(digest, list.clone()) {
            assert_eq!(other, list, "two lists with one digest");
        }
    };
    let extra = header(99);
    for n in 0..=5usize {
        let part = shares[..n].to_vec();
        check(share_root(&part), part.iter().map(|s| s.hash()).collect());
        let mut longer = part.clone();
        longer.push(extra.clone());
        check(
            share_root(&longer),
            longer.iter().map(|s| s.hash()).collect(),
        );
        for i in 0..n.saturating_sub(1) {
            let mut swapped = part.clone();
            swapped.swap(i, i + 1);
            check(
                share_root(&swapped),
                swapped.iter().map(|s| s.hash()).collect(),
            );
        }
    }
    // Payouts: value and owner are both covered, and order matters.
    let base = payout_digest(&payouts);
    for i in 0..payouts.len() {
        let mut p = payouts.clone();
        p[i].value += 1;
        assert_ne!(payout_digest(&p), base);
        let mut p = payouts.clone();
        p[i].owner[31] ^= 1;
        assert_ne!(payout_digest(&p), base);
        if i + 1 < payouts.len() {
            let mut p = payouts.clone();
            p.swap(i, i + 1);
            assert_ne!(payout_digest(&p), base);
        }
        // Moving value between two payouts keeps the total and changes the digest.
        if i + 1 < payouts.len() {
            let mut p = payouts.clone();
            p[i].value -= 1;
            p[i + 1].value += 1;
            assert_ne!(payout_digest(&p), base);
        }
    }
}

// ---------------------------------------------------------------------------
// The header MMR
// ---------------------------------------------------------------------------

/// Leaf, inner node, bagging step and root of the MMR each have a tag of
/// their own, and each binds the work beneath it. An inner node is not a
/// leaf, a bagging step is not an inner node, and an MMR whose "blocks" are
/// the inner nodes of another has another root.
#[test]
fn the_mmr_separates_leaf_node_bag_and_root() {
    let tags = [
        domains::MMR_LEAF,
        domains::MMR_NODE,
        domains::MMR_BAG,
        domains::MMR_ROOT,
    ];
    for (i, a) in tags.iter().enumerate() {
        for b in &tags[..i] {
            assert_ne!(a, b);
        }
    }
    let mut r = TestRng(0x00AB_CDEF);
    for _ in 0..200 {
        let (x, y) = (r.bytes32(), r.bytes32());
        let (dx, dy) = (1 + r.below(1 << 40) as u128, 1 + r.below(1 << 40) as u128);
        let (lx, ly) = (MmrNode::leaf(&x, dx), MmrNode::leaf(&y, dy));
        let parent = MmrNode::parent(&lx, &ly);
        assert_eq!(parent.work, dx + dy);
        // The parent of two leaves is not the leaf of any block one could
        // name with the same bytes, and not a leaf with the parent's work.
        assert_ne!(parent.hash, MmrNode::leaf(&lx.hash, dx + dy).hash);
        assert_ne!(parent.hash, MmrNode::leaf(&x, dx + dy).hash);
        // The order of the children and the work are bound.
        assert_ne!(parent, MmrNode::parent(&ly, &lx));
        let heavier = MmrNode {
            hash: ly.hash,
            work: dy + 1,
        };
        assert_ne!(parent.hash, MmrNode::parent(&lx, &heavier).hash);

        // Two leaves: one peak, the parent. Three leaves: two peaks, bagged.
        let mut two = MemMmr::default();
        two.push(lx);
        two.push(ly);
        let mut three = two.clone();
        let lz = MmrNode::leaf(&r.bytes32(), 5);
        three.push(lz);
        // An MMR whose only leaf is the parent node (an inner node passed
        // as a leaf) is not the MMR of the two leaves.
        let mut one = MemMmr::default();
        one.push(parent);
        assert_ne!(one.root(), two.root());
        // Nor is an MMR of [parent, z] the MMR of [x, y, z]: the bagging
        // step is the same, the leaf count in the root differs.
        let mut pz = MemMmr::default();
        pz.push(parent);
        pz.push(lz);
        assert_ne!(pz.root(), three.root());
        // The bag of the two peaks of `three` is not their parent node.
        let bag = tagged_parts(
            domains::MMR_BAG,
            &[&parent.hash, &lz.hash, &(parent.work + 5).to_le_bytes()],
        );
        assert_ne!(bag, MmrNode::parent(&parent, &lz).hash);
        assert_eq!(
            three.root(),
            tagged_parts(
                domains::MMR_ROOT,
                &[&bag, &(parent.work + 5).to_le_bytes(), &3u64.to_le_bytes()]
            )
        );
    }
}
