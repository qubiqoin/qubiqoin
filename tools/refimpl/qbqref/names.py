"""Q-ID names (section 9): syntax, commit hash, fees and state transitions.

For every name the chain state holds at most one record
``{ outpoint, expiry, registered }``. A record is live at height ``h`` when
``h <= expiry + GRACE`` and active when ``h <= expiry``.

The state transition is a pure function over a small in-memory mapping.
Written from the specification text only.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Dict, List, Mapping, Sequence, Tuple

from .codec import U64_MAX
from .errors import SpecError, ValidationError
from .hashes import HP
from .namesyntax import display_name, is_valid_name, name_syntax_error
from .params import NAME_FEE_LEN3, NAME_FEE_LEN4, NAME_FEE_LEN5_PLUS, NetworkParams
from .tx import OP_REGISTER, OP_RENEW, OP_UPDATE, NameCommitOut, NameOut, Outpoint, TxOut

TAG_QID_COMMIT = "Qubiqoin/qid/commit/v1"

__all__ = [
    "NameRecord",
    "SpentInput",
    "apply_name_rules",
    "commit_hash",
    "display_name",
    "is_valid_name",
    "name_fee",
    "name_fee_for_length",
    "name_syntax_error",
]


def commit_hash(name: bytes, salt: bytes, owner: bytes, target: bytes, committer: bytes) -> bytes:
    """Section 9.3: ``HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)``.

    The pre-commitment of one registration. ``name``, ``salt``, ``owner`` and
    ``target`` are the name, the salt, the ``commitment`` and the ``target`` of
    the NAME output that will register the name. ``committer`` is the
    ``commitment`` of the NAME_COMMIT output that publishes this hash: the
    policy that controls that output.
    """
    for label, value in (("salt", salt), ("owner", owner), ("target", target), ("committer", committer)):
        if len(value) != 32:
            raise SpecError("bad-field", f"{label} must be 32 bytes")
    return HP(TAG_QID_COMMIT, bytes(name), bytes(salt), bytes(owner), bytes(target), bytes(committer))


def name_fee_for_length(name_len: int) -> int:
    """Section 9.4: 50 QBQ for length 3, 10 QBQ for length 4, 1 QBQ for length 5 or more."""
    if name_len == 3:
        return NAME_FEE_LEN3
    if name_len == 4:
        return NAME_FEE_LEN4
    return NAME_FEE_LEN5_PLUS


def name_fee(outputs: Sequence[TxOut]) -> int:
    """Section 9.4: ``name_fee(tx)``; 0 unless the tx has a NAME output with op 0 or 2.

    A valid transaction has at most one NAME output (section 9.2). For a
    transaction that breaks that rule this returns the largest applicable fee;
    such a transaction is invalid anyway.
    """
    fee = 0
    for out in outputs:
        if isinstance(out, NameOut) and out.op in (OP_REGISTER, OP_RENEW):
            fee = max(fee, name_fee_for_length(len(out.name)))
    return fee


@dataclass(frozen=True)
class NameRecord:
    """Section 9.2 record of one name."""

    outpoint: Outpoint
    expiry: int
    registered: int

    def is_live(self, height: int, grace: int) -> bool:
        """Live at ``h`` when ``h <= expiry + GRACE``."""
        return height <= self.expiry + grace

    def is_active(self, height: int) -> bool:
        """Active at ``h`` when ``h <= expiry``."""
        return height <= self.expiry


@dataclass(frozen=True)
class SpentInput:
    """One input of a transaction as the name rules see it."""

    outpoint: Outpoint
    output: TxOut
    created_height: int


def _checked_u64(value: int, what: str) -> int:
    if value > U64_MAX:
        raise ValidationError("overflow", what)
    return value


def apply_name_rules(
    state: Mapping[bytes, NameRecord],
    txid: bytes,
    spent: Sequence[SpentInput],
    outputs: Sequence[TxOut],
    height: int,
    params: NetworkParams,
) -> Dict[bytes, NameRecord]:
    """Apply the section 9 rules for one transaction in a block at ``height``.

    ``state`` maps name to record and is not modified; the new mapping is
    returned. Raises ``ValidationError`` when the transaction breaks a rule of
    sections 9.2 or 9.3. Fees (section 9.4) are checked with ``name_fee`` by
    the caller as part of section 5.2.
    """
    new_state: Dict[bytes, NameRecord] = dict(state)
    spent_outpoints = {s.outpoint for s in spent}

    # Section 9.2: at most one NAME output.
    name_outputs: List[Tuple[int, NameOut]] = [(i, o) for i, o in enumerate(outputs) if isinstance(o, NameOut)]
    if len(name_outputs) > 1:
        raise ValidationError("name-multiple-outputs", "a transaction contains at most one NAME output")

    # Section 9.2: at most one spent outpoint of a live record.
    live_spent = sorted(
        name
        for name, rec in state.items()
        if rec.outpoint in spent_outpoints and rec.is_live(height, params.grace)
    )
    if len(live_spent) > 1:
        raise ValidationError("name-multiple-records-spent", "a transaction spends at most one live record")

    if not name_outputs:
        # Section 9.3 "Spending a record": a live record cannot be spent without a NAME output.
        if live_spent:
            raise ValidationError("name-record-spent-without-name-output", repr(live_spent[0]))
        return new_state

    index, out = name_outputs[0]
    name = bytes(out.name)
    err = name_syntax_error(name)
    if err is not None:
        raise ValidationError(err, repr(name))
    record = state.get(name)

    if out.op == OP_REGISTER:
        if height < params.qid_open_height:
            raise ValidationError("register-before-open-height", f"h = {height}")
        if record is not None and record.is_live(height, params.grace):
            raise ValidationError("register-name-live", "the name has a live record")
        if live_spent:
            raise ValidationError("register-spends-live-record", repr(live_spent[0]))
        if out.salt is None:
            raise ValidationError("name-salt-mismatch", "REGISTER carries a salt")
        # A spent NAME_COMMIT output C matches when it committed to exactly
        # this registration under its own controlling commitment:
        # C.commit_hash == HP(tag, name, salt, commitment, target, C.commitment).
        ages = [
            height - s.created_height
            for s in spent
            if isinstance(s.output, NameCommitOut)
            and bytes(s.output.commit_hash)
            == commit_hash(name, out.salt, out.commitment, out.target, s.output.commitment)
        ]
        if not ages:
            raise ValidationError("register-no-matching-commit", "no input spends a matching NAME_COMMIT")
        if not any(params.commit_min <= a <= params.commit_max for a in ages):
            if all(a < params.commit_min for a in ages):
                raise ValidationError("register-commit-too-young", f"age {max(ages)}")
            if all(a > params.commit_max for a in ages):
                raise ValidationError("register-commit-too-old", f"age {min(ages)}")
            raise ValidationError("register-commit-age", "no matching commit within the age window")
        new_state[name] = NameRecord(
            outpoint=(bytes(txid), index),
            expiry=_checked_u64(height + params.period, "expiry"),
            registered=height,
        )
        return new_state

    if out.op not in (OP_UPDATE, OP_RENEW):
        raise ValidationError("name-bad-op", f"op {out.op}")

    # UPDATE and RENEW: the transaction must spend the outpoint of this name's record.
    if record is None or record.outpoint not in spent_outpoints:
        raise ValidationError("name-op-without-record", "op 1 or 2 without the matching spent record")
    # A spent live record of a different name would be left without its NAME output.
    if any(other != name for other in live_spent):
        raise ValidationError("name-record-spent-without-name-output", repr(live_spent[0]))

    if out.op == OP_UPDATE:
        if not record.is_active(height):
            raise ValidationError("update-record-not-active", f"h = {height}, expiry = {record.expiry}")
        new_state[name] = NameRecord(outpoint=(bytes(txid), index), expiry=record.expiry, registered=record.registered)
        return new_state

    # RENEW
    if not record.is_live(height, params.grace):
        raise ValidationError("renew-record-not-live", f"h = {height}, expiry = {record.expiry}")
    new_expiry = _checked_u64(max(record.expiry, height) + params.period, "new_expiry")
    if new_expiry - height > 2 * params.period:
        raise ValidationError("renew-exceeds-cap", f"new_expiry - h = {new_expiry - height}")
    new_state[name] = NameRecord(outpoint=(bytes(txid), index), expiry=new_expiry, registered=record.registered)
    return new_state
