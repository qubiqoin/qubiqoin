"""Section 8.2 rule 5: the work-weighted header MMR (upstream construction)."""

from __future__ import annotations

from typing import List, Tuple

from qbqref.mmr import Mmr, MmrNode, empty_root, leaf, mmr_root, parent, peak_heights, root_from_peaks, verify

from .util import RefTestCase, hand_hp, le


def block(i: int):
    return bytes([i]) * 32, 10 + i


class Construction(RefTestCase):
    def test_leaf_and_parent_layout(self) -> None:
        a = leaf(b"\x01" * 32, 10)
        self.assertEqual(a, MmrNode(hand_hp("Qubiqoin/mmr/leaf", b"\x01" * 32, le(10, 16)), 10))
        b = leaf(b"\x02" * 32, 11)
        p = parent(a, b)
        self.assertEqual(p, MmrNode(hand_hp("Qubiqoin/mmr/node", a.hash, b.hash, le(21, 16)), 21))

    def test_empty_root(self) -> None:
        self.assertEqual(empty_root(), hand_hp("Qubiqoin/mmr/root", bytes(32), le(0, 16), le(0, 8)))
        self.assertEqual(Mmr().root(), empty_root())
        self.assertEqual(mmr_root([]), empty_root())

    def test_one_leaf_root(self) -> None:
        a = leaf(*block(0))
        self.assertEqual(mmr_root([block(0)]), hand_hp("Qubiqoin/mmr/root", a.hash, le(10, 16), le(1, 8)))

    def test_two_leaf_root(self) -> None:
        p = parent(leaf(*block(0)), leaf(*block(1)))
        self.assertEqual(mmr_root([block(0), block(1)]), hand_hp("Qubiqoin/mmr/root", p.hash, le(21, 16), le(2, 8)))

    def test_three_leaf_root_bags_peaks(self) -> None:
        p = parent(leaf(*block(0)), leaf(*block(1)))
        c = leaf(*block(2))
        bag = hand_hp("Qubiqoin/mmr/bag", p.hash, c.hash, le(33, 16))
        self.assertEqual(
            mmr_root([block(0), block(1), block(2)]),
            hand_hp("Qubiqoin/mmr/root", bag, le(33, 16), le(3, 8)),
        )

    def test_seven_leaf_root_bags_right_to_left(self) -> None:
        ls = [leaf(*block(i)) for i in range(7)]
        p4 = parent(parent(ls[0], ls[1]), parent(ls[2], ls[3]))
        p2 = parent(ls[4], ls[5])
        p1 = ls[6]
        inner_work = p2.work + p1.work
        inner = hand_hp("Qubiqoin/mmr/bag", p2.hash, p1.hash, le(inner_work, 16))
        total = p4.work + inner_work
        outer = hand_hp("Qubiqoin/mmr/bag", p4.hash, inner, le(total, 16))
        self.assertEqual(
            mmr_root([block(i) for i in range(7)]),
            hand_hp("Qubiqoin/mmr/root", outer, le(total, 16), le(7, 8)),
        )
        self.assertEqual(root_from_peaks([p4, p2, p1], 7), mmr_root([block(i) for i in range(7)]))

    def test_peak_heights(self) -> None:
        self.assertEqual(peak_heights(0), [])
        self.assertEqual(peak_heights(1), [0])
        self.assertEqual(peak_heights(7), [2, 1, 0])
        self.assertEqual(peak_heights(8), [3])
        self.assertEqual(peak_heights(10), [3, 1])

    def test_work_saturates(self) -> None:
        big = 2**128 - 1
        p = parent(leaf(b"\x01" * 32, big), leaf(b"\x02" * 32, 5))
        self.assertEqual(p.work, big)

    def test_roots_are_distinct_and_work_is_total(self) -> None:
        m = Mmr()
        roots = {m.root()}
        for i in range(40):
            m.push_block(*block(i))
            roots.add(m.root())
            self.assertEqual(sum(p.work for p in m.peaks()), sum(10 + k for k in range(i + 1)))
        self.assertEqual(len(roots), 41)

    def test_difficulty_is_part_of_the_leaf(self) -> None:
        self.assertNotEqual(mmr_root([(b"\x01" * 32, 10)]), mmr_root([(b"\x01" * 32, 11)]))


def root_by_the_text(blocks: List[Tuple[bytes, int]]) -> bytes:
    """Section 8.2.1 followed sentence by sentence, with hashlib only (no qbqref.mmr code)."""
    cap = 2**128 - 1
    peaks: List[Tuple[int, bytes, int]] = []  # (height, hash, work), left to right
    for block_hash, difficulty in blocks:
        # leaf(block) = ( HP(leaf, block_hash, u128(difficulty)), work = difficulty )
        node = (0, hand_hp("Qubiqoin/mmr/leaf", block_hash, le(difficulty, 16)), difficulty)
        # "Appending a leaf merges equal-height peaks from the right"
        while peaks and peaks[-1][0] == node[0]:
            height, l_hash, l_work = peaks.pop()
            work = min(l_work + node[2], cap)  # "work sums saturate at 2^128 - 1"
            node = (height + 1, hand_hp("Qubiqoin/mmr/node", l_hash, node[1], le(work, 16)), work)
        peaks.append(node)
    # "the peaks, left to right, correspond to the set bits of the leaf count from high to low"
    count = len(blocks)
    assert [p[0] for p in peaks] == [b for b in range(63, -1, -1) if (count >> b) & 1]
    if not peaks:
        acc_hash, acc_work = bytes(32), 0  # "With no leaves the bagged node is (0^32, 0)"
    else:
        # "bagged from right to left, starting with the rightmost peak as the accumulator"
        _, acc_hash, acc_work = peaks[-1]
        for _, p_hash, p_work in reversed(peaks[:-1]):
            work = min(p_work + acc_work, cap)
            acc_hash, acc_work = hand_hp("Qubiqoin/mmr/bag", p_hash, acc_hash, le(work, 16)), work
    return hand_hp("Qubiqoin/mmr/root", acc_hash, le(acc_work, 16), le(count, 8))


class TextOfSection821(RefTestCase):
    """The upstream-derived implementation against the specification text of section 8.2.1."""

    def test_matches_the_text_for_every_size(self) -> None:
        import random

        rng = random.Random(0x0821)
        blocks = [(rng.randbytes(32), rng.randint(0, 2**40)) for _ in range(140)]
        for n in range(0, 141):
            self.assertEqual(mmr_root(blocks[:n]), root_by_the_text(blocks[:n]), msg=f"{n} leaves")

    def test_matches_the_text_when_work_saturates(self) -> None:
        import random

        rng = random.Random(0x0822)
        choices = [0, 1, 2**64, 2**126, 2**127, 2**128 - 1]
        blocks = [(rng.randbytes(32), rng.choice(choices)) for _ in range(40)]
        for n in range(0, 41):
            self.assertEqual(mmr_root(blocks[:n]), root_by_the_text(blocks[:n]), msg=f"{n} leaves")
        # Saturation is about the running total, not about any single difficulty.
        many = [(rng.randbytes(32), 2**124) for _ in range(20)]
        self.assertEqual(mmr_root(many), root_by_the_text(many))
        m = Mmr()
        for bh, d in many:
            m.push_block(bh, d)
        self.assertEqual(m.peaks()[0].work, 2**128 - 1)  # 16 leaves of 2^124 already reach the cap


class Proofs(RefTestCase):
    def test_proofs_for_every_leaf_and_size(self) -> None:
        """Port of the upstream test."""
        m = Mmr()
        for i in range(40):
            m.push_block(*block(i))
            root = m.root()
            for j in range(i + 1):
                proof = m.prove(j)
                self.assertTrue(verify(root, leaf(*block(j)), proof), msg=f"leaf {j} of {m.leaves}")
                wrong = leaf(bytes([j]) * 32, 11 + j)
                self.assertFalse(verify(root, wrong, proof))

    def test_proof_shape(self) -> None:
        m = Mmr()
        for i in range(10):
            m.push_block(*block(i))
        proof = m.prove(5)
        self.assertEqual(proof.leaves, 10)
        self.assertEqual(proof.peak_index, 0)
        self.assertEqual(len(proof.siblings), 3)
        self.assertEqual(len(proof.peaks), 2)
        self.assertEqual(proof.peaks[0], MmrNode(bytes(32), 0))  # placeholder for the leaf's own peak
        # Leaf 5 sits in the 8-leaf peak: siblings are leaf 4, then (6,7), then (0..3).
        ls = [leaf(*block(i)) for i in range(10)]
        self.assertEqual(proof.siblings[0], ls[4])
        self.assertEqual(proof.siblings[1], parent(ls[6], ls[7]))
        self.assertEqual(proof.siblings[2], parent(parent(ls[0], ls[1]), parent(ls[2], ls[3])))
        self.assertEqual(proof.peaks[1], parent(ls[8], ls[9]))
        self.assertEqual(len(ls[4].to_bytes()), 48)

    def test_tampered_proofs_fail(self) -> None:
        m = Mmr()
        for i in range(11):
            m.push_block(*block(i))
        root = m.root()
        proof = m.prove(9)
        good = leaf(*block(9))
        self.assertTrue(verify(root, good, proof))
        from dataclasses import replace

        self.assertFalse(verify(root, good, replace(proof, leaf_index=8)))
        self.assertFalse(verify(root, good, replace(proof, leaves=12)))
        self.assertFalse(verify(root, good, replace(proof, peak_index=0)))
        self.assertFalse(verify(root, good, replace(proof, siblings=proof.siblings[:-1])))
        self.assertFalse(verify(b"\x00" * 32, good, proof))
