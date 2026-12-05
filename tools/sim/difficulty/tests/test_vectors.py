"""The proposed rules: reference implementation, simulator classes, vectors file."""

from __future__ import annotations

import json
import os
import random
import unittest

from diffsim import recommended as R
from diffsim import vectors
from diffsim.refrule import ref_median_time_past
from diffsim.rules import AsertBlock1, Wtema, make_tsrule


class TwoImplementations(unittest.TestCase):
    """`recommended.py` was written from the proposed text, `rules.py` for
    the simulator. They must be the same functions."""

    def test_ema(self):
        rng = random.Random(1)
        sim_rule = Wtema(R.EMA_N)
        for _ in range(5_000):
            n = rng.randrange(1, 8)
            t = rng.randrange(10**9, 2 * 10**9)
            ts, d = [], []
            for _ in range(n):
                t += rng.choice([0, 0, rng.randrange(120), rng.randrange(10_000), rng.randrange(10**7)])
                ts.append(t)
                d.append(rng.choice([1, 2, rng.randrange(1, 10**4), rng.randrange(1, 10**12), rng.getrandbits(100), rng.getrandbits(128)]))
            initial = rng.randrange(1, 10**10)
            hist = list(zip(ts, d))
            a = R.next_difficulty_ema(hist, initial)
            self.assertEqual(a, R.next_difficulty_ema_u128(hist, initial))
            self.assertEqual(a, sim_rule.next(ts, d, initial))

    def test_ema_128_bit_variant_at_the_edges(self):
        for d in (1, 2, 59, 3_539, 3_540, 3_541, 2**64, 2**127, R.U128_MAX - 1, R.U128_MAX, R.U128_MAX * 3_540 // 3_600, R.U128_MAX * 3_540 // 3_600 + 1):
            for s in (0, 1, 59, 60, 61, 3_540, 3_660, 2**32, 2**64 - 1):
                hist = [(0, 1), (0, 1), (s, d)]
                self.assertEqual(R.next_difficulty_ema(hist, 1), R.next_difficulty_ema_u128(hist, 1), (d, s))

    def test_ema_invalid_history(self):
        with self.assertRaises(R.InvalidHistory):
            R.next_difficulty_ema([(5, 1), (9, 1), (8, 1)], 1)
        with self.assertRaises(R.InvalidHistory):
            R.next_difficulty_ema([], 1)
        with self.assertRaises(R.InvalidHistory):
            R.next_difficulty_ema([(1, 1), (2, 1), (3, 2**128)], 1)
        # an older entry is not read at all
        self.assertEqual(R.next_difficulty_ema([(10**30, -5), (2, 1), (62, 7)], 1), 7)

    def test_asert(self):
        rng = random.Random(2)
        sim_rule = AsertBlock1(R.ASERT_HALF_LIFE)
        for _ in range(3_000):
            h = rng.randrange(0, 2_000)
            t1 = rng.randrange(10**9, 2 * 10**9)
            drift = rng.choice([0, rng.randrange(-3_000, 3_000), rng.randrange(-200_000, 200_000)])
            tp = max(t1, t1 + 60 * max(h - 1, 0) + drift)
            initial = rng.choice([1, 200, 6_000_000_000, rng.getrandbits(120)])
            # a chain of height h whose block 1 and parent carry these timestamps
            if h == 0:
                ts = [t1 - 100]
            elif h == 1:
                ts = [t1 - 100, t1]
            else:
                ts = [t1 - 100, t1] + [t1] * (h - 2) + [tp]
            d = [1] * len(ts)
            want = sim_rule.next(ts, d, initial)
            got = R.next_difficulty_asert(h, ts[-1], ts[1] if h >= 1 else None, initial)
            self.assertEqual(got, want, (h, t1, tp, initial))

    def test_timestamp_rule(self):
        rng = random.Random(3)
        rule = make_tsrule("nondec")
        for _ in range(2_000):
            n = rng.randrange(1, 30)
            t = rng.randrange(10**9, 2 * 10**9)
            ts = []
            for _ in range(n):
                t += rng.choice([0, 0, 0, 1, rng.randrange(200)])
                ts.append(t)
            self.assertEqual(R.median_time_past(ts), ref_median_time_past(ts))
            lo = R.min_timestamp(ts)
            self.assertEqual(lo, rule.lo(ts))
            self.assertFalse(R.timestamp_valid(ts, lo - 1))
            self.assertTrue(R.timestamp_valid(ts, lo))
            self.assertGreaterEqual(lo, ts[-1])


class VectorsFile(unittest.TestCase):
    def setUp(self):
        self.doc = vectors.build()

    def test_the_committed_file_is_what_the_generator_writes(self):
        if not os.path.exists(vectors.VECTORS):
            self.skipTest("vectors file not generated yet: python -m diffsim vectors")
        with open(vectors.VECTORS, encoding="utf-8") as fh:
            self.assertEqual(json.load(fh), json.loads(json.dumps(self.doc)))

    def test_cases_cover_the_edges(self):
        a = self.doc["proposal_a_ema"]["cases"]
        lens = {len(c["history"]) for c in a}
        self.assertTrue({1, 2, 3, 91} <= lens)
        exp = [c["expected"] for c in a]
        self.assertIn("invalid", exp)
        self.assertIn("1", exp)
        self.assertIn(str(R.U128_MAX), exp)
        self.assertGreater(len(a), 80)
        b = self.doc["proposal_b_asert"]["cases"]
        self.assertTrue({"0", "1", "2"} <= {c["parent_height"] for c in b})
        self.assertIn("invalid", [c["expected"] for c in b])
        self.assertGreater(len(b), 50)
        self.assertGreater(len(self.doc["timestamp_rule"]["cases"]), 8)

    def test_every_case_recomputes(self):
        for c in self.doc["proposal_a_ema"]["cases"]:
            hist = [(int(t), int(d)) for t, d in c["history"]]
            try:
                got = str(R.next_difficulty_ema(hist, int(c["initial"])))
            except R.InvalidHistory:
                got = "invalid"
            self.assertEqual(got, c["expected"], c["name"])
        for c in self.doc["proposal_b_asert"]["cases"]:
            t1 = None if c["block1_timestamp"] is None else int(c["block1_timestamp"])
            try:
                got = str(R.next_difficulty_asert(int(c["parent_height"]), int(c["parent_timestamp"]), t1, int(c["initial"])))
            except R.InvalidHistory:
                got = "invalid"
            self.assertEqual(got, c["expected"], c["name"])
        for c in self.doc["timestamp_rule"]["cases"]:
            ts = [int(t) for t in c["timestamps"]]
            self.assertEqual(str(R.min_timestamp(ts)), c["min_valid"], c["name"])
            for chk in c["checks"]:
                self.assertEqual(R.timestamp_valid(ts, int(chk["timestamp"])), chk["valid"], c["name"])

    def test_chains_replay(self):
        for ch in self.doc["proposal_a_ema"]["chains"]:
            initial = int(ch["initial"])
            hist = [(int(ch["genesis_timestamp"]), initial)]
            for t, d in zip(ch["timestamps"], ch["difficulties"]):
                self.assertTrue(R.timestamp_valid([x for x, _ in hist], int(t)), ch["name"])
                self.assertEqual(R.next_difficulty_ema(hist, initial), int(d), ch["name"])
                hist.append((int(t), int(d)))
            self.assertEqual(R.next_difficulty_ema(hist, initial), int(ch["next"]))
        low = self.doc["proposal_a_ema"]["chains"][0]
        # forty blocks at the lowest valid timestamps raise the difficulty by about a factor two, not by five orders of magnitude
        self.assertLess(int(low["next"]), 3 * int(low["initial"]))

    def test_headline_values(self):
        d0 = 6_000_000_000
        self.assertEqual(R.next_difficulty_ema([(0, d0), (100, d0), (100, d0)], 1), 6_101_694_916)
        self.assertEqual(R.next_difficulty_ema([(0, d0), (100, d0), (3_760, d0)], 1), 3_000_000_000)
        self.assertEqual(R.next_difficulty_asert(2, 1_000 + 3_660, 1_000, d0), 3_000_000_000)
        self.assertEqual(R.next_difficulty_asert(2, 1_000 + 60, 1_000, d0), d0)


if __name__ == "__main__":
    unittest.main()
