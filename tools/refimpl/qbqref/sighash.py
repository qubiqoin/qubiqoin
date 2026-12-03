"""Signature hash (section 6) and DOMAIN (section 2).

    DOMAIN = HP("Qubiqoin/domain/v1", chain_id, genesis_hash)

    P =  DOMAIN
      || sighash_flag u8
      || version u16
      || if not ACP:      H("Qubiqoin/sighash/prevouts/v1", TxIn[0] || .. || TxIn[n_in-1])
                       || H("Qubiqoin/sighash/spent/v1",    spent[0] || .. || spent[n_in-1])
      || if base = ALL:    H("Qubiqoin/sighash/outputs/v1", u16(n_out) || TxOut[0] || .. || TxOut[n_out-1])
      || if base = SINGLE: H("Qubiqoin/sighash/output/v1",  TxOut[i])
      || if ACP:           TxIn[i] || H("Qubiqoin/sighash/spent1/v1", spent[i])
         else:             u32(i)
      || commitment of the spent output [32]
      || branch u8

    M = H("Qubiqoin/sighash/v1", P)
    A = HP("Qubiqoin/auth/v1", M, key_id)

Written from the specification text only. ``A`` is the 32-byte message that
both signature components sign (section 3.2); signing itself is out of scope.
"""

from __future__ import annotations

from typing import Sequence

from .codec import u8, u16, u32
from .errors import SpecError, ValidationError
from .hashes import H, HP
from .tx import (
    SIGHASH_ALL,
    SIGHASH_ANYONECANPAY,
    SIGHASH_NONE,
    SIGHASH_SINGLE,
    VALID_SIGHASH_FLAGS,
    DataOut,
    Tx,
    TxOut,
)

TAG_DOMAIN = "Qubiqoin/domain/v1"
TAG_PREVOUTS = "Qubiqoin/sighash/prevouts/v1"
TAG_SPENT = "Qubiqoin/sighash/spent/v1"
TAG_OUTPUTS = "Qubiqoin/sighash/outputs/v1"
TAG_OUTPUT = "Qubiqoin/sighash/output/v1"
TAG_SPENT1 = "Qubiqoin/sighash/spent1/v1"
TAG_SIGHASH = "Qubiqoin/sighash/v1"
TAG_AUTH = "Qubiqoin/auth/v1"

FLAG_NAMES = {
    0x01: "ALL",
    0x02: "NONE",
    0x03: "SINGLE",
    0x81: "ALL|ANYONECANPAY",
    0x82: "NONE|ANYONECANPAY",
    0x83: "SINGLE|ANYONECANPAY",
}

__all__ = [
    "FLAG_NAMES",
    "SIGHASH_ALL",
    "SIGHASH_ANYONECANPAY",
    "SIGHASH_NONE",
    "SIGHASH_SINGLE",
    "VALID_SIGHASH_FLAGS",
    "auth_message",
    "domain",
    "is_valid_flag",
    "sighash_message",
    "sighash_preimage",
]


def domain(chain_id: str, genesis_hash: bytes) -> bytes:
    """Section 2: ``DOMAIN = HP("Qubiqoin/domain/v1", chain_id, genesis_hash)``.

    ``chain_id`` is hashed as its ASCII bytes and ``genesis_hash`` is
    ``block_hash(genesis)`` (section 2).
    """
    if len(genesis_hash) != 32:
        raise SpecError("bad-field", "genesis_hash must be 32 bytes")
    return HP(TAG_DOMAIN, chain_id.encode("ascii"), bytes(genesis_hash))


def is_valid_flag(flag: int) -> bool:
    """Section 6.1: the six valid flag values."""
    return flag in VALID_SIGHASH_FLAGS


def sighash_preimage(
    domain_hash: bytes,
    tx: Tx,
    spent: Sequence[TxOut],
    input_index: int,
    sighash_flag: int,
    branch: int,
) -> bytes:
    """Build ``P`` of section 6.2 for input ``input_index``.

    ``spent[j]`` is the output that input ``j`` spends; a reward output is
    passed (and so encoded) as a PAY output (section 6.2). Only the ``Base``
    part of ``tx`` is used; witnesses are never hashed.
    """
    if len(domain_hash) != 32:
        raise SpecError("bad-field", "DOMAIN must be 32 bytes")
    if sighash_flag not in VALID_SIGHASH_FLAGS:
        raise ValidationError("bad-sighash-flag", f"sighash_flag 0x{sighash_flag:02x}")
    n_in = len(tx.inputs)
    n_out = len(tx.outputs)
    if len(spent) != n_in:
        raise SpecError("bad-field", "one spent output per input is required")
    if not 0 <= input_index < n_in:
        raise SpecError("bad-field", "input index out of range")
    for s in spent:
        if isinstance(s, DataOut):
            raise ValidationError("spent-data-output", "DATA outputs can never be spent (section 5)")
    acp = bool(sighash_flag & SIGHASH_ANYONECANPAY)
    base = sighash_flag & 0x7F
    if base == SIGHASH_SINGLE and input_index >= n_out:
        raise ValidationError("sighash-single-no-output", f"input {input_index}, n_out {n_out}")

    spent_enc = [s.encode() for s in spent]
    p = bytearray()
    p += domain_hash
    p += u8(sighash_flag)
    p += u16(tx.version)
    if not acp:
        p += H(TAG_PREVOUTS, b"".join(txin.encode() for txin in tx.inputs))
        p += H(TAG_SPENT, b"".join(spent_enc))
    if base == SIGHASH_ALL:
        p += H(TAG_OUTPUTS, u16(n_out) + b"".join(o.encode() for o in tx.outputs))
    if base == SIGHASH_SINGLE:
        p += H(TAG_OUTPUT, tx.outputs[input_index].encode())
    if acp:
        p += tx.inputs[input_index].encode()
        p += H(TAG_SPENT1, spent_enc[input_index])
    else:
        p += u32(input_index)
    p += bytes(spent[input_index].commitment)
    p += u8(branch)
    return bytes(p)


def sighash_message(
    domain_hash: bytes,
    tx: Tx,
    spent: Sequence[TxOut],
    input_index: int,
    sighash_flag: int,
    branch: int,
) -> bytes:
    """Section 6.2: ``M = H("Qubiqoin/sighash/v1", P)``."""
    return H(TAG_SIGHASH, sighash_preimage(domain_hash, tx, spent, input_index, sighash_flag, branch))


def auth_message(m: bytes, key_id: bytes) -> bytes:
    """Section 6.3: ``A = HP("Qubiqoin/auth/v1", M, key_id)``."""
    if len(m) != 32 or len(key_id) != 32:
        raise SpecError("bad-field", "M and key_id must be 32 bytes")
    return HP(TAG_AUTH, bytes(m), bytes(key_id))
