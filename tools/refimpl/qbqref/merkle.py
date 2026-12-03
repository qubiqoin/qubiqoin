"""Block body commitments (section 8.5): tx_root, witness_root, share_root,
payout_digest and filter_hash.

Merkle root over leaves with tag prefix ``T``:

- no leaves: ``H(T + "/empty", "")``;
- otherwise combine pairs left to right with ``HP(T + "/node", l, r)``; an
  unpaired last node is promoted unchanged, never duplicated; repeat to one
  node ``r``; root = ``HP(T, r, u64(leaf count))``.

Written from the specification text only.
"""

from __future__ import annotations

from typing import List, Sequence, Tuple

from .codec import u32, u64
from .errors import SpecError
from .hashes import H, HP

TAG_TXROOT = "Qubiqoin/txroot"
TAG_WITNESSROOT = "Qubiqoin/witnessroot"
TAG_SHARES = "Qubiqoin/shares"
TAG_PAYOUTS = "Qubiqoin/payouts"
TAG_FILTER = "Qubiqoin/filter/v1"


def merkle_root(tag: str, leaves: Sequence[bytes]) -> bytes:
    """Section 8.5 Merkle root with tag prefix ``tag`` over 32-byte leaves."""
    for leaf in leaves:
        if len(leaf) != 32:
            raise SpecError("bad-field", "Merkle leaves must be 32 bytes")
    if len(leaves) == 0:
        return H(tag + "/empty", b"")
    level: List[bytes] = [bytes(x) for x in leaves]
    while len(level) > 1:
        nxt: List[bytes] = []
        for i in range(0, len(level) - 1, 2):
            nxt.append(HP(tag + "/node", level[i], level[i + 1]))
        if len(level) % 2 == 1:
            nxt.append(level[-1])  # promoted unchanged, never duplicated
        level = nxt
    return HP(tag, level[0], u64(len(leaves)))


def tx_root(txids: Sequence[bytes]) -> bytes:
    """Section 8.5: Merkle root over the transactions' txids, ``T = "Qubiqoin/txroot"``."""
    return merkle_root(TAG_TXROOT, txids)


def witness_root(wtxids: Sequence[bytes]) -> bytes:
    """Section 8.5: Merkle root over the transactions' wtxids, ``T = "Qubiqoin/witnessroot"``."""
    return merkle_root(TAG_WITNESSROOT, wtxids)


def share_root(share_block_hashes: Sequence[bytes]) -> bytes:
    """Section 8.5: ``H("Qubiqoin/shares", u32(n_shares) || block_hash(share_0) || ..)``.

    The shares are those listed in the block body, in body order. The block's
    own header is not included (it could not be: it contains this root).
    """
    for h in share_block_hashes:
        if len(h) != 32:
            raise SpecError("bad-field", "share hashes must be 32 bytes")
    return H(TAG_SHARES, u32(len(share_block_hashes)) + b"".join(bytes(h) for h in share_block_hashes))


def payout_digest(payouts: Sequence[Tuple[bytes, int]]) -> bytes:
    """Section 8.5: ``H("Qubiqoin/payouts", u32(n) || (owner Hash32 || value u64)*)``."""
    body = bytearray(u32(len(payouts)))
    for owner, value in payouts:
        if len(owner) != 32:
            raise SpecError("bad-field", "payout owner must be 32 bytes")
        body += bytes(owner) + u64(value)
    return H(TAG_PAYOUTS, bytes(body))


def filter_hash(filter_bytes: bytes) -> bytes:
    """Section 8.5: ``H("Qubiqoin/filter/v1", filter)``."""
    return H(TAG_FILTER, bytes(filter_bytes))
