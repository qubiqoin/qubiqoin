"""Section 5: transaction encoding, strict decoding, txid and wtxid."""

from __future__ import annotations

import random
from typing import List

from qbqref.errors import DecodeError
from qbqref.params import MAX_SUPPLY
from qbqref.synthetic import synth, synth_auth, synth_bundle
from qbqref.tx import (
    AUTH_LEN,
    VALID_SIGHASH_FLAGS,
    Auth,
    DataOut,
    NameCommitOut,
    NameOut,
    PayOut,
    Tx,
    TxIn,
    Witness,
    decode_base,
    decode_tx,
    decode_txout,
)

from .util import RefTestCase, hand_h, le

IN0 = TxIn(prev_txid=b"\x11" * 32, prev_index=0)
IN1 = TxIn(prev_txid=b"\x11" * 32, prev_index=1)
OUT0 = PayOut(value=1000, commitment=b"\x22" * 32)
AUTH0 = synth_auth("tx-test/auth0", 0, 0x01, "alice")
POLICY0 = b"\xab" * 40
W0 = Witness(policy=POLICY0, branch=0, preimage=None, auths=(AUTH0,))
W_EMPTY = Witness(policy=b"", branch=0, preimage=None, auths=())
BASELINE = Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(W0,))

# Byte offsets inside BASELINE.encode(), from the layout in section 5.
OFF_VERSION = 0
OFF_KIND = 42
OFF_WITNESS = 83
OFF_BRANCH = OFF_WITNESS + 2 + len(POLICY0)
OFF_HAS_PREIMAGE = OFF_BRANCH + 1
OFF_N_AUTH = OFF_HAS_PREIMAGE + 1
OFF_KEY_INDEX = OFF_N_AUTH + 1
OFF_FLAG = OFF_KEY_INDEX + 1
OFF_PROFILE = OFF_FLAG + 1


def patch(data: bytes, offset: int, value: bytes) -> bytes:
    return data[:offset] + value + data[offset + len(value) :]


def random_name(rng: random.Random) -> bytes:
    alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789"
    n = rng.randint(3, 32)
    chars = [rng.choice(alphabet) for _ in range(n)]
    for i in range(1, n - 1):
        if rng.random() < 0.1 and chars[i - 1] != 0x2D:
            chars[i] = 0x2D
    return bytes(chars)


def random_txout(rng: random.Random):
    kind = rng.randint(0, 3)
    value = rng.randint(0, MAX_SUPPLY // 8)
    if kind == 0:
        return PayOut(value=value, commitment=rng.randbytes(32))
    if kind == 1:
        return DataOut(payload=rng.randbytes(rng.randint(0, 80)))
    if kind == 2:
        return NameCommitOut(value=value, commitment=rng.randbytes(32), commit_hash=rng.randbytes(32))
    op = rng.randint(0, 2)
    return NameOut(
        value=value,
        commitment=rng.randbytes(32),
        op=op,
        name=random_name(rng),
        target=rng.randbytes(32),
        salt=rng.randbytes(32) if op == 0 else None,
    )


def random_tx(rng: random.Random) -> Tx:
    n_in = rng.randint(1, 3)
    n_out = rng.randint(1, 4)
    inputs = tuple(TxIn(prev_txid=rng.randbytes(32), prev_index=rng.randint(0, 2**32 - 1)) for _ in range(n_in))
    outputs = tuple(random_txout(rng) for _ in range(n_out))
    witnesses: List[Witness] = []
    for i in range(n_in):
        flags = [f for f in VALID_SIGHASH_FLAGS if (f & 0x7F) != 3 or i < n_out]
        auths = tuple(
            Auth(
                key_index=rng.randint(0, 255),
                sighash_flag=rng.choice(flags),
                key_bundle=b"\x01" + rng.randbytes(2656),
                ml_sig=rng.randbytes(4627),
                slh_sig=rng.randbytes(29792),
            )
            for _ in range(rng.randint(0, 2))
        )
        witnesses.append(
            Witness(
                policy=rng.randbytes(rng.randint(0, 300)),
                branch=rng.randint(0, 255),
                preimage=rng.randbytes(32) if rng.random() < 0.4 else None,
                auths=auths,
            )
        )
    return Tx(inputs=inputs, outputs=outputs, witnesses=tuple(witnesses))


class Layout(RefTestCase):
    def test_auth_is_37078_bytes(self) -> None:
        """Section 14: every participant authorization occupies 37,078 bytes."""
        self.assertEqual(AUTH_LEN, 37078)
        self.assertEqual(len(AUTH0.encode_unchecked()), 37078)
        self.assertEqual(AUTH_LEN, 1 + 1 + 2657 + 4627 + 29792)
        # 113 pair verifications per block (section 14).
        self.assertEqual(4_194_304 // AUTH_LEN, 113)

    def test_baseline_layout(self) -> None:
        expected = (
            le(1, 2)
            + le(1, 2)
            + b"\x11" * 32
            + le(0, 4)
            + le(1, 2)
            + b"\x00"
            + le(1000, 8)
            + b"\x22" * 32
            + le(40, 2)
            + POLICY0
            + b"\x00"  # branch
            + b"\x00"  # has_preimage
            + b"\x01"  # n_auth
            + b"\x00"  # key_index
            + b"\x01"  # sighash_flag
            + synth_bundle("alice")
            + synth("tx-test/auth0/ml_sig", 4627)
            + synth("tx-test/auth0/slh_sig", 29792)
        )
        self.assertEqual(BASELINE.encode(), expected)
        self.assertEqual(len(expected), 83 + 2 + 40 + 3 + 37078)
        self.assertEqual(decode_tx(expected), BASELINE)

    def test_output_layouts(self) -> None:
        c, t, s, ch = b"\x01" * 32, b"\x02" * 32, b"\x03" * 32, b"\x04" * 32
        self.assertEqual(PayOut(5, c).encode(), b"\x00" + le(5, 8) + c)
        self.assertEqual(DataOut(b"hi").encode(), b"\x01\x02hi")
        self.assertEqual(DataOut(b"").encode(), b"\x01\x00")
        self.assertEqual(NameCommitOut(5, c, ch).encode(), b"\x02" + le(5, 8) + c + ch)
        self.assertEqual(
            NameOut(5, c, 0, b"alice", t, s).encode(),
            b"\x03" + le(5, 8) + c + b"\x00" + b"\x05" + b"alice" + t + s,
        )
        self.assertEqual(
            NameOut(5, c, 1, b"alice", t).encode(),
            b"\x03" + le(5, 8) + c + b"\x01" + b"\x05" + b"alice" + t,
        )
        self.assertEqual(
            NameOut(5, c, 2, b"alice", t).encode(),
            b"\x03" + le(5, 8) + c + b"\x02" + b"\x05" + b"alice" + t,
        )

    def test_witness_with_preimage_layout(self) -> None:
        w = Witness(policy=b"\x07", branch=3, preimage=b"\x99" * 32, auths=())
        self.assertEqual(w.encode_unchecked(), le(1, 2) + b"\x07" + b"\x03" + b"\x01" + b"\x99" * 32 + b"\x00")

    def test_txid_and_wtxid(self) -> None:
        enc = BASELINE.encode()
        self.assertEqual(BASELINE.txid(), hand_h("Qubiqoin/txid/v1", enc[:OFF_WITNESS]))
        self.assertEqual(BASELINE.wtxid(), hand_h("Qubiqoin/wtxid/v1", enc))
        other = Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(POLICY0, 1, None, (AUTH0,)),))
        self.assertEqual(other.txid(), BASELINE.txid())
        self.assertNotEqual(other.wtxid(), BASELINE.wtxid())
        self.assertEqual(BASELINE.encode_base(), enc[:OFF_WITNESS])
        self.assertEqual(decode_base(enc[:OFF_WITNESS]), (1, (IN0,), (OUT0,)))


class DecoderRejections(RefTestCase):
    """Every decoder rule of section 5, one fault per case."""

    def reject(self, code: str, data: bytes) -> None:
        self.assertRejects(code, decode_tx, data, exc=DecodeError)

    def test_trailing_bytes(self) -> None:
        self.reject("trailing-bytes", BASELINE.encode() + b"\x00")

    def test_extra_witness_is_trailing_bytes(self) -> None:
        self.reject("trailing-bytes", BASELINE.encode() + W_EMPTY.encode_unchecked())

    def test_truncation(self) -> None:
        enc = BASELINE.encode()
        for cut in (0, 1, 2, 3, 4, 39, 40, 41, 42, 43, 82, 83, 84, 85, 124, 125, 126, 127, 128, 129, 130, 2786, 2787, 7414, len(enc) - 1):
            self.reject("truncated", enc[:cut])

    def test_every_prefix_of_a_small_tx_is_rejected(self) -> None:
        tx = Tx(
            inputs=(IN0, IN1),
            outputs=(
                OUT0,
                DataOut(b"memo"),
                NameCommitOut(1, b"\x01" * 32, b"\x02" * 32),
                NameOut(2, b"\x03" * 32, 0, b"alice", b"\x04" * 32, b"\x05" * 32),
            ),
            witnesses=(W_EMPTY, Witness(b"\x01\x02\x03", 0, b"\x06" * 32, ())),
        )
        enc = tx.encode()
        self.assertEqual(decode_tx(enc), tx)
        for cut in range(len(enc)):
            with self.assertRaises(DecodeError):
                decode_tx(enc[:cut])

    def test_missing_witness(self) -> None:
        tx = Tx(inputs=(IN0, IN1), outputs=(OUT0,), witnesses=(W_EMPTY, W_EMPTY))
        enc = tx.encode()
        self.reject("truncated", enc[: -len(W_EMPTY.encode_unchecked())])

    def test_version(self) -> None:
        enc = BASELINE.encode()
        for version in (0, 2, 0x0100, 0xFFFF):
            self.reject("tx-bad-version", patch(enc, OFF_VERSION, le(version, 2)))

    def test_n_in_zero(self) -> None:
        data = le(1, 2) + le(0, 2) + le(1, 2) + OUT0.encode()
        self.reject("tx-no-inputs", data)
        self.assertRejects("tx-no-inputs", Tx(inputs=(), outputs=(OUT0,), witnesses=()).encode)

    def test_n_out_zero(self) -> None:
        data = le(1, 2) + le(1, 2) + IN0.encode() + le(0, 2) + W0.encode_unchecked()
        self.reject("tx-no-outputs", data)
        self.assertRejects("tx-no-outputs", Tx(inputs=(IN0,), outputs=(), witnesses=(W0,)).encode)

    def test_duplicate_inputs(self) -> None:
        dup = Tx(inputs=(IN0, IN0), outputs=(OUT0,), witnesses=(W_EMPTY, W_EMPTY))
        self.reject("tx-duplicate-input", dup.encode_unchecked())
        self.assertRejects("tx-duplicate-input", dup.encode)
        three = Tx(inputs=(IN0, IN1, IN0), outputs=(OUT0,), witnesses=(W_EMPTY,) * 3)
        self.reject("tx-duplicate-input", three.encode_unchecked())
        # Same txid with a different index is a different outpoint.
        ok = Tx(inputs=(IN0, IN1), outputs=(OUT0,), witnesses=(W_EMPTY, W_EMPTY))
        self.assertEqual(decode_tx(ok.encode()), ok)

    def test_unknown_output_kind(self) -> None:
        enc = BASELINE.encode()
        for kind in (4, 5, 127, 255):
            self.reject("txout-unknown-kind", patch(enc, OFF_KIND, bytes([kind])))
        self.assertRejects("txout-unknown-kind", decode_txout, b"\x04" + bytes(40), exc=DecodeError)

    def test_data_longer_than_80(self) -> None:
        bad = Tx(inputs=(IN0,), outputs=(DataOut(bytes(81)),), witnesses=(W_EMPTY,))
        self.reject("data-too-long", bad.encode_unchecked())
        self.assertRejects("data-too-long", bad.encode)
        self.assertRejects("data-too-long", decode_txout, b"\x01\xff" + bytes(255), exc=DecodeError)
        for n in (0, 1, 80):
            ok = Tx(inputs=(IN0,), outputs=(DataOut(bytes(n)),), witnesses=(W_EMPTY,))
            self.assertEqual(decode_tx(ok.encode()), ok)

    def test_name_op(self) -> None:
        for op in (3, 4, 255):
            bad = Tx(
                inputs=(IN0,),
                outputs=(NameOut(1, b"\x01" * 32, op, b"alice", b"\x02" * 32),),
                witnesses=(W_EMPTY,),
            )
            self.reject("name-bad-op", bad.encode_unchecked())

    def test_name_syntax_in_name_output(self) -> None:
        cases = {
            b"ab": "name-too-short",
            b"": "name-too-short",
            b"a" * 33: "name-too-long",
            b"Alice": "name-bad-character",
            b"al.ce": "name-bad-character",
            b"-alice": "name-leading-hyphen",
            b"alice-": "name-trailing-hyphen",
            b"al--ce": "name-double-hyphen",
        }
        for name, code in cases.items():
            bad = Tx(
                inputs=(IN0,),
                outputs=(NameOut(1, b"\x01" * 32, 1, name, b"\x02" * 32),),
                witnesses=(W_EMPTY,),
            )
            with self.subTest(name=name):
                self.reject(code, bad.encode_unchecked())
                self.assertRejects(code, bad.encode)

    def test_salt_only_with_register(self) -> None:
        c, t, s = b"\x01" * 32, b"\x02" * 32, b"\x03" * 32
        self.assertRejects("name-salt-mismatch", NameOut(1, c, 0, b"alice", t, None).encode)
        self.assertRejects("name-salt-mismatch", NameOut(1, c, 1, b"alice", t, s).encode)
        self.assertRejects("name-salt-mismatch", NameOut(1, c, 2, b"alice", t, s).encode)
        # On the wire the salt of an UPDATE would simply be 32 unexpected bytes.
        with self.assertRaises(DecodeError):
            decode_txout(NameOut(1, c, 1, b"alice", t, s).encode_unchecked())
        with self.assertRaises(DecodeError):
            decode_txout(NameOut(1, c, 0, b"alice", t, None).encode_unchecked())

    def test_value_above_max_supply(self) -> None:
        for out in (
            PayOut(MAX_SUPPLY + 1, b"\x01" * 32),
            NameCommitOut(MAX_SUPPLY + 1, b"\x01" * 32, b"\x02" * 32),
            NameOut(MAX_SUPPLY + 1, b"\x01" * 32, 1, b"alice", b"\x02" * 32),
            PayOut(2**64 - 1, b"\x01" * 32),
        ):
            bad = Tx(inputs=(IN0,), outputs=(out,), witnesses=(W_EMPTY,))
            self.reject("value-exceeds-max-supply", bad.encode_unchecked())
        ok = Tx(inputs=(IN0,), outputs=(PayOut(MAX_SUPPLY, b"\x01" * 32),), witnesses=(W_EMPTY,))
        self.assertEqual(decode_tx(ok.encode()), ok)

    def test_output_sum_above_max_supply(self) -> None:
        half = MAX_SUPPLY // 2
        bad = Tx(
            inputs=(IN0,),
            outputs=(PayOut(half, b"\x01" * 32), DataOut(b""), PayOut(half + 1, b"\x01" * 32)),
            witnesses=(W_EMPTY,),
        )
        self.reject("output-sum-exceeds-max-supply", bad.encode_unchecked())
        ok = Tx(
            inputs=(IN0,),
            outputs=(PayOut(half, b"\x01" * 32), PayOut(half, b"\x01" * 32)),
            witnesses=(W_EMPTY,),
        )
        self.assertEqual(decode_tx(ok.encode()), ok)

    def test_policy_len_bound(self) -> None:
        ok = Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(bytes(4538), 0, None, ()),))
        self.assertEqual(decode_tx(ok.encode()), ok)
        bad = Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(bytes(4539), 0, None, ()),))
        self.reject("policy-too-long", bad.encode_unchecked())
        self.assertRejects("policy-too-long", bad.encode)

    def test_has_preimage_must_be_0_or_1(self) -> None:
        enc = BASELINE.encode()
        for value in (2, 3, 255):
            self.reject("bad-has-preimage", patch(enc, OFF_HAS_PREIMAGE, bytes([value])))
        with_preimage = Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(POLICY0, 0, b"\x55" * 32, (AUTH0,)),))
        self.assertEqual(decode_tx(with_preimage.encode()), with_preimage)

    def test_sighash_flag_enum(self) -> None:
        enc = BASELINE.encode()
        for flag in range(256):
            mutated = patch(enc, OFF_FLAG, bytes([flag]))
            if flag in (0x01, 0x02, 0x03, 0x81, 0x82, 0x83):
                self.assertEqual(decode_tx(mutated).witnesses[0].auths[0].sighash_flag, flag)
            else:
                self.reject("bad-sighash-flag", mutated)

    def test_single_with_input_index_beyond_outputs(self) -> None:
        for flag in (0x03, 0x83):
            auth = Auth(0, flag, AUTH0.key_bundle, AUTH0.ml_sig, AUTH0.slh_sig)
            bad = Tx(
                inputs=(IN0, IN1),
                outputs=(OUT0,),
                witnesses=(W_EMPTY, Witness(POLICY0, 0, None, (auth,))),
            )
            self.reject("sighash-single-no-output", bad.encode_unchecked())
            self.assertRejects("sighash-single-no-output", bad.encode)
            ok = Tx(
                inputs=(IN0, IN1),
                outputs=(OUT0, OUT0),
                witnesses=(W_EMPTY, Witness(POLICY0, 0, None, (auth,))),
            )
            self.assertEqual(decode_tx(ok.encode()), ok)
            first = Tx(
                inputs=(IN0, IN1),
                outputs=(OUT0,),
                witnesses=(Witness(POLICY0, 0, None, (auth,)), W_EMPTY),
            )
            self.assertEqual(decode_tx(first.encode()), first)

    def test_key_bundle_profile(self) -> None:
        enc = BASELINE.encode()
        self.assertEqual(enc[OFF_PROFILE], 0x01)
        for profile in (0x00, 0x02, 0xFF):
            self.reject("bad-key-profile", patch(enc, OFF_PROFILE, bytes([profile])))

    def test_transaction_size_limit(self) -> None:
        def with_auths(n: int) -> Tx:
            return Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(POLICY0, 0, None, (AUTH0,) * n),))

        ok = with_auths(28)
        self.assertLessEqual(len(ok.encode()), 1_048_576)
        self.assertEqual(decode_tx(ok.encode()), ok)
        too_big = with_auths(29)
        self.assertGreater(len(too_big.encode_unchecked()), 1_048_576)
        self.reject("tx-too-large", too_big.encode_unchecked())
        self.assertRejects("tx-too-large", too_big.encode)

    def test_exact_size_boundary(self) -> None:
        """A transaction of exactly 1,048,576 bytes is accepted; one more byte is not."""
        base_len = len(Tx(inputs=(IN0,), outputs=(OUT0,), witnesses=(Witness(b"", 0, None, (AUTH0,) * 28),)).encode())
        room = 1_048_576 - base_len
        self.assertGreater(room, 2 * 83)
        # Fill the remaining room with DATA outputs (2 + len bytes each).
        outputs = [OUT0]
        while room > 0:
            take = min(room, 82)
            if room - take == 1:
                take -= 1
            outputs.append(DataOut(bytes(take - 2)))
            room -= take
        exact = Tx(inputs=(IN0,), outputs=tuple(outputs), witnesses=(Witness(b"", 0, None, (AUTH0,) * 28),))
        enc = exact.encode()
        self.assertEqual(len(enc), 1_048_576)
        self.assertEqual(decode_tx(enc), exact)
        bigger = Tx(
            inputs=(IN0,),
            outputs=tuple(outputs),
            witnesses=(Witness(b"\x00", 0, None, (AUTH0,) * 28),),
        )
        self.assertEqual(len(bigger.encode_unchecked()), 1_048_577)
        self.reject("tx-too-large", bigger.encode_unchecked())

    def test_standalone_decoders_reject_trailing_bytes(self) -> None:
        self.assertRejects("trailing-bytes", decode_txout, OUT0.encode() + b"\x00", exc=DecodeError)
        self.assertRejects("truncated", decode_txout, OUT0.encode()[:-1], exc=DecodeError)
        self.assertRejects("trailing-bytes", decode_base, BASELINE.encode(), exc=DecodeError)


class Properties(RefTestCase):
    def test_round_trip_random_transactions(self) -> None:
        rng = random.Random(0x0501)
        for _ in range(60):
            tx = random_tx(rng)
            enc = tx.encode()
            back = decode_tx(enc)
            self.assertEqual(back, tx)
            self.assertEqual(back.encode(), enc)
            self.assertEqual(back.txid(), tx.txid())
            self.assertEqual(back.wtxid(), tx.wtxid())

    def test_round_trip_random_outputs(self) -> None:
        rng = random.Random(0x0502)
        for _ in range(500):
            out = random_txout(rng)
            self.assertEqual(decode_txout(out.encode()), out)

    def test_three_inputs_all_output_kinds(self) -> None:
        tx = Tx(
            inputs=(IN0, IN1, TxIn(b"\x33" * 32, 7)),
            outputs=(
                PayOut(1, b"\x01" * 32),
                DataOut(b"hello"),
                NameCommitOut(2, b"\x02" * 32, b"\x03" * 32),
                NameOut(3, b"\x04" * 32, 0, b"q-id", b"\x05" * 32, b"\x06" * 32),
            ),
            witnesses=(W0, Witness(POLICY0, 1, b"\x77" * 32, (AUTH0, AUTH0)), W_EMPTY),
        )
        self.assertEqual(decode_tx(tx.encode()), tx)
