"""Section 13 (38-part genesis commitment, genesis header) and the genesis messages of section 2."""

from __future__ import annotations

from qbqref.genesis import (
    GENESIS_PART_COUNT,
    PROTOCOL_STRING,
    anchor_bytes,
    genesis_header,
    genesis_message,
    genesis_parts,
    genesis_prev,
    labelled_genesis_parts,
)
from qbqref.header import decode_header
from qbqref.params import DEVNET, MAINNET, TESTNET
from qbqref.sighash import domain

from .util import RefTestCase, hand_h, hand_hp, le

STRING = (
    b"KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|EMA-60|Shares-v1|QID-v1|Filter-v1"
)


class Messages(RefTestCase):
    def test_genesis_messages(self) -> None:
        self.assertEqual(
            genesis_message(MAINNET),
            b"QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend.",
        )
        self.assertEqual(genesis_message(TESTNET), b"QUBIQOIN testnet")
        self.assertEqual(genesis_message(DEVNET), b"QUBIQOIN devnet")


class GenesisPrev(RefTestCase):
    def test_devnet_parts_by_hand(self) -> None:
        expected = hand_hp(
            "Qubiqoin/genesis/v1",
            b"qubiqoin-devnet-1",
            b"QUBIQOIN devnet",
            b"",  # no anchor
            b"\x03",  # u8(network id)
            b"DEVNET",
            le(200, 16),  # u128(initial_difficulty)
            le(500_000_000, 8),
            le(2_100_000, 8),
            le(2_100_000_000_000_000, 8),
            le(2, 8),  # maturity
            le(4, 8),  # payout interval
            le(32, 16),  # share ratio
            le(4, 8),  # share window
            le(8, 16),  # pool spread
            le(4, 16),  # maximum share weight
            le(256, 8),  # shares per block
            le(64, 8),  # payouts per block
            le(60, 8),  # target spacing
            le(60, 8),  # averaging constant N
            le(1_000_000, 16),  # minimum difficulty bound
            le(11, 8),  # median-time window
            le(300, 8),  # maximum future drift
            le(4_194_304, 8),
            le(1_048_576, 8),
            le(8, 8),  # branches per policy
            le(16, 8),  # keys per branch
            le(80, 8),  # DATA payload bytes
            le(5, 8),  # QID_OPEN_HEIGHT
            le(2, 8),  # COMMIT_MIN
            le(4_320, 8),  # COMMIT_MAX
            le(60, 8),  # PERIOD
            le(20, 8),  # GRACE
            le(3, 8),  # minimum name length
            le(32, 8),  # maximum name length
            le(5_000_000_000, 8),
            le(1_000_000_000, 8),
            le(100_000_000, 8),
            STRING,
        )
        self.assertEqual(genesis_prev(DEVNET, 200), expected)

    def test_mainnet_parts_by_hand(self) -> None:
        anchor = le(900_000, 8) + b"00" * 32
        expected = hand_hp(
            "Qubiqoin/genesis/v1",
            b"qubiqoin-mainnet-1",
            b"QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend.",
            anchor,
            b"\x01",
            b"STANDARD",
            le(123_456_789, 16),
            le(500_000_000, 8),
            le(2_100_000, 8),
            le(2_100_000_000_000_000, 8),
            le(100, 8),
            le(360, 8),
            le(32, 16),
            le(4, 8),  # share window
            le(8, 16),
            le(4, 16),
            le(256, 8),
            le(64, 8),
            le(60, 8),
            le(60, 8),
            le(1_000_000, 16),
            le(11, 8),
            le(300, 8),
            le(4_194_304, 8),
            le(1_048_576, 8),
            le(8, 8),
            le(16, 8),
            le(80, 8),
            le(1_440, 8),
            le(6, 8),
            le(4_320, 8),
            le(525_600, 8),
            le(43_200, 8),
            le(3, 8),
            le(32, 8),
            le(5_000_000_000, 8),
            le(1_000_000_000, 8),
            le(100_000_000, 8),
            STRING,
        )
        self.assertEqual(genesis_prev(MAINNET, 123_456_789, anchor_bytes(900_000, "00" * 32)), expected)

    def test_testnet_differs_from_mainnet_only_where_the_table_does(self) -> None:
        main = genesis_parts(MAINNET, 1)
        test = genesis_parts(TESTNET, 1)
        differing = [i for i, (a, b) in enumerate(zip(main, test)) if a != b]
        # chain_id, message, network id, maturity, QID_OPEN_HEIGHT, COMMIT_MIN, PERIOD, GRACE
        self.assertEqual(differing, [0, 1, 3, 9, 27, 28, 30, 31])

    def test_part_count_lengths_and_string(self) -> None:
        parts = genesis_parts(DEVNET, 200)
        self.assertEqual(len(parts), 38)
        self.assertEqual(GENESIS_PART_COUNT, 38)
        self.assertEqual(len(labelled_genesis_parts(DEVNET, 200)), 38)
        self.assertEqual(len(parts[3]), 1)  # u8(network id)
        self.assertEqual(len(parts[5]), 16)  # u128(initial_difficulty)
        self.assertEqual([len(p) for p in parts[11:15]], [16, 8, 16, 16])
        self.assertEqual(len(parts[19]), 16)  # u128 minimum difficulty bound
        self.assertTrue(all(len(p) == 8 for p in parts[6:11] + parts[15:19] + parts[20:37]))
        self.assertEqual(parts[37], STRING)
        self.assertEqual(PROTOCOL_STRING.encode("ascii"), STRING)

    def test_every_input_changes_the_hash(self) -> None:
        base = genesis_prev(DEVNET, 200)
        self.assertNotEqual(base, genesis_prev(TESTNET, 200))
        self.assertNotEqual(base, genesis_prev(MAINNET, 200))
        self.assertNotEqual(base, genesis_prev(DEVNET, 201))
        self.assertNotEqual(base, genesis_prev(DEVNET, 200, message=b"QUBIQOIN devnet!"))
        self.assertNotEqual(base, genesis_prev(DEVNET, 200, anchor_bytes(1, "ab" * 32)))
        self.assertNotEqual(
            genesis_prev(DEVNET, 200, anchor_bytes(1, "ab" * 32)),
            genesis_prev(DEVNET, 200, anchor_bytes(2, "ab" * 32)),
        )
        self.assertEqual(base, genesis_prev(DEVNET, 200, message=b"QUBIQOIN devnet"))

    def test_anchor_layout(self) -> None:
        h = "000000000000000000021a2b3c4d5e6f000000000000000000021a2b3c4d5e6f"
        self.assertEqual(anchor_bytes(840_000, h), le(840_000, 8) + h.encode("ascii"))
        self.assertEqual(len(anchor_bytes(840_000, h)), 72)
        self.assertRejects("bad-field", anchor_bytes, 1, "AB" * 32)  # upper case
        self.assertRejects("bad-field", anchor_bytes, 1, "ab" * 31)
        self.assertRejects("bad-field", anchor_bytes, 1, "0x" + "ab" * 31)


class GenesisHeader(RefTestCase):
    def test_header_fields(self) -> None:
        h = genesis_header(DEVNET, 1_796_342_400, 200)
        self.assertEqual(h.version, 1)
        self.assertEqual(h.height, 0)
        self.assertEqual(h.prev, genesis_prev(DEVNET, 200))
        self.assertEqual(h.miner, bytes(32))
        self.assertEqual(h.nonce, 0)
        self.assertEqual(h.timestamp, 1_796_342_400)
        self.assertEqual(h.difficulty, 200)
        self.assertEqual(h.tx_root, hand_h("Qubiqoin/txroot/empty", b""))
        self.assertEqual(h.witness_root, hand_h("Qubiqoin/witnessroot/empty", b""))
        self.assertEqual(h.share_root, hand_h("Qubiqoin/shares", le(0, 4)))
        self.assertEqual(h.payout_digest, hand_h("Qubiqoin/payouts", le(0, 4)))
        self.assertEqual(h.filter_hash, hand_h("Qubiqoin/filter/v1", le(0, 4)))
        self.assertEqual(h.mmr_root, hand_hp("Qubiqoin/mmr/root", bytes(32), le(0, 16), le(0, 8)))
        enc = h.encode()
        self.assertEqual(len(enc), 300)
        self.assertEqual(decode_header(enc), h)

    def test_header_by_hand(self) -> None:
        h = genesis_header(TESTNET, 1_796_342_400, 20_000_000)
        expected = (
            le(1, 4)
            + le(0, 8)
            + genesis_prev(TESTNET, 20_000_000)
            + hand_hp("Qubiqoin/mmr/root", bytes(32), le(0, 16), le(0, 8))
            + hand_h("Qubiqoin/txroot/empty", b"")
            + hand_h("Qubiqoin/witnessroot/empty", b"")
            + hand_h("Qubiqoin/shares", le(0, 4))
            + hand_h("Qubiqoin/filter/v1", le(0, 4))
            + hand_h("Qubiqoin/payouts", le(0, 4))
            + bytes(32)
            + le(1_796_342_400, 8)
            + le(20_000_000, 16)
            + le(0, 8)
        )
        self.assertEqual(h.encode(), expected)
        self.assertEqual(h.block_hash(), hand_h("Qubiqoin/block", expected))
        self.assertEqual(
            domain(TESTNET.chain_id, h.block_hash()),
            hand_hp("Qubiqoin/domain/v1", b"qubiqoin-testnet-1", h.block_hash()),
        )

    def test_initial_difficulty_is_committed_twice(self) -> None:
        """The initial difficulty is in genesis.prev and in the header's difficulty field."""
        a = genesis_header(DEVNET, 1_796_342_400, 200)
        b = genesis_header(DEVNET, 1_796_342_400, 201)
        self.assertNotEqual(a.prev, b.prev)
        self.assertNotEqual(a.block_hash(), b.block_hash())
        # The genesis time is only in the header.
        c = genesis_header(DEVNET, 1_796_342_401, 200)
        self.assertEqual(a.prev, c.prev)
        self.assertNotEqual(a.block_hash(), c.block_hash())
