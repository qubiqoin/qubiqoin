"""Sections 8.5 and 8.2.1: why the committed lists and trees are unambiguous.

The security audit of 2026-12-04 asked for a second look at inclusion proofs
over leaves that carry no leaf tag. For every structure a header commits to
(tx_root, witness_root, share_root, payout_digest, the header MMR) these
tests ask two questions:

1. can an inner node stand for a leaf, or a leaf for an inner node?
2. can two different lists have one root, in particular a list and the same
   list with its last element repeated?

The answer is no in every case. No defect was found. The hashes are
recomputed by hand (``tests.util``), independently of ``qbqref.hashes``.
"""

from __future__ import annotations

from typing import Dict, List, Optional, Sequence, Tuple

from qbqref.merkle import payout_digest, share_root, tx_root, witness_root
from qbqref.mmr import Mmr, leaf as mmr_leaf, mmr_root, parent as mmr_parent
from qbqref.synthetic import base_only_tx, synth_hash
from qbqref.tx import DataOut, TxIn

from .util import RefTestCase, hand_h, hand_hp, le

TREES = (
    (tx_root, "Qubiqoin/txroot", "Qubiqoin/txid/v1"),
    (witness_root, "Qubiqoin/witnessroot", "Qubiqoin/wtxid/v1"),
)


def leaves(n: int) -> List[bytes]:
    return [synth_hash(f"merkle-domains/leaf/{i}") for i in range(n)]


def node(tag: str, left: bytes, right: bytes) -> bytes:
    return hand_hp(tag + "/node", left, right)


class Tree:
    """The tree of section 8.5 as a structure: a leaf, or two children."""

    def __init__(self, value: bytes, left: Optional["Tree"] = None, right: Optional["Tree"] = None) -> None:
        self.value, self.left, self.right = value, left, right

    def frontiers(self) -> List[List[bytes]]:
        """Every way to cut the tree, each as the list of nodes left to
        right. The last one is the leaves; every other offers at least one
        inner node in the place of the leaves below it."""
        if self.left is None or self.right is None:
            return [[self.value]]
        out = [[self.value]]
        for a in self.left.frontiers():
            for b in self.right.frontiers():
                out.append(a + b)
        return out


def build(tag: str, items: Sequence[bytes]) -> Tree:
    level = [Tree(x) for x in items]
    while len(level) > 1:
        nxt = [Tree(node(tag, level[i].value, level[i + 1].value), level[i], level[i + 1]) for i in range(0, len(level) - 1, 2)]
        if len(level) % 2 == 1:
            nxt.append(level[-1])
        level = nxt
    return level[0]


def shaped_root(tag: str, count: int, index: int, leaf: bytes, siblings: Sequence[bytes]) -> Optional[bytes]:
    """A proof verifier as section 8.5 requires it: the shape of the path
    comes from the leaf count and the index."""
    if count == 0 or index >= count:
        return None
    width, idx, acc, rest = count, index, leaf, list(siblings)
    while width > 1:
        promoted = width % 2 == 1 and idx == width - 1
        if not promoted:
            if not rest:
                return None
            s = rest.pop(0)
            acc = node(tag, acc, s) if idx % 2 == 0 else node(tag, s, acc)
        idx //= 2
        width = (width + 1) // 2
    if rest:
        return None
    return hand_hp(tag, acc, le(count, 8))


def path_of(tag: str, items: Sequence[bytes], index: int) -> Tuple[List[Tuple[bool, bytes]], List[bytes]]:
    """(leaf is the left child, sibling) from the leaf upwards, and the nodes
    on the way, the leaf first."""
    path: List[Tuple[bool, bytes]] = []
    way = [items[index]]
    level, idx = list(items), index
    while len(level) > 1:
        sib = idx ^ 1
        if sib < len(level):
            left = idx % 2 == 0
            path.append((left, level[sib]))
            way.append(node(tag, level[idx], level[sib]) if left else node(tag, level[sib], level[idx]))
        nxt = [node(tag, level[i], level[i + 1]) for i in range(0, len(level) - 1, 2)]
        if len(level) % 2 == 1:
            nxt.append(level[-1])
        level, idx = nxt, idx // 2
    return path, way


class TreeDomains(RefTestCase):
    def test_every_kind_of_value_has_a_tag_of_its_own(self) -> None:
        tags = []
        for _, t, leaf_tag in TREES:
            tags += [t, t + "/empty", t + "/node", leaf_tag]
        self.assertEqual(len(set(tags)), len(tags))
        # The tag is prefixed with its length: a tag that begins like
        # another separates as well as any other.
        self.assertNotEqual(hand_h("Qubiqoin/txroot", b"/node"), hand_h("Qubiqoin/txroot/node", b""))
        self.assertNotEqual(hand_hp("t", b"ab", b"c"), hand_hp("t", b"a", b"bc"))
        self.assertNotEqual(hand_hp("t", b"abc"), hand_hp("t", b"abc", b""))
        a, b = leaves(2)
        for root, t, _ in TREES:
            self.assertEqual(root([]), hand_h(t + "/empty", b""))
            self.assertEqual(root([a]), hand_hp(t, a, le(1, 8)))
            self.assertEqual(root([a, b]), hand_hp(t, node(t, a, b), le(2, 8)))

    def test_a_transaction_of_64_bytes_is_not_an_inner_node(self) -> None:
        tx = base_only_tx([TxIn(b"\x5a" * 32, 7)], [DataOut(b"\xd7" * 20)])
        base = tx.encode_base()
        self.assertEqual(len(base), 64)
        left, right = base[:32], base[32:]
        self.assertEqual(tx.txid(), hand_h("Qubiqoin/txid/v1", base))
        for root, t, _ in TREES:
            as_node = node(t, left, right)
            self.assertNotEqual(tx.txid(), as_node)
            self.assertNotEqual(tx.txid(), hand_h(t + "/node", base))
            self.assertNotEqual(root([tx.txid()]), root([left, right]))
            self.assertNotEqual(root([as_node]), root([tx.txid()]))

    def test_no_list_of_inner_nodes_has_the_root_of_the_leaves(self) -> None:
        for root, t, _ in TREES:
            seen: Dict[bytes, List[bytes]] = {}
            tried = 0
            for n in range(1, 17):
                items = leaves(n)
                cuts = build(t, items).frontiers()
                self.assertEqual(cuts[-1], items)
                real = root(items)
                for cut in cuts:
                    r = root(cut)
                    if cut != items:
                        self.assertNotEqual(r, real, msg=f"{n} leaves")
                    self.assertEqual(seen.setdefault(r, cut), cut, msg="two lists with one root")
                    tried += 1
            self.assertGreater(tried, 1_000)

    def test_an_inner_node_does_not_prove_as_a_leaf_when_the_shape_comes_from_the_count(self) -> None:
        for root, t, _ in TREES:
            refused = 0
            for n in range(1, 20):
                items = leaves(n)
                real = root(items)
                for i in range(n):
                    path, way = path_of(t, items, i)
                    siblings = [s for _, s in path]
                    self.assertEqual(shaped_root(t, n, i, items[i], siblings), real)
                    for k in range(1, len(way)):
                        for index in range(n):
                            self.assertNotEqual(shaped_root(t, n, index, way[k], siblings[k:]), real)
                            refused += 1
                        # A verifier that lets the prover choose the sides
                        # and the length of the path accepts the inner node:
                        # this is why the shape must come from the count.
                        acc = way[k]
                        for is_left, s in path[k:]:
                            acc = node(t, acc, s) if is_left else node(t, s, acc)
                        self.assertEqual(hand_hp(t, acc, le(n, 8)), real)
                    for count in (n - 1, n + 1, 2 * n):
                        self.assertNotEqual(shaped_root(t, count, i, items[i], siblings), real)
            self.assertGreater(refused, 1_000)


class RepeatedLastElement(RefTestCase):
    def test_a_repeated_last_element_gives_another_commitment_everywhere(self) -> None:
        mmr_roots = {mmr_root([])}
        for n in range(1, 34):
            items = leaves(n)
            dup = items + [items[-1]]
            for root, _, _ in TREES:
                self.assertNotEqual(root(items), root(dup), msg=str(n))
                self.assertNotEqual(root(items), root(dup + [items[-1]]))
                if n >= 2:
                    self.assertNotEqual(root(items), root(items + items[-2:]))
            self.assertNotEqual(share_root(items), share_root(dup))
            payouts = [(owner, 1 + i) for i, owner in enumerate(items)]
            self.assertNotEqual(payout_digest(payouts), payout_digest(payouts + [payouts[-1]]))
            blocks = [(h, 100 + i) for i, h in enumerate(items)]
            r = mmr_root(blocks)
            self.assertNotEqual(r, mmr_root(blocks + [blocks[-1]]))
            self.assertNotIn(r, mmr_roots)
            mmr_roots.add(r)


class FlatLists(RefTestCase):
    def test_share_root_and_payout_digest_are_hashes_of_an_injective_encoding(self) -> None:
        hashes = leaves(5)
        self.assertEqual(share_root(hashes), hand_h("Qubiqoin/shares", le(5, 4) + b"".join(hashes)))
        payouts = [(h, 1_000 + i) for i, h in enumerate(hashes)]
        body = le(5, 4) + b"".join(o + le(v, 8) for o, v in payouts)
        self.assertEqual(payout_digest(payouts), hand_h("Qubiqoin/payouts", body))
        self.assertNotEqual(share_root([]), payout_digest([]))
        # Every prefix, every prefix with one more element, every exchange
        # of two neighbours: a digest of its own.
        seen: Dict[bytes, List[bytes]] = {}
        extra = synth_hash("merkle-domains/extra")
        for n in range(0, 6):
            part = hashes[:n]
            lists = [part, part + [extra]]
            for i in range(n - 1):
                swapped = list(part)
                swapped[i], swapped[i + 1] = swapped[i + 1], swapped[i]
                lists.append(swapped)
            for lst in lists:
                self.assertEqual(seen.setdefault(share_root(lst), lst), lst)
        base = payout_digest(payouts)
        for i in range(len(payouts)):
            changed = list(payouts)
            changed[i] = (payouts[i][0], payouts[i][1] + 1)
            self.assertNotEqual(payout_digest(changed), base)
            if i + 1 < len(payouts):
                moved = list(payouts)
                moved[i] = (payouts[i][0], payouts[i][1] - 1)
                moved[i + 1] = (payouts[i + 1][0], payouts[i + 1][1] + 1)
                self.assertNotEqual(payout_digest(moved), base)
                swapped = list(payouts)
                swapped[i], swapped[i + 1] = swapped[i + 1], swapped[i]
                self.assertNotEqual(payout_digest(swapped), base)


class MmrDomains(RefTestCase):
    def test_leaf_node_bag_and_root_are_separate(self) -> None:
        x, y, z = leaves(3)
        lx, ly, lz = mmr_leaf(x, 11), mmr_leaf(y, 13), mmr_leaf(z, 5)
        p = mmr_parent(lx, ly)
        self.assertEqual(p.work, 24)
        self.assertEqual(lx.hash, hand_hp("Qubiqoin/mmr/leaf", x, le(11, 16)))
        self.assertEqual(p.hash, hand_hp("Qubiqoin/mmr/node", lx.hash, ly.hash, le(24, 16)))
        # An inner node is not the leaf of a block with the same bytes.
        self.assertNotEqual(p.hash, mmr_leaf(lx.hash, 24).hash)
        self.assertNotEqual(p.hash, mmr_parent(ly, lx).hash)
        # The MMR of [x, y] is not an MMR with one "block" whose leaf hash
        # would be the inner node, and the bag of two peaks is not their
        # parent node.
        two = mmr_root([(x, 11), (y, 13)])
        self.assertEqual(two, hand_hp("Qubiqoin/mmr/root", p.hash, le(24, 16), le(2, 8)))
        self.assertNotEqual(two, hand_hp("Qubiqoin/mmr/root", p.hash, le(24, 16), le(1, 8)))
        bag = hand_hp("Qubiqoin/mmr/bag", p.hash, lz.hash, le(29, 16))
        self.assertNotEqual(bag, mmr_parent(p, lz).hash)
        three = mmr_root([(x, 11), (y, 13), (z, 5)])
        self.assertEqual(three, hand_hp("Qubiqoin/mmr/root", bag, le(29, 16), le(3, 8)))
        m = Mmr()
        for h, d in ((x, 11), (y, 13), (z, 5)):
            m.push_block(h, d)
        self.assertEqual(m.root(), three)
        # An MMR whose leaves are the inner node and z has another leaf
        # count, so another root, although its peaks are the same nodes.
        inner_as_leaf = Mmr()
        inner_as_leaf.push(p)
        inner_as_leaf.push(lz)
        self.assertEqual([n.hash for n in inner_as_leaf.peaks()][0], mmr_parent(p, lz).hash)
        self.assertNotEqual(inner_as_leaf.root(), three)
