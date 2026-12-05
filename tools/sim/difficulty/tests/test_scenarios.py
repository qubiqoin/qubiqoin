"""Scenario metrics, the cumulative-work model and the statistics helpers."""

from __future__ import annotations

import json
import math
import os
import random
import tempfile
import unittest

from diffsim import experiments, scenarios, workfork
from diffsim.consts import D_UNIT, T
from diffsim.rules import parse_candidate
from diffsim.stats import quantile, stable_seed, summarize, t975, wilson


class Helpers(unittest.TestCase):
    def test_settle_index(self):
        level = 100.0
        d = [100] * 5 + [300] * 10 + [90] * 19 + [130] + [110] * 25
        self.assertEqual(scenarios.settle_index(d, 0, level, run=5), 0)
        self.assertEqual(scenarios.settle_index(d, 3, level, run=5), 15)
        self.assertEqual(scenarios.settle_index(d, 3, level, run=20), 35)
        self.assertIsNone(scenarios.settle_index(d, 3, level, run=30))
        self.assertEqual(scenarios.settle_index([80, 120, 79, 121], 0, level, run=2), 0)
        self.assertIsNone(scenarios.settle_index([79, 121], 0, level, run=1))

    def test_fastest_stretch_and_blocks_within(self):
        found = [0.0, 60.0, 120.0, 121.0, 122.0, 123.0, 400.0]
        self.assertAlmostEqual(scenarios.fastest_stretch(found, 0, 2), 1.0)
        self.assertAlmostEqual(scenarios.fastest_stretch(found, 0, 3), (123.0 - 120.0) / 3)
        self.assertIsNone(scenarios.fastest_stretch(found, 5, 3))
        self.assertEqual(scenarios.blocks_within(found, 1, 60.0, 62.5), 3)
        self.assertEqual(scenarios.blocks_within(found, 1, 60.0, 1000.0), 5)

    def test_statistics(self):
        self.assertEqual(t975(10), 2.228)
        self.assertAlmostEqual(t975(99), 1.984, delta=0.002)
        self.assertAlmostEqual(t975(35), 2.030, delta=0.003)
        self.assertAlmostEqual(t975(10**6), 1.960, delta=0.001)
        s = summarize([1.0, 2.0, 3.0, 4.0, None, float("inf")])
        self.assertEqual((s["n"], s["missing"]), (4, 2))
        self.assertAlmostEqual(s["mean"], 2.5)
        self.assertAlmostEqual(s["hi"] - s["mean"], 3.182 * math.sqrt(5 / 3) / 2)
        self.assertAlmostEqual(s["median"], 2.5)
        self.assertEqual(quantile([1.0, 2.0, 3.0], 0.5), 2.0)
        w = wilson(0, 100)
        self.assertEqual(w["mean"], 0.0)
        self.assertAlmostEqual(w["hi"], 0.0370, delta=0.0005)
        self.assertEqual(stable_seed("join", 10, 6, 300, 0), stable_seed("join", 10, 6, 300, 0))
        self.assertNotEqual(stable_seed("join", 10, 6, 300, 0), stable_seed("join", 10, 6, 300, 1))
        self.assertEqual(stable_seed("a", 1), 1759239779320079)  # fixed: results must not depend on the process


class Scenarios(unittest.TestCase):
    def test_steady(self):
        r = scenarios.steady("current|mtp", 1, blocks=3_000, skip=500)
        self.assertTrue(57 < r["mean_interval"] < 64)
        self.assertTrue(5 < r["sd_log_d_pct"] < 16)
        self.assertEqual(r, scenarios.steady("current|mtp", 1, blocks=3_000, skip=500))

    def test_join_and_leave_shows_the_finding(self):
        true = [scenarios.join_leave("current|mtp", 10, 2, "true", s) for s in range(6)]
        low = [scenarios.join_leave("current|mtp", 10, 2, "lowest", s) for s in range(6)]
        mean = lambda rows, k: sum(r[k] for r in rows) / len(rows)  # noqa: E731
        self.assertTrue(8 < mean(true, "peak") < 17)
        self.assertGreater(mean(low, "peak"), 1.5 * mean(true, "peak"))
        self.assertGreater(mean(low, "next90_h"), mean(true, "next90_h"))
        fixed = [scenarios.join_leave("asert-b1-3600|nondec", 10, 2, "lowest", s) for s in range(6)]
        self.assertLess(mean(fixed, "peak"), 2.0 * mean(true, "peak"))
        for r in true + low + fixed:
            self.assertIsNotNone(r["back20_h"])
            self.assertGreater(r["attacker_share_pct"], 70)

    def test_launch(self):
        r = scenarios.launch("wtema-60|nondec", 1, 1, "one", 3)
        self.assertLess(r["settle_h"], 1.0)
        self.assertLess(abs(r["surplus_24h"]), 120)
        hi = scenarios.launch("wtema-60|nondec", 100, 1, "one", 3)
        self.assertGreater(hi["first_block_h"] + hi["slowest_block_h"], 0.2)
        self.assertLess(hi["surplus_24h"], -100)
        lo = scenarios.launch("wtema-60|nondec", 1, 100, "one", 3)
        self.assertGreater(lo["surplus_24h"], 100)
        self.assertLess(lo["fastest20_s"], 5)
        g = scenarios.launch("asert-g-1800|nondec", 1, 1, "gap6h", 3)
        b = scenarios.launch("asert-b1-1800|nondec", 1, 1, "gap6h", 3)
        self.assertGreater(g["surplus_24h"], 250)  # the schedule started six hours before the first block
        self.assertLess(abs(b["surplus_24h"]), 120)
        grow = scenarios.launch("current|mtp", 1, 1, "grow", 3)
        self.assertIsNotNone(grow["settle_h"])

    def test_hop_split_clocks_run(self):
        h = scenarios.hop("current|mtp", 3, 1.5, 1, blocks=1_500)
        self.assertTrue(0.5 < h["hop_advantage"] < 2.0)
        self.assertTrue(0 < h["hop_on_pct"] < 100)
        s = scenarios.split("wtema-60|nondec", 0.3, 6, 1)
        self.assertEqual(s["small_wins"], 0.0)
        self.assertGreater(s["blocks_large"], s["blocks_small"])
        self.assertEqual(s["reorg_depth"], s["blocks_small"])
        c = scenarios.clocks("wtema-60|nondec", "skew", 1, blocks=1_500)
        self.assertTrue(0 < c["raised_pct"] < 60)
        self.assertEqual(c["held_per_1000"], 0.0)


class WorkFork(unittest.TestCase):
    def gamma_cdf(self, k, x):
        # P(Gamma(k, 1) <= x) for integer k
        return 1.0 - math.exp(-x) * sum(x**i / math.factorial(i) for i in range(k))

    def test_single_block_is_exact(self):
        p, se = workfork.mc_probability([1000], 250.0, 100, 1)
        self.assertAlmostEqual(p, 1 - math.exp(-0.25))
        self.assertEqual(se, 0.0)

    def test_equal_blocks_against_the_gamma_distribution(self):
        seq = [100] * 12
        exact = self.gamma_cdf(12, 6.0)  # budget 600 = 6 block-works
        p, se = workfork.mc_probability(seq, 600.0, 40_000, 3)
        self.assertAlmostEqual(p, exact, delta=5 * se + 1e-9)
        bound = workfork.chernoff(seq, 600.0)
        self.assertGreaterEqual(bound, exact)
        self.assertLess(bound, 40 * exact)
        self.assertAlmostEqual(workfork.chernoff_log10(seq, 600.0), math.log10(bound), places=6)
        self.assertEqual(workfork.chernoff(seq, 2000.0), 1.0)

    def test_unequal_blocks_against_plain_sampling(self):
        seq = [100, 250, 600, 1500, 3700]
        rng = random.Random(4)
        n = 60_000
        hits = sum(1 for _ in range(n) if sum(x * rng.expovariate(1.0) for x in seq) <= 1500.0)
        p, se = workfork.mc_probability(seq, 1500.0, 40_000, 5)
        self.assertAlmostEqual(p, hits / n, delta=5 * (se + math.sqrt(p * (1 - p) / n)))
        self.assertGreaterEqual(workfork.chernoff(seq, 1500.0), p)

    def test_ladders(self):
        rule, tsr = parse_candidate("current|mtp")
        seq, ok = workfork.ladder(rule, tsr, [1_796_342_400], [200], 200, 20, 10**9)
        self.assertTrue(ok)
        self.assertEqual(seq[:8], [200, 200, 200, 200, 200, 200, 2333, 5768])
        flat, ok = workfork.ladder(rule, tsr, [1_796_342_400], [200], 200, 0, 200 * 50)
        self.assertEqual(flat, [200] * 51)
        chains = workfork.ladders(rule, tsr, [1_796_342_400], [D_UNIT], D_UNIT, D_UNIT, 100)
        self.assertGreater(len(chains), 5)
        self.assertEqual(len({tuple(s) for _, s in chains}), len(chains))
        best = workfork.best_ladder(chains, 0.3 * 100 * D_UNIT, 4_000, 1)
        self.assertGreater(best["p"], 0.005)  # steep ladder from genesis: a real chance with 30 percent of the work
        self.assertLess(best["p"], 0.3)  # Markov
        rule, tsr = parse_candidate("wtema-60|nondec")
        chains = workfork.ladders(rule, tsr, [1_796_342_400], [D_UNIT], D_UNIT, D_UNIT, 100)
        best = workfork.best_ladder(chains, 0.3 * 100 * D_UNIT, 4_000, 1)
        self.assertLess(best["log10_bound"], -6)
        ts, d = workfork.steady_base(D_UNIT)
        self.assertEqual(rule.next(ts, d, D_UNIT), D_UNIT)


class Experiments(unittest.TestCase):
    def test_cells_are_plain_data(self):
        for name in experiments.ALL:
            for quick in (True, False):
                cs = experiments.cells(name, quick)
                self.assertGreater(len(cs), 0, name)
                json.dumps(cs)
        for cand in experiments.SHORTLIST + experiments.screen_candidates():
            parse_candidate(cand)

    def test_seeds_do_not_depend_on_the_candidate_or_on_the_processes(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = os.path.join(tmp, "a")
            b = os.path.join(tmp, "b")
            experiments.run("clocks", quick=True, procs=1, out_dir=a, echo=False)
            experiments.run("clocks", quick=True, procs=3, out_dir=b, echo=False)
            with open(os.path.join(a, "clocks.json"), encoding="utf-8") as fh:
                da = json.load(fh)
            with open(os.path.join(b, "clocks.json"), encoding="utf-8") as fh:
                db = json.load(fh)
            self.assertEqual([c["result"] for c in da["cells"]], [c["result"] for c in db["cells"]])
            from diffsim import report

            self.assertEqual(report.compare(a, b, echo=False), 0)
            db["cells"][0]["result"]["mean_interval"]["mean"] += 1e-9
            with open(os.path.join(b, "clocks.json"), "w", encoding="utf-8") as fh:
                json.dump(db, fh)
            self.assertEqual(report.compare(a, b, echo=False), 1)

    def test_screen_worker(self):
        r = experiments.WORKERS["screen"]({"cand": "current|mtp"})
        self.assertFalse(r["qbq_c_2_passes"])
        self.assertEqual(f"{r['m10_h6_low']['peak']:.1f}", "66.1")
        r = experiments.WORKERS["screen"]({"cand": "asert-b1-3600|nondec"})
        self.assertTrue(r["qbq_c_2_passes"])

    def test_det_interval_charges_a_stall(self):
        # absolute ASERT: holding timestamps back stalls the chain and the burst afterwards only repays it
        self.assertGreaterEqual(experiments.det_interval("asert-b1-1800|nondec", "hold:180:10:true"), 59.9)
        # stamping 300 s ahead is worth five blocks once: 300 s over 9,000 blocks
        self.assertAlmostEqual(experiments.det_interval("asert-b1-1800|nondec", "latest"), T - 300 / 9000, delta=0.01)
        # the time warp that removing the clamp opens under the median rule
        self.assertLess(experiments.det_interval("lwma-cnone|mtp", "hold:8:1:hi"), 40.0)
        self.assertGreater(experiments.det_interval("lwma-cnone|nondec", "hold:8:1:hi"), 59.9)

    def test_a_54th_strategy_speeds_the_current_rule_up(self):
        # the saw-tooth the search found: under the current rule, in the auditor's own expectation
        # model (integer block times, second half of 6,000 blocks), blocks come faster than the
        # two percent the audit test allows; the auditor's 53 strategies do not contain it
        from diffsim import auditmodel
        from diffsim.strategies import make_strategy

        rule, tsr = parse_candidate("current|mtp")
        honest = auditmodel.mean_interval(rule, tsr, make_strategy("true"))
        saw = auditmodel.mean_interval(rule, tsr, make_strategy("saw:27:-7420:285"))
        self.assertEqual(f"{honest:.2f}", "60.00")
        self.assertLess(saw, honest * 0.98)
        self.assertEqual(f"{saw:.2f}", "57.77")
        # the same in this package's continuous-time expectation model
        self.assertAlmostEqual(experiments.det_interval("current|mtp", "saw:27:-7420:285"), 57.87, delta=0.05)
        # and not under the proposed rules
        self.assertGreater(experiments.det_interval("wtema-60|nondec", "saw:27:-7420:285"), 59.9)
        self.assertGreater(experiments.det_interval("asert-b1-3600|nondec", "saw:27:-7420:285"), 59.9)


if __name__ == "__main__":
    unittest.main()
