"""Work-weighted header Merkle Mountain Range (section 8.2 rule 5, section 8.2.1).

INDEPENDENCE NOTE: this module was first written when the specification only
said "upstream construction", so the construction (leaf contents, node
hashing, peak bagging, root, inclusion proof layout) was taken from the
upstream source (krypton-core ``mmr.rs``), read-only, with the QUBIQOIN tags
substituted. The revised specification states the construction in section
8.2.1; the code was then checked against that text (tests/test_mmr.py has a
second implementation written from the text alone) and matches it. The
inclusion proof layout is not in the specification and remains upstream's.
The data layout here (a peak stack and a per-peak subtree) is this package's
own.

    leaf(block_hash, difficulty) = ( HP(".../mmr/leaf", block_hash, u128(difficulty)), work = difficulty )
    parent(l, r)                 = ( HP(".../mmr/node", l.hash, r.hash, u128(work)), work = l.work + r.work )
    bag (right to left)          = ( HP(".../mmr/bag", p.hash, acc.hash, u128(work)), work = p.work + acc.work )
    root                         = HP(".../mmr/root", hash, u128(work), u64(leaves))

Work sums saturate at ``2^128 - 1``. With no leaves the bagged node is
``(0^32, 0)``.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import List, Optional, Sequence, Tuple

from .codec import U128_MAX, u64, u128
from .errors import SpecError
from .hashes import HP

TAG_LEAF = "Qubiqoin/mmr/leaf"
TAG_NODE = "Qubiqoin/mmr/node"
TAG_BAG = "Qubiqoin/mmr/bag"
TAG_ROOT = "Qubiqoin/mmr/root"


@dataclass(frozen=True)
class MmrNode:
    """A node: 32-byte hash and the total work beneath it."""

    hash: bytes
    work: int

    def to_bytes(self) -> bytes:
        """48-byte serialization used in proofs: ``hash || u128(work)``."""
        return bytes(self.hash) + u128(self.work)


def _sat_add(a: int, b: int) -> int:
    return min(a + b, U128_MAX)


def leaf(block_hash: bytes, difficulty: int) -> MmrNode:
    """Leaf node for one block: its ``block_hash`` and its header ``difficulty``."""
    if len(block_hash) != 32:
        raise SpecError("bad-field", "block hash must be 32 bytes")
    return MmrNode(hash=HP(TAG_LEAF, bytes(block_hash), u128(difficulty)), work=difficulty)


def parent(left: MmrNode, right: MmrNode) -> MmrNode:
    """Inner node over two equal-height subtrees."""
    work = _sat_add(left.work, right.work)
    return MmrNode(hash=HP(TAG_NODE, left.hash, right.hash, u128(work)), work=work)


def peak_heights(leaves: int) -> List[int]:
    """Heights of the peaks of an MMR with ``leaves`` leaves, left to right (set bits, high to low)."""
    return [h for h in range(63, -1, -1) if (leaves >> h) & 1]


def root_from_peaks(peaks: Sequence[MmrNode], leaves: int) -> bytes:
    """Root committing to all peaks, the leaf count and the total work."""
    acc: Optional[MmrNode] = None
    for p in reversed(peaks):
        if acc is None:
            acc = p
        else:
            work = _sat_add(p.work, acc.work)
            acc = MmrNode(hash=HP(TAG_BAG, p.hash, acc.hash, u128(work)), work=work)
    h, w = (acc.hash, acc.work) if acc is not None else (bytes(32), 0)
    return HP(TAG_ROOT, h, u128(w), u64(leaves))


def _subtree_root(nodes: Sequence[MmrNode]) -> MmrNode:
    """Root of a perfect binary tree over ``nodes`` (length a power of two)."""
    level = list(nodes)
    while len(level) > 1:
        level = [parent(level[i], level[i + 1]) for i in range(0, len(level), 2)]
    return level[0]


@dataclass(frozen=True)
class MmrProof:
    """Inclusion proof of one leaf (upstream layout).

    ``siblings`` run from the leaf up to its peak. ``peaks`` holds all peaks
    left to right with the leaf's own peak replaced by the placeholder
    ``(0^32, 0)``.
    """

    leaves: int
    leaf_index: int
    siblings: Tuple[MmrNode, ...]
    peaks: Tuple[MmrNode, ...]
    peak_index: int


class Mmr:
    """In-memory MMR over a list of leaves."""

    def __init__(self) -> None:
        self._leaves: List[MmrNode] = []
        self._peaks: List[Tuple[int, MmrNode]] = []  # (height, node), left to right

    @property
    def leaves(self) -> int:
        return len(self._leaves)

    def push(self, node: MmrNode) -> None:
        """Append a leaf, merging equal-height peaks from the right."""
        self._leaves.append(node)
        height = 0
        while self._peaks and self._peaks[-1][0] == height:
            _, left = self._peaks.pop()
            node = parent(left, node)
            height += 1
        self._peaks.append((height, node))

    def push_block(self, block_hash: bytes, difficulty: int) -> None:
        """Append the leaf of one block."""
        self.push(leaf(block_hash, difficulty))

    def peaks(self) -> List[MmrNode]:
        return [node for _, node in self._peaks]

    def root(self) -> bytes:
        """Root over all leaves pushed so far."""
        return root_from_peaks(self.peaks(), self.leaves)

    def prove(self, leaf_index: int) -> MmrProof:
        """Inclusion proof for leaf ``leaf_index``."""
        if not 0 <= leaf_index < self.leaves:
            raise SpecError("bad-field", "leaf index out of range")
        first = 0
        for pi, (height, _) in enumerate(self._peaks):
            size = 1 << height
            if first <= leaf_index < first + size:
                siblings: List[MmrNode] = []
                lo, width, idx = first, size, leaf_index - first
                # Collect siblings top-down, then reverse to leaf-to-peak order.
                while width > 1:
                    half = width // 2
                    if idx < half:
                        siblings.append(_subtree_root(self._leaves[lo + half : lo + width]))
                    else:
                        siblings.append(_subtree_root(self._leaves[lo : lo + half]))
                        lo += half
                        idx -= half
                    width = half
                siblings.reverse()
                peaks = [
                    MmrNode(hash=bytes(32), work=0) if i == pi else node
                    for i, (_, node) in enumerate(self._peaks)
                ]
                return MmrProof(
                    leaves=self.leaves,
                    leaf_index=leaf_index,
                    siblings=tuple(siblings),
                    peaks=tuple(peaks),
                    peak_index=pi,
                )
            first += size
        raise AssertionError("unreachable")


def mmr_root(blocks: Sequence[Tuple[bytes, int]]) -> bytes:
    """MMR root over ``(block_hash, difficulty)`` of blocks ``0 .. n-1`` (section 8.2 rule 5)."""
    m = Mmr()
    for block_hash, difficulty in blocks:
        m.push_block(block_hash, difficulty)
    return m.root()


def empty_root() -> bytes:
    """Root of the empty MMR, the ``mmr_root`` of the genesis header (section 13)."""
    return root_from_peaks([], 0)


def verify(root: bytes, leaf_node: MmrNode, proof: MmrProof) -> bool:
    """Check that ``leaf_node`` is leaf ``proof.leaf_index`` of the MMR with root ``root``."""
    heights = peak_heights(proof.leaves)
    if not 0 <= proof.peak_index < len(heights):
        return False
    height = heights[proof.peak_index]
    first = sum(1 << h for h in heights[: proof.peak_index])
    if (
        len(proof.peaks) != len(heights)
        or len(proof.siblings) != height
        or proof.leaf_index < first
        or proof.leaf_index >= first + (1 << height)
    ):
        return False
    node = leaf_node
    offset = proof.leaf_index - first
    for k, s in enumerate(proof.siblings):
        node = parent(node, s) if (offset >> k) & 1 == 0 else parent(s, node)
    peaks = list(proof.peaks)
    peaks[proof.peak_index] = node
    return root_from_peaks(peaks, proof.leaves) == bytes(root)
