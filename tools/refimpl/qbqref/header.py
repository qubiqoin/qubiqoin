"""Block header (sections 8.1 and 8.2).

    Header = version u32 || height u64 || prev Hash32 || mmr_root Hash32 || tx_root Hash32
             || witness_root Hash32 || share_root Hash32 || filter_hash Hash32
             || payout_digest Hash32 || miner Hash32 || timestamp u64 || difficulty u128 || nonce u64

Exactly 300 bytes.

    pow_hash   = H("Qubiqoin/header/pow", Header without the final nonce)
    block_hash = H("Qubiqoin/block", Header)

Written from the specification text only. KryptoHash verification (section
8.2 rule 6, section 8.3) and the wall-clock rule (8.2 rule 3) are out of scope.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Optional, Sequence, Tuple

from .codec import Reader, u32, u64, u128
from .errors import DecodeError, SpecError, ValidationError
from .hashes import H
from .params import MTP_WINDOW

HEADER_LEN = 300
NONCE_LEN = 8
HEADER_VERSION = 1

TAG_POW = "Qubiqoin/header/pow"
TAG_BLOCK = "Qubiqoin/block"

_HASH_FIELDS = (
    "prev",
    "mmr_root",
    "tx_root",
    "witness_root",
    "share_root",
    "filter_hash",
    "payout_digest",
    "miner",
)


def version_ok(version: int) -> bool:
    """Section 8.1: ``version & 0xFFFF == 1``; the upper 16 bits are signal bits."""
    return (version & 0xFFFF) == HEADER_VERSION


@dataclass(frozen=True)
class Header:
    """A 300-byte block header (section 8.1)."""

    version: int
    height: int
    prev: bytes
    mmr_root: bytes
    tx_root: bytes
    witness_root: bytes
    share_root: bytes
    filter_hash: bytes
    payout_digest: bytes
    miner: bytes
    timestamp: int
    difficulty: int
    nonce: int

    def encode_unchecked(self) -> bytes:
        """Serialize without the version rule (used to build negative tests)."""
        out = bytearray(u32(self.version) + u64(self.height))
        for name in _HASH_FIELDS:
            value = getattr(self, name)
            if len(value) != 32:
                raise SpecError("bad-field", f"{name} must be 32 bytes")
            out += bytes(value)
        out += u64(self.timestamp) + u128(self.difficulty) + u64(self.nonce)
        assert len(out) == HEADER_LEN
        return bytes(out)

    def encode(self) -> bytes:
        """Canonical 300-byte encoding (section 8.1)."""
        if not version_ok(self.version):
            raise SpecError("header-bad-version", f"version 0x{self.version:08x}")
        return self.encode_unchecked()

    def pow_hash(self) -> bytes:
        """Section 8.1: hash of the header without the final 8-byte nonce."""
        return pow_hash(self.encode())

    def block_hash(self) -> bytes:
        """Section 8.1: ``H("Qubiqoin/block", Header)``."""
        return block_hash(self.encode())


def pow_hash(header_bytes: bytes) -> bytes:
    """Section 8.1: ``H("Qubiqoin/header/pow", Header without the final nonce)``."""
    if len(header_bytes) != HEADER_LEN:
        raise SpecError("bad-field", "header must be 300 bytes")
    return H(TAG_POW, bytes(header_bytes[: HEADER_LEN - NONCE_LEN]))


def block_hash(header_bytes: bytes) -> bytes:
    """Section 8.1: ``H("Qubiqoin/block", Header)``."""
    if len(header_bytes) != HEADER_LEN:
        raise SpecError("bad-field", "header must be 300 bytes")
    return H(TAG_BLOCK, bytes(header_bytes))


def decode_header(data: bytes) -> Header:
    """Strict header decoder: exactly 300 bytes and ``version & 0xFFFF == 1`` (section 8.1)."""
    data = bytes(data)
    if len(data) < HEADER_LEN:
        raise DecodeError("truncated", f"header is {len(data)} bytes, need {HEADER_LEN}")
    if len(data) > HEADER_LEN:
        raise DecodeError("trailing-bytes", f"header is {len(data)} bytes, need {HEADER_LEN}")
    r = Reader(data)
    version = r.u32()
    if not version_ok(version):
        raise DecodeError("header-bad-version", f"version 0x{version:08x}")
    height = r.u64()
    hashes = [r.take(32) for _ in _HASH_FIELDS]
    timestamp = r.u64()
    difficulty = r.u128()
    nonce = r.u64()
    r.finish()
    return Header(version, height, *hashes, timestamp, difficulty, nonce)


def median_time_past(timestamps: Sequence[int]) -> int:
    """Section 8.2 rule 2: upper median of the last ``min(11, len)`` timestamps.

    ``timestamps`` are those of recent blocks ending with the parent. Sort
    ascending and take index ``len / 2``.
    """
    if not timestamps:
        raise SpecError("bad-field", "history must not be empty")
    window = sorted(timestamps[-min(MTP_WINDOW, len(timestamps)) :])
    return window[len(window) // 2]


def check_header_context(
    header: Header,
    parent: Header,
    history: Sequence[Tuple[int, int]],
    expected_difficulty: int,
    expected_mmr_root: Optional[bytes] = None,
) -> None:
    """Section 8.2 rules 1, 2, 2a, 4 and 5 (rule 5 only when ``expected_mmr_root`` is given).

    ``history`` is ``(timestamp, difficulty)`` of recent blocks ending with the
    parent. ``expected_difficulty`` is ``next_difficulty(history)`` (section
    8.4), computed by the caller. Rules 3 (wall clock) and 6 (KryptoHash) are
    out of scope.
    """
    if not version_ok(header.version):
        raise ValidationError("header-bad-version", f"version 0x{header.version:08x}")
    if header.height != parent.height + 1:
        raise ValidationError("header-bad-height", "height must be parent.height + 1")
    if bytes(header.prev) != parent.block_hash():
        raise ValidationError("header-bad-prev", "prev must be block_hash(parent)")
    mtp = median_time_past([t for t, _ in history])
    if not header.timestamp > mtp:
        raise ValidationError("header-timestamp-not-after-mtp", f"timestamp {header.timestamp}, mtp {mtp}")
    if header.timestamp < parent.timestamp:
        raise ValidationError("header-timestamp-below-parent", f"timestamp {header.timestamp}, parent {parent.timestamp}")
    if header.difficulty != expected_difficulty:
        raise ValidationError("header-bad-difficulty", "difficulty must equal next_difficulty(history)")
    if expected_mmr_root is not None and bytes(header.mmr_root) != bytes(expected_mmr_root):
        raise ValidationError("header-bad-mmr-root", "mmr_root mismatch")
