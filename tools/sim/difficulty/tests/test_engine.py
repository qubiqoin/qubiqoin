"""The mining model: determinism, validity of every block, Poisson statistics."""

from __future__ import annotations

import math
import unittest

from diffsim.consts import D_UNIT, FTL, H_UNIT, T
from diffsim.engine import Miner, Sim
from diffsim.rules import Rule, make_rule, make_tsrule, parse_candidate
from diffsim.strategies import auditor_53, latest, lowest, make_strategy, search_family, true_time


class Fixed(Rule):
    """A constant difficulty, to test the mining model on its own."""

    name = "fixed"

    def next(self, ts, d, initial):
        return initial


class Determinism(unittest.TestCase):
    def test_same_seed_same_chain(self):
        def chain(seed):
            rule, tsr = parse_candidate("current|mtp")
            sim = Sim(rule, tsr, D_UNIT, seed)
            sim.run([Miner(0, H_UNIT, true_time), Miner(1, H_UNIT * 3, make_strategy("alt"))], blocks=400)
            return sim.ts, sim.d, sim.found, sim.who

        self.assertEqual(chain(7), chain(7))
        self.assertNotEqual(chain(7)[0], chain(8)[0])

    def test_phases_continue_one_chain(self):
        rule, tsr = parse_candidate("wtema-60|nondec")
        sim = Sim(rule, tsr, D_UNIT, 3)
        sim.run([Miner(0, H_UNIT, true_time)], blocks=50)
        sim.run([Miner(0, H_UNIT, true_time), Miner(1, 5 * H_UNIT, lowest)], seconds=3600.0)
        t_mid = sim.now
        sim.run([Miner(0, H_UNIT, true_time)], seconds=1800.0)
        self.assertAlmostEqual(sim.now - t_mid, 1800.0)
        self.assertEqual(len(sim.ts), len(sim.d))
        self.assertEqual(len(sim.ts), len(sim.found))
        self.assertTrue(all(b >= a for a, b in zip(sim.found, sim.found[1:])))
        self.assertEqual(sim.work, sum(sim.d[1:]))


class Validity(unittest.TestCase):
    """Whatever a strategy asks for, every block satisfies the candidate's
    timestamp rule, is at most 300 s ahead of the true time at which it was
    accepted, and carries the difficulty the rule gives for its history."""

    def check(self, cand, specs, blocks=250, luck=True):
        rule, tsr = parse_candidate(cand)
        for j, spec in enumerate(specs):
            sim = Sim(rule, tsr, D_UNIT, seed=100 + j, luck=luck)
            miners = [Miner(0, H_UNIT, true_time, offset=-40.0), Miner(1, 4 * H_UNIT, make_strategy(spec))]
            sim.run(miners, blocks=blocks)
            ts, d = sim.ts, sim.d
            for h in range(1, len(ts)):
                self.assertGreaterEqual(ts[h], tsr.lo(ts[:h]), f"{cand} {spec} height {h}")
                self.assertLessEqual(ts[h], int(sim.found[h]) + FTL, f"{cand} {spec} height {h}")
                if h % 17 == 0:
                    self.assertEqual(d[h], rule.next(ts[:h], d[:h], D_UNIT))

    def test_every_strategy_of_the_search_is_valid_under_the_current_rules(self):
        specs = [s for s in search_family() if not s.startswith("hold:400")]
        self.check("current|mtp", specs[::7], blocks=120)

    def test_the_53_strategies_are_valid_under_every_timestamp_rule(self):
        specs = [s for _, s in auditor_53()][::6] + ["parent+1", "greedy", "look2", "smooth:60", "offset:-600"]
        for cand in ("lwma-cnone|nondec", "asert-b1-3600|strict", "wtema-60|back300", "asert-g-1800|mtp"):
            self.check(cand, specs, blocks=150)

    def test_a_block_that_cannot_be_stamped_yet_is_held(self):
        # hashrate a million times the difficulty: blocks come instantly; under "timestamp > parent's"
        # the timestamps run ahead of the clock and the chain has to wait, one block per second
        sim = Sim(Fixed(), make_tsrule("strict"), 1_000, seed=1)
        sim.run([Miner(0, 1e9, true_time)], blocks=2_000)
        self.assertGreater(sim.held_blocks, 1_500)
        for h in range(1, len(sim.ts)):
            self.assertLessEqual(sim.ts[h], int(sim.found[h]) + FTL)
        self.assertAlmostEqual((sim.found[-1] - sim.found[400]) / 1_600, 1.0, delta=0.01)
        # under the current rule six blocks may share a second
        sim = Sim(Fixed(), make_tsrule("mtp"), 1_000, seed=1)
        sim.run([Miner(0, 1e9, lowest)], blocks=6_000)
        self.assertAlmostEqual((sim.found[-1] - sim.found[3_000]) / 3_000, 1 / 6, delta=0.01)


class Poisson(unittest.TestCase):
    def test_exponential_solve_times(self):
        sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=42)
        sim.run([Miner(0, 100.0, true_time)], blocks=20_000)
        iv = [b - a for a, b in zip(sim.found, sim.found[1:])]
        mean = sum(iv) / len(iv)
        var = sum((x - mean) ** 2 for x in iv) / (len(iv) - 1)
        self.assertAlmostEqual(mean, 60.0, delta=4 * 60 / math.sqrt(20_000))
        self.assertAlmostEqual(math.sqrt(var) / mean, 1.0, delta=0.03)  # exponential: sd = mean
        self.assertAlmostEqual(sum(1 for x in iv if x > 60 * math.log(2)) / len(iv), 0.5, delta=0.015)

    def test_finder_in_proportion_to_hashrate(self):
        sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=43)
        sim.run([Miner(0, 100.0, true_time), Miner(1, 300.0, true_time), Miner(2, 600.0, true_time)], blocks=20_000)
        n = 20_000
        for ident, p in ((0, 0.1), (1, 0.3), (2, 0.6)):
            share = sum(1 for w in sim.who if w == ident) / n
            self.assertAlmostEqual(share, p, delta=4 * math.sqrt(p * (1 - p) / n))
        # ten times the hashrate: a tenth of the time
        self.assertAlmostEqual((sim.found[-1] - sim.found[0]) / n, 6.0, delta=4 * 6 / math.sqrt(n))

    def test_hashrate_change_inside_a_block(self):
        # blocks at 600 s each for 300 s, then at 6 s each: the expected number in 600 s is 0.5 + 50
        counts = []
        for seed in range(400):
            sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=seed)
            sim.run([Miner(0, 10.0, true_time)], seconds=300.0)
            sim.run([Miner(0, 1_000.0, true_time)], seconds=300.0)
            counts.append(sim.height)
            self.assertAlmostEqual(sim.now - sim.found[0], 600.0)
        mean = sum(counts) / len(counts)
        self.assertAlmostEqual(mean, 50.5, delta=4 * math.sqrt(50.5 / 400))

    def test_luck_off_is_the_expectation(self):
        sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=1, luck=False)
        sim.run([Miner(0, 100.0, true_time)], blocks=10)
        self.assertAlmostEqual(sim.found[-1] - sim.found[0], 600.0)

    def test_gate(self):
        rule, tsr = parse_candidate("current|mtp")
        sim = Sim(rule, tsr, D_UNIT, seed=9)
        thr = 1.1 * D_UNIT
        sim.run([Miner(0, H_UNIT, true_time), Miner(1, 5 * H_UNIT, true_time, gate=lambda dn, s: dn <= thr)], blocks=1_500)
        for h in range(1, sim.height + 1):
            if sim.who[h] == 1:
                self.assertLessEqual(sim.d[h], thr)
        self.assertGreater(sum(1 for w in sim.who if w == 1), 100)

    def test_clock_offset(self):
        sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=2)
        sim.run([Miner(0, 100.0, true_time, offset=120.0)], blocks=50)
        for h in range(1, 51):
            self.assertEqual(sim.ts[h], int(sim.found[h] + 120.0))
        sim = Sim(Fixed(), make_tsrule("mtp"), 6_000, seed=2)
        sim.run([Miner(0, 100.0, latest)], blocks=50)
        for h in range(1, 51):
            self.assertEqual(sim.ts[h], int(sim.found[h]) + FTL)


class SteadyState(unittest.TestCase):
    def test_the_current_rule_holds_60_seconds(self):
        rule, tsr = parse_candidate("current|mtp")
        means = []
        for seed in range(6):
            sim = Sim(rule, tsr, D_UNIT, seed)
            sim.run([Miner(0, H_UNIT, true_time)], blocks=4_000)
            means.append((sim.found[-1] - sim.found[500]) / 3_500)
        mean = sum(means) / len(means)
        self.assertTrue(59.0 < mean < 62.0, mean)

    def test_expectation_model_is_exactly_on_target_for_every_shortlisted_rule(self):
        from diffsim.experiments import SHORTLIST, det_interval

        for cand in SHORTLIST:
            self.assertAlmostEqual(det_interval(cand, "true"), T, delta=0.02, msg=cand)


if __name__ == "__main__":
    unittest.main()
