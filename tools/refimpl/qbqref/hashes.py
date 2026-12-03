"""Tagged hash functions H and HP (section 1.1) and SHA-256 for hash locks.

    H(tag, data)        = SHA3-256( u16(len(tag)) || tag || data )
    HP(tag, p1, .., pn) = SHA3-256( u16(len(tag)) || tag
                                    || u64(len(p1)) || p1 || .. || u64(len(pn)) || pn )

``tag`` is an ASCII string. SHA-256 (FIPS 180-4) appears only in hash locks.
"""

from __future__ import annotations

import hashlib

from .codec import u16, u64

HASH_LEN = 32


def _tag_bytes(tag: str) -> bytes:
    """ASCII bytes of a tag (section 1.1: "tag is an ASCII string")."""
    return tag.encode("ascii")


def H(tag: str, data: bytes) -> bytes:
    """Section 1.1: ``SHA3-256(u16(len(tag)) || tag || data)``."""
    t = _tag_bytes(tag)
    return hashlib.sha3_256(u16(len(t)) + t + bytes(data)).digest()


def HP(tag: str, *parts: bytes) -> bytes:
    """Section 1.1: tagged hash over length-prefixed parts (u64 length each)."""
    t = _tag_bytes(tag)
    h = hashlib.sha3_256()
    h.update(u16(len(t)))
    h.update(t)
    for p in parts:
        p = bytes(p)
        h.update(u64(len(p)))
        h.update(p)
    return h.digest()


def sha256(data: bytes) -> bytes:
    """SHA-256 (FIPS 180-4), used only by hash locks (sections 1.1 and 4)."""
    return hashlib.sha256(bytes(data)).digest()
