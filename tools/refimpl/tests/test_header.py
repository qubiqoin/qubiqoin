"""Sections 8.1 and 8.2: header encoding, hashes, version rule, median time past."""

from __future__ import annotations

import random

from qbqref.errors import DecodeError, ValidationError
from qbqref.header import (
    HEADER_LEN,
    Header,
    block_hash,
    check_header_context,
    decode_header,
    median_time_past,
    pow_hash,
    version_ok,
)

from .util import RefTestCase, hand_h, le


def sample_header(**overrides) -> Header:
    fields = dict(
        version=1,
        height=7,
        prev=b"\x01" * 32,
        mmr_root=b"\x02" * 32,
        tx_root=b"\x03" * 32,
        witness_root=b"\x04" * 32,
        share_root=b"\x05" * 32,
        filter_hash=b"\x06" * 32,
        payout_digest=b"\x07" * 32,
        miner=b"\x08" * 32,
        timestamp=1_800_000_000,
        difficulty=123_456_789,
        nonce=42,
    )
    fields.update(overrides)
    return Header(**fields)


def random_header(rng: random.Random) -> Header:
    return Header(
        version=1 | (rng.randint(0, 0xFFFF) << 16),
        height=rng.randint(0, 2**64 - 1),
        prev=rng.randbytes(32),
        mmr_root=rng.randbytes(32),
        tx_root=rng.randbytes(32),
        witness_root=rng.randbytes(32),
        share_root=rng.randbytes(32),
        filter_hash=rng.randbytes(32),
        payout_digest=rng.randbytes(32),
        miner=rng.randbytes(32),
        timestamp=rng.randint(0, 2**64 - 1),
        difficulty=rng.randint(0, 2**128 - 1),
        nonce=rng.randint(0, 2**64 - 1),
    )


class Encoding(RefTestCase):
    def test_header_is_exactly_300_bytes(self) -> None:
        self.assertEqual(HEADER_LEN, 300)
        self.assertEqual(len(sample_header().encode()), 300)
        self.assertEqual(4 + 8 + 8 * 32 + 8 + 16 + 8, 300)

    def test_layout(self) -> None:
        h = sample_header()
        expected = (
            le(1, 4)
            + le(7, 8)
            + b"\x01" * 32
            + b"\x02" * 32
            + b"\x03" * 32
            + b"\x04" * 32
            + b"\x05" * 32
            + b"\x06" * 32
            + b"\x07" * 32
            + b"\x08" * 32
            + le(1_800_000_000, 8)
            + le(123_456_789, 16)
            + le(42, 8)
        )
        self.assertEqual(h.encode(), expected)

    def test_hashes(self) -> None:
        h = sample_header()
        enc = h.encode()
        self.assertEqual(h.pow_hash(), hand_h("Qubiqoin/header/pow", enc[:292]))
        self.assertEqual(h.block_hash(), hand_h("Qubiqoin/block", enc))
        self.assertEqual(pow_hash(enc), h.pow_hash())
        self.assertEqual(block_hash(enc), h.block_hash())

    def test_pow_hash_excludes_only_the_nonce(self) -> None:
        a = sample_header(nonce=1)
        b = sample_header(nonce=2)
        self.assertEqual(a.pow_hash(), b.pow_hash())
        self.assertNotEqual(a.block_hash(), b.block_hash())
        # miner and difficulty are inside the proof-of-work input.
        self.assertNotEqual(a.pow_hash(), sample_header(nonce=1, miner=b"\x09" * 32).pow_hash())
        self.assertNotEqual(a.pow_hash(), sample_header(nonce=1, difficulty=5).pow_hash())
        self.assertNotEqual(a.pow_hash(), sample_header(nonce=1, timestamp=5).pow_hash())

    def test_round_trip_random_headers(self) -> None:
        rng = random.Random(0x0801)
        for _ in range(300):
            h = random_header(rng)
            enc = h.encode()
            self.assertEqual(len(enc), 300)
            self.assertEqual(decode_header(enc), h)

    def test_every_byte_matters(self) -> None:
        h = sample_header()
        enc = h.encode()
        seen = {h.block_hash()}
        for pos in range(4, 300):
            mutated = enc[:pos] + bytes([enc[pos] ^ 0x01]) + enc[pos + 1 :]
            self.assertNotEqual(decode_header(mutated), h)
            seen.add(block_hash(mutated))
        self.assertEqual(len(seen), 297)


class Rejections(RefTestCase):
    def test_wrong_length(self) -> None:
        enc = sample_header().encode()
        self.assertRejects("truncated", decode_header, enc[:-1], exc=DecodeError)
        self.assertRejects("truncated", decode_header, b"", exc=DecodeError)
        self.assertRejects("trailing-bytes", decode_header, enc + b"\x00", exc=DecodeError)

    def test_version_rule(self) -> None:
        self.assertTrue(version_ok(1))
        self.assertTrue(version_ok(0x00010001))
        self.assertTrue(version_ok(0xFFFF0001))
        for bad in (0, 2, 0x00010000, 0x00010002, 0xFFFFFFFF, 0x0101):
            self.assertFalse(version_ok(bad))
            enc = sample_header(version=bad).encode_unchecked()
            self.assertRejects("header-bad-version", decode_header, enc, exc=DecodeError)
            self.assertRejects("header-bad-version", sample_header(version=bad).encode)
        signalled = sample_header(version=0xABCD0001)
        self.assertEqual(decode_header(signalled.encode()), signalled)


class MedianTimePast(RefTestCase):
    def test_upper_median(self) -> None:
        self.assertEqual(median_time_past([5]), 5)
        self.assertEqual(median_time_past([5, 9]), 9)  # len 2: index 1
        self.assertEqual(median_time_past([9, 5]), 9)
        self.assertEqual(median_time_past([1, 2, 3]), 2)
        self.assertEqual(median_time_past([1, 2, 3, 4]), 3)
        self.assertEqual(median_time_past(list(range(1, 12))), 6)

    def test_only_last_eleven_count(self) -> None:
        ts = [1000] * 5 + list(range(1, 12))
        self.assertEqual(median_time_past(ts), 6)
        ts = list(range(100, 120))
        self.assertEqual(median_time_past(ts), sorted(ts[-11:])[5])

    def test_unsorted_history(self) -> None:
        self.assertEqual(median_time_past([50, 10, 40, 20, 30]), 30)


class Context(RefTestCase):
    def setUp(self) -> None:
        self.parent = sample_header(height=9, timestamp=1000)
        self.history = [(900 + 10 * i, 5) for i in range(11)]  # mtp = 950
        self.child = sample_header(height=10, prev=self.parent.block_hash(), timestamp=1000, difficulty=77)

    def test_valid(self) -> None:
        check_header_context(self.child, self.parent, self.history, 77, self.child.mmr_root)

    def test_height(self) -> None:
        bad = sample_header(height=11, prev=self.parent.block_hash(), timestamp=1000, difficulty=77)
        self.assertRejects("header-bad-height", check_header_context, bad, self.parent, self.history, 77, exc=ValidationError)

    def test_prev(self) -> None:
        bad = sample_header(height=10, prev=b"\x00" * 32, timestamp=1000, difficulty=77)
        self.assertRejects("header-bad-prev", check_header_context, bad, self.parent, self.history, 77, exc=ValidationError)

    def test_timestamp_must_exceed_mtp(self) -> None:
        bad = sample_header(height=10, prev=self.parent.block_hash(), timestamp=950, difficulty=77)
        self.assertRejects(
            "header-timestamp-not-after-mtp", check_header_context, bad, self.parent, self.history, 77, exc=ValidationError
        )

    def test_timestamp_not_below_parent(self) -> None:
        """Rule 2a: above the median (950) is not enough; the parent's timestamp (1000) is the bound."""
        bad = sample_header(height=10, prev=self.parent.block_hash(), timestamp=999, difficulty=77)
        self.assertRejects(
            "header-timestamp-below-parent", check_header_context, bad, self.parent, self.history, 77, exc=ValidationError
        )

    def test_difficulty_and_mmr_root(self) -> None:
        self.assertRejects(
            "header-bad-difficulty", check_header_context, self.child, self.parent, self.history, 78, exc=ValidationError
        )
        self.assertRejects(
            "header-bad-mmr-root",
            check_header_context,
            self.child,
            self.parent,
            self.history,
            77,
            b"\xff" * 32,
            exc=ValidationError,
        )
