"""Section 6 (signature hash) and DOMAIN (section 2)."""

from __future__ import annotations

from typing import List

from qbqref.errors import ValidationError
from qbqref.params import DEVNET, MAINNET
from qbqref.sighash import auth_message, domain, is_valid_flag, sighash_message, sighash_preimage
from qbqref.synthetic import base_only_tx
from qbqref.tx import DataOut, NameCommitOut, NameOut, PayOut, TxIn

from .util import RefTestCase, hand_h, hand_hp, le

GENESIS = bytes(range(32))
DOMAIN = domain(DEVNET.chain_id, GENESIS)

INPUTS = (
    TxIn(b"\xa0" * 32, 0),
    TxIn(b"\xa1" * 32, 5),
    TxIn(b"\xa2" * 32, 2**32 - 1),
)
OUTPUTS = (
    PayOut(10, b"\xb0" * 32),
    DataOut(b"memo"),
    NameOut(30, b"\xb2" * 32, 1, b"alice", b"\xb3" * 32),
)
SPENT = (
    PayOut(100, b"\xc0" * 32),
    NameCommitOut(200, b"\xc1" * 32, b"\xc2" * 32),
    NameOut(300, b"\xc3" * 32, 0, b"alice", b"\xc4" * 32, b"\xc5" * 32),
)
TX = base_only_tx(INPUTS, OUTPUTS)
FLAGS = (0x01, 0x02, 0x03, 0x81, 0x82, 0x83)


def hand_preimage(i: int, flag: int, branch: int) -> bytes:
    """P of section 6.2 assembled by hand from the layout in the specification."""
    acp = bool(flag & 0x80)
    base = flag & 0x7F
    txins = [t.prev_txid + le(t.prev_index, 4) for t in INPUTS]
    outs = [o.encode() for o in OUTPUTS]
    spent = [s.encode() for s in SPENT]
    p = DOMAIN + bytes([flag]) + le(1, 2)
    if not acp:
        p += hand_h("Qubiqoin/sighash/prevouts/v1", b"".join(txins))
        p += hand_h("Qubiqoin/sighash/spent/v1", b"".join(spent))
    if base == 1:
        p += hand_h("Qubiqoin/sighash/outputs/v1", le(len(outs), 2) + b"".join(outs))
    if base == 3:
        p += hand_h("Qubiqoin/sighash/output/v1", outs[i])
    if acp:
        p += txins[i] + hand_h("Qubiqoin/sighash/spent1/v1", spent[i])
    else:
        p += le(i, 4)
    p += SPENT[i].commitment + bytes([branch])
    return p


class DomainTests(RefTestCase):
    def test_domain_layout(self) -> None:
        self.assertEqual(DOMAIN, hand_hp("Qubiqoin/domain/v1", b"qubiqoin-devnet-1", GENESIS))

    def test_domain_binds_network_and_genesis(self) -> None:
        self.assertNotEqual(DOMAIN, domain(MAINNET.chain_id, GENESIS))
        self.assertNotEqual(DOMAIN, domain(DEVNET.chain_id, bytes(32)))


class Preimage(RefTestCase):
    def test_matches_hand_assembly_for_every_input_and_flag(self) -> None:
        for i in range(3):
            for flag in FLAGS:
                for branch in (0, 7):
                    with self.subTest(i=i, flag=flag, branch=branch):
                        p = sighash_preimage(DOMAIN, TX, SPENT, i, flag, branch)
                        self.assertEqual(p, hand_preimage(i, flag, branch))
                        self.assertEqual(
                            sighash_message(DOMAIN, TX, SPENT, i, flag, branch),
                            hand_h("Qubiqoin/sighash/v1", p),
                        )

    def test_preimage_lengths(self) -> None:
        # DOMAIN 32 + flag 1 + version 2 + ... + commitment 32 + branch 1
        fixed = 32 + 1 + 2 + 32 + 1
        expected = {
            0x01: fixed + 64 + 32 + 4,
            0x02: fixed + 64 + 4,
            0x03: fixed + 64 + 32 + 4,
            0x81: fixed + 32 + 36 + 32,
            0x82: fixed + 36 + 32,
            0x83: fixed + 32 + 36 + 32,
        }
        for flag, n in expected.items():
            self.assertEqual(len(sighash_preimage(DOMAIN, TX, SPENT, 0, flag, 0)), n)

    def test_all_messages_distinct(self) -> None:
        seen = set()
        for i in range(3):
            for flag in FLAGS:
                seen.add(sighash_message(DOMAIN, TX, SPENT, i, flag, 0))
        self.assertEqual(len(seen), 18)

    def test_witnesses_are_not_signed(self) -> None:
        from qbqref.tx import Tx, Witness

        other = Tx(inputs=INPUTS, outputs=OUTPUTS, witnesses=tuple(Witness(b"x", 9, b"\x01" * 32, ()) for _ in INPUTS))
        for flag in FLAGS:
            self.assertEqual(
                sighash_message(DOMAIN, TX, SPENT, 1, flag, 0),
                sighash_message(DOMAIN, other, SPENT, 1, flag, 0),
            )


class Commitments(RefTestCase):
    """What each flag does and does not commit to (section 6.1)."""

    def messages(self, inputs=INPUTS, outputs=OUTPUTS, spent=SPENT, i: int = 0, dom: bytes = DOMAIN, branch: int = 0) -> List[bytes]:
        tx = base_only_tx(inputs, outputs)
        return [sighash_message(dom, tx, spent, i, f, branch) for f in FLAGS]

    def changed(self, **kwargs) -> List[bool]:
        i = kwargs.get("i", 0)
        base = self.messages(i=i)
        return [a != b for a, b in zip(base, self.messages(**kwargs))]

    def test_changing_another_output(self) -> None:
        outputs = (OUTPUTS[0], DataOut(b"other"), OUTPUTS[2])
        # ALL and ALL|ACP commit to all outputs; SINGLE only to output 0; NONE to none.
        self.assertEqual(self.changed(outputs=outputs, i=0), [True, False, False, True, False, False])

    def test_changing_own_index_output(self) -> None:
        outputs = (PayOut(11, b"\xb0" * 32), OUTPUTS[1], OUTPUTS[2])
        self.assertEqual(self.changed(outputs=outputs, i=0), [True, False, True, True, False, True])
        self.assertEqual(self.changed(outputs=outputs, i=1), [True, False, False, True, False, False])

    def test_appending_an_output(self) -> None:
        outputs = OUTPUTS + (PayOut(1, b"\xdd" * 32),)
        self.assertEqual(self.changed(outputs=outputs, i=2), [True, False, False, True, False, False])

    def test_changing_another_input(self) -> None:
        inputs = (INPUTS[0], TxIn(b"\xee" * 32, 5), INPUTS[2])
        # Without ANYONECANPAY all inputs are committed; with it only this input.
        self.assertEqual(self.changed(inputs=inputs, i=0), [True, True, True, False, False, False])

    def test_changing_another_spent_output(self) -> None:
        spent = (SPENT[0], NameCommitOut(201, b"\xc1" * 32, b"\xc2" * 32), SPENT[2])
        self.assertEqual(self.changed(spent=spent, i=0), [True, True, True, False, False, False])

    def test_changing_own_spent_output_value(self) -> None:
        spent = (PayOut(101, b"\xc0" * 32), SPENT[1], SPENT[2])
        self.assertEqual(self.changed(spent=spent, i=0), [True] * 6)

    def test_changing_own_outpoint(self) -> None:
        inputs = (TxIn(b"\xa0" * 32, 1), INPUTS[1], INPUTS[2])
        self.assertEqual(self.changed(inputs=inputs, i=0), [True] * 6)

    def test_adding_an_input_keeps_anyonecanpay_messages(self) -> None:
        inputs = INPUTS + (TxIn(b"\xef" * 32, 0),)
        spent = SPENT + (PayOut(5, b"\xcf" * 32),)
        self.assertEqual(self.changed(inputs=inputs, spent=spent, i=1), [True, True, True, False, False, False])

    def test_input_position_is_committed_only_without_anyonecanpay(self) -> None:
        """Moving an input (with its output) to another index changes non-ACP messages only."""
        inputs = (INPUTS[1], INPUTS[0], INPUTS[2])
        spent = (SPENT[1], SPENT[0], SPENT[2])
        outputs = (OUTPUTS[1], OUTPUTS[0], OUTPUTS[2])
        before = self.messages(i=0)
        after = self.messages(inputs=inputs, spent=spent, outputs=outputs, i=1)
        changed = [a != b for a, b in zip(before, after)]
        # ALL|ACP changes because the output list order changed; NONE|ACP and SINGLE|ACP do not.
        self.assertEqual(changed, [True, True, True, True, False, False])

    def test_branch_and_domain_are_always_committed(self) -> None:
        self.assertEqual(self.changed(branch=1), [True] * 6)
        self.assertEqual(self.changed(dom=domain(DEVNET.chain_id, bytes(32))), [True] * 6)
        self.assertEqual(self.changed(dom=domain("qubiqoin-testnet-1", GENESIS)), [True] * 6)


class Rejections(RefTestCase):
    def test_flag_enum(self) -> None:
        for flag in range(256):
            self.assertEqual(is_valid_flag(flag), flag in FLAGS)
        for flag in (0x00, 0x04, 0x80, 0x84, 0x41, 0xC1, 0xFF):
            self.assertRejects("bad-sighash-flag", sighash_message, DOMAIN, TX, SPENT, 0, flag, 0, exc=ValidationError)

    def test_single_requires_matching_output(self) -> None:
        tx = base_only_tx(INPUTS, OUTPUTS[:2])
        for flag in (0x03, 0x83):
            sighash_message(DOMAIN, tx, SPENT, 1, flag, 0)
            self.assertRejects("sighash-single-no-output", sighash_message, DOMAIN, tx, SPENT, 2, flag, 0, exc=ValidationError)
        for flag in (0x01, 0x02, 0x81, 0x82):
            sighash_message(DOMAIN, tx, SPENT, 2, flag, 0)

    def test_data_output_cannot_be_spent(self) -> None:
        spent = (SPENT[0], DataOut(b"x"), SPENT[2])
        self.assertRejects("spent-data-output", sighash_message, DOMAIN, TX, spent, 0, 0x01, 0, exc=ValidationError)

    def test_reward_output_is_encoded_as_pay(self) -> None:
        """Section 6.2: a reward output is encoded as a PAY output."""
        owner = b"\x99" * 32
        spent = (PayOut(123, owner), SPENT[1], SPENT[2])
        p = sighash_preimage(DOMAIN, TX, spent, 0, 0x81, 0)
        self.assertIn(hand_h("Qubiqoin/sighash/spent1/v1", b"\x00" + le(123, 8) + owner), p)


class ComponentMessage(RefTestCase):
    def test_auth_message_layout(self) -> None:
        m = b"\x01" * 32
        key_id = b"\x02" * 32
        self.assertEqual(auth_message(m, key_id), hand_hp("Qubiqoin/auth/v1", m, key_id))

    def test_auth_message_binds_key(self) -> None:
        m = b"\x01" * 32
        self.assertNotEqual(auth_message(m, b"\x02" * 32), auth_message(m, b"\x03" * 32))
        self.assertRejects("bad-field", auth_message, m, b"\x02" * 31)
