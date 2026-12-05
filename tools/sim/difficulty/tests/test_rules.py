"""The difficulty rules and the timestamp rules."""

from __future__ import annotations

import random
import unittest

from diffsim.consts import T, U128_MAX
from diffsim.oldrule import old_next_difficulty
from diffsim.refrule import ref_median_time_past, ref_next_difficulty
from diffsim.rules import (
    AsertBlock1,
    AsertGenesis,
    Current,
    Lwma,
    Wtema,
    all_rules,
    asert_factor,
    asert_scale,
    make_rule,
    make_tsrule,
    parse_candidate,
)


def random_history(rng: random.Random, n: int):
    t = rng.randrange(2 * 10**9)
    ts, d = [], []
    for _ in range(n):
        t += rng.choice([rng.randrange(120), -rng.randrange(400), 0, rng.randrange(5000)])
        t = max(t, 0)
        ts.append(t)
        d.append(rng.choice([1, rng.randrange(1, 10**6), rng.getrandbits(100), U128_MAX >> rng.randrange(128)]))
    return ts, d


class ReferenceRule(unittest.TestCase):
    """Since decision 0004 the reference implementation is proposal A."""

    def test_the_reference_implementation_is_wtema_60(self):
        rng = random.Random(10)
        rule = Wtema(60)
        for _ in range(3000):
            ts, d = random_history(rng, rng.randrange(1, 200))
            if len(ts) >= 3 and ts[-1] < ts[-2]:
                ts[-1] = ts[-2] + rng.randrange(3)  # rule 2a: no valid chain goes back
            init = rng.choice([rng.randrange(1, 10**6), rng.randrange(10**6, 10**12)])
            # The simulator's candidate has the floor 1; the rule's floor is
            # 1,000,000 when the initial difficulty is at least that.
            self.assertEqual(rule.next(ts, d, init), ref_next_difficulty(list(zip(ts, d)), init, 1))
            floor = 10**6 if init >= 10**6 else 1
            want = max(rule.next(ts, d, init), floor) if len(ts) >= 3 else init
            self.assertEqual(want, ref_next_difficulty(list(zip(ts, d)), init))


class CurrentRule(unittest.TestCase):
    """The research's baseline, the rule before decision 0004 (archived in diffsim/oldrule.py)."""

    def test_current_is_the_archived_rule(self):
        rng = random.Random(11)
        rule = Current()
        for _ in range(500):
            ts, d = random_history(rng, rng.randrange(1, 200))
            init = rng.randrange(1, 10**6)
            self.assertEqual(rule.next(ts, d, init), old_next_difficulty(list(zip(ts, d)), init))

    def test_only_the_last_91_entries_matter(self):
        rng = random.Random(12)
        rule = Current()
        ts, d = random_history(rng, 300)
        self.assertEqual(rule.next(ts, d, 5), rule.next(ts[-91:], d[-91:], 5))

    def test_lwma_with_default_parameters_is_the_current_rule(self):
        rng = random.Random(13)
        lw = Lwma("x", "x")
        for _ in range(3000):
            ts, d = random_history(rng, rng.randrange(0, 200))
            init = rng.randrange(1, 10**6)
            self.assertEqual(lw.next(ts, d, init), old_next_difficulty(list(zip(ts, d)), init))

    def test_hand_computed_case_of_the_rust_unit_test(self):
        ts = [1000, 1060, 1120, 1240, 1300, 2300, 2000]
        d = [100, 100, 200, 300, 400, 500, 600]
        self.assertEqual(Current().next(ts, d, 1), 170)
        # without the clamp the 1000-second solve time counts in full: weighted 2586 - 360*5 + 1000*5
        self.assertEqual(make_rule("lwma-cnone").next(ts, d, 1), 2100 * 60 * 7 // (2 * 5786))


class LwmaVariants(unittest.TestCase):
    def test_a_regular_chain_keeps_its_difficulty_under_every_rule(self):
        for rule in all_rules():
            for n in (2, 3, 7, 8, 50, 91, 92, 200):
                ts = [10**9 + i * T for i in range(n)]
                d = [1000] * n
                self.assertEqual(rule.next(ts, d, 1000), 1000, f"{rule.name}, {n} entries")

    def test_every_rule_stays_inside_u128_and_above_zero(self):
        rng = random.Random(14)
        for rule in all_rules():
            for _ in range(150):
                ts, d = random_history(rng, rng.randrange(1, 130))
                v = rule.next(ts, d, rng.choice([1, 777, U128_MAX]))
                self.assertTrue(1 <= v <= U128_MAX, f"{rule.name}: {v}")
            # (the reference implementation rejects a history whose strictly increasing
            # timestamps would pass 2^64 - 1, as section 8.4 demands; not exercised here)
            for ts, d in (([0] * 120, [0] * 120), ([2**63 - i for i in range(120)], [U128_MAX] * 120), ([0] + [2**64 - 1] * 5, [U128_MAX] * 6)):
                v = rule.next(list(ts), list(d), U128_MAX)
                self.assertTrue(1 <= v <= U128_MAX, rule.name)

    def test_heights_one_and_two(self):
        g = 1_796_342_400
        for rule in all_rules():
            self.assertEqual(rule.next([g], [500], 500), 500, rule.name)  # block 1
        for name in ("asert-b1-3600", "wtema-60", "lwma-cnone-pad", "current"):
            # block 2 after a first block that took two hours: unchanged under these rules
            self.assertEqual(make_rule(name).next([g, g + 7200], [500, 500], 500), 500, name)
        # anchored at genesis the same first block halves the difficulty four times (half-life 1800 s, minus one block)
        self.assertEqual(AsertGenesis(1800).next([g, g + 7200 + 60], [500, 500], 500), 500 // 16)

    def test_padded_window(self):
        pad = make_rule("lwma-cnone-pad")
        g = 10**9
        # genesis timestamp far in the past: not used
        a = pad.next([g - 10**7, g, g + 60, g + 120], [9, 9, 9, 9], 9)
        b = pad.next([g - 5, g, g + 60, g + 120], [9, 9, 9, 9], 9)
        self.assertEqual(a, b)
        # three one-second blocks after block 1: weighted = sum(60*i, i=1..87) + 88 + 89 + 90
        ts = [g - 5, g, g + 1, g + 2, g + 3]
        d = [1000] * 5
        weighted = 60 * (87 * 88 // 2) + 88 + 89 + 90
        self.assertEqual(pad.next(ts, d, 1000), 90 * 1000 * 60 * 91 // (2 * weighted))
        # at most 17 percent per block from the first block on (the experiment `screen` reports 1.17)
        ts, d = [g], [1000]
        for _ in range(60):
            nd = pad.next(ts, d, 1000)
            self.assertLessEqual(nd, d[-1] * 1.18 + 1)
            ts.append(ts[-1])
            d.append(nd)

    def test_step_limit_and_floor(self):
        g = 10**9
        ts = [g] * 8
        d = [1000] * 8
        self.assertEqual(make_rule("lwma-cnone").next(ts, d, 1000), 7000 * 60 * 8 // (2 * (7 * 7 * 60 // 20)))
        self.assertEqual(make_rule("lwma-cnone-s2").next(ts, d, 1000), 2000)
        self.assertEqual(make_rule("lwma-cnone-f4").next(ts, d, 1000), 7000 * 60 * 8 // (2 * (7 * 7 * 60 // 4)))

    def test_signed_solve_times(self):
        ts = [1000, 1060, 1000, 1120, 1180, 1240, 1300, 1360]
        d = [100] * 8
        w = 60 * 1 - 60 * 2 + 120 * 3 + 60 * 4 + 60 * 5 + 60 * 6 + 60 * 7
        self.assertEqual(make_rule("lwma-signed").next(ts, d, 1), 700 * 60 * 8 // (2 * w))


class Asert(unittest.TestCase):
    def test_the_cubic(self):
        self.assertEqual(asert_factor(0), 65536)
        self.assertEqual(asert_factor(65535), 131071)
        prev, worst = 0, 0.0
        for frac in range(65536):
            v = asert_factor(frac)
            self.assertGreaterEqual(v, prev)
            prev = v
            worst = max(worst, abs(v / (65536 * 2 ** (frac / 65536)) - 1))
        self.assertLess(worst, 0.00013)

    def test_scale(self):
        a = 6_000_000_000
        self.assertEqual(asert_scale(a, 0, 3600), a)
        self.assertEqual(asert_scale(a, 3600, 3600), 2 * a)
        self.assertEqual(asert_scale(a, -3600, 3600), a // 2)
        self.assertEqual(asert_scale(a, 36000, 3600), a << 10)
        # floor of the exponent, also when negative: -1 second is exponent -19 (of 65536), not -18
        self.assertEqual((-1 * 65536) // 3600, -19)
        self.assertEqual(asert_scale(a, -1, 3600), (a * asert_factor(65536 - 19)) >> 17)
        self.assertEqual(asert_scale(a, 1, 3600), (a * asert_factor(18)) >> 16)
        # limits
        self.assertEqual(asert_scale(a, 3600 * 200, 3600), U128_MAX)
        self.assertEqual(asert_scale(a, -3600 * 200, 3600), 1)
        self.assertEqual(asert_scale(U128_MAX, 1, 3600), U128_MAX)
        self.assertEqual(asert_scale(1, -1, 3600), 1)
        self.assertEqual(asert_scale(U128_MAX, 0, 3600), U128_MAX)
        self.assertEqual(asert_scale(a, -(2**70), 3600), 1)
        self.assertEqual(asert_scale(a, 2**70, 3600), U128_MAX)

    def test_scale_is_monotone_in_the_exponent(self):
        a = 123_456_789_012
        prev = 0
        for num in range(-9000, 9000, 7):
            v = asert_scale(a, num, 1800)
            self.assertGreaterEqual(v, prev)
            prev = v

    def test_block1_anchor_depends_only_on_parent_and_block_one(self):
        rule = AsertBlock1(3600)
        g = 10**9
        ts1 = [g - 999, g, g + 5, g + 6, g + 7000, g + 7001]
        ts2 = [g - 1, g, g + 3000, g + 6000, g + 6500, g + 7001]
        d = [77] * 6
        self.assertEqual(rule.next(ts1, d, 10**9), rule.next(ts2, [5] * 6, 10**9))
        self.assertEqual(rule.next(ts1, d, 10**9), asert_scale(10**9, 4 * T - 7001, 3600))
        self.assertEqual(rule.next([g, g + 1], [1, 1], 10**9), 10**9)


class WtemaRule(unittest.TestCase):
    def test_formula(self):
        r = Wtema(60)
        g = 10**9
        self.assertEqual(r.next([g, g + 9, g + 9 + 60], [5, 1000, 1000], 7), 1000)
        self.assertEqual(r.next([g, g + 9, g + 9], [5, 1000, 1000], 7), -(-1000 * 60 // 59))  # ceil
        self.assertEqual(r.next([g, g + 9, g + 9 + 3600], [5, 1000, 1000], 7), -(-1000 * 3600 // (3540 + 3600)))
        self.assertEqual(r.next([g, g + 9, g + 9 + 10**7], [5, 1000, 1000], 7), 1)
        self.assertEqual(r.next([g, g + 9, g + 9], [5, 1, 1], 7), 2)  # rounding up: never stuck at a low value
        self.assertEqual(r.next([g, g + 9, g + 9], [5, U128_MAX, U128_MAX], 7), U128_MAX)
        self.assertEqual(r.next([g, g + 9], [5, 5], 7), 7)
        # a timestamp below the parent's (possible only under the median rule): denominator at least T
        self.assertEqual(r.next([g, g + 10**6, g], [5, 1000, 1000], 7), 60 * 1000)
        self.assertEqual(Wtema(60, cap=3600).next([g, g + 9, g + 9 + 10**7], [5, 1000, 1000], 7), -(-1000 * 3600 // (3540 + 3600)))

    def test_no_sequence_of_solve_times_beats_equal_spacing(self):
        # the product of the per-block factors for a given total time is largest for equal spacing
        rng = random.Random(15)
        r = Wtema(60)
        for _ in range(200):
            k = rng.randrange(2, 40)
            cuts = sorted(rng.randrange(0, k * T + 1) for _ in range(k - 1))
            solves = [b - a for a, b in zip([0] + cuts, cuts + [k * T])]
            ts, d = [0, 60, 120], [10**12] * 3
            for s in solves:
                d.append(r.next(ts, d, 1))
                ts.append(ts[-1] + s)
            d.append(r.next(ts, d, 1))
            # total reported time is exactly k * T: the difficulty must not have fallen
            self.assertGreaterEqual(d[-1], d[2], solves)


class TimestampRules(unittest.TestCase):
    def test_lower_bounds(self):
        ts = [100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 1100, 1200, 50]
        mtp = ref_median_time_past(ts)
        self.assertEqual(mtp, 700)
        self.assertEqual(make_tsrule("mtp").lo(ts), 701)
        self.assertEqual(make_tsrule("nondec").lo(ts), 701)
        self.assertEqual(make_tsrule("nondec").lo(ts[:-1]), 1200)
        self.assertEqual(make_tsrule("strict").lo(ts[:-1]), 1201)
        self.assertEqual(make_tsrule("back300").lo(ts[:-1]), 900)
        self.assertEqual(make_tsrule("back300").lo(ts), 701)
        self.assertEqual(make_tsrule("mtp").lo([5]), 6)

    def test_candidate_names(self):
        r, t = parse_candidate("wtema-60|nondec")
        self.assertEqual((r.name, t.name), ("wtema-60", "nondec"))
        r, t = parse_candidate("current")
        self.assertEqual((r.name, t.name), ("current", "mtp"))
        self.assertEqual(make_rule("asert-b1-2400").tau, 2400)
        with self.assertRaises(KeyError):
            make_rule("nonsense")


if __name__ == "__main__":
    unittest.main()
