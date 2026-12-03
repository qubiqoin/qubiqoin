"""Fixed-width little-endian integer coding and a strict reader (section 1).

Section 1: all integers are unsigned, fixed width, little-endian; a decoder
must reject truncated input and trailing bytes.
"""

from __future__ import annotations

from .errors import DecodeError, SpecError

U8_MAX = (1 << 8) - 1
U16_MAX = (1 << 16) - 1
U32_MAX = (1 << 32) - 1
U64_MAX = (1 << 64) - 1
U128_MAX = (1 << 128) - 1


def _uint(value: int, width: int) -> bytes:
    """Encode ``value`` as an unsigned little-endian integer of ``width`` bytes."""
    if not isinstance(value, int) or isinstance(value, bool):
        raise SpecError("int-out-of-range", f"not an integer: {value!r}")
    if value < 0 or value >> (8 * width):
        raise SpecError("int-out-of-range", f"{value} does not fit in u{8 * width}")
    return value.to_bytes(width, "little")


def u8(value: int) -> bytes:
    """u8 (section 1)."""
    return _uint(value, 1)


def u16(value: int) -> bytes:
    """u16 little-endian (section 1)."""
    return _uint(value, 2)


def u32(value: int) -> bytes:
    """u32 little-endian (section 1)."""
    return _uint(value, 4)


def u64(value: int) -> bytes:
    """u64 little-endian (section 1)."""
    return _uint(value, 8)


def u128(value: int) -> bytes:
    """u128 little-endian (section 1)."""
    return _uint(value, 16)


def checked_add_u64(a: int, b: int, what: str) -> int:
    """Checked u64 addition. Section 1: all arithmetic is checked; overflow is invalid."""
    s = a + b
    if s > U64_MAX:
        raise SpecError("overflow", what)
    return s


def require_bytes(value: object, length: int, what: str) -> bytes:
    """Return ``value`` as bytes after checking it is exactly ``length`` bytes."""
    if not isinstance(value, (bytes, bytearray)):
        raise SpecError("bad-field", f"{what}: expected bytes")
    if len(value) != length:
        raise SpecError("bad-field", f"{what}: expected {length} bytes, got {len(value)}")
    return bytes(value)


class Reader:
    """Strict cursor over a byte string.

    ``take`` raises ``DecodeError("truncated")`` when the input is too short and
    ``finish`` raises ``DecodeError("trailing-bytes")`` when input is left over
    (section 1).
    """

    def __init__(self, data: bytes) -> None:
        self._data = bytes(data)
        self._pos = 0

    @property
    def pos(self) -> int:
        """Number of bytes consumed so far."""
        return self._pos

    def remaining(self) -> int:
        """Number of bytes not yet consumed."""
        return len(self._data) - self._pos

    def take(self, n: int) -> bytes:
        """Consume exactly ``n`` bytes."""
        if n < 0 or self.remaining() < n:
            raise DecodeError("truncated", f"need {n} bytes at offset {self._pos}, have {self.remaining()}")
        out = self._data[self._pos : self._pos + n]
        self._pos += n
        return out

    def u8(self) -> int:
        return self.take(1)[0]

    def u16(self) -> int:
        return int.from_bytes(self.take(2), "little")

    def u32(self) -> int:
        return int.from_bytes(self.take(4), "little")

    def u64(self) -> int:
        return int.from_bytes(self.take(8), "little")

    def u128(self) -> int:
        return int.from_bytes(self.take(16), "little")

    def finish(self) -> None:
        """Reject trailing bytes (section 1)."""
        if self.remaining() != 0:
            raise DecodeError("trailing-bytes", f"{self.remaining()} bytes left at offset {self._pos}")
