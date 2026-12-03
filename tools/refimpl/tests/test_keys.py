"""Section 3.1: key bundle and key id."""

from __future__ import annotations

from qbqref.errors import DecodeError
from qbqref.keys import (
    KEY_BUNDLE_LEN,
    ML_PK_LEN,
    ML_SIG_LEN,
    SLH_PK_LEN,
    SLH_SIG_LEN,
    KeyBundle,
    decode_key_bundle,
    key_id,
)
from qbqref.synthetic import synth, synth_bundle

from .util import RefTestCase, hand_h


class KeyBundleTests(RefTestCase):
    def test_lengths_match_section_3(self) -> None:
        self.assertEqual(ML_PK_LEN, 2592)
        self.assertEqual(SLH_PK_LEN, 64)
        self.assertEqual(KEY_BUNDLE_LEN, 2657)
        self.assertEqual(ML_SIG_LEN, 4627)
        self.assertEqual(SLH_SIG_LEN, 29792)

    def test_encoding_layout(self) -> None:
        ml = synth("k/ml", ML_PK_LEN)
        slh = synth("k/slh", SLH_PK_LEN)
        enc = KeyBundle(ml_pk=ml, slh_pk=slh).encode()
        self.assertEqual(len(enc), 2657)
        self.assertEqual(enc, b"\x01" + ml + slh)

    def test_key_id_is_tagged_hash_of_bundle(self) -> None:
        enc = synth_bundle("alice")
        self.assertEqual(key_id(enc), hand_h("Qubiqoin/keybundle/v1", enc))
        self.assertEqual(decode_key_bundle(enc).key_id(), key_id(enc))

    def test_round_trip(self) -> None:
        enc = synth_bundle("bob")
        self.assertEqual(decode_key_bundle(enc).encode(), enc)

    def test_unknown_profile_is_rejected(self) -> None:
        enc = synth_bundle("carol")
        for profile in (0x00, 0x02, 0xFF):
            self.assertRejects("bad-key-profile", decode_key_bundle, bytes([profile]) + enc[1:], exc=DecodeError)
        self.assertRejects("bad-key-profile", KeyBundle(ml_pk=enc[1:2593], slh_pk=enc[2593:], profile=2).encode)

    def test_wrong_length_is_rejected(self) -> None:
        enc = synth_bundle("dave")
        self.assertRejects("truncated", decode_key_bundle, enc[:-1], exc=DecodeError)
        self.assertRejects("truncated", decode_key_bundle, b"", exc=DecodeError)
        self.assertRejects("trailing-bytes", decode_key_bundle, enc + b"\x00", exc=DecodeError)
        self.assertRejects("bad-field", key_id, enc[:-1])

    def test_different_bundles_have_different_ids(self) -> None:
        a = synth_bundle("alice")
        flipped = a[:-1] + bytes([a[-1] ^ 1])
        self.assertNotEqual(key_id(a), key_id(flipped))
