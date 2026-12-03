"""Shared helpers for the test suite."""

from __future__ import annotations

import hashlib
import unittest
from typing import Any, Callable, Type

from qbqref.errors import SpecError


def sha3(data: bytes) -> bytes:
    """SHA3-256 straight from hashlib, used to recompute tagged hashes by hand."""
    return hashlib.sha3_256(data).digest()


def le(value: int, width: int) -> bytes:
    """Little-endian integer, independent of qbqref.codec."""
    return value.to_bytes(width, "little")


def hand_h(tag: str, data: bytes) -> bytes:
    """Section 1.1 ``H`` assembled by hand."""
    t = tag.encode("ascii")
    return sha3(le(len(t), 2) + t + data)


def hand_hp(tag: str, *parts: bytes) -> bytes:
    """Section 1.1 ``HP`` assembled by hand."""
    t = tag.encode("ascii")
    buf = le(len(t), 2) + t
    for p in parts:
        buf += le(len(p), 8) + p
    return sha3(buf)


def kid(i: int) -> bytes:
    """A fake 32-byte key id whose byte order follows ``i``."""
    return bytes([i]) * 32


class RefTestCase(unittest.TestCase):
    """TestCase with an assertion for a specific rejection code."""

    def assertRejects(
        self,
        code: str,
        fn: Callable[..., Any],
        *args: Any,
        exc: Type[SpecError] = SpecError,
        **kwargs: Any,
    ) -> None:
        with self.assertRaises(exc) as cm:
            fn(*args, **kwargs)
        self.assertEqual(cm.exception.code, code, msg=str(cm.exception))
