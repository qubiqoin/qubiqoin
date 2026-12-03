"""Block body encoding (section 8.5).

    Block = Header || u32 n_shares || Header[n_shares] || u32 n_txs || ( u32 len || Tx )[n_txs]

- Serialized block size <= 4,194,304 bytes, everything included.
- ``n_shares <= 256``. Shares are strictly ascending by ``block_hash``.
- ``tx_root`` and ``witness_root`` are Merkle roots over the transactions'
  txids and wtxids; ``share_root`` commits to the share block hashes.

Written from the specification text only. This module covers the encoding
and the commitments that can be checked from the block alone. Share crediting
(section 8.6), proof of work, the filter and payout commitments (which need
chain state) are out of scope here.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import List, Tuple

from .codec import Reader, u32
from .errors import DecodeError, SpecError, ValidationError
from .header import HEADER_LEN, Header, decode_header
from .merkle import share_root, tx_root, witness_root
from .params import MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK, MAX_TX_BYTES
from .tx import Tx, decode_tx


@dataclass(frozen=True)
class Block:
    """A block: header, share headers and transactions (section 8.5)."""

    header: Header
    shares: Tuple[Header, ...]
    txs: Tuple[Tx, ...]

    def check(self) -> None:
        """Context-free rules of section 8.5 except the size limit."""
        if len(self.shares) > MAX_SHARES_PER_BLOCK:
            raise SpecError("block-too-many-shares", f"n_shares = {len(self.shares)}")
        hashes = [s.block_hash() for s in self.shares]
        for a, b in zip(hashes, hashes[1:]):
            if a == b:
                raise SpecError("block-shares-duplicate", "shares must be unique")
            if a > b:
                raise SpecError("block-shares-not-ascending", "shares must be strictly ascending by block_hash")

    def encode_unchecked(self) -> bytes:
        """Serialize without enforcing the section 8.5 rules (used to build negative tests)."""
        out = bytearray(self.header.encode_unchecked())
        out += u32(len(self.shares))
        for s in self.shares:
            out += s.encode_unchecked()
        out += u32(len(self.txs))
        for tx in self.txs:
            enc = tx.encode_unchecked()
            out += u32(len(enc)) + enc
        return bytes(out)

    def encode(self) -> bytes:
        """The one valid encoding of this block, at most 4,194,304 bytes."""
        self.check()
        out = bytearray(self.header.encode())
        out += u32(len(self.shares))
        for s in self.shares:
            out += s.encode()
        out += u32(len(self.txs))
        for tx in self.txs:
            enc = tx.encode()
            out += u32(len(enc)) + enc
        if len(out) > MAX_BLOCK_BYTES:
            raise SpecError("block-too-large", f"{len(out)} bytes")
        return bytes(out)


def decode_block(data: bytes) -> Block:
    """Strict block decoder (section 8.5).

    Rejects: more than 4,194,304 bytes, truncation, trailing bytes, any
    malformed header or transaction, ``n_shares > 256``, shares not strictly
    ascending by ``block_hash``, a transaction length prefix above 1,048,576
    or one that is not the exact length of the transaction that follows.
    """
    data = bytes(data)
    if len(data) > MAX_BLOCK_BYTES:
        raise DecodeError("block-too-large", f"{len(data)} bytes")
    r = Reader(data)
    header = decode_header(r.take(HEADER_LEN))
    n_shares = r.u32()
    if n_shares > MAX_SHARES_PER_BLOCK:
        raise DecodeError("block-too-many-shares", f"n_shares = {n_shares}")
    shares: List[Header] = []
    prev_hash = None
    for _ in range(n_shares):
        share = decode_header(r.take(HEADER_LEN))
        h = share.block_hash()
        if prev_hash is not None:
            if h == prev_hash:
                raise DecodeError("block-shares-duplicate", "shares must be unique")
            if h < prev_hash:
                raise DecodeError("block-shares-not-ascending", "shares must be strictly ascending by block_hash")
        prev_hash = h
        shares.append(share)
    n_txs = r.u32()
    txs: List[Tx] = []
    for _ in range(n_txs):
        length = r.u32()
        if length > MAX_TX_BYTES:
            raise DecodeError("tx-too-large", f"len = {length}")
        txs.append(decode_tx(r.take(length)))
    r.finish()
    return Block(header=header, shares=tuple(shares), txs=tuple(txs))


def check_block_commitments(block: Block) -> None:
    """Check the header commitments that depend only on the body (section 8.5).

    ``tx_root``, ``witness_root`` and ``share_root``. Also rejects a share that
    is the block's own header (section 8.6).
    """
    if bytes(block.header.tx_root) != tx_root([tx.txid() for tx in block.txs]):
        raise ValidationError("block-bad-tx-root", "tx_root mismatch")
    if bytes(block.header.witness_root) != witness_root([tx.wtxid() for tx in block.txs]):
        raise ValidationError("block-bad-witness-root", "witness_root mismatch")
    share_hashes = [s.block_hash() for s in block.shares]
    if bytes(block.header.share_root) != share_root(share_hashes):
        raise ValidationError("block-bad-share-root", "share_root mismatch")
    if block.header.block_hash() in share_hashes:
        raise ValidationError("block-share-is-own-header", "a block cannot list its own header as a share")
