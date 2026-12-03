"""Transactions (section 5).

    Tx      = Base || Witness[n_in]
    Base    = version u16 (= 1) || n_in u16 || TxIn[n_in] || n_out u16 || TxOut[n_out]
    TxIn    = prev_txid Hash32 || prev_index u32

    TxOut   = kind u8 || body
      kind 0  PAY          value u64 || commitment Hash32
      kind 1  DATA         len u8 (0..=80) || payload[len]
      kind 2  NAME_COMMIT  value u64 || commitment Hash32 || commit_hash Hash32
      kind 3  NAME         value u64 || commitment Hash32 || op u8 || name_len u8 || name[name_len]
                           || target Hash32 || salt [32] (only when op = 0)

    Witness = policy_len u16 || policy[policy_len] || branch u8
              || has_preimage u8 (0 or 1) || preimage [32] (only when has_preimage = 1)
              || n_auth u8 || Auth[n_auth]
    Auth    = key_index u8 || sighash_flag u8 || KeyBundle [2657] || ml_sig [4627] || slh_sig [29792]

    txid  = H("Qubiqoin/txid/v1",  Base)
    wtxid = H("Qubiqoin/wtxid/v1", Tx)

Written from the specification text only. Rules that need chain context
(policy commitment match, branch selection, threshold, time locks, signature
checks, fees, names) live in validate.py and names.py.

Decoder scope (section 1): this decoder rejects, while decoding, an undefined
``sighash_flag``, SINGLE with an input index ``>= n_out``, a key bundle
profile other than 0x01, a malformed name in a NAME output and value
overflow. The witness ``policy`` is opaque bytes here and is decoded
canonically during input validation (section 5.1 rule 3). ``n_auth``,
``branch`` and ``key_index`` are checked during input validation (section 5
and section 5.1 rules 4 and 7); see SPEC-QUESTIONS.md Q30.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import ClassVar, List, Optional, Sequence, Tuple, Union

from .codec import U32_MAX, Reader, u8, u16, u32, u64
from .errors import DecodeError, SpecError
from .hashes import H
from .keys import KEY_BUNDLE_LEN, ML_SIG_LEN, PROFILE_PQ_DUAL_V1, SLH_SIG_LEN
from .namesyntax import name_syntax_error
from .params import MAX_DATA_BYTES, MAX_POLICY_BYTES, MAX_SUPPLY, MAX_TX_BYTES, NAME_MAX_LEN, NAME_MIN_LEN

TX_VERSION = 1

KIND_PAY = 0
KIND_DATA = 1
KIND_NAME_COMMIT = 2
KIND_NAME = 3

OP_REGISTER = 0
OP_UPDATE = 1
OP_RENEW = 2

# Section 6.1
SIGHASH_ALL = 0x01
SIGHASH_NONE = 0x02
SIGHASH_SINGLE = 0x03
SIGHASH_ANYONECANPAY = 0x80
VALID_SIGHASH_FLAGS = (0x01, 0x02, 0x03, 0x81, 0x82, 0x83)

TAG_TXID = "Qubiqoin/txid/v1"
TAG_WTXID = "Qubiqoin/wtxid/v1"

TXIN_LEN = 36
AUTH_LEN = 2 + KEY_BUNDLE_LEN + ML_SIG_LEN + SLH_SIG_LEN  # 37078 (section 14)

Outpoint = Tuple[bytes, int]


def _hash32(value: object, what: str) -> bytes:
    if not isinstance(value, (bytes, bytearray)) or len(value) != 32:
        raise SpecError("bad-field", f"{what} must be 32 bytes")
    return bytes(value)


def _check_value(value: int) -> None:
    """Section 5: ``value <= MAX_SUPPLY`` for each output."""
    if not isinstance(value, int) or value < 0:
        raise SpecError("bad-field", "value must be a non-negative integer")
    if value > MAX_SUPPLY:
        raise SpecError("value-exceeds-max-supply", f"value {value}")


@dataclass(frozen=True)
class TxIn:
    """Section 5: ``prev_txid Hash32 || prev_index u32``."""

    prev_txid: bytes
    prev_index: int

    @property
    def outpoint(self) -> Outpoint:
        return (bytes(self.prev_txid), self.prev_index)

    def encode(self) -> bytes:
        return _hash32(self.prev_txid, "prev_txid") + u32(self.prev_index)


@dataclass(frozen=True)
class PayOut:
    """Kind 0 PAY: ``value u64 || commitment Hash32``."""

    value: int
    commitment: bytes
    kind: ClassVar[int] = KIND_PAY

    def check(self) -> None:
        _check_value(self.value)
        _hash32(self.commitment, "commitment")

    def encode_unchecked(self) -> bytes:
        return u8(self.kind) + u64(self.value) + bytes(self.commitment)

    def encode(self) -> bytes:
        self.check()
        return self.encode_unchecked()


@dataclass(frozen=True)
class DataOut:
    """Kind 1 DATA: ``len u8 (0..=80) || payload[len]``. Carries no value (section 5)."""

    payload: bytes
    kind: ClassVar[int] = KIND_DATA

    def check(self) -> None:
        if len(self.payload) > MAX_DATA_BYTES:
            raise SpecError("data-too-long", f"DATA payload is {len(self.payload)} bytes")

    def encode_unchecked(self) -> bytes:
        return u8(self.kind) + u8(len(self.payload)) + bytes(self.payload)

    def encode(self) -> bytes:
        self.check()
        return self.encode_unchecked()


@dataclass(frozen=True)
class NameCommitOut:
    """Kind 2 NAME_COMMIT: ``value u64 || commitment Hash32 || commit_hash Hash32``."""

    value: int
    commitment: bytes
    commit_hash: bytes
    kind: ClassVar[int] = KIND_NAME_COMMIT

    def check(self) -> None:
        _check_value(self.value)
        _hash32(self.commitment, "commitment")
        _hash32(self.commit_hash, "commit_hash")

    def encode_unchecked(self) -> bytes:
        return u8(self.kind) + u64(self.value) + bytes(self.commitment) + bytes(self.commit_hash)

    def encode(self) -> bytes:
        self.check()
        return self.encode_unchecked()


@dataclass(frozen=True)
class NameOut:
    """Kind 3 NAME: ``value || commitment || op || name_len || name || target || salt (op = 0 only)``."""

    value: int
    commitment: bytes
    op: int
    name: bytes
    target: bytes
    salt: Optional[bytes] = None
    kind: ClassVar[int] = KIND_NAME

    def check(self) -> None:
        _check_value(self.value)
        _hash32(self.commitment, "commitment")
        if self.op not in (OP_REGISTER, OP_UPDATE, OP_RENEW):
            raise SpecError("name-bad-op", f"op {self.op}")
        err = name_syntax_error(self.name)
        if err is not None:
            raise SpecError(err, repr(bytes(self.name)))
        _hash32(self.target, "target")
        if self.op == OP_REGISTER:
            if self.salt is None:
                raise SpecError("name-salt-mismatch", "REGISTER carries a salt")
            _hash32(self.salt, "salt")
        elif self.salt is not None:
            raise SpecError("name-salt-mismatch", "salt is present only when op = 0")

    def encode_unchecked(self) -> bytes:
        out = (
            u8(self.kind)
            + u64(self.value)
            + bytes(self.commitment)
            + u8(self.op)
            + u8(len(self.name))
            + bytes(self.name)
            + bytes(self.target)
        )
        if self.salt is not None:
            out += bytes(self.salt)
        return out

    def encode(self) -> bytes:
        self.check()
        return self.encode_unchecked()


TxOut = Union[PayOut, DataOut, NameCommitOut, NameOut]


def output_value(out: TxOut) -> int:
    """Value of an output; DATA outputs carry no value (section 5)."""
    return 0 if isinstance(out, DataOut) else out.value


def output_commitment(out: TxOut) -> Optional[bytes]:
    """The policy commitment that controls an output (kinds 0, 2, 3), or ``None`` for DATA."""
    return None if isinstance(out, DataOut) else bytes(out.commitment)


@dataclass(frozen=True)
class Auth:
    """Section 5: one participant authorization, exactly 37,078 bytes.

    ``key_bundle``, ``ml_sig`` and ``slh_sig`` are opaque byte strings.
    """

    key_index: int
    sighash_flag: int
    key_bundle: bytes
    ml_sig: bytes
    slh_sig: bytes

    def encode_unchecked(self) -> bytes:
        return u8(self.key_index) + u8(self.sighash_flag) + bytes(self.key_bundle) + bytes(self.ml_sig) + bytes(self.slh_sig)


@dataclass(frozen=True)
class Witness:
    """Section 5: the witness of one input. ``preimage`` is ``None`` when ``has_preimage = 0``."""

    policy: bytes
    branch: int
    preimage: Optional[bytes]
    auths: Tuple[Auth, ...]

    def encode_unchecked(self) -> bytes:
        out = bytearray(u16(len(self.policy)) + bytes(self.policy) + u8(self.branch))
        if self.preimage is None:
            out += u8(0)
        else:
            out += u8(1) + bytes(self.preimage)
        out += u8(len(self.auths))
        for a in self.auths:
            out += a.encode_unchecked()
        return bytes(out)


def check_base(version: int, inputs: Sequence[TxIn], outputs: Sequence[TxOut]) -> None:
    """Context-free rules of section 5 for the ``Base`` part."""
    if version != TX_VERSION:
        raise SpecError("tx-bad-version", f"version {version}")
    if len(inputs) < 1:
        raise SpecError("tx-no-inputs", "n_in >= 1")
    if len(inputs) > 0xFFFF:
        raise SpecError("int-out-of-range", "n_in")
    seen = set()
    for txin in inputs:
        _hash32(txin.prev_txid, "prev_txid")
        if not 0 <= txin.prev_index <= U32_MAX:
            raise SpecError("int-out-of-range", "prev_index")
        if txin.outpoint in seen:
            raise SpecError("tx-duplicate-input", "no two inputs reference the same outpoint")
        seen.add(txin.outpoint)
    if len(outputs) < 1:
        raise SpecError("tx-no-outputs", "n_out >= 1")
    if len(outputs) > 0xFFFF:
        raise SpecError("int-out-of-range", "n_out")
    total = 0
    for out in outputs:
        out.check()
        total += output_value(out)
        if total > MAX_SUPPLY:
            raise SpecError("output-sum-exceeds-max-supply", f"sum {total}")


def check_witness(w: Witness, input_index: int, n_out: int) -> None:
    """Context-free rules of sections 5 and 6.1 for the witness of input ``input_index``."""
    if len(w.policy) > MAX_POLICY_BYTES:
        raise SpecError("policy-too-long", f"policy_len = {len(w.policy)}")
    if not 0 <= w.branch <= 0xFF:
        raise SpecError("int-out-of-range", "branch")
    if w.preimage is not None and len(w.preimage) != 32:
        raise SpecError("bad-field", "preimage must be 32 bytes")
    if len(w.auths) > 0xFF:
        raise SpecError("int-out-of-range", "n_auth")
    for a in w.auths:
        if not 0 <= a.key_index <= 0xFF:
            raise SpecError("int-out-of-range", "key_index")
        if a.sighash_flag not in VALID_SIGHASH_FLAGS:
            raise SpecError("bad-sighash-flag", f"sighash_flag 0x{a.sighash_flag:02x}")
        if (a.sighash_flag & 0x7F) == SIGHASH_SINGLE and input_index >= n_out:
            raise SpecError("sighash-single-no-output", f"input {input_index}, n_out {n_out}")
        if len(a.key_bundle) != KEY_BUNDLE_LEN:
            raise SpecError("bad-field", "KeyBundle must be 2657 bytes")
        if a.key_bundle[0] != PROFILE_PQ_DUAL_V1:
            raise SpecError("bad-key-profile", f"profile 0x{a.key_bundle[0]:02x}")
        if len(a.ml_sig) != ML_SIG_LEN:
            raise SpecError("bad-field", "ml_sig must be 4627 bytes")
        if len(a.slh_sig) != SLH_SIG_LEN:
            raise SpecError("bad-field", "slh_sig must be 29792 bytes")


def encode_base_unchecked(version: int, inputs: Sequence[TxIn], outputs: Sequence[TxOut]) -> bytes:
    """Serialize a ``Base`` without enforcing rules (used to build negative tests)."""
    out = bytearray(u16(version) + u16(len(inputs)))
    for txin in inputs:
        out += txin.encode()
    out += u16(len(outputs))
    for o in outputs:
        out += o.encode_unchecked()
    return bytes(out)


@dataclass(frozen=True)
class Tx:
    """A transaction (section 5)."""

    inputs: Tuple[TxIn, ...]
    outputs: Tuple[TxOut, ...]
    witnesses: Tuple[Witness, ...]
    version: int = TX_VERSION

    def check(self) -> None:
        """Enforce every context-free rule of section 5 except the size limit."""
        check_base(self.version, self.inputs, self.outputs)
        if len(self.witnesses) != len(self.inputs):
            raise SpecError("witness-count-mismatch", "exactly one witness per input")
        for i, w in enumerate(self.witnesses):
            check_witness(w, i, len(self.outputs))

    def encode_base(self) -> bytes:
        """The ``Base`` encoding, the preimage of ``txid``."""
        check_base(self.version, self.inputs, self.outputs)
        return encode_base_unchecked(self.version, self.inputs, self.outputs)

    def encode_unchecked(self) -> bytes:
        """Serialize without enforcing rules (used to build negative tests)."""
        out = bytearray(encode_base_unchecked(self.version, self.inputs, self.outputs))
        for w in self.witnesses:
            out += w.encode_unchecked()
        return bytes(out)

    def encode(self) -> bytes:
        """The one valid encoding of this transaction, at most 1,048,576 bytes."""
        self.check()
        out = self.encode_unchecked()
        if len(out) > MAX_TX_BYTES:
            raise SpecError("tx-too-large", f"{len(out)} bytes")
        return out

    def txid(self) -> bytes:
        """Section 5: ``H("Qubiqoin/txid/v1", Base)``."""
        return H(TAG_TXID, self.encode_base())

    def wtxid(self) -> bytes:
        """Section 5: ``H("Qubiqoin/wtxid/v1", Tx)``."""
        return H(TAG_WTXID, self.encode())


def _read_txout(r: Reader) -> TxOut:
    kind = r.u8()
    if kind == KIND_PAY:
        value = r.u64()
        if value > MAX_SUPPLY:
            raise DecodeError("value-exceeds-max-supply", f"value {value}")
        return PayOut(value=value, commitment=r.take(32))
    if kind == KIND_DATA:
        n = r.u8()
        if n > MAX_DATA_BYTES:
            raise DecodeError("data-too-long", f"len = {n}")
        return DataOut(payload=r.take(n))
    if kind == KIND_NAME_COMMIT:
        value = r.u64()
        if value > MAX_SUPPLY:
            raise DecodeError("value-exceeds-max-supply", f"value {value}")
        commitment = r.take(32)
        return NameCommitOut(value=value, commitment=commitment, commit_hash=r.take(32))
    if kind == KIND_NAME:
        value = r.u64()
        if value > MAX_SUPPLY:
            raise DecodeError("value-exceeds-max-supply", f"value {value}")
        commitment = r.take(32)
        op = r.u8()
        if op not in (OP_REGISTER, OP_UPDATE, OP_RENEW):
            raise DecodeError("name-bad-op", f"op {op}")
        name_len = r.u8()
        if name_len < NAME_MIN_LEN:
            raise DecodeError("name-too-short", f"name_len = {name_len}")
        if name_len > NAME_MAX_LEN:
            raise DecodeError("name-too-long", f"name_len = {name_len}")
        name = r.take(name_len)
        err = name_syntax_error(name)
        if err is not None:
            raise DecodeError(err, repr(name))
        target = r.take(32)
        salt = r.take(32) if op == OP_REGISTER else None
        return NameOut(value=value, commitment=commitment, op=op, name=name, target=target, salt=salt)
    raise DecodeError("txout-unknown-kind", f"kind {kind}")


def _read_base(r: Reader) -> Tuple[int, List[TxIn], List[TxOut]]:
    version = r.u16()
    if version != TX_VERSION:
        raise DecodeError("tx-bad-version", f"version {version}")
    n_in = r.u16()
    if n_in < 1:
        raise DecodeError("tx-no-inputs", "n_in = 0")
    inputs: List[TxIn] = []
    seen = set()
    for _ in range(n_in):
        txin = TxIn(prev_txid=r.take(32), prev_index=r.u32())
        if txin.outpoint in seen:
            raise DecodeError("tx-duplicate-input", "no two inputs reference the same outpoint")
        seen.add(txin.outpoint)
        inputs.append(txin)
    n_out = r.u16()
    if n_out < 1:
        raise DecodeError("tx-no-outputs", "n_out = 0")
    outputs: List[TxOut] = []
    total = 0
    for _ in range(n_out):
        out = _read_txout(r)
        total += output_value(out)
        if total > MAX_SUPPLY:
            raise DecodeError("output-sum-exceeds-max-supply", f"sum {total}")
        outputs.append(out)
    return version, inputs, outputs


def _read_witness(r: Reader, input_index: int, n_out: int) -> Witness:
    policy_len = r.u16()
    if policy_len > MAX_POLICY_BYTES:
        raise DecodeError("policy-too-long", f"policy_len = {policy_len}")
    policy = r.take(policy_len)
    branch = r.u8()
    has_preimage = r.u8()
    if has_preimage > 1:
        raise DecodeError("bad-has-preimage", f"has_preimage = {has_preimage}")
    preimage = r.take(32) if has_preimage == 1 else None
    n_auth = r.u8()
    auths: List[Auth] = []
    for _ in range(n_auth):
        key_index = r.u8()
        flag = r.u8()
        if flag not in VALID_SIGHASH_FLAGS:
            raise DecodeError("bad-sighash-flag", f"sighash_flag 0x{flag:02x}")
        if (flag & 0x7F) == SIGHASH_SINGLE and input_index >= n_out:
            raise DecodeError("sighash-single-no-output", f"input {input_index}, n_out {n_out}")
        bundle = r.take(KEY_BUNDLE_LEN)
        if bundle[0] != PROFILE_PQ_DUAL_V1:
            raise DecodeError("bad-key-profile", f"profile 0x{bundle[0]:02x}")
        ml_sig = r.take(ML_SIG_LEN)
        slh_sig = r.take(SLH_SIG_LEN)
        auths.append(Auth(key_index=key_index, sighash_flag=flag, key_bundle=bundle, ml_sig=ml_sig, slh_sig=slh_sig))
    return Witness(policy=policy, branch=branch, preimage=preimage, auths=tuple(auths))


def _as_decode_error(exc: SpecError) -> DecodeError:
    return exc if isinstance(exc, DecodeError) else DecodeError(exc.code, exc.detail)


def decode_txout(data: bytes) -> TxOut:
    """Strictly decode one ``TxOut`` (section 5); trailing bytes are rejected."""
    r = Reader(data)
    out = _read_txout(r)
    r.finish()
    return out


def decode_base(data: bytes) -> Tuple[int, Tuple[TxIn, ...], Tuple[TxOut, ...]]:
    """Strictly decode a ``Base`` on its own (the preimage of ``txid``)."""
    r = Reader(data)
    version, inputs, outputs = _read_base(r)
    r.finish()
    return version, tuple(inputs), tuple(outputs)


def decode_tx(data: bytes) -> Tx:
    """Strict transaction decoder enforcing every context-free bound of section 5.

    Rejects: more than 1,048,576 bytes, truncation, trailing bytes, version
    other than 1, ``n_in = 0``, ``n_out = 0``, duplicate inputs, unknown output
    kinds, DATA longer than 80, unknown ``op``, malformed names, values above
    MAX_SUPPLY, an output sum above MAX_SUPPLY, ``policy_len > 4538``,
    ``has_preimage`` other than 0 or 1, invalid sighash flags, SINGLE with an
    input index ``>= n_out`` and key bundle profiles other than 0x01.
    """
    data = bytes(data)
    if len(data) > MAX_TX_BYTES:
        raise DecodeError("tx-too-large", f"{len(data)} bytes")
    r = Reader(data)
    version, inputs, outputs = _read_base(r)
    witnesses = [_read_witness(r, i, len(outputs)) for i in range(len(inputs))]
    r.finish()
    tx = Tx(inputs=tuple(inputs), outputs=tuple(outputs), witnesses=tuple(witnesses), version=version)
    # Section 1: exactly one valid encoding. Re-encoding must reproduce the input.
    try:
        again = tx.encode()
    except SpecError as exc:  # pragma: no cover - the checks above are meant to be complete
        raise _as_decode_error(exc) from exc
    if again != data:  # pragma: no cover - internal consistency guard
        raise DecodeError("non-canonical", "re-encoding differs from input")
    return tx
