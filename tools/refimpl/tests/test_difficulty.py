"""Section 8.4: the difficulty (relative EMA, decision 0004), and rule 2a of 8.2."""

from __future__ import annotations

import json
import random
from fractions import Fraction
from pathlib import Path
from typing import List, Tuple

from qbqref.difficulty import difficulty_floor, next_difficulty, next_difficulty_u128
from qbqref.header import median_time_past

from .util import RefTestCase

History = List[Tuple[int, int]]
CAP = 2**128 - 1
RESEARCH = Path(__file__).resolve().parents[3] / "docs" / "research" / "difficulty-adjustment-vectors.json"


def step(d: int, s: int, start: int = 1_000_000) -> History:
    """Three entries; the parent has difficulty ``d`` and solve time ``s``."""
    return [(start - 60, 7), (start, 7), (start + s, d)]


def by_fractions(history: History, initial: int, floor: int) -> int:
    """Section 8.4 with exact rationals (a second formulation)."""
    if len(history) < 3:
        return initial
    s = history[-1][0] - history[-2][0]
    q = Fraction(history[-1][1] * 3600, 3540 + s)
    ceil = q.numerator // q.denominator + (1 if q.denominator != 1 else 0)
    return min(max(ceil, floor), CAP)


class Ema(RefTestCase):
    def test_blocks_one_and_two_have_the_initial_difficulty(self) -> None:
        for count in range(3):
            h = [(1_000 * i, 5) for i in range(count)]
            self.assertEqual(next_difficulty(h, 1234), 1234)
            self.assertEqual(next_difficulty_u128(h, 1234), 1234)
        self.assertNotEqual(next_difficulty(step(5000, 60), 1234), 1234)

    def test_hand_computed(self) -> None:
        self.assertEqual(next_difficulty(step(6_000_000, 60), 1), 6_000_000)  # 60 s keeps it
        self.assertEqual(next_difficulty(step(5_900_000, 0), 1), 6_000_000)  # 0 s: + 1/59
        self.assertEqual(next_difficulty(step(6_000_000, 3_660), 1), 3_000_000)  # halves
        self.assertEqual(next_difficulty(step(1, 59), 1), 2)  # rounding up: no trap at 1
        self.assertEqual(next_difficulty(step(1, 60), 1), 1)
        self.assertEqual(next_difficulty(step(200, 77), 1), 200)
        self.assertEqual(next_difficulty(step(200, 79), 1), 199)

    def test_floor_is_the_minimum_initial_difficulty_except_on_devnet(self) -> None:
        self.assertEqual(difficulty_floor(0), 1)
        self.assertEqual(difficulty_floor(200), 1)
        self.assertEqual(difficulty_floor(999_999), 1)
        self.assertEqual(difficulty_floor(1_000_000), 1_000_000)
        self.assertEqual(difficulty_floor(20_000_000), 1_000_000)
        self.assertEqual(difficulty_floor(6_000_000_000), 1_000_000)
        # 20,000,000 * 3600 / 1,003,540 = 71,746.02 -> 71,747: the floor holds it at 1,000,000.
        self.assertEqual(next_difficulty(step(20_000_000, 10**6), 20_000_000), 1_000_000)
        self.assertEqual(next_difficulty(step(1_000_000, 0), 20_000_000), 1_016_950)
        # Devnet: 2,000 * 3600 / 103,540 = 69.5 -> 70.
        self.assertEqual(next_difficulty(step(2_000, 10**5), 200), 70)
        self.assertEqual(next_difficulty(step(200, 0), 200), 204)
        # The override used for the research vectors.
        self.assertEqual(next_difficulty(step(20_000_000, 10**6), 20_000_000, 1), 71_747)

    def test_only_the_last_two_entries_are_read(self) -> None:
        older = [(i, CAP) for i in range(300)]
        self.assertEqual(next_difficulty(older + step(3_660_000, 120)[1:], 1), 3_600_000)

    def test_parent_before_grandparent_is_rejected(self) -> None:
        self.assertRejects("history-goes-back", next_difficulty, step(5, -1), 1)
        self.assertRejects("history-goes-back", next_difficulty_u128, [(0, 1), (2**64 - 1, 1), (0, 5)], 1)
        self.assertEqual(next_difficulty(step(5_900_000, 0), 1), 6_000_000)  # equal timestamps are fine

    def test_out_of_range_inputs_are_rejected(self) -> None:
        self.assertRejects("int-out-of-range", next_difficulty, step(2**128, 60), 1)
        self.assertRejects("int-out-of-range", next_difficulty, [(0, 1), (0, 1), (2**64, 1)], 1)

    def test_saturation_and_wide_denominator(self) -> None:
        self.assertEqual(next_difficulty(step(CAP, 0), 1), CAP)
        self.assertEqual(next_difficulty(step(CAP, 60), 1), CAP)
        h = [(0, 1), (0, 1), (2**64 - 1, CAP)]
        self.assertEqual(next_difficulty(h, 1), next_difficulty_u128(h, 1))
        self.assertEqual(next_difficulty(h, 1), by_fractions(h, 1, 1))

    def test_u128_procedure_and_fractions_agree_on_random_inputs(self) -> None:
        rng = random.Random(0x0804)
        for _ in range(20_000):
            d = rng.choice([0, 1, rng.randrange(1, 10**9), rng.getrandbits(rng.choice([64, 100, 127, 128]))])
            s = rng.choice([0, 1, 59, 60, 61, rng.randrange(10**6), rng.getrandbits(63)])
            initial = rng.choice([1, 200, 20_000_000, rng.getrandbits(128)])
            h = step(d, s, start=60 + rng.randrange(2**63))
            want = by_fractions(h, initial, difficulty_floor(initial))
            self.assertEqual(next_difficulty(h, initial), want)
            self.assertEqual(next_difficulty_u128(h, initial), want)

    def test_simulation_converges_to_target_spacing(self) -> None:
        """Hashrate 1,000,000 from difficulty 1,000 (60,000 times too low; about
        60 * ln(60,000) = 660 blocks to catch up): settles near 60,000,000."""
        hashrate, start = 1_000_000, 1_000
        hist: History = [(0, start)]
        ts = 0
        for _ in range(1_500):
            d = next_difficulty(hist[-91:], start)
            ts += max(1, d // hashrate)
            hist.append((ts, d))
        last = hist[-1][1]
        self.assertTrue(54_000_000 < last < 66_000_000, msg=str(last))


class ResearchVectors(RefTestCase):
    """docs/research/difficulty-adjustment-vectors.json, computed by
    tools/sim/difficulty/diffsim/recommended.py with the floor 1: every
    proposal-A value must be reproduced with the floor 1."""

    @classmethod
    def setUpClass(cls) -> None:
        cls.v = json.loads(RESEARCH.read_text(encoding="utf-8"))

    def test_cases(self) -> None:
        cases = self.v["proposal_a_ema"]["cases"]
        self.assertEqual(len(cases), 89)
        for c in cases:
            h = [(int(t), int(d)) for t, d in c["history"]]
            initial = int(c["initial"])
            with self.subTest(c["name"]):
                if c["expected"] == "invalid":
                    self.assertRejects("history-goes-back", next_difficulty, h, initial, 1)
                    self.assertRejects("history-goes-back", next_difficulty_u128, h, initial, 1)
                else:
                    self.assertEqual(next_difficulty(h, initial, 1), int(c["expected"]))
                    self.assertEqual(next_difficulty_u128(h, initial, 1), int(c["expected"]))
                    # Under the floor of section 8.4 the result is the research value raised to the floor.
                    if len(h) >= 3:
                        self.assertEqual(next_difficulty(h, initial), max(int(c["expected"]), difficulty_floor(initial)))

    def test_chains(self) -> None:
        chains = self.v["proposal_a_ema"]["chains"]
        self.assertEqual(len(chains), 4)
        for c in chains:
            initial = int(c["initial"])
            h: History = [(int(c["genesis_timestamp"]), initial)]
            for t, d in zip(c["timestamps"], c["difficulties"]):
                self.assertEqual(next_difficulty(h, initial, 1), int(d), c["name"])
                h.append((int(t), int(d)))
            self.assertEqual(next_difficulty(h, initial, 1), int(c["next"]), c["name"])

    def test_timestamp_rule(self) -> None:
        cases = self.v["timestamp_rule"]["cases"]
        self.assertEqual(len(cases), 9)
        for c in cases:
            ts = [int(t) for t in c["timestamps"]]
            lowest = max(median_time_past(ts) + 1, ts[-1])
            self.assertEqual(lowest, int(c["min_valid"]), c["name"])
            for probe in c["checks"]:
                self.assertEqual(int(probe["timestamp"]) >= lowest, probe["valid"], c["name"])
