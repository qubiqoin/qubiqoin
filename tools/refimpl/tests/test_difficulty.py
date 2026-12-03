"""Section 8.4: LWMA-1 difficulty."""

from __future__ import annotations

import random
from typing import List, Tuple

from qbqref.difficulty import next_difficulty

from .util import RefTestCase

History = List[Tuple[int, int]]


def spaced(count: int, spacing: int, difficulty: int, start: int = 1_000_000) -> History:
    return [(start + i * spacing, difficulty) for i in range(count)]


def by_the_text(history: History, initial: int) -> int:
    """Section 8.4 computed step by step with explicit lists (a second formulation)."""
    if len(history) < 7:
        return initial
    n = min(len(history) - 1, 90)
    window = history[-(n + 1) :]
    ts = [window[0][0]]
    for i in range(1, n + 1):
        ts.append(max(window[i][0], ts[i - 1] + 1))
    solves = [min(ts[i] - ts[i - 1], 360) for i in range(1, n + 1)]
    weighted = max(sum(s * (i + 1) for i, s in enumerate(solves)), n * n * 60 // 20, 1)
    cap = 2**128 - 1
    sum_d = 0
    for i in range(1, n + 1):
        sum_d = min(sum_d + window[i][1], cap)
    num = min(min(sum_d * 60, cap) * (n + 1), cap)
    return max(1, num // (2 * weighted))


class Lwma(RefTestCase):
    def test_fewer_than_seven_entries_returns_initial(self) -> None:
        for count in range(0, 7):
            self.assertEqual(next_difficulty(spaced(count, 60, 5000), 1234), 1234)
        self.assertNotEqual(next_difficulty(spaced(7, 1, 5000), 1234), 1234)

    def test_constant_target_spacing_keeps_difficulty(self) -> None:
        for count in (7, 8, 20, 91, 92, 200):
            with self.subTest(count=count):
                self.assertEqual(next_difficulty(spaced(count, 60, 1_000_000), 1), 1_000_000)

    def test_fast_blocks_raise_difficulty(self) -> None:
        d = next_difficulty(spaced(91, 1, 1_000_000), 1)
        # weighted = sum(i) = 4095 < floor = 90*90*60/20 = 24300, so the floor applies.
        self.assertEqual(d, 90 * 1_000_000 * 60 * 91 // (2 * 24300))
        self.assertGreater(d, 1_000_000)

    def test_slow_blocks_lower_difficulty_with_clamp(self) -> None:
        d = next_difficulty(spaced(91, 3600, 1_000_000), 1)
        # Every solve time is clamped to 360: weighted = 360 * 4095.
        self.assertEqual(d, 90 * 1_000_000 * 60 * 91 // (2 * 360 * 4095))
        self.assertEqual(d, 166_666)

    def test_only_last_ninety_one_entries_matter(self) -> None:
        recent = spaced(91, 45, 777_777)
        older = [(i, 5) for i in range(300)]
        self.assertEqual(next_difficulty(older + recent, 1), next_difficulty(recent, 1))

    def test_oldest_window_entry_difficulty_is_not_summed(self) -> None:
        h = spaced(91, 60, 1_000_000)
        changed = [(h[0][0], 999_999_999)] + h[1:]
        self.assertEqual(next_difficulty(changed, 1), next_difficulty(h, 1))
        changed = h[:1] + [(h[1][0], 999_999_999)] + h[2:]
        self.assertNotEqual(next_difficulty(changed, 1), next_difficulty(h, 1))

    def test_non_monotonic_timestamps(self) -> None:
        h = spaced(100, 60, 1000) + [(0, 1000)]  # a timestamp far in the past
        d = next_difficulty(h, 1000)
        self.assertEqual(d, by_the_text(h, 1000))
        self.assertLessEqual(d, 1100)
        identical = [(500, 1000)] * 50
        # All solve times become 1; the weighted floor n*n*T/20 applies.
        self.assertEqual(next_difficulty(identical, 1), 49 * 1000 * 60 * 50 // (2 * (49 * 49 * 60 // 20)))

    def test_far_future_timestamp_is_bounded(self) -> None:
        h = spaced(100, 60, 1000) + [(10_000_000_000, 1000)]
        d = next_difficulty(h, 1000)
        self.assertGreater(d, 850)
        self.assertEqual(d, by_the_text(h, 1000))

    def test_minimum_difficulty_is_one(self) -> None:
        self.assertEqual(next_difficulty(spaced(91, 3600, 1), 1), 1)
        self.assertEqual(next_difficulty(spaced(91, 3600, 0), 1), 1)

    def test_saturating_arithmetic(self) -> None:
        big = 2**128 - 1
        h = spaced(91, 60, big)
        # sum_d saturates at 2^128 - 1, then the products saturate too.
        self.assertEqual(next_difficulty(h, 1), big // (2 * 60 * 4095))
        h = spaced(91, 60, 2**120)
        self.assertEqual(next_difficulty(h, 1), by_the_text(h, 1))

    def test_timestamp_overflow_is_refused(self) -> None:
        """Section 8.4: t_{i-1} + 1 must not wrap or panic; the history is rejected."""
        h = [(2**64 - 1, 1000)] * 7
        self.assertRejects("overflow", next_difficulty, h, 1)
        # No raw timestamp equals 2^64 - 1, yet the strictly-increasing rule climbs past it.
        h = [(2**64 - 5, 1000)] + [(0, 1000)] * 8
        self.assertRejects("overflow", next_difficulty, h, 1)
        # Four steps of +1 stay in range: t = 2^64 - 5 .. 2^64 - 1 for i = 0..4, then i = 5 overflows.
        h = [(0, 1000)] * 4 + [(2**64 - 5, 1000)] + [(0, 1000)] * 4
        self.assertEqual(next_difficulty(h, 1), by_the_text(h, 1))
        h = [(0, 1000)] * 3 + [(2**64 - 5, 1000)] + [(0, 1000)] * 5
        self.assertRejects("overflow", next_difficulty, h, 1)

    def test_maximal_timestamp_as_newest_entry_does_not_overflow(self) -> None:
        """A newest timestamp of 2^64 - 1 needs no ``+ 1``, so the formula is still defined (Q29)."""
        h = spaced(8, 60, 1000, start=1000) + [(2**64 - 1, 1000)]
        self.assertEqual(next_difficulty(h, 1), by_the_text(h, 1))

    def test_saturation_already_matters_near_2_109(self) -> None:
        """Section 1 says saturation matters "near 2^120"; for LWMA it starts near 2^109 (Q31).

        With n = 90 the numerator is 90 * d * 60 * 91 = 491,400 * d, which reaches
        2^128 at d of about 2^109.1.
        """
        cap = 2**128 - 1
        below = 2**109
        self.assertLess(491_400 * below, cap)
        self.assertEqual(next_difficulty(spaced(91, 60, below), 1), below)  # exact: no saturation
        above = 2**110
        self.assertGreater(491_400 * above, cap)
        saturated = next_difficulty(spaced(91, 60, above), 1)
        self.assertEqual(saturated, cap // (2 * 60 * 4095))
        self.assertLess(saturated, above)  # constant target spacing no longer keeps the difficulty

    def test_matches_second_formulation_on_random_histories(self) -> None:
        rng = random.Random(0x0804)
        for _ in range(400):
            count = rng.randint(0, 130)
            ts = rng.randint(0, 2**40)
            h: History = []
            for _ in range(count):
                ts = max(0, ts + rng.choice([-500, -1, 0, 1, 30, 60, 61, 120, 359, 360, 361, 5000]))
                h.append((ts, rng.randint(0, 2 ** rng.choice([8, 32, 64, 100, 128]) - 1)))
            self.assertEqual(next_difficulty(h, 4242), by_the_text(h, 4242))

    def test_simulation_converges_to_target_spacing(self) -> None:
        """Port of the upstream convergence test: hashrate 1,000,000 gives difficulty near 60,000,000."""
        hashrate, start = 1_000_000, 1_000
        hist: History = [(0, start)]
        ts = 0
        for _ in range(600):
            d = next_difficulty(hist[-91:], start)
            ts += max(1, d // hashrate)
            hist.append((ts, d))
        last = hist[-1][1]
        self.assertTrue(48_000_000 < last < 72_000_000, msg=str(last))
