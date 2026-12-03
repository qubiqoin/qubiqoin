"""Section 11: compact block filter (SipHash-2-4, Golomb-Rice, element set)."""

from __future__ import annotations

import random

from qbqref.errors import DecodeError
from qbqref.filter import (
    FILTER_M,
    FILTER_P,
    block_filter_elements,
    build_filter,
    decode_filter,
    filter_key,
    filter_match,
    filter_values,
    golomb_rice_decode,
    golomb_rice_encode,
    hash_to_range,
    name_element,
    siphash24,
)
from qbqref.merkle import filter_hash
from qbqref.tx import DataOut, NameCommitOut, NameOut, PayOut

from .util import RefTestCase, hand_h, hand_hp, le

# SipHash-2-4 64-bit reference vectors (vectors_sip64 of the SipHash reference
# implementation, the same values as the test vectors of the SipHash paper):
# key = 00 01 .. 0f, message i = 00 01 .. (i-1), output as 8 little-endian bytes.
SIPHASH_VECTORS = [
    "310e0edd47db6f72", "fd67dc93c539f874", "5a4fa9d909806c0d", "2d7efbd796666785",
    "b7877127e09427cf", "8da699cd64557618", "cee3fe586e46c9cb", "37d1018bf50002ab",
    "6224939a79f5f593", "b0e4a90bdf82009e", "f3b9dd94c5bb5d7a", "a7ad6b22462fb3f4",
    "fbe50e86bc8f1e75", "903d84c02756ea14", "eef27a8e90ca23f7", "e545be4961ca29a1",
    "db9bc2577fcc2a3f", "9447be2cf5e99a69", "9cd38d96f0b3c14b", "bd6179a71dc96dbb",
    "98eea21af25cd6be", "c7673b2eb0cbf2d0", "883ea3e395675393", "c8ce5ccd8c030ca8",
    "94af49f6c650adb8", "eab8858ade92e1bc", "f315bb5bb835d817", "adcf6b0763612e2f",
    "a5c91da7acaa4dde", "716595876650a2a6", "28ef495c53a387ad", "42c341d8fa92d832",
    "ce7cf2722f512771", "e37859f94623f3a7", "381205bb1ab0e012", "ae97a10fd434e015",
    "b4a31508beff4d31", "81396229f0907902", "4d0cf49ee5d4dcca", "5c73336a76d8bf9a",
    "d0a704536ba93e0e", "925958fcd6420cad", "a915c29bc8067318", "952b79f3bc0aa6d4",
    "f21df2e41d4535f9", "87577519048f53a9", "10a56cf5dfcd9adb", "eb75095ccd986cd0",
    "51a9cb9ecba312e6", "96afadfc2ce666c7", "72fe52975a4364ee", "5a1645b276d592a1",
    "b274cb8ebf87870a", "6f9bb4203de7b381", "eaecb2a30b22a87f", "9924a43cc1315724",
    "bd838d3aafbf8db7", "0b1a2a3265d51aea", "135079a3231ce660", "932b2846e4d70666",
    "e1915f5cb1eca46c", "f325965ca16d629f", "575ff28e60381be5", "724506eb4c328a95",
]

PREV = b"\x5a" * 32
HEIGHT = 1234


def elements(n: int, seed: int = 0x1101):
    rng = random.Random(seed)
    return [rng.randbytes(32) for _ in range(n)]


class SipHash(RefTestCase):
    def test_reference_vectors(self) -> None:
        key = bytes(range(16))
        self.assertEqual(len(SIPHASH_VECTORS), 64)
        for i, expected in enumerate(SIPHASH_VECTORS):
            msg = bytes(range(i))
            self.assertEqual(siphash24(key, msg).to_bytes(8, "little").hex(), expected, msg=f"length {i}")

    def test_paper_example(self) -> None:
        """Appendix A of the SipHash paper: 15-byte message, output 0xa129ca6149be45e5."""
        self.assertEqual(siphash24(bytes(range(16)), bytes(range(15))), 0xA129CA6149BE45E5)

    def test_key_length(self) -> None:
        self.assertRejects("bad-field", siphash24, bytes(15), b"")


class GolombRice(RefTestCase):
    def test_bit_layout(self) -> None:
        # delta 0: unary "0" then 19 zero bits -> 20 zero bits, padded to 3 bytes.
        self.assertEqual(golomb_rice_encode([0]), b"\x00\x00\x00")
        # delta 1: "0" + 18 zeros + "1" -> bit 19 set (0-based from the MSB): 0x00 0x00 0x10.
        self.assertEqual(golomb_rice_encode([1]), b"\x00\x00\x10")
        # delta 2^19: quotient 1 -> "10" then 19 zeros.
        self.assertEqual(golomb_rice_encode([1 << 19]), b"\x80\x00\x00")
        # delta 3 * 2^19 + 5: "1110" then 19-bit 5 (binary ...101).
        self.assertEqual(golomb_rice_encode([(3 << 19) + 5]), bytes([0b11100000, 0, 0b00000000 | (5 << 1)]))
        # two values pack back to back: 40 bits = 5 bytes.
        self.assertEqual(golomb_rice_encode([1, 1]), b"\x00\x00\x10\x00\x01")

    def test_small_parameter_layout(self) -> None:
        # P = 2: 5 -> quotient 1, remainder 01 -> "10" + "01"; 2 -> "0" + "10"; total 1001 010 + pad.
        self.assertEqual(golomb_rice_encode([5, 2], p=2), bytes([0b10010100]))

    def test_round_trip(self) -> None:
        rng = random.Random(0x1102)
        for _ in range(200):
            deltas = [rng.randint(0, 2 ** rng.choice([0, 5, 19, 20, 24])) for _ in range(rng.randint(0, 40))]
            enc = golomb_rice_encode(deltas)
            self.assertEqual(golomb_rice_decode(enc, len(deltas)), deltas)

    def test_decoder_is_strict_about_the_tail(self) -> None:
        enc = golomb_rice_encode([1])
        self.assertRejects("trailing-bytes", golomb_rice_decode, enc + b"\x00", 1, exc=DecodeError)
        self.assertRejects("truncated", golomb_rice_decode, enc[:-1], 1, exc=DecodeError)
        self.assertRejects("filter-nonzero-padding", golomb_rice_decode, b"\x00\x00\x11", 1, exc=DecodeError)
        self.assertRejects("truncated", golomb_rice_decode, b"\xff\xff", 1, exc=DecodeError)


class Filter(RefTestCase):
    def test_parameters(self) -> None:
        self.assertEqual((FILTER_P, FILTER_M), (19, 784_931))

    def test_key(self) -> None:
        self.assertEqual(
            filter_key(PREV, HEIGHT),
            hand_hp("Qubiqoin/filter/key/v1", PREV, le(HEIGHT, 8))[:16],
        )
        self.assertNotEqual(filter_key(PREV, HEIGHT), filter_key(PREV, HEIGHT + 1))
        self.assertNotEqual(filter_key(PREV, HEIGHT), filter_key(b"\x5b" * 32, HEIGHT))

    def test_empty_filter_is_u32_zero(self) -> None:
        self.assertEqual(build_filter([], PREV, HEIGHT), b"\x00\x00\x00\x00")
        self.assertEqual(decode_filter(b"\x00\x00\x00\x00"), (0, []))
        self.assertFalse(filter_match(b"\x00\x00\x00\x00", PREV, HEIGHT, b"\x01" * 32))

    def test_single_element_by_hand(self) -> None:
        e = b"\x07" * 32
        key = filter_key(PREV, HEIGHT)
        value = (siphash24(key, e) * FILTER_M) >> 64
        self.assertEqual(hash_to_range(key, e, FILTER_M), value)
        self.assertLess(value, FILTER_M)
        f = build_filter([e], PREV, HEIGHT)
        self.assertEqual(f[:4], le(1, 4))
        q, r = value >> 19, value & ((1 << 19) - 1)
        bits = "1" * q + "0" + format(r, "019b")
        bits += "0" * (-len(bits) % 8)
        self.assertEqual(f[4:], int(bits, 2).to_bytes(len(bits) // 8, "big"))
        self.assertEqual(decode_filter(f), (1, [value]))

    def test_values_are_sorted_differences(self) -> None:
        elems = elements(10)
        key = filter_key(PREV, HEIGHT)
        f_range = 10 * FILTER_M
        values = sorted((siphash24(key, e) * f_range) >> 64 for e in elems)
        self.assertEqual(filter_values(elems, PREV, HEIGHT), values)
        deltas = [values[0]] + [b - a for a, b in zip(values, values[1:])]
        self.assertEqual(build_filter(elems, PREV, HEIGHT), le(10, 4) + golomb_rice_encode(deltas))

    def test_duplicates_are_removed_and_order_is_irrelevant(self) -> None:
        elems = elements(10)
        f = build_filter(elems, PREV, HEIGHT)
        self.assertEqual(build_filter(elems + elems[:5], PREV, HEIGHT), f)
        self.assertEqual(build_filter(list(reversed(elems)), PREV, HEIGHT), f)
        self.assertEqual(f[:4], le(10, 4))

    def test_membership(self) -> None:
        for n in (1, 2, 10, 100, 500):
            elems = elements(n, seed=n)
            f = build_filter(elems, PREV, HEIGHT)
            count, values = decode_filter(f)
            self.assertEqual(count, n)
            self.assertEqual(values, sorted(values))
            for e in elems:
                self.assertTrue(filter_match(f, PREV, HEIGHT, e))
            misses = sum(filter_match(f, PREV, HEIGHT, e) for e in elements(300, seed=n + 9999))
            self.assertLessEqual(misses, 2)  # false-positive rate is about 1 / 784,931 per query

    def test_filter_depends_on_parent_and_height(self) -> None:
        elems = elements(10)
        f = build_filter(elems, PREV, HEIGHT)
        self.assertNotEqual(f, build_filter(elems, b"\x5b" * 32, HEIGHT))
        self.assertNotEqual(f, build_filter(elems, PREV, HEIGHT + 1))

    def test_decoder_rejections(self) -> None:
        f = build_filter(elements(10), PREV, HEIGHT)
        self.assertRejects("truncated", decode_filter, b"\x00\x00\x00", exc=DecodeError)
        self.assertRejects("trailing-bytes", decode_filter, f + b"\x00", exc=DecodeError)
        self.assertRejects("trailing-bytes", decode_filter, le(0, 4) + b"\x00", exc=DecodeError)
        with self.assertRaises(DecodeError):
            decode_filter(f[:-1])
        self.assertRejects("truncated", decode_filter, le(2**32 - 1, 4), exc=DecodeError)
        # N = 1 and a value >= M.
        too_big = le(1, 4) + golomb_rice_encode([FILTER_M])
        self.assertRejects("filter-value-out-of-range", decode_filter, too_big, exc=DecodeError)

    def test_element_length(self) -> None:
        self.assertRejects("bad-field", build_filter, [b"\x00" * 31], PREV, HEIGHT)

    def test_filter_hash(self) -> None:
        f = build_filter(elements(3), PREV, HEIGHT)
        self.assertEqual(filter_hash(f), hand_h("Qubiqoin/filter/v1", f))


class ElementSet(RefTestCase):
    def test_block_elements(self) -> None:
        c = [bytes([i]) * 32 for i in range(1, 12)]
        spent = [PayOut(1, c[0]), NameCommitOut(1, c[1], c[9]), NameOut(1, c[2], 1, b"old-name", c[10])]
        created = [
            PayOut(1, c[3]),
            DataOut(b"not an element"),
            NameCommitOut(1, c[4], c[9]),
            NameOut(1, c[5], 0, b"alice", c[6], c[9]),
            PayOut(2, c[3]),  # duplicate commitment
        ]
        owners = [c[7], c[0]]
        got = block_filter_elements(spent, created, owners)
        expected = sorted({c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], name_element(b"alice")})
        self.assertEqual(got, expected)
        self.assertEqual(name_element(b"alice"), hand_h("Qubiqoin/qid/name/v1", b"alice"))
        # commit_hash, salt, and the name/target of a spent NAME output are not elements.
        self.assertNotIn(c[9], got)
        self.assertNotIn(c[10], got)
        self.assertNotIn(name_element(b"old-name"), got)
