"""Section 8.5: block body encoding and the commitments checkable from the block alone."""

from __future__ import annotations

from dataclasses import replace
from typing import List, Tuple

from qbqref.block import Block, check_block_commitments, decode_block
from qbqref.errors import DecodeError, ValidationError
from qbqref.header import Header
from qbqref.merkle import share_root, tx_root, witness_root
from qbqref.synthetic import synth_auth, synth_hash
from qbqref.tx import DataOut, PayOut, Tx, TxIn, Witness

from .util import RefTestCase, le

AUTH = synth_auth("block-test/auth", 0, 0x01, "alice")


def header(label: str, **over) -> Header:
    fields = dict(
        version=1,
        height=50,
        prev=synth_hash(label + "/prev"),
        mmr_root=synth_hash(label + "/mmr"),
        tx_root=synth_hash(label + "/tx"),
        witness_root=synth_hash(label + "/wit"),
        share_root=synth_hash(label + "/share"),
        filter_hash=synth_hash(label + "/filter"),
        payout_digest=synth_hash(label + "/payout"),
        miner=synth_hash(label + "/miner"),
        timestamp=1_800_000_000,
        difficulty=1000,
        nonce=1,
    )
    fields.update(over)
    return Header(**fields)


def small_tx(label: str, n_auth: int = 1) -> Tx:
    return Tx(
        inputs=(TxIn(synth_hash(label + "/in"), 0),),
        outputs=(PayOut(5, synth_hash(label + "/out")), DataOut(label.encode())),
        witnesses=(Witness(b"\x01\x02\x03", 0, None, (AUTH,) * n_auth),),
    )


def sorted_shares(n: int) -> Tuple[Header, ...]:
    shares = [header(f"block-test/share/{i}", nonce=i) for i in range(n)]
    return tuple(sorted(shares, key=lambda s: s.block_hash()))


def committed_block(shares: Tuple[Header, ...], txs: Tuple[Tx, ...]) -> Block:
    h = header(
        "block-test/header",
        tx_root=tx_root([t.txid() for t in txs]),
        witness_root=witness_root([t.wtxid() for t in txs]),
        share_root=share_root([s.block_hash() for s in shares]),
    )
    return Block(header=h, shares=shares, txs=txs)


class Encoding(RefTestCase):
    def test_empty_body_layout(self) -> None:
        b = committed_block((), ())
        enc = b.encode()
        self.assertEqual(enc, b.header.encode() + le(0, 4) + le(0, 4))
        self.assertEqual(len(enc), 308)
        self.assertEqual(decode_block(enc), b)

    def test_layout_with_shares_and_transactions(self) -> None:
        shares = sorted_shares(3)
        txs = (small_tx("block-test/tx/0"), small_tx("block-test/tx/1", n_auth=0))
        b = committed_block(shares, txs)
        expected = b.header.encode() + le(3, 4) + b"".join(s.encode() for s in shares) + le(2, 4)
        for t in txs:
            expected += le(len(t.encode()), 4) + t.encode()
        self.assertEqual(b.encode(), expected)
        self.assertEqual(decode_block(expected), b)
        check_block_commitments(b)

    def test_256_shares_are_allowed(self) -> None:
        b = committed_block(sorted_shares(256), ())
        self.assertEqual(decode_block(b.encode()), b)


class Rejections(RefTestCase):
    def reject(self, code: str, data: bytes) -> None:
        self.assertRejects(code, decode_block, data, exc=DecodeError)

    def test_truncation_and_trailing_bytes(self) -> None:
        enc = committed_block(sorted_shares(2), (small_tx("block-test/tx/0", n_auth=0),)).encode()
        self.reject("trailing-bytes", enc + b"\x00")
        for cut in range(len(enc)):
            with self.assertRaises(DecodeError):
                decode_block(enc[:cut])
        self.reject("truncated", enc[:-1])
        self.reject("truncated", enc[:299])
        self.reject("truncated", enc[:303])

    def test_257_shares(self) -> None:
        b = Block(header=header("block-test/header"), shares=sorted_shares(257), txs=())
        self.reject("block-too-many-shares", b.encode_unchecked())
        self.assertRejects("block-too-many-shares", b.encode)

    def test_shares_must_be_strictly_ascending_by_block_hash(self) -> None:
        shares = sorted_shares(3)
        swapped = Block(header=header("block-test/header"), shares=(shares[1], shares[0], shares[2]), txs=())
        self.reject("block-shares-not-ascending", swapped.encode_unchecked())
        self.assertRejects("block-shares-not-ascending", swapped.encode)
        dup = Block(header=header("block-test/header"), shares=(shares[0], shares[0]), txs=())
        self.reject("block-shares-duplicate", dup.encode_unchecked())

    def test_share_and_header_version_rule(self) -> None:
        bad_share = Block(header=header("block-test/header"), shares=(header("block-test/s", version=2),), txs=())
        self.reject("header-bad-version", bad_share.encode_unchecked())
        bad_header = Block(header=header("block-test/header", version=0x00010000), shares=(), txs=())
        self.reject("header-bad-version", bad_header.encode_unchecked())

    def test_transaction_length_prefix_must_be_exact(self) -> None:
        tx = small_tx("block-test/tx/0")
        enc_tx = tx.encode()
        prefix = header("block-test/header").encode() + le(0, 4) + le(1, 4)
        self.assertEqual(decode_block(prefix + le(len(enc_tx), 4) + enc_tx).txs, (tx,))
        self.reject("truncated", prefix + le(len(enc_tx) - 1, 4) + enc_tx[:-1])
        self.reject("trailing-bytes", prefix + le(len(enc_tx) + 1, 4) + enc_tx + b"\x00")
        # A prefix one too small cuts the transaction short (its last byte is left outside the frame).
        self.reject("truncated", prefix + le(len(enc_tx) - 1, 4) + enc_tx)
        self.reject("truncated", prefix + le(len(enc_tx) + 1, 4) + enc_tx)

    def test_transaction_length_prefix_bound(self) -> None:
        prefix = header("block-test/header").encode() + le(0, 4) + le(1, 4)
        self.reject("tx-too-large", prefix + le(1_048_577, 4))
        self.reject("tx-too-large", prefix + le(2**32 - 1, 4))
        self.reject("truncated", prefix + le(1_048_576, 4))

    def test_missing_transactions(self) -> None:
        prefix = header("block-test/header").encode() + le(0, 4)
        self.reject("truncated", prefix + le(1, 4))
        self.reject("truncated", prefix + le(2**32 - 1, 4))

    def test_malformed_transaction_inside_a_block(self) -> None:
        tx = small_tx("block-test/tx/0", n_auth=0)
        bad = replace(tx, version=2).encode_unchecked()
        prefix = header("block-test/header").encode() + le(0, 4) + le(1, 4)
        self.reject("tx-bad-version", prefix + le(len(bad), 4) + bad)

    def test_block_size_limit(self) -> None:
        big_tx = small_tx("block-test/big", n_auth=28)
        frame = le(len(big_tx.encode()), 4) + big_tx.encode()
        self.assertLessEqual(len(frame), 1_048_576 + 4)
        head = header("block-test/header").encode() + le(0, 4)
        four = head + le(4, 4) + frame * 4
        self.assertLessEqual(len(four), 4_194_304)
        self.assertEqual(len(decode_block(four).txs), 4)
        five = head + le(5, 4) + frame * 5
        self.assertGreater(len(five), 4_194_304)
        self.reject("block-too-large", five)

    def test_exact_block_size_boundary(self) -> None:
        """A block of exactly 4,194,304 bytes is accepted; one more byte is not."""
        big_tx = small_tx("block-test/big", n_auth=28)
        frame = le(len(big_tx.encode()), 4) + big_tx.encode()
        head = header("block-test/header").encode() + le(0, 4)
        room = 4_194_304 - len(head) - 4 - 4 * len(frame)
        fillers: List[bytes] = []
        while room > 0:
            # A filler transaction: one input, DATA outputs, an empty witness.
            take = min(room, 4000)
            if 0 < room - take < 200:
                take = room - 200
            overhead = 4 + 2 + 2 + 36 + 2 + 5  # frame len, version, n_in, TxIn, n_out, empty witness
            body = take - overhead
            outputs = []
            while body > 0:
                piece = min(body, 82)
                if body - piece == 1:
                    piece -= 1
                outputs.append(DataOut(bytes(piece - 2)))
                body -= piece
            filler = Tx(inputs=(TxIn(synth_hash("block-test/filler"), len(fillers)),), outputs=tuple(outputs), witnesses=(Witness(b"", 0, None, ()),))
            enc = filler.encode()
            self.assertEqual(len(enc) + 4, take)
            fillers.append(le(len(enc), 4) + enc)
            room -= take
        exact = head + le(4 + len(fillers), 4) + frame * 4 + b"".join(fillers)
        self.assertEqual(len(exact), 4_194_304)
        self.assertEqual(len(decode_block(exact).txs), 4 + len(fillers))
        self.reject("block-too-large", exact + b"\x00")


class SignatureBound(RefTestCase):
    def test_113_authorizations_fit_in_a_block(self) -> None:
        """Section 14: the block size bounds a block to 113 pair verifications, and 113 do fit."""
        from qbqref.policy import Branch, make_policy

        def policy_bytes(n: int) -> bytes:
            keys = tuple(synth_hash(f"block-test/113/key/{n}/{i}") for i in range(n))
            return make_policy([Branch(k=n, key_ids=keys)]).encode()

        def tx_with(label: str, auth_counts: Tuple[int, ...]) -> Tx:
            return Tx(
                inputs=tuple(TxIn(synth_hash(f"{label}/in"), i) for i in range(len(auth_counts))),
                outputs=(DataOut(b""),),
                witnesses=tuple(Witness(policy_bytes(n), 0, None, (AUTH,) * n) for n in auth_counts),
            )

        # Four transactions with 16 + 12 = 28 authorizations each, and one with a single authorization.
        txs = tuple(tx_with(f"block-test/113/tx/{i}", (16, 12)) for i in range(4)) + (tx_with("block-test/113/tx/4", (1,)),)
        for tx in txs:
            self.assertLessEqual(len(tx.encode()), 1_048_576)
        block = committed_block((), txs)
        enc = block.encode()
        self.assertEqual(sum(len(w.auths) for tx in txs for w in tx.witnesses), 113)
        self.assertLessEqual(len(enc), 4_194_304)
        self.assertEqual(decode_block(enc), block)
        # A 114th authorization cannot fit even with no framing at all besides the 308 fixed bytes.
        self.assertGreater(308 + 114 * 37_078, 4_194_304)


class Commitments(RefTestCase):
    def setUp(self) -> None:
        self.block = committed_block(sorted_shares(2), (small_tx("block-test/tx/0", n_auth=0), small_tx("block-test/tx/1", n_auth=0)))

    def test_valid(self) -> None:
        check_block_commitments(self.block)

    def test_tx_root_and_witness_root(self) -> None:
        reordered = replace(self.block, txs=(self.block.txs[1], self.block.txs[0]))
        self.assertRejects("block-bad-tx-root", check_block_commitments, reordered, exc=ValidationError)
        # Changing only a witness keeps the txid but changes the wtxid.
        tx0 = self.block.txs[0]
        altered = replace(tx0, witnesses=(replace(tx0.witnesses[0], branch=1),))
        self.assertEqual(altered.txid(), tx0.txid())
        mutated = replace(self.block, txs=(altered, self.block.txs[1]))
        self.assertRejects("block-bad-witness-root", check_block_commitments, mutated, exc=ValidationError)

    def test_share_root(self) -> None:
        fewer = replace(self.block, shares=self.block.shares[:1])
        self.assertRejects("block-bad-share-root", check_block_commitments, fewer, exc=ValidationError)

    def test_own_header_is_not_a_share(self) -> None:
        own = self.block.header
        b = Block(header=own, shares=(own,), txs=self.block.txs)
        # The share root cannot commit to the header's own hash, so this fails on the root first.
        self.assertRejects("block-bad-share-root", check_block_commitments, b, exc=ValidationError)
