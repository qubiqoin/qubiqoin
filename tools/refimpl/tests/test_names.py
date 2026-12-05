"""Section 9: name syntax, commit hash, fees and the state-transition rules."""

from __future__ import annotations

from typing import Dict, List, Optional, Sequence

from qbqref.errors import ValidationError
from qbqref.names import (
    NameRecord,
    SpentInput,
    apply_name_rules,
    commit_hash,
    display_name,
    is_valid_name,
    name_fee,
    name_fee_for_length,
    name_syntax_error,
)
from qbqref.params import COIN, DEVNET, MAINNET, TESTNET
from qbqref.synthetic import base_only_tx, synth_hash
from qbqref.tx import DataOut, NameCommitOut, NameOut, PayOut, TxIn, TxOut
from qbqref.validate import BlockContext, UtxoEntry, validate_tx

from .util import RefTestCase, hand_hp

P = DEVNET  # open 5, commit age 2..4320, period 60, grace 20
ALICE = synth_hash("names/owner/alice")
BOB = synth_hash("names/owner/bob")
TARGET = synth_hash("names/target/1")
TARGET2 = synth_hash("names/target/2")
CAROL = synth_hash("names/owner/carol")
SALT = synth_hash("names/salt/1")
SALT2 = synth_hash("names/salt/2")


class NameSyntax(RefTestCase):
    """Section 9.1, every rule."""

    def test_accepts(self) -> None:
        for name in (
            b"abc",
            b"a-b",
            b"a1b",
            b"123",
            b"0-0",
            b"alice",
            b"a-b-c-d",
            b"q" * 32,
            b"a" + b"-a" * 15 + b"a",
            b"xn-abc",
            b"9lives",
        ):
            with self.subTest(name=name):
                self.assertIsNone(name_syntax_error(name))
                self.assertTrue(is_valid_name(name))

    def test_rejects(self) -> None:
        cases = {
            b"": "name-too-short",
            b"a": "name-too-short",
            b"ab": "name-too-short",
            b"a" * 33: "name-too-long",
            b"a" * 64: "name-too-long",
            b"Abc": "name-bad-character",
            b"abC": "name-bad-character",
            b"ABC": "name-bad-character",
            b"a.b": "name-bad-character",
            b"abc.q": "name-bad-character",
            b"a_b": "name-bad-character",
            b"a b": "name-bad-character",
            b"a\x00b": "name-bad-character",
            b"ab\n": "name-bad-character",
            "caf\u00e9".encode("utf-8"): "name-bad-character",
            "\u0430bc".encode("utf-8"): "name-bad-character",  # Cyrillic a
            b"-ab": "name-leading-hyphen",
            b"ab-": "name-trailing-hyphen",
            b"-a-": "name-leading-hyphen",
            b"---": "name-leading-hyphen",
            b"a--b": "name-double-hyphen",
            b"ab--cd": "name-double-hyphen",
            b"a---b": "name-double-hyphen",
        }
        for name, code in cases.items():
            with self.subTest(name=name):
                self.assertEqual(name_syntax_error(name), code)
                self.assertFalse(is_valid_name(name))

    def test_every_byte_value(self) -> None:
        allowed = set(b"abcdefghijklmnopqrstuvwxyz0123456789-")
        for b in range(256):
            name = b"a" + bytes([b]) + b"a"
            self.assertEqual(is_valid_name(name), b in allowed, msg=hex(b))

    def test_length_bounds(self) -> None:
        for n in range(0, 40):
            self.assertEqual(is_valid_name(b"a" * n), 3 <= n <= 32)

    def test_display_form(self) -> None:
        self.assertEqual(display_name(b"alice"), "alice.q")
        with self.assertRaises(ValueError):
            display_name(b"Alice")


class CommitHashAndFees(RefTestCase):
    def test_commit_hash_layout(self) -> None:
        # Five parts in this order: name, salt, owner, target, committer.
        self.assertEqual(
            commit_hash(b"alice", SALT, ALICE, TARGET, BOB),
            hand_hp("Qubiqoin/qid/commit/v1", b"alice", SALT, ALICE, TARGET, BOB),
        )

    def test_commit_hash_binds_every_part(self) -> None:
        base = commit_hash(b"alice", SALT, ALICE, TARGET, CAROL)
        self.assertNotEqual(base, commit_hash(b"alicf", SALT, ALICE, TARGET, CAROL))
        self.assertNotEqual(base, commit_hash(b"alice", SALT2, ALICE, TARGET, CAROL))
        self.assertNotEqual(base, commit_hash(b"alice", SALT, BOB, TARGET, CAROL))
        self.assertNotEqual(base, commit_hash(b"alice", SALT, ALICE, TARGET2, CAROL))
        self.assertNotEqual(base, commit_hash(b"alice", SALT, ALICE, TARGET, BOB))

    def test_commit_hash_parts_have_an_order(self) -> None:
        base = commit_hash(b"alice", SALT, ALICE, TARGET, CAROL)
        self.assertNotEqual(base, commit_hash(b"alice", SALT, TARGET, ALICE, CAROL))
        self.assertNotEqual(base, commit_hash(b"alice", SALT, ALICE, CAROL, TARGET))
        self.assertNotEqual(base, commit_hash(b"alice", SALT, CAROL, TARGET, ALICE))

    def test_commit_hash_is_not_the_three_part_hash_of_the_earlier_draft(self) -> None:
        # Until QBQ-C-1 was fixed the rule was HP(tag, name, salt, owner). A
        # hash over three parts is never the hash over five, whatever they are.
        old = hand_hp("Qubiqoin/qid/commit/v1", b"alice", SALT, ALICE)
        self.assertNotEqual(old, commit_hash(b"alice", SALT, ALICE, TARGET, CAROL))
        self.assertNotEqual(old, commit_hash(b"alice", SALT, ALICE, ALICE, ALICE))

    def test_commit_hash_wants_32_byte_parts(self) -> None:
        for bad in (
            (b"alice", SALT[:31], ALICE, TARGET, CAROL),
            (b"alice", SALT, ALICE + b"\x00", TARGET, CAROL),
            (b"alice", SALT, ALICE, TARGET[:31], CAROL),
            (b"alice", SALT, ALICE, TARGET, b""),
        ):
            self.assertRejects("bad-field", commit_hash, *bad)

    def test_fee_table(self) -> None:
        self.assertEqual(name_fee_for_length(3), 50 * COIN)
        self.assertEqual(name_fee_for_length(4), 10 * COIN)
        for n in range(5, 33):
            self.assertEqual(name_fee_for_length(n), 1 * COIN)
        self.assertEqual((50 * COIN, 10 * COIN, COIN), (5_000_000_000, 1_000_000_000, 100_000_000))

    def test_name_fee_of_outputs(self) -> None:
        pay = PayOut(1, ALICE)
        self.assertEqual(name_fee([pay, DataOut(b"")]), 0)
        self.assertEqual(name_fee([NameCommitOut(1, ALICE, SALT)]), 0)
        self.assertEqual(name_fee([NameOut(0, ALICE, 0, b"abc", TARGET, SALT)]), 50 * COIN)
        self.assertEqual(name_fee([NameOut(0, ALICE, 0, b"abcd", TARGET, SALT)]), 10 * COIN)
        self.assertEqual(name_fee([pay, NameOut(0, ALICE, 0, b"abcde", TARGET, SALT)]), COIN)
        self.assertEqual(name_fee([NameOut(0, ALICE, 2, b"abc", TARGET)]), 50 * COIN)
        self.assertEqual(name_fee([NameOut(0, ALICE, 2, b"abcd", TARGET)]), 10 * COIN)
        self.assertEqual(name_fee([NameOut(0, ALICE, 1, b"abc", TARGET)]), 0)  # UPDATE is free

    def test_network_parameters(self) -> None:
        self.assertEqual((MAINNET.qid_open_height, MAINNET.commit_min, MAINNET.commit_max), (1440, 6, 4320))
        self.assertEqual((MAINNET.period, MAINNET.grace), (525_600, 43_200))
        self.assertEqual((TESTNET.qid_open_height, TESTNET.commit_min, TESTNET.commit_max), (20, 2, 4320))
        self.assertEqual((TESTNET.period, TESTNET.grace), (2_000, 200))
        self.assertEqual((DEVNET.qid_open_height, DEVNET.commit_min, DEVNET.commit_max), (5, 2, 4320))
        self.assertEqual((DEVNET.period, DEVNET.grace), (60, 20))


class Harness:
    """A tiny name-state driver: applies the section 9 rules and keeps the record map."""

    def __init__(self) -> None:
        self.state: Dict[bytes, NameRecord] = {}
        self._n = 0

    def fresh_txid(self) -> bytes:
        self._n += 1
        return synth_hash(f"names/txid/{self._n}")

    def coin(self, created: int = 1, value: int = 1000) -> SpentInput:
        return SpentInput((self.fresh_txid(), 0), PayOut(value, ALICE), created)

    def commit(
        self,
        name: bytes,
        salt: bytes,
        owner: bytes,
        created: int,
        target: bytes = TARGET,
        committer: Optional[bytes] = None,
    ) -> SpentInput:
        """A NAME_COMMIT output controlled by ``committer`` (the owner unless
        given) that commits to registering ``name`` for ``owner`` with ``target``."""
        committer = owner if committer is None else committer
        out = NameCommitOut(1000, committer, commit_hash(name, salt, owner, target, committer))
        return SpentInput((self.fresh_txid(), 0), out, created)

    def apply(self, spent: Sequence[SpentInput], outputs: Sequence[TxOut], h: int) -> bytes:
        txid = self.fresh_txid()
        self.state = apply_name_rules(self.state, txid, spent, outputs, h, P)
        return txid

    def record_input(self, name: bytes) -> SpentInput:
        """The current record outpoint of ``name`` as a spendable input."""
        rec = self.state[name]
        return SpentInput(rec.outpoint, NameOut(0, ALICE, 1, name, TARGET), rec.registered)

    def register(self, name: bytes = b"alice", h: int = 10, owner: bytes = ALICE, salt: bytes = SALT) -> bytes:
        c = self.commit(name, salt, owner, h - 2)
        return self.apply([c], [NameOut(0, owner, 0, name, TARGET, salt)], h)


class StateRules(RefTestCase):
    def setUp(self) -> None:
        self.h = Harness()

    def reject(self, code: str, spent: Sequence[SpentInput], outputs: Sequence[TxOut], height: int) -> None:
        before = dict(self.h.state)
        self.assertRejects(code, self.h.apply, spent, outputs, height, exc=ValidationError)
        self.assertEqual(self.h.state, before)

    # -- REGISTER ---------------------------------------------------------

    def test_register_creates_record(self) -> None:
        txid = self.h.register(b"alice", h=10)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid, 0), expiry=70, registered=10))

    def test_record_outpoint_is_the_name_output_index(self) -> None:
        c = self.h.commit(b"alice", SALT, ALICE, 8)
        txid = self.h.apply([c], [PayOut(1, BOB), DataOut(b"x"), NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)
        self.assertEqual(self.h.state[b"alice"].outpoint, (txid, 2))

    def test_register_without_commit_fails(self) -> None:
        self.reject("register-no-matching-commit", [self.h.coin()], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_register_with_unrelated_commit_fails(self) -> None:
        other = self.h.commit(b"bobby", SALT, ALICE, 8)
        self.reject("register-no-matching-commit", [other], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)
        wrong_salt = self.h.commit(b"alice", SALT2, ALICE, 8)
        self.reject("register-no-matching-commit", [wrong_salt], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_commit_hash_in_pay_output_does_not_count(self) -> None:
        """The matching input must be a NAME_COMMIT output, not any output."""
        # A PAY output cannot carry a commit_hash field at all; the nearest
        # thing is the hash in its commitment field.
        fake = SpentInput((self.h.fresh_txid(), 0), PayOut(1000, commit_hash(b"alice", SALT, ALICE, TARGET, ALICE)), 8)
        self.reject("register-no-matching-commit", [fake], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_commit_too_young_fails(self) -> None:
        out = [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)]
        for age in (0, 1):
            self.reject("register-commit-too-young", [self.h.commit(b"alice", SALT, ALICE, 10 - age)], out, 10)
        self.h.apply([self.h.commit(b"alice", SALT, ALICE, 8)], out, 10)  # age 2 = COMMIT_MIN

    def test_commit_too_old_fails(self) -> None:
        out = [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)]
        self.reject("register-commit-too-old", [self.h.commit(b"alice", SALT, ALICE, 100)], out, 100 + 4321)
        self.h.apply([self.h.commit(b"alice", SALT, ALICE, 100)], out, 100 + 4320)  # age = COMMIT_MAX

    def test_one_good_commit_among_several_is_enough(self) -> None:
        young = self.h.commit(b"alice", SALT, ALICE, 9)
        good = self.h.commit(b"alice", SALT, ALICE, 8)
        self.h.apply([young, good, self.h.coin()], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_register_before_open_height_fails(self) -> None:
        out = [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)]
        self.reject("register-before-open-height", [self.h.commit(b"alice", SALT, ALICE, 2)], out, 4)
        self.h.apply([self.h.commit(b"alice", SALT, ALICE, 2)], out, 5)  # h = QID_OPEN_HEIGHT

    def test_commit_for_owner_x_cannot_register_for_owner_y(self) -> None:
        c = self.h.commit(b"alice", SALT, ALICE, 8)
        self.reject("register-no-matching-commit", [c], [NameOut(0, BOB, 0, b"alice", TARGET, SALT)], 10)
        self.h.apply([c], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    # -- What the pre-commitment binds (QBQ-C-1) ----------------------------

    def test_commit_for_target_x_cannot_register_target_y(self) -> None:
        """The defect of QBQ-C-1: until it was fixed the target was free."""
        c = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET)
        self.reject("register-no-matching-commit", [c], [NameOut(0, ALICE, 0, b"alice", TARGET2, SALT)], 10)
        self.h.apply([c], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)
        self.assertIn(b"alice", self.h.state)

    def test_owner_and_target_cannot_be_exchanged(self) -> None:
        c = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET)
        self.reject("register-no-matching-commit", [c], [NameOut(0, TARGET, 0, b"alice", ALICE, SALT)], 10)

    def test_committer_need_not_be_the_owner_or_the_target(self) -> None:
        c = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET, committer=CAROL)
        self.assertEqual(bytes(c.output.commitment), CAROL)
        self.h.apply([c], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_owner_target_and_committer_may_all_be_one_commitment(self) -> None:
        c = self.h.commit(b"alice", SALT, ALICE, 8, target=ALICE, committer=ALICE)
        self.h.apply([c], [NameOut(0, ALICE, 0, b"alice", ALICE, SALT)], 10)

    def test_a_copied_commit_hash_under_another_commitment_matches_nothing(self) -> None:
        """Anyone can write the published 32 bytes into an output of their
        own. The hash was made for the registrant's committer, so the copy
        does not match any registration: not the registrant's own, not one
        with the copier's target, not one with the copier as owner."""
        honest = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET, committer=ALICE)
        copy = SpentInput((self.h.fresh_txid(), 0), NameCommitOut(1000, BOB, honest.output.commit_hash), 8)
        for owner, target in ((ALICE, TARGET), (ALICE, BOB), (BOB, BOB), (BOB, TARGET)):
            with self.subTest(owner=owner, target=target):
                self.reject("register-no-matching-commit", [copy], [NameOut(0, owner, 0, b"alice", target, SALT)], 10)
        # Spending the copy next to a coin, or two copies, changes nothing.
        copy2 = SpentInput((self.h.fresh_txid(), 0), NameCommitOut(5, CAROL, honest.output.commit_hash), 7)
        self.reject(
            "register-no-matching-commit",
            [copy, copy2, self.h.coin()],
            [NameOut(0, ALICE, 0, b"alice", BOB, SALT)],
            10,
        )

    def test_a_copy_under_the_registrants_commitment_registers_only_what_was_committed(self) -> None:
        """The same bytes in an output under the registrant's committer are a
        gift only the registrant can spend, and it is good for the committed
        registration and no other."""
        honest = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET, committer=CAROL)
        gift = SpentInput((self.h.fresh_txid(), 0), NameCommitOut(7, CAROL, honest.output.commit_hash), 8)
        self.reject("register-no-matching-commit", [gift], [NameOut(0, ALICE, 0, b"alice", TARGET2, SALT)], 10)
        self.reject("register-no-matching-commit", [gift], [NameOut(0, BOB, 0, b"alice", TARGET, SALT)], 10)
        self.h.apply([gift], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_a_commit_made_with_the_three_part_rule_registers_nothing(self) -> None:
        old = hand_hp("Qubiqoin/qid/commit/v1", b"alice", SALT, ALICE)
        c = SpentInput((self.h.fresh_txid(), 0), NameCommitOut(1000, ALICE, old), 8)
        for target in (TARGET, ALICE):
            self.reject("register-no-matching-commit", [c], [NameOut(0, ALICE, 0, b"alice", target, SALT)], 10)

    def test_the_matching_commit_is_found_among_others_for_other_targets(self) -> None:
        other_target = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET2)
        good = self.h.commit(b"alice", SALT, ALICE, 8, target=TARGET)
        self.h.apply([other_target, good], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10)

    def test_the_age_is_that_of_the_matching_commit(self) -> None:
        """A commitment for another target that is old enough does not lend
        its age to a matching one that is too young."""
        old_other = self.h.commit(b"alice", SALT, ALICE, 5, target=TARGET2)
        young_good = self.h.commit(b"alice", SALT, ALICE, 9, target=TARGET)
        self.reject(
            "register-commit-too-young",
            [old_other, young_good],
            [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)],
            10,
        )

    def test_duplicate_live_name_fails(self) -> None:
        self.h.register(b"alice", h=10)  # expiry 70, live through 90
        out = [NameOut(0, BOB, 0, b"alice", TARGET, SALT2)]
        for height in (10, 11, 70, 71, 90):
            self.reject("register-name-live", [self.h.commit(b"alice", SALT2, BOB, height - 2)], out, height)

    def test_register_must_not_spend_a_live_record(self) -> None:
        self.h.register(b"alice", h=10)
        c = self.h.commit(b"bobby", SALT, BOB, 18)
        self.reject(
            "register-spends-live-record",
            [c, self.h.record_input(b"alice")],
            [NameOut(0, BOB, 0, b"bobby", TARGET, SALT)],
            20,
        )

    # -- UPDATE -----------------------------------------------------------

    def test_update_by_spending_the_record_keeps_expiry(self) -> None:
        self.h.register(b"alice", h=10)
        txid = self.h.apply([self.h.record_input(b"alice")], [NameOut(0, BOB, 1, b"alice", TARGET2)], 30)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid, 0), expiry=70, registered=10))
        # The new outpoint is now the record; it can be updated again, up to and including expiry.
        txid2 = self.h.apply([self.h.record_input(b"alice")], [NameOut(0, ALICE, 1, b"alice", TARGET)], 70)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid2, 0), expiry=70, registered=10))

    def test_update_without_spending_the_record_fails(self) -> None:
        self.h.register(b"alice", h=10)
        self.reject("name-op-without-record", [self.h.coin()], [NameOut(0, BOB, 1, b"alice", TARGET2)], 30)

    def test_update_of_unregistered_name_fails(self) -> None:
        self.reject("name-op-without-record", [self.h.coin()], [NameOut(0, BOB, 1, b"alice", TARGET2)], 30)
        self.reject("name-op-without-record", [self.h.coin()], [NameOut(0, BOB, 2, b"alice", TARGET2)], 30)

    def test_update_with_a_stale_outpoint_fails(self) -> None:
        self.h.register(b"alice", h=10)
        old = self.h.record_input(b"alice")
        self.h.apply([old], [NameOut(0, BOB, 1, b"alice", TARGET2)], 30)
        self.reject("name-op-without-record", [old], [NameOut(0, ALICE, 1, b"alice", TARGET)], 31)

    def test_update_with_a_different_name_fails(self) -> None:
        self.h.register(b"alice", h=10)
        self.reject("name-op-without-record", [self.h.record_input(b"alice")], [NameOut(0, BOB, 1, b"bobby", TARGET2)], 30)

    def test_update_cannot_use_another_names_record(self) -> None:
        self.h.register(b"alice", h=10)  # live through 90
        self.h.register(b"bobby", h=40, owner=BOB, salt=SALT2)  # live through 120
        alice_rec = self.h.record_input(b"alice")
        bobby_rec = self.h.record_input(b"bobby")
        # Spending bobby's record does not authorize an operation on alice.
        self.reject("name-op-without-record", [bobby_rec], [NameOut(0, BOB, 1, b"alice", TARGET2)], 50)
        # Two live records in one transaction.
        self.reject("name-multiple-records-spent", [alice_rec, bobby_rec], [NameOut(0, BOB, 1, b"alice", TARGET2)], 50)
        # alice's record is dead at 95; bobby's is live and would be left without its NAME output.
        self.reject(
            "name-record-spent-without-name-output",
            [alice_rec, bobby_rec],
            [NameOut(0, BOB, 2, b"alice", TARGET2)],
            95,
        )

    def test_update_during_grace_fails_but_renew_works(self) -> None:
        self.h.register(b"alice", h=10)  # expiry 70, grace through 90
        rec = self.h.record_input(b"alice")
        for height in (71, 90):
            self.reject("update-record-not-active", [rec], [NameOut(0, ALICE, 1, b"alice", TARGET2)], height)
        txid = self.h.apply([rec], [NameOut(0, ALICE, 2, b"alice", TARGET2)], 80)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid, 0), expiry=140, registered=10))

    # -- RENEW ------------------------------------------------------------

    def test_renew_extends_from_expiry_while_active(self) -> None:
        self.h.register(b"alice", h=10)
        txid = self.h.apply([self.h.record_input(b"alice")], [NameOut(0, BOB, 2, b"alice", TARGET)], 20)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid, 0), expiry=130, registered=10))

    def test_renew_beyond_the_two_period_cap_fails(self) -> None:
        self.h.register(b"alice", h=10)  # expiry 70
        self.h.apply([self.h.record_input(b"alice")], [NameOut(0, ALICE, 2, b"alice", TARGET)], 10)  # expiry 130
        rec = self.h.record_input(b"alice")
        out = [NameOut(0, ALICE, 2, b"alice", TARGET)]
        # new_expiry = 190; 190 - h <= 120 needs h >= 70.
        for height in (10, 11, 69):
            self.reject("renew-exceeds-cap", [rec], out, height)
        self.h.apply([rec], out, 70)
        self.assertEqual(self.h.state[b"alice"].expiry, 190)

    def test_renew_without_the_record_fails(self) -> None:
        self.h.register(b"alice", h=10)
        self.reject("name-op-without-record", [self.h.coin()], [NameOut(0, ALICE, 2, b"alice", TARGET)], 20)

    def test_renew_after_grace_fails(self) -> None:
        self.h.register(b"alice", h=10)  # live through 90
        rec = self.h.record_input(b"alice")
        self.reject("renew-record-not-live", [rec], [NameOut(0, ALICE, 2, b"alice", TARGET)], 91)
        self.reject("update-record-not-active", [rec], [NameOut(0, ALICE, 1, b"alice", TARGET)], 91)

    def test_renew_at_last_grace_height(self) -> None:
        self.h.register(b"alice", h=10)
        self.h.apply([self.h.record_input(b"alice")], [NameOut(0, ALICE, 2, b"alice", TARGET)], 90)
        self.assertEqual(self.h.state[b"alice"].expiry, 150)  # max(70, 90) + 60

    # -- Spending a record --------------------------------------------------

    def test_spending_a_live_record_without_recreating_it_fails(self) -> None:
        self.h.register(b"alice", h=10)
        rec = self.h.record_input(b"alice")
        for height in (11, 70, 71, 90):
            self.reject("name-record-spent-without-name-output", [rec], [PayOut(1, BOB)], height)
            self.reject("name-record-spent-without-name-output", [rec, self.h.coin()], [DataOut(b"bye")], height)

    def test_after_grace_old_output_is_a_coin_and_name_is_free(self) -> None:
        self.h.register(b"alice", h=10)  # live through 90
        old = self.h.record_input(b"alice")
        # Still protected at the last live height.
        self.reject("name-record-spent-without-name-output", [old], [PayOut(1, BOB)], 90)
        # From height 91 the old output is an ordinary coin.
        self.h.apply([old], [PayOut(1, BOB)], 91)
        # ... and the name can be registered again by someone else.
        c = self.h.commit(b"alice", SALT2, BOB, 89, target=TARGET2)
        txid = self.h.apply([c], [NameOut(0, BOB, 0, b"alice", TARGET2, SALT2)], 91)
        self.assertEqual(self.h.state[b"alice"], NameRecord(outpoint=(txid, 0), expiry=151, registered=91))

    def test_reregistration_makes_the_old_output_a_coin(self) -> None:
        self.h.register(b"alice", h=10)
        old = self.h.record_input(b"alice")
        c = self.h.commit(b"alice", SALT2, BOB, 89, target=TARGET2)
        self.h.apply([c], [NameOut(0, BOB, 0, b"alice", TARGET2, SALT2)], 91)
        # The old output is no longer the record's outpoint: free to spend, useless for name ops.
        self.h.apply([old], [PayOut(1, ALICE)], 92)
        self.reject("name-op-without-record", [old], [NameOut(0, ALICE, 1, b"alice", TARGET)], 92)
        self.reject("name-op-without-record", [old], [NameOut(0, ALICE, 2, b"alice", TARGET)], 92)

    def test_after_the_name_lapsed_the_old_preimage_serves_only_the_old_committer(self) -> None:
        """Name, salt, owner and target of a registration are public once it
        is mined. When the name has lapsed they can be committed to again,
        but only an output under the old committer matches them."""
        self.h.register(b"alice", h=10)  # owner = committer = ALICE, target = TARGET, live through 90
        out = [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)]
        replay = SpentInput(
            (self.h.fresh_txid(), 0), NameCommitOut(1, BOB, commit_hash(b"alice", SALT, ALICE, TARGET, ALICE)), 89
        )
        self.reject("register-no-matching-commit", [replay], out, 91)
        # Somebody else's fresh commitment for the same owner and target is a
        # registration like any other: its hash names its own committer.
        fresh = self.h.commit(b"alice", SALT2, ALICE, 89, target=TARGET, committer=BOB)
        self.reject("register-name-live", [fresh], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT2)], 90)
        # The old committer can use the old preimage again.
        again = self.h.commit(b"alice", SALT, ALICE, 89, target=TARGET, committer=ALICE)
        self.h.apply([again], out, 91)
        self.assertEqual(self.h.state[b"alice"].registered, 91)

    def test_dead_record_may_be_spent_in_the_registering_transaction(self) -> None:
        self.h.register(b"alice", h=10)
        old = self.h.record_input(b"alice")
        c = self.h.commit(b"alice", SALT2, BOB, 89, target=TARGET2)
        self.h.apply([c, old], [NameOut(0, BOB, 0, b"alice", TARGET2, SALT2)], 91)

    # -- Counting rules -----------------------------------------------------

    def test_two_name_outputs_fail(self) -> None:
        self.h.register(b"alice", h=10)
        c = self.h.commit(b"bobby", SALT, BOB, 18)
        self.reject(
            "name-multiple-outputs",
            [c, self.h.record_input(b"alice")],
            [NameOut(0, BOB, 0, b"bobby", TARGET, SALT), NameOut(0, ALICE, 1, b"alice", TARGET)],
            20,
        )
        c1 = self.h.commit(b"carol", SALT, BOB, 18)
        c2 = self.h.commit(b"david", SALT, BOB, 18)
        self.reject(
            "name-multiple-outputs",
            [c1, c2],
            [NameOut(0, BOB, 0, b"carol", TARGET, SALT), NameOut(0, BOB, 0, b"david", TARGET, SALT)],
            20,
        )

    def test_transactions_without_names_leave_state_alone(self) -> None:
        self.h.register(b"alice", h=10)
        before = dict(self.h.state)
        self.h.apply([self.h.coin()], [PayOut(1, BOB), NameCommitOut(1, BOB, SALT)], 20)
        self.assertEqual(self.h.state, before)

    def test_state_argument_is_not_mutated(self) -> None:
        state: Dict[bytes, NameRecord] = {}
        c = self.h.commit(b"alice", SALT, ALICE, 8)
        new = apply_name_rules(state, b"\x01" * 32, [c], [NameOut(0, ALICE, 0, b"alice", TARGET, SALT)], 10, P)
        self.assertEqual(state, {})
        self.assertIn(b"alice", new)


class FeeRule(RefTestCase):
    """Section 5.2 with section 9.4, through ``validate_tx`` (witness checks off)."""

    def setUp(self) -> None:
        self.ctx_height = 10
        self.commit_out = NameCommitOut(60 * COIN, ALICE, commit_hash(b"abc", SALT, ALICE, TARGET, ALICE))
        self.commit_op = (synth_hash("fee/commit"), 0)
        self.utxo = {self.commit_op: UtxoEntry(self.commit_out, 8)}

    def run_tx(self, outputs: List[TxOut], utxo: Optional[dict] = None, names: Optional[dict] = None, h: int = 10):
        tx = base_only_tx([TxIn(*self.commit_op)], outputs)
        ctx = BlockContext(height=h, mtp=0, params=P, domain=bytes(32))
        return validate_tx(tx, utxo or self.utxo, names or {}, ctx, check_witnesses=False)

    def test_fee_below_required_name_fee_fails(self) -> None:
        name_out = NameOut(0, ALICE, 0, b"abc", TARGET, SALT)
        change = PayOut(10 * COIN + 1, ALICE)  # fee = 50 QBQ - 1 qubit
        self.assertRejects("fee-below-name-fee", self.run_tx, [name_out, change], exc=ValidationError)

    def test_exact_name_fee_is_enough(self) -> None:
        name_out = NameOut(0, ALICE, 0, b"abc", TARGET, SALT)
        result = self.run_tx([name_out, PayOut(10 * COIN, ALICE)])
        self.assertEqual(result.fee, 50 * COIN)
        self.assertEqual(result.names[b"abc"].expiry, 70)

    def test_fee_by_length(self) -> None:
        for name, required in ((b"abcd", 10 * COIN), (b"abcde", COIN), (b"a" * 32, COIN)):
            commit_out = NameCommitOut(60 * COIN, ALICE, commit_hash(name, SALT, ALICE, TARGET, ALICE))
            utxo = {self.commit_op: UtxoEntry(commit_out, 8)}
            name_out = NameOut(0, ALICE, 0, name, TARGET, SALT)
            with self.subTest(name=name):
                self.assertRejects(
                    "fee-below-name-fee",
                    self.run_tx,
                    [name_out, PayOut(60 * COIN - required + 1, ALICE)],
                    utxo,
                    exc=ValidationError,
                )
                self.assertEqual(self.run_tx([name_out, PayOut(60 * COIN - required, ALICE)], utxo).fee, required)

    def test_renew_pays_the_fee_and_update_does_not(self) -> None:
        record_op = self.commit_op
        utxo = {record_op: UtxoEntry(NameOut(60 * COIN, ALICE, 0, b"abc", TARGET, SALT), 10)}
        names = {b"abc": NameRecord(outpoint=record_op, expiry=70, registered=10)}
        renew = NameOut(10 * COIN + 1, ALICE, 2, b"abc", TARGET)
        self.assertRejects("fee-below-name-fee", self.run_tx, [renew], utxo, names, 20, exc=ValidationError)
        renew_ok = NameOut(10 * COIN, ALICE, 2, b"abc", TARGET)
        self.assertEqual(self.run_tx([renew_ok], utxo, names, 20).fee, 50 * COIN)
        update = NameOut(60 * COIN, BOB, 1, b"abc", TARGET2)
        result = self.run_tx([update], utxo, names, 20)
        self.assertEqual(result.fee, 0)
        self.assertEqual(result.names[b"abc"].expiry, 70)

    def test_outputs_exceeding_inputs_fail(self) -> None:
        self.assertRejects("value-underflow", self.run_tx, [PayOut(60 * COIN + 1, ALICE)], exc=ValidationError)
