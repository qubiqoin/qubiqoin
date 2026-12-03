"""QScript v1 policies (section 4).

    Policy = version u8 (= 1) || n_branches u8 || Branch[n_branches]

    Branch = flags u8 || k u8 || n u8 || key_id[n]
             || hashlock [32]      if flags bit 0
             || after_height u64   if flags bit 1
             || after_time u64     if flags bit 2
             || older u32          if flags bit 3

    commitment = H("Qubiqoin/policy/v1", Policy)

Written from the specification text only.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Optional, Tuple

from .codec import U32_MAX, U64_MAX, Reader, u8, u32, u64
from .errors import DecodeError, SpecError
from .hashes import H, sha256
from .params import MAX_BRANCHES, MAX_KEYS_PER_BRANCH, MAX_POLICY_BYTES

POLICY_VERSION = 1
TAG_POLICY = "Qubiqoin/policy/v1"

FLAG_HASHLOCK = 0x01
FLAG_AFTER_HEIGHT = 0x02
FLAG_AFTER_TIME = 0x04
FLAG_OLDER = 0x08
FLAG_RESERVED_MASK = 0xF0


@dataclass(frozen=True)
class Branch:
    """One branch of a policy (section 4). ``n`` is ``len(key_ids)``."""

    k: int
    key_ids: Tuple[bytes, ...]
    hashlock: Optional[bytes] = None
    after_height: Optional[int] = None
    after_time: Optional[int] = None
    older: Optional[int] = None

    @property
    def n(self) -> int:
        """Number of keys of the branch."""
        return len(self.key_ids)

    @property
    def flags(self) -> int:
        """The ``flags`` byte implied by the optional fields that are present."""
        f = 0
        if self.hashlock is not None:
            f |= FLAG_HASHLOCK
        if self.after_height is not None:
            f |= FLAG_AFTER_HEIGHT
        if self.after_time is not None:
            f |= FLAG_AFTER_TIME
        if self.older is not None:
            f |= FLAG_OLDER
        return f

    def encode_unchecked(self) -> bytes:
        """Serialize without enforcing the section 4 rules (used to build negative tests)."""
        out = bytearray()
        out += u8(self.flags) + u8(self.k) + u8(self.n)
        for kid in self.key_ids:
            out += bytes(kid)
        if self.hashlock is not None:
            out += bytes(self.hashlock)
        if self.after_height is not None:
            out += u64(self.after_height)
        if self.after_time is not None:
            out += u64(self.after_time)
        if self.older is not None:
            out += u32(self.older)
        return bytes(out)

    def check(self) -> None:
        """Enforce every per-branch rule of section 4."""
        n = self.n
        if n < 1 or n > MAX_KEYS_PER_BRANCH:
            raise SpecError("policy-n-out-of-range", f"n = {n}")
        if self.k < 1:
            raise SpecError("policy-k-zero", "every branch needs a signature threshold k >= 1")
        if self.k > n:
            raise SpecError("policy-k-exceeds-n", f"k = {self.k}, n = {n}")
        for kid in self.key_ids:
            if not isinstance(kid, (bytes, bytearray)) or len(kid) != 32:
                raise SpecError("bad-field", "key_id must be 32 bytes")
        for a, b in zip(self.key_ids, self.key_ids[1:]):
            if bytes(a) == bytes(b):
                raise SpecError("policy-keyids-duplicate", "key ids must be unique")
            if bytes(a) > bytes(b):
                raise SpecError("policy-keyids-not-ascending", "key ids must be strictly ascending")
        if self.hashlock is not None and len(self.hashlock) != 32:
            raise SpecError("bad-field", "hashlock must be 32 bytes")
        if self.after_height is not None:
            if self.after_height < 1:
                raise SpecError("policy-after-height-zero", "after_height must be >= 1 when present")
            if self.after_height > U64_MAX:
                raise SpecError("int-out-of-range", "after_height")
        if self.after_time is not None:
            if self.after_time < 1:
                raise SpecError("policy-after-time-zero", "after_time must be >= 1 when present")
            if self.after_time > U64_MAX:
                raise SpecError("int-out-of-range", "after_time")
        if self.older is not None:
            if self.older < 1:
                raise SpecError("policy-older-zero", "older must be >= 1 when present")
            if self.older > U32_MAX:
                raise SpecError("int-out-of-range", "older")

    def encode(self) -> bytes:
        """Canonical encoding of a valid branch."""
        self.check()
        return self.encode_unchecked()


@dataclass(frozen=True)
class Policy:
    """A QScript v1 policy (section 4)."""

    branches: Tuple[Branch, ...]
    version: int = POLICY_VERSION

    def encode_unchecked(self) -> bytes:
        """Serialize without enforcing the section 4 rules (used to build negative tests)."""
        out = bytearray(u8(self.version) + u8(len(self.branches)))
        for b in self.branches:
            out += b.encode_unchecked()
        return bytes(out)

    def check(self) -> None:
        """Enforce every rule of section 4."""
        if self.version != POLICY_VERSION:
            raise SpecError("policy-bad-version", f"version {self.version}")
        nb = len(self.branches)
        if nb < 1 or nb > MAX_BRANCHES:
            raise SpecError("policy-bad-branch-count", f"n_branches = {nb}")
        encoded = []
        for b in self.branches:
            b.check()
            encoded.append(b.encode_unchecked())
        for a, b in zip(encoded, encoded[1:]):
            if a == b:
                raise SpecError("policy-branches-duplicate", "branches must be unique")
            if a > b:
                raise SpecError("policy-branches-not-ascending", "branches must be strictly ascending by encoding")

    def encode(self) -> bytes:
        """The one valid encoding of this policy (sections 1 and 4)."""
        self.check()
        out = self.encode_unchecked()
        assert len(out) <= MAX_POLICY_BYTES
        return out

    def commitment(self) -> bytes:
        """Section 4: ``H("Qubiqoin/policy/v1", Policy)``."""
        return commitment(self.encode())


def make_policy(branches: Iterable[Branch]) -> Policy:
    """Build a canonical policy: key ids and branches are put in the required order.

    Duplicates are not removed; they make ``encode`` fail, as section 4 requires.
    """
    canon = [
        Branch(
            k=b.k,
            key_ids=tuple(sorted(bytes(x) for x in b.key_ids)),
            hashlock=b.hashlock,
            after_height=b.after_height,
            after_time=b.after_time,
            older=b.older,
        )
        for b in branches
    ]
    canon.sort(key=lambda b: b.encode_unchecked())
    return Policy(branches=tuple(canon))


def commitment(policy_bytes: bytes) -> bytes:
    """Section 4: commitment of an encoded policy. Hashes the bytes as given."""
    return H(TAG_POLICY, bytes(policy_bytes))


def decode_policy(data: bytes) -> Policy:
    """Strict decoder enforcing every rule of section 4 and section 1.

    Rejects: truncation, trailing bytes, version != 1, n_branches outside 1..8,
    reserved flag bits, n outside 1..16, k outside 1..n, key ids that are not
    strictly ascending, zero time locks, branches not strictly ascending.
    """
    data = bytes(data)
    r = Reader(data)
    version = r.u8()
    if version != POLICY_VERSION:
        raise DecodeError("policy-bad-version", f"version {version}")
    nb = r.u8()
    if nb < 1 or nb > MAX_BRANCHES:
        raise DecodeError("policy-bad-branch-count", f"n_branches = {nb}")
    branches = []
    prev_enc: Optional[bytes] = None
    for _ in range(nb):
        start = r.pos
        flags = r.u8()
        if flags & FLAG_RESERVED_MASK:
            raise DecodeError("policy-reserved-flags", f"flags 0x{flags:02x}")
        k = r.u8()
        n = r.u8()
        if n < 1 or n > MAX_KEYS_PER_BRANCH:
            raise DecodeError("policy-n-out-of-range", f"n = {n}")
        if k < 1:
            raise DecodeError("policy-k-zero", "k = 0")
        if k > n:
            raise DecodeError("policy-k-exceeds-n", f"k = {k}, n = {n}")
        key_ids = []
        for _ in range(n):
            kid = r.take(32)
            if key_ids:
                if kid == key_ids[-1]:
                    raise DecodeError("policy-keyids-duplicate", "key ids must be unique")
                if kid < key_ids[-1]:
                    raise DecodeError("policy-keyids-not-ascending", "key ids must be strictly ascending")
            key_ids.append(kid)
        hashlock = r.take(32) if flags & FLAG_HASHLOCK else None
        after_height = None
        if flags & FLAG_AFTER_HEIGHT:
            after_height = r.u64()
            if after_height < 1:
                raise DecodeError("policy-after-height-zero", "after_height = 0")
        after_time = None
        if flags & FLAG_AFTER_TIME:
            after_time = r.u64()
            if after_time < 1:
                raise DecodeError("policy-after-time-zero", "after_time = 0")
        older = None
        if flags & FLAG_OLDER:
            older = r.u32()
            if older < 1:
                raise DecodeError("policy-older-zero", "older = 0")
        enc = data[start : r.pos]
        if prev_enc is not None:
            if enc == prev_enc:
                raise DecodeError("policy-branches-duplicate", "branches must be unique")
            if enc < prev_enc:
                raise DecodeError("policy-branches-not-ascending", "branches must be strictly ascending by encoding")
        prev_enc = enc
        branches.append(
            Branch(
                k=k,
                key_ids=tuple(key_ids),
                hashlock=hashlock,
                after_height=after_height,
                after_time=after_time,
                older=older,
            )
        )
    r.finish()
    policy = Policy(branches=tuple(branches))
    # Section 1: exactly one valid encoding. Re-encoding must reproduce the input.
    try:
        again = policy.encode()
    except SpecError as exc:  # pragma: no cover - the checks above are meant to be complete
        raise DecodeError(exc.code, exc.detail) from exc
    if again != data:  # pragma: no cover - internal consistency guard
        raise DecodeError("non-canonical", "re-encoding differs from input")
    return policy


def branch_conditions_error(
    branch: Branch,
    *,
    height: int,
    mtp: int,
    created_height: int,
    preimage: Optional[bytes],
) -> Optional[str]:
    """Evaluate the non-signature conditions of a branch (table in section 4).

    ``height`` is the height ``h`` of the spending block, ``mtp`` the parent
    median-time-past (section 8.2) and ``created_height`` the height ``c`` at
    which the spent output was created. Returns ``None`` when the hashlock,
    after_height, after_time and older conditions all hold, otherwise the code
    of the first failing condition. The preimage must be present if and only
    if the branch has a hashlock (section 5.1 rule 5).
    """
    if branch.hashlock is not None:
        if preimage is None:
            return "preimage-missing"
        if len(preimage) != 32 or sha256(preimage) != bytes(branch.hashlock):
            return "preimage-mismatch"
    elif preimage is not None:
        return "preimage-unexpected"
    if branch.after_height is not None and not height >= branch.after_height:
        return "after-height-not-reached"
    if branch.after_time is not None and not mtp >= branch.after_time:
        return "after-time-not-reached"
    if branch.older is not None:
        due = created_height + branch.older
        # Section 4: if c + older overflows u64 the condition is not met.
        if due > U64_MAX or not height >= due:
            return "older-not-reached"
    return None


def threshold_met(branch: Branch, valid_key_indexes: Iterable[int]) -> bool:
    """Section 4 threshold: exactly ``k`` valid authorizations from distinct keys of the branch."""
    idx = list(valid_key_indexes)
    return len(idx) == branch.k and len(set(idx)) == len(idx) and all(0 <= i < branch.n for i in idx)
