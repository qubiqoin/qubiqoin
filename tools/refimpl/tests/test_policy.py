"""Section 4: policy encoding, strict decoding, commitment, branch conditions."""

from __future__ import annotations

import hashlib
import random
from typing import List

from qbqref.errors import DecodeError
from qbqref.policy import (
    Branch,
    Policy,
    branch_conditions_error,
    commitment,
    decode_policy,
    make_policy,
    threshold_met,
)

from .util import RefTestCase, hand_h, kid, le


def random_policy(rng: random.Random) -> Policy:
    """A random valid policy."""
    branches: List[Branch] = []
    for _ in range(rng.randint(1, 8)):
        n = rng.randint(1, 16)
        keys = set()
        while len(keys) < n:
            keys.add(rng.randbytes(32))
        branches.append(
            Branch(
                k=rng.randint(1, n),
                key_ids=tuple(keys),
                hashlock=rng.randbytes(32) if rng.random() < 0.3 else None,
                after_height=rng.randint(1, 2**64 - 1) if rng.random() < 0.3 else None,
                after_time=rng.randint(1, 2**64 - 1) if rng.random() < 0.3 else None,
                older=rng.randint(1, 2**32 - 1) if rng.random() < 0.3 else None,
            )
        )
    return make_policy(branches)


def raw_branch(flags: int, k: int, keys: List[bytes], tail: bytes = b"") -> bytes:
    """Hand-assembled branch bytes, independent of the encoder."""
    return bytes([flags, k, len(keys)]) + b"".join(keys) + tail


def raw_policy(branches: List[bytes], version: int = 1, count: int = -1) -> bytes:
    """Hand-assembled policy bytes."""
    return bytes([version, len(branches) if count < 0 else count]) + b"".join(branches)


class Encoding(RefTestCase):
    def test_single_owner_layout(self) -> None:
        p = Policy(branches=(Branch(k=1, key_ids=(kid(7),)),))
        self.assertEqual(p.encode(), b"\x01\x01" + b"\x00\x01\x01" + kid(7))
        self.assertEqual(len(p.encode()), 37)

    def test_all_optional_fields_layout_and_order(self) -> None:
        b = Branch(k=1, key_ids=(kid(1), kid(2)), hashlock=b"\xaa" * 32, after_height=5, after_time=6, older=7)
        self.assertEqual(
            b.encode(),
            b"\x0f\x01\x02" + kid(1) + kid(2) + b"\xaa" * 32 + le(5, 8) + le(6, 8) + le(7, 4),
        )

    def test_flag_bits(self) -> None:
        self.assertEqual(Branch(k=1, key_ids=(kid(1),), hashlock=bytes(32)).flags, 0x01)
        self.assertEqual(Branch(k=1, key_ids=(kid(1),), after_height=1).flags, 0x02)
        self.assertEqual(Branch(k=1, key_ids=(kid(1),), after_time=1).flags, 0x04)
        self.assertEqual(Branch(k=1, key_ids=(kid(1),), older=1).flags, 0x08)

    def test_max_policy_is_4538_bytes(self) -> None:
        """Section 14: Policy bytes 4,538 = 2 + 8 * (3 + 16*32 + 32 + 8 + 8 + 4)."""
        branches = []
        for b in range(8):
            branches.append(
                Branch(
                    k=16,
                    key_ids=tuple(bytes([b, i]) + bytes(30) for i in range(16)),
                    hashlock=bytes([b]) * 32,
                    after_height=1 + b,
                    after_time=1 + b,
                    older=1 + b,
                )
            )
        p = make_policy(branches)
        enc = p.encode()
        self.assertEqual(len(enc), 4538)
        self.assertEqual(decode_policy(enc), p)

    def test_commitment_is_tagged_hash(self) -> None:
        p = Policy(branches=(Branch(k=1, key_ids=(kid(7),)),))
        self.assertEqual(p.commitment(), hand_h("Qubiqoin/policy/v1", p.encode()))
        self.assertEqual(commitment(b"abc"), hand_h("Qubiqoin/policy/v1", b"abc"))

    def test_encoder_refuses_invalid_policies(self) -> None:
        self.assertRejects("policy-bad-branch-count", Policy(branches=()).encode)
        self.assertRejects("policy-k-zero", Policy(branches=(Branch(k=0, key_ids=(kid(1),)),)).encode)
        self.assertRejects("policy-keyids-not-ascending", Policy(branches=(Branch(k=1, key_ids=(kid(2), kid(1))),)).encode)
        self.assertRejects("policy-bad-version", Policy(branches=(Branch(k=1, key_ids=(kid(1),)),), version=2).encode)


class DecoderRejections(RefTestCase):
    """Every rule of section 4, one fault per case."""

    def reject(self, code: str, data: bytes) -> None:
        self.assertRejects(code, decode_policy, data, exc=DecodeError)

    def test_valid_baseline(self) -> None:
        data = raw_policy([raw_branch(0, 1, [kid(1)])])
        self.assertEqual(decode_policy(data).encode(), data)

    def test_empty_and_truncated(self) -> None:
        self.reject("truncated", b"")
        self.reject("truncated", b"\x01")
        data = make_policy(
            [
                Branch(k=1, key_ids=(kid(1),)),
                Branch(k=2, key_ids=(kid(1), kid(2)), hashlock=bytes(32), after_height=9, after_time=9, older=9),
            ]
        ).encode()
        for cut in range(2, len(data)):
            self.reject("truncated", data[:cut])

    def test_trailing_bytes(self) -> None:
        data = raw_policy([raw_branch(0, 1, [kid(1)])])
        self.reject("trailing-bytes", data + b"\x00")
        self.reject("trailing-bytes", data + data)

    def test_version(self) -> None:
        for version in (0, 2, 255):
            self.reject("policy-bad-version", raw_policy([raw_branch(0, 1, [kid(1)])], version=version))

    def test_n_branches_zero(self) -> None:
        self.reject("policy-bad-branch-count", b"\x01\x00")

    def test_n_branches_nine(self) -> None:
        nine = [raw_branch(0, 1, [kid(i)]) for i in range(1, 10)]
        self.reject("policy-bad-branch-count", raw_policy(nine))
        self.assertEqual(len(decode_policy(raw_policy(nine[:8])).branches), 8)

    def test_reserved_flag_bits(self) -> None:
        for bit in (0x10, 0x20, 0x40, 0x80):
            self.reject("policy-reserved-flags", raw_policy([raw_branch(bit, 1, [kid(1)])]))
        self.reject("policy-reserved-flags", raw_policy([raw_branch(0xF0, 1, [kid(1)])]))

    def test_k_zero(self) -> None:
        self.reject("policy-k-zero", raw_policy([raw_branch(0, 0, [kid(1)])]))

    def test_k_greater_than_n(self) -> None:
        self.reject("policy-k-exceeds-n", raw_policy([raw_branch(0, 2, [kid(1)])]))
        self.reject("policy-k-exceeds-n", raw_policy([raw_branch(0, 17, [kid(i) for i in range(16)])]))

    def test_n_zero(self) -> None:
        self.reject("policy-n-out-of-range", raw_policy([raw_branch(0, 1, [])]))
        self.reject("policy-n-out-of-range", raw_policy([raw_branch(0, 0, [])]))

    def test_n_seventeen(self) -> None:
        keys = [kid(i) for i in range(17)]
        self.reject("policy-n-out-of-range", raw_policy([raw_branch(0, 1, keys)]))
        self.assertEqual(decode_policy(raw_policy([raw_branch(0, 16, keys[:16])])).branches[0].n, 16)

    def test_key_ids_not_ascending(self) -> None:
        self.reject("policy-keyids-not-ascending", raw_policy([raw_branch(0, 1, [kid(2), kid(1)])]))
        self.reject("policy-keyids-not-ascending", raw_policy([raw_branch(0, 1, [kid(1), kid(3), kid(2)])]))
        # Byte-string order: the first differing byte decides.
        a = b"\x01" + b"\xff" * 31
        b = b"\x02" + b"\x00" * 31
        self.assertEqual(decode_policy(raw_policy([raw_branch(0, 1, [a, b])])).branches[0].key_ids, (a, b))
        self.reject("policy-keyids-not-ascending", raw_policy([raw_branch(0, 1, [b, a])]))

    def test_duplicate_key_ids(self) -> None:
        self.reject("policy-keyids-duplicate", raw_policy([raw_branch(0, 1, [kid(1), kid(1)])]))

    def test_branches_not_ascending(self) -> None:
        b1 = raw_branch(0, 1, [kid(1)])
        b2 = raw_branch(0, 1, [kid(2)])
        self.assertEqual(len(decode_policy(raw_policy([b1, b2])).branches), 2)
        self.reject("policy-branches-not-ascending", raw_policy([b2, b1]))
        # flags is the first byte, so a branch with more flags sorts later.
        b3 = raw_branch(0x08, 1, [kid(0)], le(5, 4))
        self.assertEqual(len(decode_policy(raw_policy([b1, b3])).branches), 2)
        self.reject("policy-branches-not-ascending", raw_policy([b3, b1]))

    def test_duplicate_branches(self) -> None:
        b1 = raw_branch(0, 1, [kid(1)])
        self.reject("policy-branches-duplicate", raw_policy([b1, b1]))

    def test_after_height_zero(self) -> None:
        self.reject("policy-after-height-zero", raw_policy([raw_branch(0x02, 1, [kid(1)], le(0, 8))]))
        self.assertEqual(decode_policy(raw_policy([raw_branch(0x02, 1, [kid(1)], le(1, 8))])).branches[0].after_height, 1)

    def test_after_time_zero(self) -> None:
        self.reject("policy-after-time-zero", raw_policy([raw_branch(0x04, 1, [kid(1)], le(0, 8))]))

    def test_older_zero(self) -> None:
        self.reject("policy-older-zero", raw_policy([raw_branch(0x08, 1, [kid(1)], le(0, 4))]))

    def test_optional_field_must_be_complete(self) -> None:
        self.reject("truncated", raw_policy([raw_branch(0x01, 1, [kid(1)], bytes(31))]))
        self.reject("truncated", raw_policy([raw_branch(0x02, 1, [kid(1)], bytes(7))]))
        self.reject("truncated", raw_policy([raw_branch(0x08, 1, [kid(1)], bytes(3))]))
        self.reject("trailing-bytes", raw_policy([raw_branch(0x00, 1, [kid(1)], bytes(4))]))


class Properties(RefTestCase):
    def test_round_trip_random_policies(self) -> None:
        rng = random.Random(0x0401)
        for _ in range(300):
            p = random_policy(rng)
            enc = p.encode()
            self.assertLessEqual(len(enc), 4538)
            self.assertEqual(decode_policy(enc), p)
            self.assertEqual(decode_policy(enc).encode(), enc)

    def test_single_byte_flip_fails_or_changes_commitment(self) -> None:
        rng = random.Random(0x0402)
        for _ in range(12):
            p = random_policy(rng)
            enc = p.encode()
            original = p.commitment()
            for pos in range(len(enc)):
                for mask in (0x01, 0x80, 0xFF):
                    mutated = enc[:pos] + bytes([enc[pos] ^ mask]) + enc[pos + 1 :]
                    try:
                        q = decode_policy(mutated)
                    except DecodeError:
                        continue
                    self.assertNotEqual(q.commitment(), original)
                    self.assertNotEqual(q, p)

    def test_every_accepted_encoding_is_canonical(self) -> None:
        """Random byte soup that decodes must re-encode to itself (one valid encoding)."""
        rng = random.Random(0x0403)
        accepted = 0
        for _ in range(4000):
            n = rng.randint(1, 3)
            keys = sorted(rng.randbytes(32) for _ in range(n))
            flags = rng.choice([0, 1, 2, 4, 8, 3, 15, 16])
            tail = b""
            if flags & 1:
                tail += rng.randbytes(32)
            if flags & 2:
                tail += le(rng.randint(0, 3), 8)
            if flags & 4:
                tail += le(rng.randint(0, 3), 8)
            if flags & 8:
                tail += le(rng.randint(0, 3), 4)
            data = raw_policy([raw_branch(flags, rng.randint(0, n + 1), keys, tail)], version=rng.choice([1, 1, 1, 2]))
            data += b"\x00" * rng.choice([0, 0, 0, 1])
            try:
                p = decode_policy(data)
            except DecodeError:
                continue
            accepted += 1
            self.assertEqual(p.encode(), data)
        self.assertGreater(accepted, 100)

    def test_make_policy_sorts(self) -> None:
        p = make_policy(
            [
                Branch(k=1, key_ids=(kid(9),), older=3),
                Branch(k=1, key_ids=(kid(3), kid(2))),
            ]
        )
        self.assertEqual(p.branches[0].key_ids, (kid(2), kid(3)))
        self.assertEqual(p.branches[1].older, 3)
        decode_policy(p.encode())


class BranchConditions(RefTestCase):
    """Table in section 4."""

    def cond(self, branch: Branch, h: int = 100, mtp: int = 1000, c: int = 10, preimage=None):
        return branch_conditions_error(branch, height=h, mtp=mtp, created_height=c, preimage=preimage)

    def test_plain_branch(self) -> None:
        self.assertIsNone(self.cond(Branch(k=1, key_ids=(kid(1),))))

    def test_hashlock(self) -> None:
        secret = b"\x11" * 32
        b = Branch(k=1, key_ids=(kid(1),), hashlock=hashlib.sha256(secret).digest())
        self.assertIsNone(self.cond(b, preimage=secret))
        self.assertEqual(self.cond(b, preimage=None), "preimage-missing")
        self.assertEqual(self.cond(b, preimage=b"\x12" * 32), "preimage-mismatch")
        self.assertEqual(self.cond(Branch(k=1, key_ids=(kid(1),)), preimage=secret), "preimage-unexpected")

    def test_after_height(self) -> None:
        b = Branch(k=1, key_ids=(kid(1),), after_height=100)
        self.assertEqual(self.cond(b, h=99), "after-height-not-reached")
        self.assertIsNone(self.cond(b, h=100))
        self.assertIsNone(self.cond(b, h=101))

    def test_after_time_uses_parent_mtp(self) -> None:
        b = Branch(k=1, key_ids=(kid(1),), after_time=1000)
        self.assertEqual(self.cond(b, mtp=999), "after-time-not-reached")
        self.assertIsNone(self.cond(b, mtp=1000))

    def test_older(self) -> None:
        b = Branch(k=1, key_ids=(kid(1),), older=5)
        self.assertEqual(self.cond(b, h=14, c=10), "older-not-reached")
        self.assertIsNone(self.cond(b, h=15, c=10))

    def test_older_overflow_means_not_met(self) -> None:
        """Section 4: if c + older overflows u64 the condition is not met."""
        b = Branch(k=1, key_ids=(kid(1),), older=2**32 - 1)
        self.assertEqual(self.cond(b, h=2**64 - 1, c=2**64 - 2), "older-not-reached")
        self.assertEqual(self.cond(b, h=2**64 - 1, c=2**64 - 2**32 + 1), "older-not-reached")
        self.assertIsNone(self.cond(b, h=2**64 - 1, c=2**64 - 2**32))

    def test_all_conditions_together(self) -> None:
        secret = b"\x22" * 32
        b = Branch(
            k=1,
            key_ids=(kid(1),),
            hashlock=hashlib.sha256(secret).digest(),
            after_height=50,
            after_time=500,
            older=5,
        )
        self.assertIsNone(self.cond(b, h=50, mtp=500, c=45, preimage=secret))
        self.assertEqual(self.cond(b, h=49, mtp=500, c=44, preimage=secret), "after-height-not-reached")
        self.assertEqual(self.cond(b, h=50, mtp=499, c=45, preimage=secret), "after-time-not-reached")
        self.assertEqual(self.cond(b, h=50, mtp=500, c=46, preimage=secret), "older-not-reached")

    def test_threshold_is_exactly_k_distinct_keys(self) -> None:
        b = Branch(k=2, key_ids=(kid(1), kid(2), kid(3)))
        self.assertTrue(threshold_met(b, [0, 2]))
        self.assertFalse(threshold_met(b, [0]))
        self.assertFalse(threshold_met(b, [0, 1, 2]))
        self.assertFalse(threshold_met(b, [1, 1]))
        self.assertFalse(threshold_met(b, [0, 3]))


class Templates(RefTestCase):
    """The standard templates of section 4 are ordinary policies."""

    def test_templates_encode_and_decode(self) -> None:
        owner, heir, a, b, c = kid(1), kid(2), kid(3), kid(4), kid(5)
        secret_hash = hashlib.sha256(b"s" * 32).digest()
        templates = {
            "single": make_policy([Branch(k=1, key_ids=(owner,))]),
            "multisig": make_policy([Branch(k=2, key_ids=(a, b, c))]),
            "savings-height": make_policy([Branch(k=1, key_ids=(owner,), after_height=1000)]),
            "savings-time": make_policy([Branch(k=1, key_ids=(owner,), after_time=1_800_000_000)]),
            "inheritance": make_policy([Branch(k=1, key_ids=(owner,)), Branch(k=1, key_ids=(heir,), older=52560)]),
            "escrow": make_policy([Branch(k=2, key_ids=(a, b, c))]),
            "htlc": make_policy(
                [
                    Branch(k=1, key_ids=(a,), hashlock=secret_hash),
                    Branch(k=1, key_ids=(owner,), after_height=500),
                ]
            ),
        }
        for name, p in templates.items():
            with self.subTest(name):
                self.assertEqual(decode_policy(p.encode()), p)
        # HTLC: the hashlock branch (flags 0x01) sorts before the refund branch (flags 0x02).
        self.assertIsNotNone(templates["htlc"].branches[0].hashlock)
        self.assertEqual(templates["htlc"].branches[1].after_height, 500)
