"""Simulator: determinism, supply conservation, consensus rules on templates, strategies."""

import unittest

from rewardsim.experiments import hashrates
from rewardsim.params import INITIAL_SUBSIDY, MAX_SHARES_PER_BLOCK, SHARE_WINDOW
from rewardsim.sim import INF, Share, SimConfig, Simulator, honest_pick, run
from rewardsim.stats import mean_ci, t_crit
from rewardsim.strategies import (
    BUDGET_UNITS,
    Batch,
    Combo,
    Delay,
    Dump,
    HoardFalling,
    Honest,
    HonestInstant,
    Omit,
    OmitWhenScaled,
    PoolTiming,
    Private,
    StuffOwnBlock,
    ValueTiming,
)

ALL_STRATEGIES = [
    lambda: Private(),
    lambda: Private(release_age=30),
    lambda: Private(release_age=30, omit=True),
    lambda: Delay(1),
    lambda: Delay(31),
    lambda: Delay(8, own_blocks=True),
    lambda: Batch(16),
    lambda: PoolTiming(1.2),
    lambda: Omit(),
    lambda: OmitWhenScaled(),
    lambda: Dump(),
    lambda: Dump(own_blocks=True),
    lambda: StuffOwnBlock(),
    lambda: HoardFalling(),
    lambda: HoardFalling(lookback=8, eps=0.02),
    lambda: ValueTiming(1.2),
    lambda: Combo(),
    lambda: HonestInstant(),
]


def cfg(alpha=0.33, blocks=1500, seed=3, strategy=None, **kw):
    strategies = {0: strategy} if strategy is not None else {}
    return SimConfig(hashrates=hashrates(alpha, 5), blocks=blocks, seed=seed, strategies=strategies,
                     validate=True, **kw)


def conserved(res):
    return res["minted"] == res["pool_end"] + res["unpaid_end"] + sum(res["paid"])


class Determinism(unittest.TestCase):
    def test_same_seed_same_result(self):
        a = run(cfg(strategy=PoolTiming(1.2)))
        b = run(cfg(strategy=PoolTiming(1.2)))
        for key in ("credited", "paid", "share_credit", "shares_found", "blocks_found", "pool_end", "time"):
            self.assertEqual(a[key], b[key], key)

    def test_different_seed_different_result(self):
        self.assertNotEqual(run(cfg(seed=3))["credited"], run(cfg(seed=4))["credited"])

    def test_event_stream_does_not_depend_on_strategy(self):
        base = run(cfg())
        for make in ALL_STRATEGIES:
            res = run(cfg(strategy=make()))
            self.assertEqual(res["blocks_found"], base["blocks_found"])
            self.assertEqual(res["shares_found"], base["shares_found"])
            self.assertEqual(res["time"], base["time"])

    def test_explicit_honest_strategy_is_the_default(self):
        self.assertEqual(run(cfg(strategy=Honest()))["credited"], run(cfg())["credited"])


class Conservation(unittest.TestCase):
    def test_supply_is_conserved_under_every_strategy(self):
        # validate=True also checks every template against the consensus rules
        for make in ALL_STRATEGIES:
            for alpha in (0.05, 0.45):
                res = run(cfg(alpha=alpha, blocks=1200, strategy=make()))
                self.assertTrue(conserved(res), make().name)
                self.assertEqual(res["minted"], 1200 * INITIAL_SUBSIDY)

    def test_supply_is_conserved_with_lwma_fees_and_hashrate_changes(self):
        for make in (lambda: None, lambda: Combo(), lambda: HoardFalling(), lambda: StuffOwnBlock()):
            res = run(cfg(blocks=1500, strategy=make(), mode="lwma", fee_mean=123_456_789, fee_dist="exp",
                          cycle=[(200, 1.0), (200, 0.1)]))
            self.assertTrue(conserved(res))
            self.assertEqual(res["future_violations"], 0)

    def test_payout_interval(self):
        res = run(cfg(blocks=1000))
        for i in range(6):
            heights = [h for h, _ in res["payouts"][i]]
            self.assertTrue(heights, "every miner is paid")
            self.assertGreaterEqual(heights[0], 361)
            self.assertTrue(all(b - a >= 361 for a, b in zip(heights, heights[1:])))


class ConsensusRules(unittest.TestCase):
    def test_honest_pick_takes_the_oldest_256(self):
        shares = [Share(100 + (i % 7), 0, 1, (i * 7919) % 1000, 0.0) for i in range(400)]
        picked = honest_pick(shares)
        self.assertEqual(len(picked), MAX_SHARES_PER_BLOCK)
        want = sorted(shares, key=lambda s: (s.height, s.key))[:MAX_SHARES_PER_BLOCK]
        self.assertEqual(set(map(id, picked)), set(map(id, want)))
        self.assertEqual(honest_pick(shares[:10]), shares[:10])

    def test_withheld_shares_expire_after_the_window(self):
        # a 1 % miner that never broadcasts finds a block about every 100 blocks
        res = run(cfg(alpha=0.01, blocks=3000, strategy=Private()))
        self.assertGreater(res["shares_expired"][0], 0.5 * res["shares_found"][0])
        self.assertEqual(sum(res["shares_expired"][1:]), 0)

    def test_window_is_32_blocks(self):
        # delay 31: the release block is the last that can credit the share; delay 32 can never be credited
        late = run(cfg(alpha=0.10, blocks=1500, strategy=Delay(31)))
        self.assertLess(late["shares_expired"][0], 0.5 * late["shares_found"][0])
        self.assertLessEqual(late["lag_mean"][0], SHARE_WINDOW - 1)
        never = run(cfg(alpha=0.10, blocks=1500, strategy=Delay(32)))
        # no attacker share is ever credited as a share; only its own block headers earn
        self.assertIsNone(never["lag_mean"][0])
        self.assertGreater(never["shares_expired"][0], 0.9 * never["shares_found"][0])
        self.assertGreater(never["credited"][0], 0)

    def test_invalid_template_is_rejected(self):
        class Cheat(Private):
            def select(self, cands, h, d):
                return list(self.sim.pending)          # includes shares the finder cannot know

        class Twice(Honest):
            is_honest = False

            def select(self, cands, h, d):
                return cands + cands[:1]

        with self.assertRaises(AssertionError):
            run(cfg(alpha=0.5, blocks=300, strategy=Twice()))
        sim = Simulator(cfg(alpha=0.3, blocks=300, strategy=Cheat(), share_delay=30.0))
        with self.assertRaises(AssertionError):
            sim.run()

    def test_unreleased_shares_are_invisible_to_others(self):
        res = run(cfg(alpha=0.2, blocks=800, strategy=Private()))
        # every credited attacker share was credited by an attacker block: lag is at least that of
        # waiting for an own block, and honest miners never see them
        self.assertGreater(res["lag_mean"][0], 1.0)
        self.assertLess(res["lag_mean"][1], 0.5)


class Strategies(unittest.TestCase):
    def test_baseline_is_proportional(self):
        res = run(cfg(alpha=0.2, blocks=6000, measure_from=301))
        share = res["share_credit"][0] / sum(res["share_credit"])
        self.assertAlmostEqual(share / 0.2, 1.0, delta=0.03)

    def test_one_block_delay_costs_and_pool_timing_pays(self):
        base = run(cfg(alpha=0.1, blocks=6000, measure_from=301))["share_credit"][0]
        late = run(cfg(alpha=0.1, blocks=6000, measure_from=301, strategy=Delay(1)))["share_credit"][0]
        timed = run(cfg(alpha=0.1, blocks=6000, measure_from=301, strategy=PoolTiming(1.2)))["share_credit"][0]
        self.assertLess(late / base, 0.97)
        self.assertGreater(timed / base, 1.08)

    def test_dump_triggers_scaling_only_with_enough_hashrate(self):
        small = run(cfg(alpha=0.05, blocks=3000, strategy=Dump()))
        big = run(cfg(alpha=0.45, blocks=3000, strategy=Dump()))
        self.assertLess(small["n_scaled"], 10)
        self.assertGreater(big["n_scaled"], 100)
        self.assertEqual(BUDGET_UNITS, 256)

    def test_held_shares_are_marked_unreleased(self):
        sim = Simulator(cfg(alpha=0.05, blocks=25, strategy=Delay(31)))   # nothing is 31 blocks old yet
        sim.run()
        held = [s for s in sim.pending if s.owner == 0]
        self.assertTrue(held)
        self.assertTrue(all(s.release == INF for s in held))
        self.assertTrue(all(s.release != INF for s in sim.pending if s.owner != 0))


class Stats(unittest.TestCase):
    def test_t_quantiles(self):
        self.assertAlmostEqual(t_crit(1), 12.706, places=3)
        self.assertAlmostEqual(t_crit(15), 2.131, places=3)
        self.assertAlmostEqual(t_crit(40), 2.021, places=3)
        self.assertAlmostEqual(t_crit(1000), 1.962, places=3)

    def test_mean_ci(self):
        r = mean_ci([1.0, 2.0, 3.0, 4.0])
        self.assertAlmostEqual(r["mean"], 2.5)
        self.assertAlmostEqual(r["sd"], 1.2909944, places=6)
        self.assertAlmostEqual(r["hi"] - r["mean"], 3.182 * 1.2909944 / 2, places=5)


if __name__ == "__main__":
    unittest.main()
