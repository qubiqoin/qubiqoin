"""The share window as a parameter, and what was added to study it: the timing rule,
omission and block withholding, per-miner chain knowledge, slow links, forced long
rounds, partitions and the block weight cap."""

import unittest

from rewardsim.experiments import D0, hashrates
from rewardsim.params import SHARE_WINDOW
from rewardsim.policy import CMAX, NP, P_STEP, timing_policy
from rewardsim.sim import SimConfig, Simulator, run
from rewardsim.strategies import (
    Batch,
    Combo,
    Delay,
    Dump,
    Omit,
    OmitLast,
    OptTiming,
    PoolTiming,
    Private,
    StuffOwnBlock,
    Withhold,
)
from rewardsim.window import WINDOWS, candidates, drop_strategies
from rewardsim.strategies import make

H = D0 / 60.0


def cfg(alpha=0.33, blocks=1500, seed=3, strategy=None, **kw):
    strategies = {0: strategy} if strategy is not None else {}
    return SimConfig(hashrates=hashrates(alpha, 5), blocks=blocks, seed=seed, strategies=strategies,
                     validate=True, **kw)


def conserved(res):
    return res["minted"] == res["pool_end"] + res["unpaid_end"] + sum(res["paid"])


KEYS = ("credited", "paid", "share_credit", "shares_found", "shares_expired", "blocks_found", "pool_end", "time")


class DefaultIsThePresentRule(unittest.TestCase):
    def test_window_32_is_the_default(self):
        self.assertEqual(SHARE_WINDOW, 32)
        self.assertEqual(SimConfig(hashrates=[1.0], blocks=1).share_window, 32)
        for st in (None, PoolTiming(1.2), Dump(own_blocks=True)):
            a = run(cfg(strategy=st))
            b = run(cfg(strategy=type(st)(1.2) if isinstance(st, PoolTiming) else
                        (Dump(own_blocks=True) if st is not None else None), share_window=32))
            for key in KEYS:
                self.assertEqual(a[key], b[key], key)

    def test_window_bounds(self):
        with self.assertRaises(ValueError):
            Simulator(cfg(share_window=0))
        with self.assertRaises(ValueError):
            Simulator(cfg(share_window=33))


class WindowRule(unittest.TestCase):
    def test_a_share_is_credited_within_the_window_or_never(self):
        for w in (2, 3, 4, 8):
            res = run(cfg(alpha=0.2, blocks=1500, share_window=w, strategy=Delay(w - 1)))
            self.assertTrue(conserved(res))
            self.assertLessEqual(max(i for i, x in enumerate(res["lag_hist"]) if x), w - 1)
            never = run(cfg(alpha=0.2, blocks=1500, share_window=w, strategy=Delay(w)))
            self.assertIsNone(never["lag_mean"][0])                 # released one block too late: nothing credited
            self.assertGreater(never["shares_expired"][0], 0.9 * never["shares_found"][0])

    def test_honest_shares_expire_only_under_a_short_window(self):
        long = run(cfg(blocks=4000, share_window=32))
        short = run(cfg(blocks=4000, share_window=2))
        self.assertEqual(sum(long["shares_expired"]), 0)
        self.assertGreater(sum(short["shares_expired"]), 0)
        self.assertLess(sum(short["shares_expired"]), 0.01 * sum(short["shares_found"]))
        self.assertEqual(long["blocks_found"], short["blocks_found"])   # the window does not change who mines what
        self.assertEqual(long["shares_found"], short["shares_found"])

    def test_every_candidate_strategy_builds_valid_templates_and_conserves_supply(self):
        # validate=True checks every template against the consensus rules for the window in force
        for w in WINDOWS:
            for a in (0.10, 0.45):
                for label, spec in candidates(w, a) + drop_strategies(w, a):
                    st = make(spec if isinstance(spec, str) else (spec[0], spec[1]))
                    res = run(cfg(alpha=a, blocks=500, share_window=w, strategy=st))
                    self.assertTrue(conserved(res), (w, a, label))


class TimingRule(unittest.TestCase):
    def test_last_block_means_release_now(self):
        cstar, own = timing_policy(8, 0.1, 1 / 32)
        self.assertEqual(cstar.shape, (9, NP))
        self.assertTrue((cstar[1] == 0).all())           # one block left: release whatever the pool
        self.assertTrue(own[1].all())

    def test_release_is_earlier_when_the_pool_is_fuller_and_when_less_time_is_left(self):
        cstar, _ = timing_policy(32, 0.1, 1 / 32)
        low, high = int(4 / P_STEP), int(12 / P_STEP)
        self.assertEqual(cstar[32][low], CMAX)                  # empty pool: wait for a later block
        self.assertLess(cstar[32][high], 64)                    # full pool: release once the round is not short
        self.assertGreater(cstar[32][high], 0)                  # (a short round would leave it fuller still)
        mid = int(8.5 / P_STEP)
        self.assertGreaterEqual(cstar[32][mid], cstar[4][mid])

    def test_gain_grows_with_the_window(self):
        adv = {}
        for w in (2, 8, 32):
            base = run(cfg(alpha=0.1, blocks=6000, share_window=w, measure_from=301))["share_credit"][0]
            timed = run(cfg(alpha=0.1, blocks=6000, share_window=w, measure_from=301,
                            strategy=OptTiming(q=0.1)))["share_credit"][0]
            adv[w] = timed / base
        self.assertAlmostEqual(adv[2], 1.0, delta=0.01)
        self.assertGreater(adv[8], adv[2] + 0.04)
        self.assertGreater(adv[32], adv[8] + 0.08)
        self.assertGreater(adv[32], 1.18)                # at least what the fixed threshold of the first report gave


class TimingRuleModel(unittest.TestCase):
    def test_model_prediction_matches_the_simulator(self):
        from rewardsim.crosscheck import timing_rule_prediction
        self.assertAlmostEqual(timing_rule_prediction(2, 0.1, 30_000, 1), 1.0, delta=0.003)
        model = timing_rule_prediction(8, 0.1, 30_000, 1)
        base = run(cfg(alpha=0.1, blocks=8000, share_window=8, measure_from=301))["share_credit"][0]
        timed = run(cfg(alpha=0.1, blocks=8000, share_window=8, measure_from=301,
                        strategy=OptTiming(q=0.1)))["share_credit"][0]
        self.assertAlmostEqual(model, 1.09, delta=0.01)
        self.assertAlmostEqual(timed / base, model, delta=0.02)


class Omission(unittest.TestCase):
    def test_omission_makes_shares_expire_only_under_a_short_window(self):
        long = run(cfg(alpha=0.45, blocks=3000, share_window=32, strategy=Omit()))
        short = run(cfg(alpha=0.45, blocks=3000, share_window=2, strategy=Omit()))
        self.assertEqual(sum(long["shares_expired"][1:]), 0)
        frac = sum(short["shares_expired"][1:]) / sum(short["shares_found"][1:])
        self.assertAlmostEqual(frac, 0.45 ** 2, delta=0.06)        # left out of two blocks in a row
        self.assertLess(short["shares_expired"][0], 0.01 * short["shares_found"][0])

    def test_omit_last_only_drops_shares_in_their_last_block(self):
        res = run(cfg(alpha=0.45, blocks=3000, share_window=2, strategy=OmitLast()))
        all_ = run(cfg(alpha=0.45, blocks=3000, share_window=2, strategy=Omit()))
        self.assertGreater(sum(res["shares_expired"][1:]), 0)
        self.assertLess(sum(res["shares_expired"][1:]), sum(all_["shares_expired"][1:]))


class Withholding(unittest.TestCase):
    def test_a_withholder_that_never_wins_a_tie_loses_most_of_its_blocks(self):
        res = run(cfg(alpha=0.10, blocks=3000, strategy=Withhold(gamma=0)))
        self.assertTrue(conserved(res))
        self.assertGreater(res["n_withheld_lost"], 0.8 * res["n_withheld"])
        self.assertLess(res["blocks_found"][0], 0.05 * res["blocks"])
        self.assertGreater(res["wasted"][0], 0)

    def test_a_withholder_that_always_wins_keeps_them(self):
        res = run(cfg(alpha=0.10, blocks=3000, strategy=Withhold(gamma=1)))
        self.assertTrue(conserved(res))
        self.assertEqual(res["n_withheld_lost"], 0)
        self.assertEqual(res["wasted"][0], 0)
        self.assertGreater(res["blocks_found"][0], 0.08 * res["blocks"])

    def test_withholding_is_refused_where_it_is_not_modelled(self):
        with self.assertRaises(ValueError):
            Simulator(cfg(strategy=Withhold(), mode="lwma"))


class ChainKnowledge(unittest.TestCase):
    def test_same_as_the_default_model_when_miners_lag_one_block_at_most(self):
        a = run(SimConfig(hashrates=[H / 5] * 5, blocks=3000, seed=4, validate=True))
        b = run(SimConfig(hashrates=[H / 5] * 5, blocks=3000, seed=4, validate=True, awareness="chain"))
        self.assertEqual(a["blocks_found"], b["blocks_found"])
        tot_a, tot_b = sum(a["share_credit"]), sum(b["share_credit"])
        for i in range(5):
            self.assertAlmostEqual(a["share_credit"][i] / tot_a, b["share_credit"][i] / tot_b, delta=0.002)

    def test_deterministic_and_conserving(self):
        kw = dict(hashrates=[H / 20] * 20, blocks=2000, seed=5, validate=True, awareness="chain",
                  block_delay=15.0, share_delay=15.0, share_window=3, link_extra=[60.0] + [0.0] * 19)
        a, b = run(SimConfig(**kw)), run(SimConfig(**kw))
        for key in KEYS:
            self.assertEqual(a[key], b[key], key)
        self.assertTrue(conserved(a))

    def test_long_delays_cost_shares_only_under_a_short_window(self):
        kw = dict(hashrates=[H / 20] * 20, blocks=3000, seed=5, validate=True, awareness="chain",
                  block_delay=15.0, share_delay=15.0)
        long = run(SimConfig(share_window=32, **kw))
        short = run(SimConfig(share_window=2, **kw))
        self.assertEqual(sum(long["shares_expired"]), 0)
        self.assertGreater(sum(short["shares_expired"]), 0.01 * sum(short["shares_found"]))

    def test_a_slow_link_loses_races_and_under_a_short_window_its_shares(self):
        kw = dict(hashrates=[H / 20] * 20, blocks=4000, seed=5, validate=True, awareness="chain",
                  link_extra=[120.0] + [0.0] * 19)
        long = run(SimConfig(share_window=32, **kw))
        short = run(SimConfig(share_window=2, **kw))
        self.assertLess(long["blocks_found"][0], 0.5 * long["blocks"] / 20)       # most of its blocks lose the race
        self.assertGreater(long["wasted"][0], 0)
        self.assertGreater(long["share_credit"][0] / sum(long["share_credit"]), 0.045)
        self.assertLess(short["share_credit"][0] / sum(short["share_credit"]), 0.02)
        self.assertTrue(conserved(long) and conserved(short))

    def test_strategies_are_refused(self):
        with self.assertRaises(ValueError):
            run(cfg(strategy=Private(), awareness="chain"))


class ForcedRoundsAndPartitions(unittest.TestCase):
    def test_a_forced_long_round_fills_blocks(self):
        res = run(SimConfig(hashrates=[H / 5] * 5, blocks=1000, seed=6, validate=True, burst=(100, 600)))
        self.assertTrue(conserved(res))
        self.assertGreaterEqual(res["n_full"], 2 * 8)
        self.assertEqual(sum(res["shares_expired"]), 0)             # 32 blocks are room enough
        short = run(SimConfig(hashrates=[H / 5] * 5, blocks=1000, seed=6, validate=True, burst=(100, 600),
                              share_window=2))
        self.assertGreater(sum(short["shares_expired"]), 8 * 50)    # two blocks carry 512 of more than 600

    def test_partition_only_the_first_round_of_the_losing_side_can_count(self):
        kw = dict(hashrates=[H / 10] * 10, blocks=3000, seed=6, validate=True, partition=(400, 10, [5, 6, 7, 8, 9]))
        long = run(SimConfig(share_window=32, **kw))["partition"]
        short = run(SimConfig(share_window=8, **kw))["partition"]
        self.assertGreater(long["n"], 3)
        self.assertLess(long["valid"], 0.25 * long["found"])
        self.assertEqual(long["recorded"], long["valid"])           # merged within 32 blocks: all credited
        self.assertEqual(short["recorded"], 0)                      # 10 blocks later an 8-block window has closed
        self.assertEqual(short["found"], long["found"])
        res = run(SimConfig(share_window=4, **kw))
        self.assertTrue(conserved(res))


class WeightCap(unittest.TestCase):
    def test_honest_templates_respect_the_cap_and_stuffing_is_bounded(self):
        res = run(cfg(alpha=0.45, blocks=2000, max_block_weight=64))
        self.assertTrue(conserved(res))
        self.assertEqual(res["n_scaled"], 0)
        res = run(cfg(alpha=0.45, blocks=2000, max_block_weight=64, strategy=Private(release_age=30)))
        self.assertTrue(conserved(res))

    def test_a_template_over_the_cap_is_rejected(self):
        from rewardsim.sim import Share
        sim = Simulator(cfg(max_block_weight=2))
        d = sim.next_d
        shares = [Share(1, 1, d, key, 0.0) for key in (1, 2, 3)]
        sim._validate(shares[:2], shares, 1, d)
        with self.assertRaises(AssertionError):
            sim._validate(shares, shares, 1, d)


if __name__ == "__main__":
    unittest.main()
