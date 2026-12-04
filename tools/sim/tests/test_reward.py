"""Reward arithmetic: hand-computed cases and the upstream reward.rs tests as fixtures."""

import random
import unittest

from rewardsim.params import (
    HALVING_INTERVAL,
    INITIAL_SUBSIDY,
    MAX_PAYOUTS_PER_BLOCK,
    SHARE_RATIO,
    U64_MAX,
    U128_MAX,
    subsidy,
)
from rewardsim.reward import Account, Ledger, RewardError, apply, mul_div, share_difficulty

IV = 360
D = 1_000_000
S = INITIAL_SUBSIDY          # 500,000,000


def mul_div_literal(a, b, c):
    """reward.rs:106-118 transcribed line by line (one-bit shifts)."""
    if c == 0:
        return 0
    while b >= 1 << 63 or c >= 1 << 63:
        b >>= 1
        c >>= 1
    if c == 0:
        return 0
    return a * b // c


class MulDiv(unittest.TestCase):
    def test_small_values(self):
        self.assertEqual(mul_div(10, 3, 4), 7)
        self.assertEqual(mul_div(500_000_000, 1, 256), 1_953_125)
        self.assertEqual(mul_div(0, 5, 7), 0)
        self.assertEqual(mul_div(7, 0, 5), 0)

    def test_zero_divisor(self):
        self.assertEqual(mul_div(5, 5, 0), 0)

    def test_divisor_shifted_to_zero(self):
        # b needs 65 shifts to drop below 2^63; c = 1 becomes 0 on the way
        self.assertEqual(mul_div(5, 1 << 127, 1), 0)

    def test_large_operands_are_scaled_together(self):
        self.assertEqual(mul_div(1000, 1 << 100, 1 << 101), 500)
        self.assertEqual(mul_div(U64_MAX, U128_MAX, U128_MAX), U64_MAX)

    def test_truncation_differs_from_exact_arithmetic(self):
        # documented upstream behaviour: the shift drops low bits of b and c
        a, b, c = U64_MAX, (1 << 64) + 1, (1 << 64) + 3
        self.assertEqual(mul_div(a, b, c), mul_div_literal(a, b, c))
        self.assertEqual(mul_div(a, b, c), a * (b >> 2) // (c >> 2))
        self.assertNotEqual(mul_div(a, b, c), a * b // c)

    def test_matches_literal_port_on_random_inputs(self):
        rnd = random.Random(1)
        for _ in range(20_000):
            a = rnd.getrandbits(rnd.randint(1, 64))
            b = rnd.getrandbits(rnd.randint(1, 128))
            c = rnd.getrandbits(rnd.randint(1, 128))
            self.assertEqual(mul_div(a, b, c), mul_div_literal(a, b, c))


class ShareDifficulty(unittest.TestCase):
    def test_floor_and_ratio(self):
        self.assertEqual(SHARE_RATIO, 32)
        for d, want in ((0, 1), (1, 1), (31, 1), (32, 1), (63, 1), (64, 2), (1000, 31),
                        (3_200_000, 100_000), (6_000_000_000, 187_500_000)):
            self.assertEqual(share_difficulty(d), want, d)


class Emission(unittest.TestCase):
    def test_schedule(self):
        # emission.rs test `schedule` and consensus-v1.md section 10
        self.assertEqual(subsidy(0), 0)
        self.assertEqual(subsidy(1), 500_000_000)
        self.assertEqual(subsidy(HALVING_INTERVAL), 500_000_000)
        self.assertEqual(subsidy(HALVING_INTERVAL + 1), 250_000_000)
        self.assertEqual(subsidy(2 * HALVING_INTERVAL + 1), 125_000_000)
        self.assertEqual(subsidy(60_900_000), 1)
        self.assertEqual(subsidy(60_900_001), 0)
        self.assertEqual(subsidy(64 * HALVING_INTERVAL + 1), 0)


class HandComputed(unittest.TestCase):
    """Every expected number below was worked out by hand (see the comments)."""

    def test_single_header_on_empty_pool(self):
        # pool = 0 + 500,000,000; credit = 500,000,000 * D / (8 * 32 * D) = 1,953,125
        fx = apply(Ledger(), 10, D, S, [("A", D)], IV)
        self.assertEqual(fx.credited, 1_953_125)
        self.assertEqual(fx.pool, 498_046_875)
        self.assertEqual(fx.accounts, [("A", Account(1_953_125, 10))])
        self.assertEqual(fx.payouts, [])
        self.assertFalse(fx.scaled)

    def test_second_block_uses_the_carried_pool(self):
        led = Ledger()
        led.commit(apply(led, 1, D, S, [("A", D)], IV))
        # pool = 498,046,875 + 500,000,000 = 998,046,875; / 256 = 3,898,620.6 -> 3,898,620
        fx = apply(led, 2, D, S, [("B", D)], IV)
        self.assertEqual(fx.credited, 3_898_620)
        self.assertEqual(fx.pool, 998_046_875 - 3_898_620)

    def test_thirty_two_equal_shares_take_one_eighth(self):
        shares = [("A", D)] + [(f"m{i}", D) for i in range(31)]
        fx = apply(Ledger(), 5, D, S, shares, IV)
        self.assertEqual(fx.credited, 62_500_000)          # 32 * 1,953,125 = pool / 8
        self.assertEqual(fx.pool, 437_500_000)
        self.assertTrue(all(c == 1_953_125 for c in fx.share_credits))

    def test_same_owner_credits_accumulate(self):
        fx = apply(Ledger(), 5, D, S, [("A", D), ("A", D), ("B", D), ("A", D)], IV)
        self.assertEqual(dict(fx.accounts)["A"], Account(3 * 1_953_125, 5))
        self.assertEqual(dict(fx.accounts)["B"], Account(1_953_125, 5))

    def test_weight_is_proportional_and_capped_at_four_difficulties(self):
        led = Ledger()
        cases = (
            (10 * D, 7_812_500),      # capped: 500,000,000 * 4 / 256
            (4 * D, 7_812_500),
            (2 * D, 3_906_250),       # 500,000,000 * 2 / 256
            (D // 2, 976_562),        # 976,562.5 rounded down
            (3 * D + 1, 5_859_376),   # 500,000,000 * 3,000,001 / 256,000,000 = 5,859,376.95
        )
        for w, want in cases:
            fx = apply(led, 5, D, S, [("A", w)], IV)
            self.assertEqual(fx.credited, want, w)

    def test_zero_difficulty_counts_as_one(self):
        # difficulty.max(1): denominator 256, cap 4; weight 1 -> pool / 256
        fx = apply(Ledger(), 5, 0, S, [("A", 1)], IV)
        self.assertEqual(fx.credited, 1_953_125)

    def test_scaling_with_257_equal_shares(self):
        # raw credits 257 * 1,953,125 = 501,953,125 > 500,000,000, so each becomes
        # 500,000,000 * 1,953,125 / 501,953,125 = 500,000,000 / 257 = 1,945,525.29 -> 1,945,525
        # and 500,000,000 - 257 * 1,945,525 = 75 stays in the pool
        shares = [("F", D)] + [("B", D)] * 256
        fx = apply(Ledger(), 5, D, S, shares, IV)
        self.assertTrue(fx.scaled)
        self.assertEqual(fx.share_credits, [1_945_525] * 257)
        self.assertEqual(fx.credited, 499_999_925)
        self.assertEqual(fx.pool, 75)
        self.assertEqual(dict(fx.accounts)["B"].amount, 256 * 1_945_525)
        self.assertEqual(dict(fx.accounts)["F"].amount, 1_945_525)

    def test_scaling_with_heavy_shares(self):
        # header: 1 unit, 100 shares of 4 units each: 401 units against a budget of 256.
        # header 500,000,000 / 401 = 1,246,882.79; share 4 * 500,000,000 / 401 = 4,987,531.17
        shares = [("F", D)] + [("B", 4 * D)] * 100
        fx = apply(Ledger(), 5, D, S, shares, IV)
        self.assertTrue(fx.scaled)
        self.assertEqual(fx.share_credits[0], 1_246_882)
        self.assertEqual(fx.share_credits[1:], [4_987_531] * 100)
        self.assertEqual(fx.credited, 499_999_982)

    def test_leaving_out_others_raises_own_credit_only_when_scaled(self):
        led = Ledger(pool=40 * S)
        me = ("me", D)
        few = [(f"o{i}", D) for i in range(31)]
        many = [(f"o{i}", D) for i in range(256)]
        alone = apply(led, 10, D, 0, [me], IV).share_credits[0]
        self.assertEqual(apply(led, 10, D, 0, [me] + few, IV).share_credits[0], alone)   # within budget: no effect
        self.assertLess(apply(led, 10, D, 0, [me] + many, IV).share_credits[0], alone)   # scaled: diluted (R-2)

    def test_credits_never_exceed_the_pool(self):
        rnd = random.Random(7)
        for _ in range(300):
            pool = rnd.randint(0, 10**12)
            d = rnd.randint(1, 10**9)
            shares = [(rnd.randint(0, 5), rnd.randint(1, 6 * d)) for _ in range(rnd.randint(1, 257))]
            fx = apply(Ledger(pool=pool), 400, d, rnd.randint(0, 10**9), shares, IV)
            self.assertEqual(sum(fx.share_credits), fx.credited)
            self.assertEqual(sum(fx.per_owner.values()), fx.credited)
            self.assertLessEqual(fx.credited, fx.pool_before)
            self.assertEqual(fx.pool + fx.credited, fx.pool_before)

    def test_payout_waits_the_full_interval(self):
        led = Ledger()
        led.commit(apply(led, 1, D, S, [("A", D)], IV))
        self.assertEqual(led.account("A"), Account(1_953_125, 1))
        # height 360: accounts with since <= 0 are due: none
        fx = apply(led, 360, D, 0, [], IV)
        self.assertEqual(fx.payouts, [])
        # height 361: since 1 <= 361 - 360. The block's own credit is paid with it.
        fx = apply(led, 361, D, 0, [("A", D)], IV)
        own = (498_046_875) // 256            # 1,945,495
        self.assertEqual(own, 1_945_495)
        self.assertEqual(fx.payouts, [("A", 1_953_125 + own)])
        self.assertEqual(fx.accounts, [("A", None)])
        led.commit(fx)
        self.assertIsNone(led.account("A"))
        # the next credit opens a new account with a new `since`
        led.commit(apply(led, 362, D, 0, [("A", D)], IV))
        self.assertEqual(led.account("A").since, 362)

    def test_payouts_are_ordered_by_since_then_owner(self):
        led = Ledger(accounts={"b": Account(5, 2), "a": Account(7, 2), "c": Account(9, 1), "d": Account(1, 50)})
        fx = apply(led, 362, D, 0, [], IV)
        self.assertEqual(fx.payouts, [("c", 9), ("a", 7), ("b", 5)])

    def test_overflow_is_an_error(self):
        with self.assertRaises(RewardError):
            apply(Ledger(pool=U64_MAX), 1, D, 1, [], IV)
        led = Ledger(pool=U64_MAX // 2, accounts={"A": Account(U64_MAX - 5, 1)})
        with self.assertRaises(RewardError):
            apply(led, 2, D, 0, [("A", 4 * D)], IV)


# --------------------------------------------------------------------------- upstream fixtures
def upstream_simulate(fractions, blocks):
    """reward.rs:253-281 `simulate`: shares in exact proportion, SHARE_RATIO per block."""
    d = 1_000_000
    led = Ledger()
    paid = [0] * len(fractions)
    minted = 0
    owners = [bytes([i + 1]) * 32 for i in range(len(fractions))]
    total = sum(fractions)
    carry = [0] * len(fractions)
    for h in range(1, blocks + 1):
        shares = []
        for i, f in enumerate(fractions):
            carry[i] += f * SHARE_RATIO
            while carry[i] >= total:
                carry[i] -= total
                shares.append((owners[i], share_difficulty(d) * SHARE_RATIO))
        inflow = subsidy(h)
        minted += inflow
        fx = apply(led, h, d, inflow, shares, IV)
        for owner, value in fx.payouts:
            paid[owners.index(owner)] += value
        led.commit(fx)
    unpaid = led.pool() + led.unpaid()
    return paid, minted, unpaid


class UpstreamFixtures(unittest.TestCase):
    def test_rewards_follow_hashrate_and_conserve_supply(self):
        # reward.rs:283-295
        fractions = [880, 100, 10, 10]
        paid, minted, unpaid = upstream_simulate(fractions, 3 * IV)
        total_paid = sum(paid)
        self.assertEqual(total_paid + unpaid, minted, "no coin created or lost")
        for i, f in enumerate(fractions):
            share = paid[i] / total_paid
            self.assertLess(abs(share - f / 1000.0), 0.004, f"miner {i}: {share}")
        self.assertGreater(paid[2], 0, "a 1% miner is paid too")

    def test_excluding_other_shares_does_not_raise_own_credit(self):
        # reward.rs:297-320
        led = Ledger(pool=40 * INITIAL_SUBSIDY)
        d = 1_000_000
        me = (bytes([9]) * 32, d)
        others = [(bytes([i + 20]) * 32, d) for i in range(31)]
        alone = apply(led, 10, d, 0, [me], IV)
        shared = apply(led, 10, d, 0, [me] + others, IV)

        def mine(fx):
            return dict(fx.accounts)[me[0]].amount

        self.assertEqual(mine(alone), mine(shared))
        self.assertEqual(mine(alone), 40 * INITIAL_SUBSIDY // 256)      # 78,125,000

    def test_payouts_are_bounded_and_ordered(self):
        # reward.rs:322-342
        led = Ledger(pool=0)
        for i in range(200):
            owner = i.to_bytes(4, "big") + bytes(28)
            led.accounts[owner] = Account(1, i % 3)
        fx = apply(led, IV + 5, 1000, 0, [], IV)
        self.assertEqual(len(fx.payouts), MAX_PAYOUTS_PER_BLOCK)
        self.assertTrue(all(a is None for _, a in fx.accounts))
        # the 64 paid are the oldest: all 67 accounts with since 0 come before any other
        paid = {o for o, _ in fx.payouts}
        since0 = sorted(o for o, a in led.accounts.items() if a.since == 0)
        self.assertEqual(paid, set(since0[:64]))

    def test_extreme_difficulties_do_not_overflow(self):
        # reward.rs:344-354
        pool = U64_MAX // 2
        d = U128_MAX // 64
        fx = apply(Ledger(pool=pool), 1, d, 0, [(b"\x01" * 32, d), (b"\x02" * 32, U128_MAX)], IV)
        self.assertLessEqual(fx.credited, pool)
        self.assertEqual(fx.pool + fx.credited, pool)
        # by hand: the denominator 256 * d saturates at u128::MAX, which is 64 * d + 63, so
        # the first share gets pool * d / (64 d) = pool / 64 and the second, capped at 4 d,
        # gets pool / 16 (both rounded down after the common shift)
        self.assertEqual(fx.share_credits[0], pool // 64)
        self.assertEqual(fx.share_credits[1], pool // 16)


if __name__ == "__main__":
    unittest.main()
