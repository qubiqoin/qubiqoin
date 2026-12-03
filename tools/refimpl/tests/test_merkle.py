"""Section 8.5: tx_root, witness_root, share_root, payout_digest, filter_hash."""

from __future__ import annotations

from typing import List

from qbqref.merkle import filter_hash, merkle_root, payout_digest, share_root, tx_root, witness_root

from .util import RefTestCase, hand_h, hand_hp, le

T = "Qubiqoin/txroot"
W = "Qubiqoin/witnessroot"


def leaves(n: int) -> List[bytes]:
    return [bytes([i + 1]) * 32 for i in range(n)]


def node(tag: str, left: bytes, right: bytes) -> bytes:
    return hand_hp(tag + "/node", left, right)


def root(tag: str, top: bytes, count: int) -> bytes:
    return hand_hp(tag, top, le(count, 8))


class MerkleRoots(RefTestCase):
    def test_empty(self) -> None:
        self.assertEqual(tx_root([]), hand_h("Qubiqoin/txroot/empty", b""))
        self.assertEqual(witness_root([]), hand_h("Qubiqoin/witnessroot/empty", b""))
        self.assertNotEqual(tx_root([]), witness_root([]))

    def test_one_leaf(self) -> None:
        (a,) = leaves(1)
        self.assertEqual(tx_root([a]), root(T, a, 1))

    def test_two_leaves(self) -> None:
        a, b = leaves(2)
        self.assertEqual(tx_root([a, b]), root(T, node(T, a, b), 2))
        self.assertNotEqual(tx_root([a, b]), tx_root([b, a]))

    def test_three_leaves_promote_unpaired(self) -> None:
        a, b, c = leaves(3)
        self.assertEqual(tx_root([a, b, c]), root(T, node(T, node(T, a, b), c), 3))
        # Never duplicated: this is not the Bitcoin rule.
        self.assertNotEqual(tx_root([a, b, c]), root(T, node(T, node(T, a, b), node(T, c, c)), 3))

    def test_five_leaves(self) -> None:
        a, b, c, d, e = leaves(5)
        top = node(T, node(T, node(T, a, b), node(T, c, d)), e)
        self.assertEqual(tx_root([a, b, c, d, e]), root(T, top, 5))

    def test_six_leaves(self) -> None:
        a, b, c, d, e, f = leaves(6)
        top = node(T, node(T, node(T, a, b), node(T, c, d)), node(T, e, f))
        self.assertEqual(tx_root([a, b, c, d, e, f]), root(T, top, 6))

    def test_seven_leaves(self) -> None:
        a, b, c, d, e, f, g = leaves(7)
        top = node(T, node(T, node(T, a, b), node(T, c, d)), node(T, node(T, e, f), g))
        self.assertEqual(tx_root([a, b, c, d, e, f, g]), root(T, top, 7))

    def test_eight_leaves(self) -> None:
        ls = leaves(8)
        l1 = [node(T, ls[i], ls[i + 1]) for i in range(0, 8, 2)]
        l2 = [node(T, l1[0], l1[1]), node(T, l1[2], l1[3])]
        self.assertEqual(tx_root(ls), root(T, node(T, l2[0], l2[1]), 8))

    def test_witness_root_uses_its_own_tags(self) -> None:
        a, b, c = leaves(3)
        self.assertEqual(witness_root([a, b, c]), root(W, node(W, node(W, a, b), c), 3))
        self.assertNotEqual(witness_root([a, b, c]), tx_root([a, b, c]))

    def test_leaf_count_is_committed(self) -> None:
        """A promoted node cannot be confused with a smaller tree."""
        a, b, c = leaves(3)
        inner = node(T, a, b)
        self.assertNotEqual(tx_root([a, b, c]), tx_root([inner, c]))

    def test_all_sizes_distinct(self) -> None:
        roots = {merkle_root(T, leaves(n)) for n in range(0, 40)}
        self.assertEqual(len(roots), 40)

    def test_bad_leaf_length(self) -> None:
        self.assertRejects("bad-field", tx_root, [b"\x00" * 31])


class OtherCommitments(RefTestCase):
    def test_share_root(self) -> None:
        self.assertEqual(share_root([]), hand_h("Qubiqoin/shares", le(0, 4)))
        a, b = leaves(2)
        self.assertEqual(share_root([a, b]), hand_h("Qubiqoin/shares", le(2, 4) + a + b))
        self.assertNotEqual(share_root([a, b]), share_root([b, a]))

    def test_payout_digest(self) -> None:
        self.assertEqual(payout_digest([]), hand_h("Qubiqoin/payouts", le(0, 4)))
        a, b = leaves(2)
        self.assertEqual(
            payout_digest([(a, 5), (b, 2**64 - 1)]),
            hand_h("Qubiqoin/payouts", le(2, 4) + a + le(5, 8) + b + le(2**64 - 1, 8)),
        )

    def test_filter_hash(self) -> None:
        self.assertEqual(filter_hash(le(0, 4)), hand_h("Qubiqoin/filter/v1", le(0, 4)))
