"""Deterministic synthetic test material (TEST ONLY).

Nothing here is consensus. These helpers produce reproducible opaque bytes for
keys, hashes and "signatures" so that tests and vector files do not depend on
a post-quantum library, the clock or the operating system's randomness.

    synth(label, n) = SHAKE256( "qbqref/synthetic/v1/" || label )[:n]

Synthetic key bundles are NOT valid ML-DSA / SLH-DSA public keys and synthetic
signatures do NOT verify under the real PQ-DUAL-v1 scheme.
"""

from __future__ import annotations

import hashlib
from dataclasses import dataclass
from typing import List, Optional, Sequence, Tuple, TypeVar

_T = TypeVar("_T")

from .keys import KEY_BUNDLE_LEN, ML_PK_LEN, ML_SIG_LEN, PROFILE_PQ_DUAL_V1, SLH_PK_LEN, SLH_SIG_LEN, key_id
from .policy import Branch, Policy, make_policy
from .sighash import auth_message, sighash_message
from .tx import SIGHASH_ALL, Auth, Tx, TxIn, TxOut, Witness
from .validate import stub_sign_test_only

SYNTH_PREFIX = b"qbqref/synthetic/v1/"


def synth(label: str, n: int) -> bytes:
    """``SHAKE256("qbqref/synthetic/v1/" || label)[:n]``."""
    return hashlib.shake_256(SYNTH_PREFIX + label.encode("utf-8")).digest(n)


def synth_hash(label: str) -> bytes:
    """A synthetic 32-byte value."""
    return synth(label, 32)


class DetRng:
    """A small deterministic generator for test data, independent of the ``random`` module.

    Draw ``i`` is ``SHAKE256("qbqref/synthetic/v1/rng/" || label || "/" || decimal(i))``.
    The output depends only on the label and the order of calls, not on the
    Python version. Not for cryptographic use.
    """

    def __init__(self, label: str) -> None:
        self._label = label
        self._counter = 0

    def bytes(self, n: int) -> bytes:
        """``n`` pseudo-random bytes."""
        out = synth(f"rng/{self._label}/{self._counter}", n)
        self._counter += 1
        return out

    def randint(self, lo: int, hi: int) -> int:
        """An integer in ``lo..hi`` inclusive (modulo reduction of a wide draw; bias is negligible)."""
        span = hi - lo + 1
        if span <= 0:
            raise ValueError("empty range")
        width = (span.bit_length() + 7) // 8 + 8
        return lo + int.from_bytes(self.bytes(width), "big") % span

    def choice(self, seq: Sequence[_T]) -> _T:
        """One element of ``seq``."""
        return seq[self.randint(0, len(seq) - 1)]


def synth_bundle(label: str) -> bytes:
    """A synthetic 2657-byte key bundle: ``0x01 || synth(label/ml_pk) || synth(label/slh_pk)``."""
    out = bytes([PROFILE_PQ_DUAL_V1]) + synth(label + "/ml_pk", ML_PK_LEN) + synth(label + "/slh_pk", SLH_PK_LEN)
    assert len(out) == KEY_BUNDLE_LEN
    return out


def synth_key_id(label: str) -> bytes:
    """Key id (section 3.1) of ``synth_bundle(label)``."""
    return key_id(synth_bundle(label))


def synth_auth(label: str, key_index: int, sighash_flag: int, bundle_label: str) -> Auth:
    """An Auth with opaque synthetic signature bytes (they do not verify under any scheme)."""
    return Auth(
        key_index=key_index,
        sighash_flag=sighash_flag,
        key_bundle=synth_bundle(bundle_label),
        ml_sig=synth(label + "/ml_sig", ML_SIG_LEN),
        slh_sig=synth(label + "/slh_sig", SLH_SIG_LEN),
    )


def single_owner_policy(bundle_label: str) -> Policy:
    """The "single owner" template of section 4: one branch, 1-of-1."""
    return make_policy([Branch(k=1, key_ids=(synth_key_id(bundle_label),))])


@dataclass(frozen=True)
class Spend:
    """How one input is authorized in ``build_stub_signed_tx``.

    ``signers`` are bundle labels; each must be a key of the selected branch.
    """

    policy: Policy
    branch: int
    signers: Tuple[str, ...]
    sighash_flag: int = SIGHASH_ALL
    preimage: Optional[bytes] = None


def placeholder_witness() -> Witness:
    """An empty witness used where only the ``Base`` of a transaction matters."""
    return Witness(policy=b"", branch=0, preimage=None, auths=())


def base_only_tx(inputs: Sequence[TxIn], outputs: Sequence[TxOut]) -> Tx:
    """A transaction whose witnesses are placeholders (for txid, sighash and name-rule work)."""
    return Tx(inputs=tuple(inputs), outputs=tuple(outputs), witnesses=tuple(placeholder_witness() for _ in inputs))


def build_stub_signed_tx(
    domain_hash: bytes,
    inputs: Sequence[TxIn],
    outputs: Sequence[TxOut],
    spent: Sequence[TxOut],
    spends: Sequence[Spend],
) -> Tx:
    """Build a transaction whose Auths carry the TEST-ONLY stub signatures.

    The result passes ``validate.stub_verify_auth_test_only``; it would not
    pass real PQ-DUAL-v1 verification.
    """
    skeleton = base_only_tx(inputs, outputs)
    witnesses: List[Witness] = []
    for i, sp in enumerate(spends):
        branch = sp.policy.branches[sp.branch]
        auths: List[Auth] = []
        m = sighash_message(domain_hash, skeleton, spent, i, sp.sighash_flag, sp.branch)
        indexed = sorted((branch.key_ids.index(synth_key_id(label)), label) for label in sp.signers)
        for key_index, label in indexed:
            bundle = synth_bundle(label)
            ml_sig, slh_sig = stub_sign_test_only(bundle, auth_message(m, key_id(bundle)))
            auths.append(
                Auth(key_index=key_index, sighash_flag=sp.sighash_flag, key_bundle=bundle, ml_sig=ml_sig, slh_sig=slh_sig)
            )
        witnesses.append(
            Witness(policy=sp.policy.encode(), branch=sp.branch, preimage=sp.preimage, auths=tuple(auths))
        )
    return Tx(inputs=tuple(inputs), outputs=tuple(outputs), witnesses=tuple(witnesses))
