"""Section 1.1: H, HP and the underlying primitives."""

from __future__ import annotations

import hashlib

from qbqref import codec
from qbqref.errors import DecodeError, SpecError
from qbqref.hashes import H, HP, sha256

from .util import RefTestCase, le, sha3


class KnownAnswers(RefTestCase):
    """Known answers that do not depend on this package being right."""

    def test_sha3_256_empty(self) -> None:
        self.assertEqual(
            hashlib.sha3_256(b"").hexdigest(),
            "a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a",
        )

    def test_sha3_256_abc(self) -> None:
        self.assertEqual(
            hashlib.sha3_256(b"abc").hexdigest(),
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532",
        )

    def test_sha256_known_answers(self) -> None:
        self.assertEqual(
            sha256(b"").hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        )
        self.assertEqual(
            sha256(b"abc").hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )


class TaggedHashes(RefTestCase):
    def test_h_layout(self) -> None:
        self.assertEqual(H("ab", b"cd"), sha3(b"\x02\x00" + b"ab" + b"cd"))
        self.assertEqual(H("", b""), sha3(b"\x00\x00"))
        tag = "Qubiqoin/policy/v1"
        self.assertEqual(H(tag, b"\x01\x02"), sha3(le(len(tag), 2) + tag.encode() + b"\x01\x02"))

    def test_hp_layout(self) -> None:
        self.assertEqual(
            HP("ab", b"c", b""),
            sha3(b"\x02\x00" + b"ab" + le(1, 8) + b"c" + le(0, 8)),
        )

    def test_hp_without_parts_equals_h_of_empty(self) -> None:
        self.assertEqual(HP("x"), H("x", b""))

    def test_hp_part_boundaries_matter(self) -> None:
        self.assertNotEqual(HP("t", b"ab", b"c"), HP("t", b"a", b"bc"))
        self.assertNotEqual(HP("t", b"abc"), HP("t", b"abc", b""))

    def test_h_and_hp_differ(self) -> None:
        self.assertNotEqual(H("t", b"abc"), HP("t", b"abc"))

    def test_tag_separates(self) -> None:
        self.assertNotEqual(H("Qubiqoin/txid/v1", b"x"), H("Qubiqoin/wtxid/v1", b"x"))

    def test_non_ascii_tag_is_refused(self) -> None:
        with self.assertRaises(UnicodeEncodeError):
            H("t\u00e9", b"")


class Codec(RefTestCase):
    def test_little_endian(self) -> None:
        self.assertEqual(codec.u16(0x0102), b"\x02\x01")
        self.assertEqual(codec.u32(1), b"\x01\x00\x00\x00")
        self.assertEqual(codec.u64(2**64 - 1), b"\xff" * 8)
        self.assertEqual(codec.u128(1 << 120), b"\x00" * 15 + b"\x01")

    def test_out_of_range(self) -> None:
        self.assertRejects("int-out-of-range", codec.u8, 256)
        self.assertRejects("int-out-of-range", codec.u16, -1)
        self.assertRejects("int-out-of-range", codec.u64, 2**64)
        self.assertRejects("int-out-of-range", codec.u128, 2**128)

    def test_reader_truncation_and_trailing(self) -> None:
        r = codec.Reader(b"\x01\x02\x03")
        self.assertEqual(r.u16(), 0x0201)
        self.assertRejects("truncated", r.u16, exc=DecodeError)
        self.assertRejects("trailing-bytes", r.finish, exc=DecodeError)
        self.assertEqual(r.u8(), 3)
        r.finish()

    def test_checked_add(self) -> None:
        self.assertEqual(codec.checked_add_u64(2**64 - 2, 1, "x"), 2**64 - 1)
        self.assertRejects("overflow", codec.checked_add_u64, 2**64 - 1, 1, "x", exc=SpecError)
