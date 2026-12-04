"""The independent floating-point models and the simulator must tell the same story."""

import unittest

from rewardsim.crosscheck import private_model, timing_model
from rewardsim.experiments import hashrates
from rewardsim.sim import SimConfig, run
from rewardsim.strategies import PoolTiming, Private


class IndependentModels(unittest.TestCase):
    def test_own_blocks_only_exact_shares_gives_the_upstream_figure(self):
        # shares in exact proportion (upstream test harness): about 4 to 6 %
        self.assertAlmostEqual(private_model(0.33, True, 60_000, 1), 1.047, delta=0.01)
        self.assertAlmostEqual(private_model(0.20, True, 60_000, 1), 1.056, delta=0.01)

    def test_own_blocks_only_random_shares_matches_the_simulator(self):
        model = private_model(0.33, False, 60_000, 1)
        base = run(SimConfig(hashrates=hashrates(0.33, 5), blocks=8000, seed=5, measure_from=301))
        priv = run(SimConfig(hashrates=hashrates(0.33, 5), blocks=8000, seed=5, measure_from=301,
                             strategies={0: Private()}))
        sim = priv["share_credit"][0] / base["share_credit"][0]
        self.assertAlmostEqual(model, 1.015, delta=0.01)
        self.assertAlmostEqual(sim, model, delta=0.015)

    def test_pool_timing_matches_the_simulator(self):
        model = timing_model(1.2, 60_000, 1)
        base = run(SimConfig(hashrates=hashrates(0.01, 5), blocks=12_000, seed=5, measure_from=301))
        timed = run(SimConfig(hashrates=hashrates(0.01, 5), blocks=12_000, seed=5, measure_from=301,
                              strategies={0: PoolTiming(1.2)}))
        sim = timed["share_credit"][0] / base["share_credit"][0]
        self.assertAlmostEqual(model, 1.18, delta=0.015)
        self.assertAlmostEqual(sim, model, delta=0.03)


if __name__ == "__main__":
    unittest.main()
