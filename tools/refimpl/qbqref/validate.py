"""Transaction-level validation (sections 5.1 and 5.2, with section 9) against
an in-memory UTXO map.

Signature verification is delegated to a ``verify_auth`` callback:

    verify_auth(key_bundle, A, ml_sig, slh_sig) -> bool

which must implement ``ValidAuth`` of section 3.2 (ML-DSA-87 AND
SLH-DSA-SHAKE-256s over the 32-byte message ``A`` of section 6.3). No
post-quantum library is available to this package, so the default callback is
``stub_verify_auth_test_only``.

TEST ONLY: the stub is NOT a signature scheme. Its "signatures" are a public
deterministic function of the key bundle and the message, so anyone can
produce them. It exists so that the structural rules around signatures (which
message is signed, by which key, under which flag) can be exercised. Never
use it to accept real transactions.

Written from the specification text only.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass
from typing import Callable, Dict, List, Mapping, Sequence, Tuple

from .codec import U64_MAX
from .errors import DecodeError, SpecError, ValidationError
from .keys import CTX_ML, CTX_SLH, KEY_BUNDLE_LEN, ML_SIG_LEN, PROFILE_PQ_DUAL_V1, SLH_SIG_LEN, key_id
from .names import NameRecord, SpentInput, apply_name_rules, name_fee
from .params import MAX_TX_BYTES, NetworkParams
from .policy import branch_conditions_error, commitment as policy_commitment, decode_policy
from .rewards import Payout, payout_txid
from .sighash import auth_message, sighash_message
from .tx import VALID_SIGHASH_FLAGS, DataOut, Outpoint, PayOut, Tx, TxOut, output_commitment, output_value

VerifyAuth = Callable[[bytes, bytes, bytes, bytes], bool]


def stub_sign_test_only(key_bundle: bytes, message_a: bytes) -> Tuple[bytes, bytes]:
    """TEST ONLY. Deterministic stand-in for ``(ml_sig, slh_sig)`` of section 3.2.

    ``ml_sig  = SHAKE256("qbqref/test-only/sig" || ctx_ml  || KeyBundle || A)[:4627]``
    ``slh_sig = SHAKE256("qbqref/test-only/sig" || ctx_slh || KeyBundle || A)[:29792]``

    This is not a signature: it needs no secret key.
    """
    ml = hashlib.shake_256(b"qbqref/test-only/sig" + CTX_ML + bytes(key_bundle) + bytes(message_a)).digest(ML_SIG_LEN)
    slh = hashlib.shake_256(b"qbqref/test-only/sig" + CTX_SLH + bytes(key_bundle) + bytes(message_a)).digest(SLH_SIG_LEN)
    return ml, slh


def stub_verify_auth_test_only(key_bundle: bytes, message_a: bytes, ml_sig: bytes, slh_sig: bytes) -> bool:
    """TEST ONLY default ``verify_auth``: accepts exactly the output of ``stub_sign_test_only``.

    Mirrors the shape of ``ValidAuth`` (section 3.2): both components must
    hold; there is no path in which one component is sufficient.
    """
    if len(key_bundle) != KEY_BUNDLE_LEN or key_bundle[0] != PROFILE_PQ_DUAL_V1:
        return False
    if len(message_a) != 32:
        return False
    ml, slh = stub_sign_test_only(key_bundle, message_a)
    ml_ok = bytes(ml_sig) == ml
    slh_ok = bytes(slh_sig) == slh
    return ml_ok and slh_ok


@dataclass(frozen=True)
class UtxoEntry:
    """An unspent output: the output, the height ``c`` it was created at and the reward flag (section 10.1)."""

    output: TxOut
    height: int
    is_reward: bool = False


@dataclass(frozen=True)
class BlockContext:
    """What a transaction needs to know about the block that contains it.

    ``height`` is ``h``, ``mtp`` is the parent median-time-past (section 8.2),
    ``domain`` is DOMAIN of section 2.
    """

    height: int
    mtp: int
    params: NetworkParams
    domain: bytes


@dataclass(frozen=True)
class TxResult:
    """Outcome of a valid transaction: its fee and the states after it."""

    fee: int
    utxo: Dict[Outpoint, UtxoEntry]
    names: Dict[bytes, NameRecord]


Utxo = Mapping[Outpoint, UtxoEntry]


def lookup_inputs(tx: Tx, utxo: Utxo) -> List[UtxoEntry]:
    """Section 5.1 rule 1: every spent output exists and is unspent.

    ``utxo`` must already include outputs created by earlier transactions of
    the same block. DATA outputs are never in the UTXO set (section 5).
    """
    entries: List[UtxoEntry] = []
    for i, txin in enumerate(tx.inputs):
        entry = utxo.get(txin.outpoint)
        if entry is None or isinstance(entry.output, DataOut):
            raise ValidationError("input-missing", f"input {i}")
        entries.append(entry)
    return entries


def check_maturity(entries: Sequence[UtxoEntry], ctx: BlockContext) -> None:
    """Section 5.1 rule 2: a reward output is spendable from ``c + maturity``."""
    for i, entry in enumerate(entries):
        if entry.is_reward and not ctx.height >= entry.height + ctx.params.maturity:
            raise ValidationError("reward-immature", f"input {i}")


def validate_witness(
    tx: Tx,
    input_index: int,
    entries: Sequence[UtxoEntry],
    ctx: BlockContext,
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
) -> None:
    """Section 5.1 rules 3 to 8 for one input."""
    entry = entries[input_index]
    w = tx.witnesses[input_index]
    spent_commitment = output_commitment(entry.output)

    # Rule 3: the policy hashes to the spent commitment and decodes canonically.
    if policy_commitment(w.policy) != spent_commitment:
        raise ValidationError("policy-commitment-mismatch", f"input {input_index}")
    try:
        policy = decode_policy(w.policy)
    except DecodeError as exc:
        raise ValidationError("policy-not-canonical", exc.code) from exc

    # Rule 4: branch selection.
    if not w.branch < len(policy.branches):
        raise ValidationError("branch-out-of-range", f"branch {w.branch}")
    branch = policy.branches[w.branch]

    # Rules 5 and 6: preimage if and only if hashlock; time conditions.
    err = branch_conditions_error(
        branch,
        height=ctx.height,
        mtp=ctx.mtp,
        created_height=entry.height,
        preimage=w.preimage,
    )
    if err is not None:
        raise ValidationError(err, f"input {input_index}")

    # Rule 7: exactly k authorizations, key indexes strictly ascending and < n.
    if len(w.auths) != branch.k:
        raise ValidationError("auth-count-mismatch", f"n_auth = {len(w.auths)}, k = {branch.k}")
    indexes = [a.key_index for a in w.auths]
    if any(b <= a for a, b in zip(indexes, indexes[1:])):
        raise ValidationError("auth-key-index-not-ascending", str(indexes))
    if any(not i < branch.n for i in indexes):
        raise ValidationError("auth-key-index-out-of-range", str(indexes))

    # Rule 8: profile, key id, flag, and ValidAuth over the message A of section 6.3.
    spent_outputs = [e.output for e in entries]
    for a in w.auths:
        if len(a.key_bundle) != KEY_BUNDLE_LEN or a.key_bundle[0] != PROFILE_PQ_DUAL_V1:
            raise ValidationError("bad-key-profile", f"input {input_index}")
        kid = key_id(a.key_bundle)
        if kid != bytes(branch.key_ids[a.key_index]):
            raise ValidationError("auth-key-id-mismatch", f"key_index {a.key_index}")
        if a.sighash_flag not in VALID_SIGHASH_FLAGS:
            raise ValidationError("bad-sighash-flag", f"0x{a.sighash_flag:02x}")
        m = sighash_message(ctx.domain, tx, spent_outputs, input_index, a.sighash_flag, w.branch)
        message_a = auth_message(m, kid)
        if not verify_auth(bytes(a.key_bundle), message_a, bytes(a.ml_sig), bytes(a.slh_sig)):
            raise ValidationError("auth-invalid", f"input {input_index}, key_index {a.key_index}")


def check_value(tx: Tx, entries: Sequence[UtxoEntry]) -> int:
    """Section 5.2: ``fee = sum(inputs) - sum(outputs)`` must not underflow and ``fee >= name_fee(tx)``."""
    total_in = 0
    for entry in entries:
        total_in += output_value(entry.output)
        if total_in > U64_MAX:
            raise ValidationError("overflow", "sum of input values exceeds u64")
    total_out = sum(output_value(o) for o in tx.outputs)
    if total_out > total_in:
        raise ValidationError("value-underflow", f"inputs {total_in}, outputs {total_out}")
    fee = total_in - total_out
    required = name_fee(tx.outputs)
    if fee < required:
        raise ValidationError("fee-below-name-fee", f"fee {fee}, required {required}")
    return fee


def validate_tx(
    tx: Tx,
    utxo: Utxo,
    names: Mapping[bytes, NameRecord],
    ctx: BlockContext,
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
    check_witnesses: bool = True,
) -> TxResult:
    """Validate one transaction and return the fee and the next UTXO and name states.

    Applies, in this order: the context-free rules of section 5, section 5.1
    rule 1 and 2, section 5.1 rules 3 to 8 (skipped when ``check_witnesses`` is
    false, which is only for tests and vectors that isolate the other rules),
    section 9, section 5.2. The inputs ``utxo`` and ``names`` are not modified.
    """
    try:
        if check_witnesses:
            encoded_len = len(tx.encode())
        else:
            tx.encode_base()
            encoded_len = 0
    except SpecError as exc:
        raise ValidationError(exc.code, exc.detail) from exc
    if encoded_len > MAX_TX_BYTES:  # pragma: no cover - encode() already enforces this
        raise ValidationError("tx-too-large", str(encoded_len))

    entries = lookup_inputs(tx, utxo)
    check_maturity(entries, ctx)
    if check_witnesses:
        for i in range(len(tx.inputs)):
            validate_witness(tx, i, entries, ctx, verify_auth)

    txid = tx.txid()
    spent = [
        SpentInput(outpoint=txin.outpoint, output=entry.output, created_height=entry.height)
        for txin, entry in zip(tx.inputs, entries)
    ]
    new_names = apply_name_rules(names, txid, spent, tx.outputs, ctx.height, ctx.params)
    fee = check_value(tx, entries)

    new_utxo: Dict[Outpoint, UtxoEntry] = dict(utxo)
    for txin in tx.inputs:
        del new_utxo[txin.outpoint]
    for index, out in enumerate(tx.outputs):
        if isinstance(out, DataOut):
            continue  # never added to the UTXO set (section 5)
        new_utxo[(txid, index)] = UtxoEntry(output=out, height=ctx.height, is_reward=False)
    return TxResult(fee=fee, utxo=new_utxo, names=new_names)


def apply_transactions(
    txs: Sequence[Tx],
    utxo: Utxo,
    names: Mapping[bytes, NameRecord],
    ctx: BlockContext,
    verify_auth: VerifyAuth = stub_verify_auth_test_only,
    check_witnesses: bool = True,
) -> Tuple[Dict[Outpoint, UtxoEntry], Dict[bytes, NameRecord], List[int]]:
    """Section 8.5: apply a block's transactions in order; a later one may spend an earlier one's outputs."""
    cur_utxo: Dict[Outpoint, UtxoEntry] = dict(utxo)
    cur_names: Dict[bytes, NameRecord] = dict(names)
    fees: List[int] = []
    for tx in txs:
        result = validate_tx(tx, cur_utxo, cur_names, ctx, verify_auth, check_witnesses)
        cur_utxo, cur_names = result.utxo, result.names
        fees.append(result.fee)
    return cur_utxo, cur_names, fees


def apply_payouts(
    utxo: Utxo,
    parent_hash: bytes,
    height: int,
    payouts: Sequence[Payout],
) -> Dict[Outpoint, UtxoEntry]:
    """Section 10.1: add the reward outputs of the block at ``height`` with parent hash ``parent_hash``.

    Payout ``j`` creates ``PAY { value, commitment = owner }`` at outpoint
    ``(HP("Qubiqoin/payout/v1", p, u64(h)), j)``, flagged as a reward output
    created at ``height``.
    """
    new_utxo: Dict[Outpoint, UtxoEntry] = dict(utxo)
    txid = payout_txid(parent_hash, height)
    for j, p in enumerate(payouts):
        outpoint = (txid, j)
        if outpoint in new_utxo:  # pragma: no cover - would need a hash collision
            raise ValidationError("payout-outpoint-exists", "duplicate payout outpoint")
        new_utxo[outpoint] = UtxoEntry(output=PayOut(value=p.value, commitment=p.owner), height=height, is_reward=True)
    return new_utxo


def utxo_total(utxo: Utxo) -> int:
    """Sum of the values of all unspent outputs (section 10.2)."""
    return sum(output_value(e.output) for e in utxo.values())


__all__ = [
    "BlockContext",
    "TxResult",
    "UtxoEntry",
    "VerifyAuth",
    "apply_payouts",
    "apply_transactions",
    "check_maturity",
    "check_value",
    "lookup_inputs",
    "stub_sign_test_only",
    "stub_verify_auth_test_only",
    "utxo_total",
    "validate_tx",
    "validate_witness",
]
