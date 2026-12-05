"""Pre-launch delta audit 2026-12-05: properties of difficulty rule A (section 8.4,
decision 0004) in the reference implementation, on adversarial inputs.

Properties that hold; they stay enabled. The Rust side is compared with this
implementation case by case in ``crates/qubiqoin-core/tests/audit2_difficulty.rs``.
"""

from __future__ import annotations

import random

from qbqref.codec import U64_MAX, U128_MAX
from qbqref.difficulty import difficulty_floor, next_difficulty, next_difficulty_u128
from qbqref.errors import SpecError
from qbqref.genesis import GENESIS_PART_COUNT, labelled_genesis_parts
from qbqref.params import DEVNET, MIN_INITIAL_DIFFICULTY, TESTNET

from .util import RefTestCase

NT, BASE = 3600, 3540


def hist(s: int, d: int):
    return [(0, 1), (10, 1), (10 + s, d)]


def edge_difficulties(r: random.Random):
    boundary = U128_MAX // NT
    out = [1, 2, 59, 60, MIN_INITIAL_DIFFICULTY - 1, MIN_INITIAL_DIFFICULTY, 6_000_000_000, U128_MAX, U128_MAX - 1]
    out += [boundary + k for k in range(-3, 4)]
    out += [boundary * BASE // NT + k for k in range(-3, 4)]
    out += [r.getrandbits(128) for _ in range(200)]
    out += [r.getrandbits(r.randrange(1, 128)) or 1 for _ in range(200)]
    return out


def edge_solve_times(r: random.Random):
    out = [0, 1, 59, 60, 61, 3660, 1_000_000, U64_MAX - 10, U64_MAX - 10 - 10]
    out += [r.getrandbits(64) % (U64_MAX - 20) for _ in range(30)]
    out += [r.randrange(0, 4000) for _ in range(30)]
    return out


class RuleAProperties(RefTestCase):
    def test_the_128_bit_procedure_is_the_definition(self) -> None:
        r = random.Random(0xA2D1FF)
        for d in edge_difficulties(r):
            for s in edge_solve_times(r):
                for init in (1, 200, MIN_INITIAL_DIFFICULTY, 6_000_000_000):
                    h = hist(s, d)
                    self.assertEqual(next_difficulty(h, init), next_difficulty_u128(h, init), msg=f"d={d} s={s} init={init}")

    def test_bounds_rise_and_fall(self) -> None:
        r = random.Random(0xA2B0)
        for d in edge_difficulties(r):
            for init in (1, 200, MIN_INITIAL_DIFFICULTY, 6_000_000_000):
                f = difficulty_floor(init)
                prev = None
                for s in sorted(edge_solve_times(r)):
                    got = next_difficulty(hist(s, d), init)
                    self.assertGreaterEqual(got, f)
                    self.assertLessEqual(got, U128_MAX)
                    # The largest rise per block is the factor 3600/3540, rounded up.
                    self.assertLessEqual(got, max(f, min(U128_MAX, -((-d * NT) // BASE))))
                    # A longer solve time never yields a higher difficulty.
                    if prev is not None:
                        self.assertLessEqual(got, prev, msg=f"d={d} s={s}")
                    prev = got
                # 60 seconds keep a difficulty that is above the floor.
                if f <= d:
                    self.assertEqual(next_difficulty(hist(60, d), init), d)

    def test_a_higher_parent_difficulty_never_yields_a_lower_one(self) -> None:
        r = random.Random(0xA2C0)
        ds = sorted(edge_difficulties(r))
        for s in edge_solve_times(r):
            prev = 0
            for d in ds:
                got = next_difficulty(hist(s, d), 200)
                self.assertGreaterEqual(got, prev, msg=f"s={s} d={d}")
                prev = got

    def test_the_floor_is_reached_and_left_again(self) -> None:
        init = 6_000_000_000
        d = init
        t = 0
        h = [(0, init), (0, init)]
        # A stall of a year: down to the floor in one block, not below.
        h.append((365 * 86_400, init))
        d = next_difficulty(h, init)
        self.assertEqual(d, MIN_INITIAL_DIFFICULTY)
        # From the floor, fast blocks raise it again (no trap).
        t = 365 * 86_400
        for _ in range(5):
            h.append((t, d))
            d = next_difficulty(h, init)
        self.assertGreater(d, MIN_INITIAL_DIFFICULTY)

    def test_blocks_one_and_two_and_a_backwards_history(self) -> None:
        for n in (0, 1, 2):
            self.assertEqual(next_difficulty([(9 - i, 5) for i in range(n)], 777), 777)
        with self.assertRaises(SpecError):
            next_difficulty([(0, 1), (1000, 7), (999, 6000)], 1)
        self.assertEqual(next_difficulty([(0, 1), (1000, 7), (1000, 5900)], 1), 6000)

    def test_the_genesis_commits_to_the_rule(self) -> None:
        for params, init in ((TESTNET, 20_000_000), (DEVNET, 200)):
            parts = labelled_genesis_parts(params, init)
            self.assertEqual(len(parts), GENESIS_PART_COUNT)
            self.assertEqual(GENESIS_PART_COUNT, 38)
            labels = [label for label, _ in parts]
            self.assertIn("u64 averaging constant N", labels)
            i = labels.index("u128 minimum difficulty bound")
            self.assertEqual(parts[i][1], MIN_INITIAL_DIFFICULTY.to_bytes(16, "little"))
            self.assertTrue(any(b"EMA-60" in value for _, value in parts))
