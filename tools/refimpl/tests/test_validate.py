"""Sections 5.1 and 5.2: transaction validation against an in-memory UTXO map.

Signatures here are the TEST-ONLY stub of qbqref.validate; these tests cover
the structural rules around signatures, not post-quantum cryptography.
"""

from __future__ import annotations

import hashlib
from dataclasses import replace
from typing import Dict, List, Sequence, Tuple

from qbqref.errors import ValidationError
from qbqref.keys import key_id
from qbqref.names import NameRecord
from qbqref.params import DEVNET
from qbqref.policy import Branch, Policy, commitment, make_policy
from qbqref.sighash import auth_message, domain, sighash_message
from qbqref.synthetic import (
    Spend,
    build_stub_signed_tx,
    single_owner_policy,
    synth_bundle,
    synth_hash,
    synth_key_id,
)
from qbqref.tx import Auth, DataOut, NameCommitOut, NameOut, Outpoint, PayOut, Tx, TxIn, TxOut, Witness
from qbqref.validate import (
    BlockContext,
    UtxoEntry,
    apply_transactions,
    stub_sign_test_only,
    stub_verify_auth_test_only,
    validate_tx,
)

from .util import RefTestCase

DOMAIN = domain(DEVNET.chain_id, bytes(range(32)))
ALICE = single_owner_policy("alice")
BOB = single_owner_policy("bob")
CAROL = single_owner_policy("carol")
DEST = synth_hash("validate/dest")


def ctx(height: int = 100, mtp: int = 10_000, dom: bytes = DOMAIN) -> BlockContext:
    return BlockContext(height=height, mtp=mtp, params=DEVNET, domain=dom)


def outpoint(label: str, index: int = 0) -> Outpoint:
    return (synth_hash("validate/outpoint/" + label), index)


def utxo_of(*items: Tuple[Outpoint, TxOut, int]) -> Dict[Outpoint, UtxoEntry]:
    return {op: UtxoEntry(out, height) for op, out, height in items}


def spend_tx(
    utxo: Dict[Outpoint, UtxoEntry],
    ops: Sequence[Outpoint],
    outputs: Sequence[TxOut],
    spends: Sequence[Spend],
    dom: bytes = DOMAIN,
) -> Tx:
    return build_stub_signed_tx(
        dom,
        [TxIn(*op) for op in ops],
        outputs,
        [utxo[op].output for op in ops],
        spends,
    )


def with_witness(tx: Tx, index: int, witness: Witness) -> Tx:
    ws = list(tx.witnesses)
    ws[index] = witness
    return replace(tx, witnesses=tuple(ws))


class StubCallback(RefTestCase):
    def test_stub_requires_both_components(self) -> None:
        bundle = synth_bundle("alice")
        a = b"\x42" * 32
        ml, slh = stub_sign_test_only(bundle, a)
        self.assertEqual((len(ml), len(slh)), (4627, 29792))
        self.assertTrue(stub_verify_auth_test_only(bundle, a, ml, slh))
        bad_ml = bytes([ml[0] ^ 1]) + ml[1:]
        bad_slh = slh[:-1] + bytes([slh[-1] ^ 1])
        self.assertFalse(stub_verify_auth_test_only(bundle, a, bad_ml, slh))
        self.assertFalse(stub_verify_auth_test_only(bundle, a, ml, bad_slh))
        self.assertFalse(stub_verify_auth_test_only(bundle, b"\x43" * 32, ml, slh))
        self.assertFalse(stub_verify_auth_test_only(synth_bundle("bob"), a, ml, slh))
        self.assertFalse(stub_verify_auth_test_only(b"\x02" + bundle[1:], a, ml, slh))
        # The two components are different byte strings: one cannot stand in for the other.
        self.assertNotEqual(ml, slh[: len(ml)])


class SingleOwner(RefTestCase):
    def setUp(self) -> None:
        self.op = outpoint("alice-coin")
        self.utxo = utxo_of((self.op, PayOut(1000, ALICE.commitment()), 1))
        self.spend = Spend(ALICE, 0, ("alice",))

    def tx(self, outputs: Sequence[TxOut] = (PayOut(900, DEST),), spend: Spend = None, dom: bytes = DOMAIN) -> Tx:
        return spend_tx(self.utxo, [self.op], outputs, [spend or self.spend], dom)

    def reject(self, code: str, tx: Tx, utxo=None, context: BlockContext = None, **kw) -> None:
        self.assertRejects(code, validate_tx, tx, utxo or self.utxo, {}, context or ctx(), exc=ValidationError, **kw)

    def test_valid_spend(self) -> None:
        tx = self.tx(outputs=(PayOut(900, DEST), DataOut(b"memo"), NameCommitOut(50, DEST, bytes(32))))
        result = validate_tx(tx, self.utxo, {}, ctx())
        self.assertEqual(result.fee, 50)
        self.assertNotIn(self.op, result.utxo)
        txid = tx.txid()
        self.assertEqual(result.utxo[(txid, 0)], UtxoEntry(PayOut(900, DEST), 100, False))
        self.assertNotIn((txid, 1), result.utxo)  # DATA outputs never enter the UTXO set
        self.assertEqual(result.utxo[(txid, 2)].output.value, 50)
        self.assertEqual(len(result.utxo), 2)
        self.assertIn(self.op, self.utxo)  # the input map is not modified

    def test_missing_and_double_spend(self) -> None:
        tx = self.tx()
        self.reject("input-missing", tx, utxo={outpoint("other"): self.utxo[self.op]})
        after = validate_tx(tx, self.utxo, {}, ctx()).utxo
        self.reject("input-missing", tx, utxo=after)

    def test_reward_maturity(self) -> None:
        entry = UtxoEntry(PayOut(1000, ALICE.commitment()), height=99, is_reward=True)
        utxo = {self.op: entry}
        tx = self.tx()
        self.reject("reward-immature", tx, utxo=utxo, context=ctx(height=100))  # maturity 2: needs h >= 101
        validate_tx(tx, utxo, {}, ctx(height=101))
        validate_tx(tx, {self.op: replace(entry, is_reward=False)}, {}, ctx(height=99))

    def test_policy_must_hash_to_the_spent_commitment(self) -> None:
        tx = self.tx(spend=Spend(BOB, 0, ("bob",)))
        self.reject("policy-commitment-mismatch", tx)

    def test_policy_must_decode_canonically(self) -> None:
        a, b = sorted([synth_key_id("alice"), synth_key_id("bob")])
        raw = Policy(branches=(Branch(k=1, key_ids=(b, a)),)).encode_unchecked()  # key ids descending
        utxo = utxo_of((self.op, PayOut(1000, commitment(raw)), 1))
        good = self.tx()
        tx = with_witness(good, 0, replace(good.witnesses[0], policy=raw))
        self.assertRejects("policy-not-canonical", validate_tx, tx, utxo, {}, ctx(), exc=ValidationError)
        # Trailing bytes after a canonical policy are just as fatal.
        raw2 = ALICE.encode() + b"\x00"
        utxo2 = utxo_of((self.op, PayOut(1000, commitment(raw2)), 1))
        tx2 = with_witness(good, 0, replace(good.witnesses[0], policy=raw2))
        self.assertRejects("policy-not-canonical", validate_tx, tx2, utxo2, {}, ctx(), exc=ValidationError)

    def test_branch_out_of_range(self) -> None:
        good = self.tx()
        for branch in (1, 8, 255):
            self.reject("branch-out-of-range", with_witness(good, 0, replace(good.witnesses[0], branch=branch)))

    def test_unexpected_preimage(self) -> None:
        good = self.tx()
        self.reject("preimage-unexpected", with_witness(good, 0, replace(good.witnesses[0], preimage=bytes(32))))

    def test_auth_count_must_equal_k(self) -> None:
        good = self.tx()
        w = good.witnesses[0]
        self.reject("auth-count-mismatch", with_witness(good, 0, replace(w, auths=())))
        self.reject("auth-count-mismatch", with_witness(good, 0, replace(w, auths=w.auths * 2)))

    def test_key_index_out_of_range(self) -> None:
        good = self.tx()
        w = good.witnesses[0]
        moved = replace(w.auths[0], key_index=1)
        self.reject("auth-key-index-out-of-range", with_witness(good, 0, replace(w, auths=(moved,))))

    def test_key_bundle_must_match_key_id(self) -> None:
        good = self.tx()
        w = good.witnesses[0]
        bundle = synth_bundle("mallory")
        m = sighash_message(DOMAIN, good, [self.utxo[self.op].output], 0, 0x01, 0)
        ml, slh = stub_sign_test_only(bundle, auth_message(m, key_id(bundle)))
        forged = Auth(0, 0x01, bundle, ml, slh)
        self.reject("auth-key-id-mismatch", with_witness(good, 0, replace(w, auths=(forged,))))

    def test_invalid_signature_components(self) -> None:
        good = self.tx()
        w = good.witnesses[0]
        a = w.auths[0]
        bad_ml = replace(a, ml_sig=bytes([a.ml_sig[0] ^ 1]) + a.ml_sig[1:])
        bad_slh = replace(a, slh_sig=a.slh_sig[:-1] + bytes([a.slh_sig[-1] ^ 1]))
        self.reject("auth-invalid", with_witness(good, 0, replace(w, auths=(bad_ml,))))
        self.reject("auth-invalid", with_witness(good, 0, replace(w, auths=(bad_slh,))))

    def test_flag_is_signed(self) -> None:
        good = self.tx()
        w = good.witnesses[0]
        for flag in (0x02, 0x03, 0x81, 0x82, 0x83):
            reflagged = replace(w.auths[0], sighash_flag=flag)
            self.reject("auth-invalid", with_witness(good, 0, replace(w, auths=(reflagged,))))

    def test_every_flag_validates_when_signed_with_it(self) -> None:
        for flag in (0x01, 0x02, 0x03, 0x81, 0x82, 0x83):
            tx = self.tx(spend=Spend(ALICE, 0, ("alice",), sighash_flag=flag))
            self.assertEqual(validate_tx(tx, self.utxo, {}, ctx()).fee, 100)

    def test_signature_is_bound_to_domain(self) -> None:
        other = domain(DEVNET.chain_id, bytes(32))
        tx = self.tx(dom=other)
        self.reject("auth-invalid", tx)
        validate_tx(tx, self.utxo, {}, ctx(dom=other))
        self.reject("auth-invalid", self.tx(dom=domain("qubiqoin-testnet-1", bytes(range(32)))))

    def test_outputs_are_signed_under_all_but_not_under_none(self) -> None:
        signed_all = self.tx()
        tampered = replace(signed_all, outputs=(PayOut(900, synth_hash("thief")),))
        self.reject("auth-invalid", tampered)
        signed_none = self.tx(spend=Spend(ALICE, 0, ("alice",), sighash_flag=0x02))
        redirected = replace(signed_none, outputs=(PayOut(900, synth_hash("thief")),))
        validate_tx(redirected, self.utxo, {}, ctx())

    def test_spent_value_is_signed(self) -> None:
        tx = self.tx()
        richer = utxo_of((self.op, PayOut(1001, ALICE.commitment()), 1))
        self.reject("auth-invalid", tx, utxo=richer)

    def test_value_underflow(self) -> None:
        self.reject("value-underflow", self.tx(outputs=(PayOut(1001, DEST),)))
        self.assertEqual(validate_tx(self.tx(outputs=(PayOut(1000, DEST),)), self.utxo, {}, ctx()).fee, 0)

    def test_pluggable_callback(self) -> None:
        tx = self.tx()
        self.reject("auth-invalid", tx, verify_auth=lambda *_: False)
        seen: List[Tuple[bytes, bytes]] = []

        def recording(bundle: bytes, a: bytes, ml_sig: bytes, slh_sig: bytes) -> bool:
            seen.append((bundle, a))
            return True

        validate_tx(tx, self.utxo, {}, ctx(), verify_auth=recording)
        bundle = synth_bundle("alice")
        m = sighash_message(DOMAIN, tx, [self.utxo[self.op].output], 0, 0x01, 0)
        self.assertEqual(seen, [(bundle, auth_message(m, key_id(bundle)))])

    def test_context_free_rules_still_apply(self) -> None:
        tx = self.tx()
        dup = replace(tx, inputs=tx.inputs * 2, witnesses=tx.witnesses * 2)
        self.reject("tx-duplicate-input", dup)
        w = tx.witnesses[0]
        bad_profile = replace(w.auths[0], key_bundle=b"\x02" + w.auths[0].key_bundle[1:])
        self.reject("bad-key-profile", with_witness(tx, 0, replace(w, auths=(bad_profile,))))
        bad_flag = replace(w.auths[0], sighash_flag=0x04)
        self.reject("bad-sighash-flag", with_witness(tx, 0, replace(w, auths=(bad_flag,))))

    def test_name_commit_and_name_outputs_spend_like_coins(self) -> None:
        for out in (
            NameCommitOut(1000, ALICE.commitment(), bytes(32)),
            NameOut(1000, ALICE.commitment(), 1, b"stale", bytes(32)),  # not a record's outpoint
        ):
            utxo = utxo_of((self.op, out, 1))
            tx = spend_tx(utxo, [self.op], [PayOut(900, DEST)], [self.spend])
            self.assertEqual(validate_tx(tx, utxo, {}, ctx()).fee, 100)


class Multisig(RefTestCase):
    def setUp(self) -> None:
        self.policy = make_policy(
            [Branch(k=2, key_ids=(synth_key_id("alice"), synth_key_id("bob"), synth_key_id("carol")))]
        )
        self.op = outpoint("multisig")
        self.utxo = utxo_of((self.op, PayOut(1000, self.policy.commitment()), 1))

    def tx(self, signers: Tuple[str, ...]) -> Tx:
        return spend_tx(self.utxo, [self.op], [PayOut(900, DEST)], [Spend(self.policy, 0, signers)])

    def reject(self, code: str, tx: Tx) -> None:
        self.assertRejects(code, validate_tx, tx, self.utxo, {}, ctx(), exc=ValidationError)

    def test_any_two_of_three(self) -> None:
        for signers in (("alice", "bob"), ("alice", "carol"), ("bob", "carol"), ("carol", "alice")):
            validate_tx(self.tx(signers), self.utxo, {}, ctx())

    def test_one_or_three_signatures_fail(self) -> None:
        self.reject("auth-count-mismatch", self.tx(("alice",)))
        self.reject("auth-count-mismatch", self.tx(("alice", "bob", "carol")))

    def test_key_indexes_must_be_strictly_ascending(self) -> None:
        good = self.tx(("alice", "bob"))
        w = good.witnesses[0]
        swapped = with_witness(good, 0, replace(w, auths=(w.auths[1], w.auths[0])))
        self.reject("auth-key-index-not-ascending", swapped)
        doubled = with_witness(good, 0, replace(w, auths=(w.auths[0], w.auths[0])))
        self.reject("auth-key-index-not-ascending", doubled)

    def test_auth_key_index_selects_the_key(self) -> None:
        good = self.tx(("alice", "bob"))
        w = good.witnesses[0]
        first, second = w.auths
        wrong = replace(second, key_index=2 if second.key_index != 2 else 1)
        if wrong.key_index > first.key_index:
            self.reject("auth-key-id-mismatch", with_witness(good, 0, replace(w, auths=(first, wrong))))
        else:
            self.reject("auth-key-index-not-ascending", with_witness(good, 0, replace(w, auths=(first, wrong))))


class Htlc(RefTestCase):
    """Section 4 HTLC template: claim = recipient + hashlock, refund = owner + after_height."""

    def setUp(self) -> None:
        self.secret = synth_hash("htlc/secret")
        self.policy = make_policy(
            [
                Branch(k=1, key_ids=(synth_key_id("bob"),), hashlock=hashlib.sha256(self.secret).digest()),
                Branch(k=1, key_ids=(synth_key_id("alice"),), after_height=150),
            ]
        )
        self.assertIsNotNone(self.policy.branches[0].hashlock)
        self.op = outpoint("htlc")
        self.utxo = utxo_of((self.op, PayOut(1000, self.policy.commitment()), 90))

    def tx(self, spend: Spend) -> Tx:
        return spend_tx(self.utxo, [self.op], [PayOut(900, DEST)], [spend])

    def reject(self, code: str, tx: Tx, height: int = 100) -> None:
        self.assertRejects(code, validate_tx, tx, self.utxo, {}, ctx(height=height), exc=ValidationError)

    def test_claim_with_preimage(self) -> None:
        validate_tx(self.tx(Spend(self.policy, 0, ("bob",), preimage=self.secret)), self.utxo, {}, ctx())

    def test_claim_without_or_with_wrong_preimage(self) -> None:
        self.reject("preimage-missing", self.tx(Spend(self.policy, 0, ("bob",))))
        self.reject("preimage-mismatch", self.tx(Spend(self.policy, 0, ("bob",), preimage=bytes(32))))

    def test_preimage_is_not_signed(self) -> None:
        """Section 6.3: the hash-lock preimage is not part of the signed message."""
        with_secret = self.tx(Spend(self.policy, 0, ("bob",), preimage=self.secret))
        without = self.tx(Spend(self.policy, 0, ("bob",)))
        self.assertEqual(with_secret.witnesses[0].auths, without.witnesses[0].auths)

    def test_refund_only_from_after_height(self) -> None:
        refund = self.tx(Spend(self.policy, 1, ("alice",)))
        self.reject("after-height-not-reached", refund, height=149)
        validate_tx(refund, self.utxo, {}, ctx(height=150))

    def test_refund_branch_takes_no_preimage(self) -> None:
        refund = self.tx(Spend(self.policy, 1, ("alice",), preimage=self.secret))
        self.reject("preimage-unexpected", refund, height=150)

    def test_branch_is_signed(self) -> None:
        """A signature made for one branch does not authorize another branch."""
        both = make_policy(
            [Branch(k=1, key_ids=(synth_key_id("alice"),)), Branch(k=1, key_ids=(synth_key_id("alice"),), older=1)]
        )
        utxo = utxo_of((self.op, PayOut(1000, both.commitment()), 90))
        tx = spend_tx(utxo, [self.op], [PayOut(900, DEST)], [Spend(both, 0, ("alice",))])
        validate_tx(tx, utxo, {}, ctx())
        moved = with_witness(tx, 0, replace(tx.witnesses[0], branch=1))
        self.assertRejects("auth-invalid", validate_tx, moved, utxo, {}, ctx(), exc=ValidationError)


class TimeLocks(RefTestCase):
    def check(self, branch: Branch, created: int, height: int, mtp: int, code: str = None) -> None:
        policy = make_policy([branch])
        op = outpoint("timelock")
        utxo = utxo_of((op, PayOut(1000, policy.commitment()), created))
        tx = spend_tx(utxo, [op], [PayOut(900, DEST)], [Spend(policy, 0, ("alice",))])
        if code is None:
            validate_tx(tx, utxo, {}, ctx(height=height, mtp=mtp))
        else:
            self.assertRejects(code, validate_tx, tx, utxo, {}, ctx(height=height, mtp=mtp), exc=ValidationError)

    def test_after_time_compares_parent_mtp(self) -> None:
        b = Branch(k=1, key_ids=(synth_key_id("alice"),), after_time=5000)
        self.check(b, created=1, height=100, mtp=4999, code="after-time-not-reached")
        self.check(b, created=1, height=100, mtp=5000)

    def test_older_counts_from_creation_height(self) -> None:
        b = Branch(k=1, key_ids=(synth_key_id("alice"),), older=10)
        self.check(b, created=95, height=104, mtp=0, code="older-not-reached")
        self.check(b, created=95, height=105, mtp=0)

    def test_inheritance_template(self) -> None:
        policy = make_policy(
            [Branch(k=1, key_ids=(synth_key_id("alice"),)), Branch(k=1, key_ids=(synth_key_id("bob"),), older=50)]
        )
        op = outpoint("inheritance")
        utxo = utxo_of((op, PayOut(1000, policy.commitment()), 60))
        owner_tx = spend_tx(utxo, [op], [PayOut(900, DEST)], [Spend(policy, 0, ("alice",))])
        validate_tx(owner_tx, utxo, {}, ctx(height=61))
        heir_tx = spend_tx(utxo, [op], [PayOut(900, DEST)], [Spend(policy, 1, ("bob",))])
        self.assertRejects("older-not-reached", validate_tx, heir_tx, utxo, {}, ctx(height=109), exc=ValidationError)
        validate_tx(heir_tx, utxo, {}, ctx(height=110))


class MultipleInputs(RefTestCase):
    def setUp(self) -> None:
        self.ops = [outpoint("a"), outpoint("b"), outpoint("c")]
        self.utxo = utxo_of(
            (self.ops[0], PayOut(100, ALICE.commitment()), 1),
            (self.ops[1], PayOut(200, BOB.commitment()), 2),
            (self.ops[2], NameCommitOut(300, CAROL.commitment(), bytes(32)), 3),
        )
        self.spends = [Spend(ALICE, 0, ("alice",)), Spend(BOB, 0, ("bob",)), Spend(CAROL, 0, ("carol",))]

    def test_three_inputs(self) -> None:
        tx = spend_tx(self.utxo, self.ops, [PayOut(550, DEST)], self.spends)
        result = validate_tx(tx, self.utxo, {}, ctx())
        self.assertEqual(result.fee, 50)
        self.assertEqual(len(result.utxo), 1)

    def test_witnesses_cannot_be_swapped(self) -> None:
        tx = spend_tx(self.utxo, self.ops, [PayOut(550, DEST)], self.spends)
        swapped = replace(tx, witnesses=(tx.witnesses[1], tx.witnesses[0], tx.witnesses[2]))
        self.assertRejects("policy-commitment-mismatch", validate_tx, swapped, self.utxo, {}, ctx(), exc=ValidationError)

    def test_anyonecanpay_allows_adding_inputs(self) -> None:
        outputs = [PayOut(250, DEST)]
        solo = spend_tx(self.utxo, self.ops[:1], outputs, [Spend(ALICE, 0, ("alice",), sighash_flag=0x81)])
        both = spend_tx(
            self.utxo,
            self.ops[:2],
            outputs,
            [Spend(ALICE, 0, ("alice",), sighash_flag=0x81), Spend(BOB, 0, ("bob",))],
        )
        # Alice's ALL|ANYONECANPAY authorization is the same with or without Bob's input.
        self.assertEqual(solo.witnesses[0], both.witnesses[0])
        self.assertEqual(validate_tx(both, self.utxo, {}, ctx()).fee, 50)
        # Without ANYONECANPAY the same move invalidates Alice's signature.
        solo_all = spend_tx(self.utxo, self.ops[:1], outputs, [Spend(ALICE, 0, ("alice",))])
        grafted = replace(both, witnesses=(solo_all.witnesses[0], both.witnesses[1]))
        self.assertRejects("auth-invalid", validate_tx, grafted, self.utxo, {}, ctx(), exc=ValidationError)

    def test_in_block_chaining(self) -> None:
        mid = single_owner_policy("carol").commitment()
        tx1 = spend_tx(self.utxo, self.ops[:1], [PayOut(90, mid)], [Spend(ALICE, 0, ("alice",))])
        utxo_after = validate_tx(tx1, self.utxo, {}, ctx()).utxo
        op1 = (tx1.txid(), 0)
        tx2 = spend_tx(utxo_after, [op1], [PayOut(80, DEST)], [Spend(CAROL, 0, ("carol",))])
        utxo, names, fees = apply_transactions([tx1, tx2], self.utxo, {}, ctx())
        self.assertEqual(fees, [10, 10])
        self.assertIn((tx2.txid(), 0), utxo)
        self.assertNotIn(op1, utxo)
        self.assertEqual(names, {})
        # Order matters: a transaction cannot spend an output of a later transaction.
        self.assertRejects("input-missing", apply_transactions, [tx2, tx1], self.utxo, {}, ctx(), exc=ValidationError)


class AtomicSale(RefTestCase):
    """Section 9.5: seller signs SINGLE|ANYONECANPAY, buyer completes the transaction."""

    def test_sale(self) -> None:
        name = b"alice"
        record_op = outpoint("name-record")
        buyer_op = outpoint("buyer-coin")
        utxo = utxo_of(
            (record_op, NameOut(10, ALICE.commitment(), 0, name, synth_hash("old-target"), bytes(32)), 10),
            (buyer_op, PayOut(5000, BOB.commitment()), 20),
        )
        names = {name: NameRecord(outpoint=record_op, expiry=70, registered=10)}
        pay_seller = PayOut(4000, ALICE.commitment())
        new_name = NameOut(10, BOB.commitment(), 1, name, synth_hash("new-target"))
        change = PayOut(900, BOB.commitment())

        # The seller can sign with only their own input and output present.
        offer = spend_tx(utxo, [record_op], [pay_seller], [Spend(ALICE, 0, ("alice",), sighash_flag=0x83)])
        full = spend_tx(
            utxo,
            [record_op, buyer_op],
            [pay_seller, new_name, change],
            [Spend(ALICE, 0, ("alice",), sighash_flag=0x83), Spend(BOB, 0, ("bob",))],
        )
        self.assertEqual(offer.witnesses[0], full.witnesses[0])

        result = validate_tx(full, utxo, names, ctx(height=30))
        self.assertEqual(result.fee, 100)
        self.assertEqual(result.names[name], NameRecord(outpoint=(full.txid(), 1), expiry=70, registered=10))

        # The seller's offer alone is not a valid transaction: it spends a live record without a NAME output.
        self.assertRejects(
            "name-record-spent-without-name-output", validate_tx, offer, utxo, names, ctx(height=30), exc=ValidationError
        )
        # The buyer cannot lower the seller's payment.
        cheated = replace(full, outputs=(PayOut(1, ALICE.commitment()), new_name, change))
        self.assertRejects("auth-invalid", validate_tx, cheated, utxo, names, ctx(height=30), exc=ValidationError)
