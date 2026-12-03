"""Addresses (section 7): Bech32m over a 32-byte policy commitment.

    address = bech32m( hrp, [0] || convertbits(commitment, 8 -> 5, pad = true) )

Bech32m is implemented here from BIP-350 (checksum constant 0x2bc830a3) and
BIP-173 (character set, polymod generator, HRP expansion). Decoding requires
lower case or upper case (not mixed), a valid checksum, the expected HRP, type
0, exactly 32 payload bytes and zero padding bits.
"""

from __future__ import annotations

from typing import List, Optional, Tuple

from .errors import DecodeError, SpecError

CHARSET = "qpzry9x8gf2tvdw0s3jn54khce6mua7l"
BECH32M_CONST = 0x2BC830A3
_GENERATOR = (0x3B6A57B2, 0x26508E6D, 0x1EA119FA, 0x3D4233DD, 0x2A1462B3)
BECH32_MAX_LEN = 90  # BIP-173 overall length limit

ADDRESS_TYPE_POLICY = 0
COMMITMENT_LEN = 32
_PAYLOAD_GROUPS = 52  # ceil(256 / 5)


def _polymod(values: List[int]) -> int:
    chk = 1
    for v in values:
        top = chk >> 25
        chk = ((chk & 0x1FFFFFF) << 5) ^ v
        for i in range(5):
            if (top >> i) & 1:
                chk ^= _GENERATOR[i]
    return chk


def _hrp_expand(hrp: str) -> List[int]:
    return [ord(c) >> 5 for c in hrp] + [0] + [ord(c) & 31 for c in hrp]


def _create_checksum(hrp: str, data: List[int]) -> List[int]:
    polymod = _polymod(_hrp_expand(hrp) + data + [0, 0, 0, 0, 0, 0]) ^ BECH32M_CONST
    return [(polymod >> (5 * (5 - i))) & 31 for i in range(6)]


def bech32m_encode(hrp: str, data: List[int]) -> str:
    """Encode 5-bit ``data`` under ``hrp`` with the Bech32m checksum. Output is lower case."""
    if not hrp or any(ord(c) < 33 or ord(c) > 126 for c in hrp) or hrp != hrp.lower():
        raise SpecError("bad-hrp", repr(hrp))
    if any(not 0 <= d < 32 for d in data):
        raise SpecError("bad-field", "data values must be 5-bit")
    combined = data + _create_checksum(hrp, data)
    return hrp + "1" + "".join(CHARSET[d] for d in combined)


def bech32m_decode(s: str, max_len: Optional[int] = BECH32_MAX_LEN) -> Tuple[str, List[int]]:
    """Decode a Bech32m string to ``(hrp, data)`` (lower-cased HRP, data without the checksum).

    Rejection codes: ``bech32-char-out-of-range``, ``bech32-mixed-case``,
    ``bech32-too-long``, ``bech32-no-separator``, ``bech32-empty-hrp``,
    ``bech32-too-short``, ``bech32-bad-character``, ``bech32-bad-checksum``.
    """
    if any(ord(c) < 33 or ord(c) > 126 for c in s):
        raise DecodeError("bech32-char-out-of-range", "characters must be in 33..126")
    if s.lower() != s and s.upper() != s:
        raise DecodeError("bech32-mixed-case", "mixed case")
    if max_len is not None and len(s) > max_len:
        raise DecodeError("bech32-too-long", f"{len(s)} characters")
    s = s.lower()
    pos = s.rfind("1")
    if pos < 0:
        raise DecodeError("bech32-no-separator", "no separator")
    if pos < 1:
        raise DecodeError("bech32-empty-hrp", "empty human-readable part")
    if pos + 7 > len(s):
        raise DecodeError("bech32-too-short", "data part shorter than the checksum")
    hrp = s[:pos]
    data: List[int] = []
    for c in s[pos + 1 :]:
        d = CHARSET.find(c)
        if d < 0:
            raise DecodeError("bech32-bad-character", repr(c))
        data.append(d)
    if _polymod(_hrp_expand(hrp) + data) != BECH32M_CONST:
        raise DecodeError("bech32-bad-checksum", "checksum mismatch")
    return hrp, data[:-6]


def convertbits(data: List[int], frombits: int, tobits: int, pad: bool) -> Optional[List[int]]:
    """General power-of-two base conversion (BIP-173 reference algorithm).

    With ``pad = False`` returns ``None`` if the leftover bits are not a short
    all-zero padding.
    """
    acc = 0
    bits = 0
    ret: List[int] = []
    maxv = (1 << tobits) - 1
    max_acc = (1 << (frombits + tobits - 1)) - 1
    for value in data:
        if value < 0 or (value >> frombits):
            return None
        acc = ((acc << frombits) | value) & max_acc
        bits += frombits
        while bits >= tobits:
            bits -= tobits
            ret.append((acc >> bits) & maxv)
    if pad:
        if bits:
            ret.append((acc << (tobits - bits)) & maxv)
    elif bits >= frombits or ((acc << (tobits - bits)) & maxv):
        return None
    return ret


def encode_address(hrp: str, commitment: bytes) -> str:
    """Section 7: address of a 32-byte policy commitment (lower case)."""
    if len(commitment) != COMMITMENT_LEN:
        raise SpecError("bad-field", "commitment must be 32 bytes")
    groups = convertbits(list(commitment), 8, 5, True)
    assert groups is not None and len(groups) == _PAYLOAD_GROUPS
    return bech32m_encode(hrp, [ADDRESS_TYPE_POLICY] + groups)


def decode_address(address: str, expected_hrp: str) -> bytes:
    """Section 7: decode an address for the network whose HRP is ``expected_hrp``.

    Rejection codes beyond those of ``bech32m_decode``: ``address-wrong-hrp``,
    ``address-empty``, ``address-wrong-type``, ``address-wrong-length``,
    ``address-nonzero-padding``.
    """
    hrp, data = bech32m_decode(address)
    if hrp != expected_hrp:
        raise DecodeError("address-wrong-hrp", f"{hrp!r}, expected {expected_hrp!r}")
    if not data:
        raise DecodeError("address-empty", "no program type")
    if data[0] != ADDRESS_TYPE_POLICY:
        raise DecodeError("address-wrong-type", f"type {data[0]}")
    groups = data[1:]
    if len(groups) != _PAYLOAD_GROUPS:
        raise DecodeError("address-wrong-length", f"{len(groups)} payload groups, need {_PAYLOAD_GROUPS}")
    # 52 groups carry 260 bits: 32 bytes and 4 padding bits that must be zero.
    if groups[-1] & 0x0F:
        raise DecodeError("address-nonzero-padding", "padding bits must be zero")
    payload = convertbits(groups, 5, 8, False)
    if payload is None or len(payload) != COMMITMENT_LEN:
        raise DecodeError("address-wrong-length", "payload is not exactly 32 bytes")
    return bytes(payload)
