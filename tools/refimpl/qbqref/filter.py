"""Compact block filter (section 11).

    k      = first 16 bytes of HP("Qubiqoin/filter/key/v1", prev, u64(height))
    N      = number of elements
    P = 19,  M = 784,931,  F = N * M
    value  = ( SipHash-2-4(k, element) * F ) >> 64        (128-bit product)
    filter = u32(N) || Golomb-Rice coding with parameter P of the ascending
             differences of the sorted values, bits written most significant
             first, final byte padded with zero bits

With ``N = 0`` the filter is ``u32(0)``.

Written from the specification text, with BIP-158 for what "as in BIP-158"
refers to (Golomb-Rice bit layout, SipHash key split) and the SipHash paper
for SipHash-2-4. SipHash and Golomb-Rice are implemented here, not imported.
"""

from __future__ import annotations

from typing import Iterable, List, Sequence, Tuple

from .codec import U32_MAX, u32, u64
from .errors import DecodeError, SpecError
from .hashes import H, HP
from .tx import DataOut, NameOut, TxOut

FILTER_P = 19
FILTER_M = 784_931
TAG_FILTER_KEY = "Qubiqoin/filter/key/v1"
TAG_QID_NAME = "Qubiqoin/qid/name/v1"

_MASK64 = (1 << 64) - 1


def _rotl(x: int, b: int) -> int:
    return ((x << b) | (x >> (64 - b))) & _MASK64


def siphash24(key: bytes, data: bytes) -> int:
    """SipHash-2-4 with a 16-byte key, 64-bit output (Aumasson and Bernstein).

    The key is split as ``k0 = LE64(key[0:8])``, ``k1 = LE64(key[8:16])``.
    """
    if len(key) != 16:
        raise SpecError("bad-field", "SipHash key must be 16 bytes")
    k0 = int.from_bytes(key[:8], "little")
    k1 = int.from_bytes(key[8:], "little")
    v0 = k0 ^ 0x736F6D6570736575
    v1 = k1 ^ 0x646F72616E646F6D
    v2 = k0 ^ 0x6C7967656E657261
    v3 = k1 ^ 0x7465646279746573

    def sipround() -> None:
        nonlocal v0, v1, v2, v3
        v0 = (v0 + v1) & _MASK64
        v1 = _rotl(v1, 13)
        v1 ^= v0
        v0 = _rotl(v0, 32)
        v2 = (v2 + v3) & _MASK64
        v3 = _rotl(v3, 16)
        v3 ^= v2
        v0 = (v0 + v3) & _MASK64
        v3 = _rotl(v3, 21)
        v3 ^= v0
        v2 = (v2 + v1) & _MASK64
        v1 = _rotl(v1, 17)
        v1 ^= v2
        v2 = _rotl(v2, 32)

    data = bytes(data)
    full = len(data) - (len(data) % 8)
    for off in range(0, full, 8):
        m = int.from_bytes(data[off : off + 8], "little")
        v3 ^= m
        sipround()
        sipround()
        v0 ^= m
    last = ((len(data) & 0xFF) << 56) | int.from_bytes(data[full:], "little")
    v3 ^= last
    sipround()
    sipround()
    v0 ^= last
    v2 ^= 0xFF
    for _ in range(4):
        sipround()
    return v0 ^ v1 ^ v2 ^ v3


def filter_key(prev: bytes, height: int) -> bytes:
    """Section 11: first 16 bytes of ``HP("Qubiqoin/filter/key/v1", prev, u64(height))``."""
    if len(prev) != 32:
        raise SpecError("bad-field", "prev must be 32 bytes")
    return HP(TAG_FILTER_KEY, bytes(prev), u64(height))[:16]


def hash_to_range(key: bytes, element: bytes, f: int) -> int:
    """Section 11: ``(SipHash-2-4(k, element) * F) >> 64``."""
    return (siphash24(key, element) * f) >> 64


class _BitWriter:
    """Most-significant-bit-first bit writer; the final byte is zero padded."""

    def __init__(self) -> None:
        self._out = bytearray()
        self._acc = 0
        self._nbits = 0

    def write_bit(self, bit: int) -> None:
        self._acc = (self._acc << 1) | (bit & 1)
        self._nbits += 1
        if self._nbits == 8:
            self._out.append(self._acc)
            self._acc = 0
            self._nbits = 0

    def write_bits(self, value: int, count: int) -> None:
        for i in range(count - 1, -1, -1):
            self.write_bit((value >> i) & 1)

    def finish(self) -> bytes:
        if self._nbits:
            self._out.append(self._acc << (8 - self._nbits))
            self._acc = 0
            self._nbits = 0
        return bytes(self._out)


class _BitReader:
    """Most-significant-bit-first bit reader."""

    def __init__(self, data: bytes) -> None:
        self._data = bytes(data)
        self._pos = 0  # bit position

    def read_bit(self) -> int:
        byte = self._pos >> 3
        if byte >= len(self._data):
            raise DecodeError("truncated", "filter bit stream ended early")
        bit = (self._data[byte] >> (7 - (self._pos & 7))) & 1
        self._pos += 1
        return bit

    def read_bits(self, count: int) -> int:
        v = 0
        for _ in range(count):
            v = (v << 1) | self.read_bit()
        return v

    def check_end(self) -> None:
        """Only zero padding bits of the current byte may remain; no further bytes."""
        byte = (self._pos + 7) >> 3
        if byte != len(self._data):
            raise DecodeError("trailing-bytes", "bytes after the last coded value")
        while self._pos & 7:
            if self.read_bit():
                raise DecodeError("filter-nonzero-padding", "padding bits must be zero")


def golomb_rice_encode(deltas: Sequence[int], p: int = FILTER_P) -> bytes:
    """Golomb-Rice code each delta as in BIP-158: quotient ``delta >> p`` in unary
    (that many 1 bits, then a 0 bit), then the low ``p`` bits, most significant first."""
    w = _BitWriter()
    for d in deltas:
        if d < 0:
            raise SpecError("bad-field", "deltas must be non-negative")
        q = d >> p
        for _ in range(q):
            w.write_bit(1)
        w.write_bit(0)
        w.write_bits(d & ((1 << p) - 1), p)
    return w.finish()


def golomb_rice_decode(data: bytes, count: int, p: int = FILTER_P) -> List[int]:
    """Inverse of ``golomb_rice_encode`` for exactly ``count`` deltas; strict about the tail."""
    r = _BitReader(data)
    out: List[int] = []
    for _ in range(count):
        q = 0
        while r.read_bit():
            q += 1
        out.append((q << p) | r.read_bits(p))
    r.check_end()
    return out


def dedup_elements(elements: Iterable[bytes]) -> List[bytes]:
    """Section 11: elements are 32 bytes each, duplicates removed."""
    out = sorted({bytes(e) for e in elements})
    for e in out:
        if len(e) != 32:
            raise SpecError("bad-field", "filter elements must be 32 bytes")
    return out


def filter_values(elements: Iterable[bytes], prev: bytes, height: int) -> List[int]:
    """Sorted hashed values of the (deduplicated) elements. Equal values are kept."""
    elems = dedup_elements(elements)
    n = len(elems)
    key = filter_key(prev, height)
    f = n * FILTER_M
    return sorted(hash_to_range(key, e, f) for e in elems)


def build_filter(elements: Iterable[bytes], prev: bytes, height: int) -> bytes:
    """Section 11: the filter of a block with parent hash ``prev`` at ``height``."""
    elems = dedup_elements(elements)
    n = len(elems)
    if n > U32_MAX:
        raise SpecError("int-out-of-range", "too many filter elements")
    if n == 0:
        return u32(0)
    values = filter_values(elems, prev, height)
    deltas = [values[0]] + [b - a for a, b in zip(values, values[1:])]
    return u32(n) + golomb_rice_encode(deltas)


def decode_filter(filter_bytes: bytes) -> Tuple[int, List[int]]:
    """Decode a filter to ``(N, sorted values)``.

    Strict about what the encoder of section 11 can produce: exact length,
    zero padding bits, every value below ``F = N * M``.
    """
    filter_bytes = bytes(filter_bytes)
    if len(filter_bytes) < 4:
        raise DecodeError("truncated", "filter shorter than its count")
    n = int.from_bytes(filter_bytes[:4], "little")
    body = filter_bytes[4:]
    # Every coded value takes at least P + 1 bits; reject absurd counts early.
    if n * (FILTER_P + 1) > len(body) * 8:
        raise DecodeError("truncated", "filter body too short for its count")
    deltas = golomb_rice_decode(body, n)
    values: List[int] = []
    acc = 0
    for d in deltas:
        acc += d
        values.append(acc)
    if values and values[-1] >= n * FILTER_M:
        raise DecodeError("filter-value-out-of-range", "value >= N * M")
    return n, values


def filter_match(filter_bytes: bytes, prev: bytes, height: int, element: bytes) -> bool:
    """Probabilistic membership test: does ``element`` hash to a value in the filter."""
    n, values = decode_filter(filter_bytes)
    if n == 0:
        return False
    target = hash_to_range(filter_key(prev, height), element, n * FILTER_M)
    return target in set(values)


def name_element(name: bytes) -> bytes:
    """Section 11: ``H("Qubiqoin/qid/name/v1", name)``, the filter element of a NAME output's name."""
    return H(TAG_QID_NAME, bytes(name))


def block_filter_elements(
    spent_outputs: Iterable[TxOut],
    created_outputs: Iterable[TxOut],
    payout_owners: Iterable[bytes],
) -> List[bytes]:
    """Section 11 element set of a block, deduplicated and sorted.

    - the commitment of every output spent by the block's transactions
      (a spent reward output contributes its owner commitment);
    - the commitment of every PAY, NAME_COMMIT and NAME output created;
    - the owner commitment of every payout of the block;
    - for every NAME output created: its target and the hash of its name.
    """
    elems: List[bytes] = []
    for o in spent_outputs:
        if isinstance(o, DataOut):
            raise SpecError("bad-field", "DATA outputs can never be spent")
        elems.append(bytes(o.commitment))
    for o in created_outputs:
        if isinstance(o, DataOut):
            continue
        elems.append(bytes(o.commitment))
        if isinstance(o, NameOut):
            elems.append(bytes(o.target))
            elems.append(name_element(o.name))
    for owner in payout_owners:
        elems.append(bytes(owner))
    return dedup_elements(elems)
