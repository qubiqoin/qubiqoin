"""Section 7: Bech32m addresses, checked against the published BIP-350 vectors."""

from __future__ import annotations

import random

from qbqref.address import (
    BECH32M_CONST,
    CHARSET,
    bech32m_decode,
    bech32m_encode,
    convertbits,
    decode_address,
    encode_address,
)
from qbqref.errors import DecodeError
from qbqref.params import DEVNET, MAINNET, TESTNET

from .util import RefTestCase

# BIP-350, "Test vectors for Bech32m": valid strings.
BIP350_VALID = [
    "A1LQFN3A",
    "a1lqfn3a",
    "an83characterlonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11sg7hg6",
    "abcdef1l7aum6echk45nj3s0wdvt2fg8x9yrzpqzd3ryx",
    "11llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllludsr8",
    "split1checkupstagehandshakeupstreamerranterredcaperredlc445v",
    "?1v759aa",
]

# BIP-350, "Test vectors for Bech32m": invalid strings with the published reason.
BIP350_INVALID = [
    ("\x201xj0phk", "bech32-char-out-of-range"),  # HRP character out of range
    ("\x7f1g6xzxy", "bech32-char-out-of-range"),  # HRP character out of range
    ("\x801vctc34", "bech32-char-out-of-range"),  # HRP character out of range
    (
        "an84characterslonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11d6pts4",
        "bech32-too-long",  # overall max length exceeded
    ),
    ("qyrz8wqd2c9m", "bech32-no-separator"),  # No separator character
    ("1qyrz8wqd2c9m", "bech32-empty-hrp"),  # Empty HRP
    ("y1b0jsk6g", "bech32-bad-character"),  # Invalid data character
    ("lt1igcx5c0", "bech32-bad-character"),  # Invalid data character
    ("in1muywd", "bech32-too-short"),  # Too short checksum
    ("mm1crxm3i", "bech32-bad-character"),  # Invalid character in checksum
    ("au1s5cgom", "bech32-bad-character"),  # Invalid character in checksum
    ("M1VUXWEZ", "bech32-bad-checksum"),  # checksum calculated with uppercase form of HRP
    ("16plkw9", "bech32-empty-hrp"),  # empty HRP
    ("1p2gdwpf", "bech32-empty-hrp"),  # empty HRP
]

# BIP-350, valid Bech32m segwit addresses with their scriptPubKey (OP_n, push, program).
BIP350_SEGWIT_VALID = [
    (
        "bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kt5nd6y",
        "5128751e76e8199196d454941c45d1b3a323f1433bd6751e76e8199196d454941c45d1b3a323f1433bd6",
    ),
    ("BC1SW50QGDZ25J", "6002751e"),
    ("bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs", "5210751e76e8199196d454941c45d1b3a323"),
    (
        "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
        "5120000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433",
    ),
    (
        "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0",
        "512079be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
    ),
]

# BIP-350, invalid segwit addresses that already fail at the Bech32m layer.
BIP350_SEGWIT_INVALID_BECH32M = [
    ("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqh2y7hd", "bech32-bad-checksum"),  # Bech32 instead of Bech32m
    ("tb1z0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqglt7rf", "bech32-bad-checksum"),  # Bech32 instead of Bech32m
    ("BC1S0XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ54WELL", "bech32-bad-checksum"),  # Bech32 instead of Bech32m
    ("bc1p38j9r5y49hruaue7wxjce0updqjuyyx0kh56v8s25huc6995vvpql3jow4", "bech32-bad-character"),  # Invalid character in checksum
    ("tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq47Zagq", "bech32-mixed-case"),  # Mixed case
]

# BIP-350, valid Bech32m strings whose 5-to-8 conversion must fail.
BIP350_BAD_PADDING = [
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v07qwwzcrf",  # zero padding of more than 4 bits
    "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vpggkg4j",  # Non-zero padding in 8-to-5 conversion
]


class Bip350(RefTestCase):
    def test_checksum_constant(self) -> None:
        self.assertEqual(BECH32M_CONST, 0x2BC830A3)
        self.assertEqual(CHARSET, "qpzry9x8gf2tvdw0s3jn54khce6mua7l")

    def test_valid_strings(self) -> None:
        for s in BIP350_VALID:
            with self.subTest(s):
                hrp, data = bech32m_decode(s)
                self.assertEqual(bech32m_encode(hrp, data), s.lower())

    def test_invalid_strings(self) -> None:
        for s, code in BIP350_INVALID:
            with self.subTest(repr(s)):
                self.assertRejects(code, bech32m_decode, s, exc=DecodeError)

    def test_segwit_addresses_decode_to_published_programs(self) -> None:
        for addr, script_hex in BIP350_SEGWIT_VALID:
            with self.subTest(addr):
                script = bytes.fromhex(script_hex)
                hrp, data = bech32m_decode(addr)
                self.assertIn(hrp, ("bc", "tb"))
                version = script[0] - 0x50
                program = script[2:]
                self.assertEqual(script[1], len(program))
                self.assertEqual(data[0], version)
                self.assertEqual(bytes(convertbits(data[1:], 5, 8, False)), program)
                self.assertEqual(bech32m_encode(hrp, [version] + convertbits(list(program), 8, 5, True)), addr.lower())

    def test_segwit_invalid_at_bech32m_layer(self) -> None:
        for addr, code in BIP350_SEGWIT_INVALID_BECH32M:
            with self.subTest(addr):
                self.assertRejects(code, bech32m_decode, addr, exc=DecodeError)

    def test_published_padding_failures(self) -> None:
        for addr in BIP350_BAD_PADDING:
            with self.subTest(addr):
                _, data = bech32m_decode(addr)
                self.assertIsNone(convertbits(data[1:], 5, 8, False))

    def test_published_empty_data_vector(self) -> None:
        """BIP-350 lists ``bc1gmk9yu`` as invalid ("Empty data section").

        The published string carries a Bech32 (BIP-173, constant 1) checksum,
        so at the Bech32m layer it already fails the checksum. An empty data
        section with a correct Bech32m checksum decodes to no data at all.
        """
        self.assertRejects("bech32-bad-checksum", bech32m_decode, "bc1gmk9yu", exc=DecodeError)
        self.assertEqual(bech32m_decode(bech32m_encode("bc", [])), ("bc", []))


class Addresses(RefTestCase):
    COMMITMENT = bytes(range(1, 33))

    def test_round_trip_all_networks(self) -> None:
        rng = random.Random(0x0701)
        for params in (MAINNET, TESTNET, DEVNET):
            for _ in range(50):
                c = rng.randbytes(32)
                addr = encode_address(params.hrp, c)
                self.assertTrue(addr.startswith(params.hrp + "1q"))
                self.assertEqual(addr, addr.lower())
                self.assertEqual(len(addr), len(params.hrp) + 1 + 53 + 6)
                self.assertEqual(decode_address(addr, params.hrp), c)

    def test_hrps(self) -> None:
        self.assertEqual((MAINNET.hrp, TESTNET.hrp, DEVNET.hrp), ("qbq", "tqbq", "dqbq"))

    def test_upper_case_is_accepted(self) -> None:
        addr = encode_address("qbq", self.COMMITMENT)
        self.assertEqual(decode_address(addr.upper(), "qbq"), self.COMMITMENT)

    def test_mixed_case_is_rejected(self) -> None:
        addr = encode_address("qbq", self.COMMITMENT)
        self.assertRejects("bech32-mixed-case", decode_address, "QBQ" + addr[3:], "qbq", exc=DecodeError)
        self.assertRejects("bech32-mixed-case", decode_address, addr[:-1] + addr[-1].upper(), "qbq", exc=DecodeError)
        pos = next(i for i, ch in enumerate(addr) if ch.isalpha() and i > 4)
        self.assertRejects("bech32-mixed-case", decode_address, addr[:pos] + addr[pos].upper() + addr[pos + 1 :], "qbq", exc=DecodeError)

    def test_wrong_hrp_is_rejected(self) -> None:
        for made, expected in (("tqbq", "qbq"), ("qbq", "tqbq"), ("dqbq", "qbq"), ("bc", "qbq")):
            addr = encode_address(made, self.COMMITMENT)
            self.assertRejects("address-wrong-hrp", decode_address, addr, expected, exc=DecodeError)

    def test_wrong_type_is_rejected(self) -> None:
        groups = convertbits(list(self.COMMITMENT), 8, 5, True)
        for program_type in (1, 2, 16, 31):
            addr = bech32m_encode("qbq", [program_type] + groups)
            self.assertRejects("address-wrong-type", decode_address, addr, "qbq", exc=DecodeError)

    def test_wrong_length_is_rejected(self) -> None:
        for n in (0, 1, 20, 31, 33, 40):
            groups = convertbits(list(bytes(n)), 8, 5, True)
            addr = bech32m_encode("qbq", [0] + groups)
            with self.subTest(n=n):
                self.assertRejects("address-wrong-length", decode_address, addr, "qbq", exc=DecodeError)
        # 51 and 53 groups are not 32 bytes either.
        groups = convertbits(list(self.COMMITMENT), 8, 5, True)
        self.assertRejects("address-wrong-length", decode_address, bech32m_encode("qbq", [0] + groups[:-1]), "qbq", exc=DecodeError)
        self.assertRejects("address-wrong-length", decode_address, bech32m_encode("qbq", [0] + groups + [0]), "qbq", exc=DecodeError)

    def test_empty_data_is_rejected(self) -> None:
        self.assertRejects("address-empty", decode_address, bech32m_encode("qbq", []), "qbq", exc=DecodeError)

    def test_non_zero_padding_is_rejected(self) -> None:
        groups = convertbits(list(self.COMMITMENT), 8, 5, True)
        self.assertEqual(len(groups), 52)
        self.assertEqual(groups[-1] & 0x0F, 0)
        for bit in (1, 2, 4, 8):
            bad = groups[:-1] + [groups[-1] | bit]
            addr = bech32m_encode("qbq", [0] + bad)
            self.assertRejects("address-nonzero-padding", decode_address, addr, "qbq", exc=DecodeError)

    def test_bad_checksum_is_rejected(self) -> None:
        addr = encode_address("qbq", self.COMMITMENT)
        last = CHARSET[(CHARSET.index(addr[-1]) + 1) % 32]
        self.assertRejects("bech32-bad-checksum", decode_address, addr[:-1] + last, "qbq", exc=DecodeError)
        mid = len(addr) // 2
        swapped = CHARSET[(CHARSET.index(addr[mid]) + 5) % 32]
        self.assertRejects("bech32-bad-checksum", decode_address, addr[:mid] + swapped + addr[mid + 1 :], "qbq", exc=DecodeError)

    def test_other_rejections(self) -> None:
        addr = encode_address("qbq", self.COMMITMENT)
        self.assertRejects("bech32-bad-character", decode_address, addr[:10] + "b" + addr[11:], "qbq", exc=DecodeError)
        self.assertRejects("bech32-no-separator", decode_address, "qbq", "qbq", exc=DecodeError)
        self.assertRejects("bech32-char-out-of-range", decode_address, addr + " ", "qbq", exc=DecodeError)
        self.assertRejects("bech32-char-out-of-range", decode_address, " " + addr, "qbq", exc=DecodeError)

    def test_single_character_errors_are_detected(self) -> None:
        """Bech32m detects every single-character substitution."""
        rng = random.Random(0x0702)
        addr = encode_address("dqbq", self.COMMITMENT)
        for pos in range(5, len(addr)):
            repl = rng.choice([c for c in CHARSET if c != addr[pos]])
            with self.assertRaises(DecodeError):
                decode_address(addr[:pos] + repl + addr[pos + 1 :], "dqbq")

    def test_known_layout(self) -> None:
        """The all-zero commitment encodes to type 0 followed by 52 zero groups."""
        addr = encode_address("qbq", bytes(32))
        self.assertEqual(addr[:4], "qbq1")
        self.assertEqual(addr[4 : 4 + 53], "q" * 53)
