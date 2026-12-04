"""LWMA difficulty rule: hand-computed cases and the upstream difficulty.rs tests."""

import unittest

from rewardsim.difficulty import median_time_past, next_difficulty
from rewardsim.params import LWMA_WINDOW


def upstream_simulate(hashrate, start, blocks):
    """difficulty.rs:38-47."""
    hist = [(0, start)]
    ts = 0
    for _ in range(blocks):
        d = next_difficulty(hist[max(0, len(hist) - (LWMA_WINDOW + 1)):], start)
        ts += max(d // hashrate, 1)
        hist.append((ts, d))
    return hist


class Lwma(unittest.TestCase):
    def test_short_history_returns_initial(self):
        self.assertEqual(next_difficulty([(i * 60, 5000) for i in range(6)], 777), 777)

    def test_exact_spacing_keeps_difficulty(self):
        # weighted = 60 * n(n+1)/2, so next = sum_d * 60 * (n+1) / (2 * weighted) = sum_d / n
        for n in (7, 30, 91, 200):
            hist = [(i * 60, 1000) for i in range(n)]
            self.assertEqual(next_difficulty(hist, 1), 1000)

    def test_seven_entries_by_hand(self):
        # n = 6, solve times 30 s: weighted = 30 * (1+..+6) = 630, floor = 36*60/20 = 108
        # next = 6000 * 60 * 7 / (2 * 630) = 2000
        hist = [(i * 30, 1000) for i in range(7)]
        self.assertEqual(next_difficulty(hist, 1), 2000)

    def test_fast_blocks_hit_the_floor(self):
        # solve times forced to 1 s: weighted = 21 < floor 108 -> next = 6 * D * 60 * 7 / 216
        hist = [(0, 600)] * 7
        self.assertEqual(next_difficulty(hist, 1), 6 * 600 * 60 * 7 // 216)   # 7000: at most x11.67 per block

    def test_slow_blocks_are_clamped_to_six_spacings(self):
        # solve times of a day are clamped to 360 s: next = D / 6
        hist = [(i * 86_400, 6000) for i in range(7)]
        self.assertEqual(next_difficulty(hist, 1), 1000)

    def test_minimum_is_one(self):
        hist = [(i * 86_400, 1) for i in range(20)]
        self.assertEqual(next_difficulty(hist, 1), 1)

    def test_median_time_past_is_the_upper_median(self):
        self.assertEqual(median_time_past([(5, 1)]), 5)
        self.assertEqual(median_time_past([(1, 1), (9, 1)]), 9)
        self.assertEqual(median_time_past([(i, 1) for i in range(20)]), 14)   # last 11: 9..19 -> 14
        self.assertEqual(median_time_past([(3, 1), (1, 1), (2, 1)]), 2)


class UpstreamFixtures(unittest.TestCase):
    def test_converges_to_target_spacing(self):
        hist = upstream_simulate(1_000_000, 1_000, 600)
        last = hist[-1][1]
        ideal = 60_000_000
        self.assertTrue(ideal * 8 // 10 < last < ideal * 12 // 10, last)

    def test_stable_with_constant_hashrate(self):
        hist = upstream_simulate(500, 30_000, 400)
        for a, b in zip(hist[300:], hist[301:]):
            self.assertTrue(40 <= b[0] - a[0] <= 80, b[0] - a[0])

    def test_future_and_out_of_order_timestamps_are_bounded(self):
        hist = [(i * 60, 1000) for i in range(100)]
        hist.append((10_000_000, 1000))
        self.assertGreater(next_difficulty(hist, 1000), 850)
        hist = [(i * 60, 1000) for i in range(100)]
        hist.append((0, 1000))
        self.assertLessEqual(next_difficulty(hist, 1000), 1100)


if __name__ == "__main__":
    unittest.main()
