"""The simulator reproduces the audit report's numbers for the current rule.

Finding QBQ-C-2 (docs/audit/2026-12-04-core-and-crypto.md) gives a table of
expectations, the difficulties of 14 backdated blocks from genesis, and the
result of 53 timestamp strategies. All three come out of this package with
the reference implementation's `next_difficulty`.
"""

from __future__ import annotations

import unittest

from diffsim import auditmodel
from diffsim.consts import D_UNIT, H_UNIT
from diffsim.engine import Miner, Sim
from diffsim.rules import parse_candidate
from diffsim.strategies import auditor_53, lowest, make_strategy, true_time


class AuditTable(unittest.TestCase):
    def test_the_table_of_the_finding_to_the_printed_digit(self):
        rule, tsr = parse_candidate("current|mtp")
        for (m, hours, back), (peak, first, ninety) in auditmodel.AUDIT_TABLE.items():
            got = auditmodel.join_and_leave(rule, tsr, m, hours, back)
            self.assertEqual(f"{got[0]:.1f}", f"{peak:.1f}", (m, hours, back))
            self.assertEqual(f"{got[1]:.2f}", f"{first:.2f}", (m, hours, back))
            self.assertEqual(f"{got[2]:.1f}", f"{ninety:.1f}", (m, hours, back))

    def test_the_line_the_ignored_rust_test_prints(self):
        rule, tsr = parse_candidate("current|mtp")
        justified, _, _ = auditmodel.join_and_leave(rule, tsr, 10, 6, False)
        reached, first, ninety = auditmodel.join_and_leave(rule, tsr, 10, 6, True)
        line = f"difficulty {justified:.1f} x with true timestamps, {reached:.1f} x with backdated ones; afterwards the first block takes {first:.2f} h and 90 blocks take {ninety:.1f} h"
        self.assertEqual(line, "difficulty 11.0 x with true timestamps, 66.1 x with backdated ones; afterwards the first block takes 0.97 h and 90 blocks take 15.9 h")
        self.assertGreater(reached, 2.0 * justified)  # the property QBQ-C-2 states does not hold today

    def test_the_fourteen_backdated_blocks_from_genesis(self):
        rule, tsr = parse_candidate("current|mtp")
        got = auditmodel.backdated_from_genesis(rule, tsr, 20)
        self.assertEqual(got[:14], auditmodel.BACKDATED_FROM_GENESIS)
        # the factors the finding quotes: 11.66 at block 7, 1,648 at block 14, 4,567 at 16, 26,086 at 20
        self.assertEqual(f"{got[6] / got[5]:.2f}", "11.66")
        self.assertEqual(got[13] // 200, 1648)
        self.assertEqual(got[15] // 200, 4567)
        self.assertEqual(got[19] // 200, 26086)

    def test_the_same_chain_through_the_poisson_engine(self):
        # the difficulties of a chain of lowest timestamps do not depend on when the blocks are found
        rule, tsr = parse_candidate("current|mtp")
        sim = Sim(rule, tsr, 200, seed=5)
        sim.run([Miner(0, 1000.0, lowest)], blocks=14)
        self.assertEqual(sim.d[1:], auditmodel.BACKDATED_FROM_GENESIS)
        self.assertLess(sim.ts[-1], sim.ts[0] + 14)

    def test_the_53_strategies(self):
        rule, tsr = parse_candidate("current|mtp")
        res = [(auditmodel.mean_interval(rule, tsr, make_strategy(spec)), name) for name, spec in auditor_53()]
        self.assertEqual(len(res), 53)
        honest = res[0][0]
        fastest = min(res)
        self.assertEqual(f"{honest:.2f}", "60.00")
        self.assertEqual(f"{fastest[0]:.2f}", "59.97")
        self.assertGreaterEqual(fastest[0], honest * 0.98)


class EngineAgainstExpectation(unittest.TestCase):
    """The Poisson engine with the luck switched off (`luck=False`: a block
    takes exactly difficulty / hashrate; the finder follows the auditor's
    pattern) is the auditor's model in continuous time. It must give the
    audit table up to the rounding of block times to whole seconds."""

    def run_row(self, m, hours, back):
        rule, tsr = parse_candidate("current|mtp")
        sim = Sim(rule, tsr, D_UNIT, seed=0, luck=False)
        honest = Miner(0, H_UNIT, true_time)
        sim.run([honest], blocks=300)
        big = Miner(1, H_UNIT * m, lowest if back else true_time)
        h0 = sim.height
        sim.run([honest, big], seconds=hours * 3600.0, soft=True, pattern=lambda k: 0 if k % (m + 1) == 0 else 1)
        h1, left = sim.height, sim.now
        sim.run([honest], blocks=90)
        peak = max(sim.d[h0 + 1 :]) / D_UNIT
        return peak, (sim.found[h1 + 1] - left) / 3600.0, (sim.now - left) / 3600.0

    def test_rows(self):
        for key in ((10, 6, False), (10, 6, True), (5, 6, True), (100, 2, False), (20, 2, True)):
            want = auditmodel.AUDIT_TABLE[key]
            got = self.run_row(*key)
            for g, w in zip(got, want):
                self.assertAlmostEqual(g / w, 1.0, delta=0.06, msg=f"{key}: {got} against {want}")

    def test_poisson_first_block_matches_its_expectation(self):
        # with luck on, the first block after the miner leaves takes difficulty / hashrate on average
        from diffsim import scenarios

        rows = [scenarios.join_leave("current|mtp", 10, 2, "true", seed) for seed in range(60)]
        mean_sampled = sum(r["first_h"] for r in rows) / len(rows)
        mean_expected = sum(r["first_expected_h"] for r in rows) / len(rows)
        self.assertAlmostEqual(mean_sampled / mean_expected, 1.0, delta=0.35)
        # the expectation model's 10.7 x and 0.18 h are inside the spread of the runs
        peaks = sorted(r["peak"] for r in rows)
        self.assertTrue(peaks[0] < 10.7 * 1.25 and peaks[-1] > 10.7)
        self.assertTrue(0.12 < mean_expected < 0.24, mean_expected)


if __name__ == "__main__":
    unittest.main()
