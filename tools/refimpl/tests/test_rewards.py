"""Section 10: emission, mul_div, reward application, payout outpoints, supply invariant."""

from __future__ import annotations

import random
from typing import Dict, List, Tuple

from qbqref.errors import ValidationError
from qbqref.params import COIN, MAX_SUPPLY
from qbqref.rewards import (
    Account,
    Payout,
    RewardState,
    apply_rewards,
    block_inflow,
    commit_effects,
    issued_through,
    last_subsidy_height,
    mul_div,
    payout_outpoints,
    payout_txid,
    share_difficulty,
    subsidy,
)
from qbqref.tx import PayOut
from qbqref.validate import UtxoEntry, apply_payouts, utxo_total

from .util import RefTestCase, hand_hp, le

IV = 360


def owner(i: int) -> bytes:
    return bytes([i]) * 32


class Emission(RefTestCase):
    def test_subsidy_schedule(self) -> None:
        self.assertEqual(subsidy(0), 0)
        self.assertEqual(subsidy(1), 500_000_000)
        self.assertEqual(subsidy(2_100_000), 500_000_000)
        self.assertEqual(subsidy(2_100_001), 250_000_000)
        self.assertEqual(subsidy(4_200_000), 250_000_000)
        self.assertEqual(subsidy(4_200_001), 125_000_000)

    def test_last_non_zero_subsidy_is_at_60_900_000(self) -> None:
        self.assertEqual(last_subsidy_height(), 60_900_000)
        self.assertEqual(subsidy(60_900_000), 1)
        self.assertEqual(subsidy(60_900_001), 0)
        self.assertEqual(subsidy(60_900_000 - 2_100_000), 3)  # 500,000,000 >> 27

    def test_subsidy_is_zero_for_huge_heights(self) -> None:
        self.assertEqual(subsidy(134_400_000), 0)  # (h - 1) / 2,100,000 = 63
        self.assertEqual(subsidy(134_400_001), 0)  # (h - 1) / 2,100,000 = 64
        for h in (2**32, 2**62, 2**63, 2**63 + 1, 2**64 - 1):
            self.assertEqual(subsidy(h), 0)

    def test_total_emission(self) -> None:
        """Section 10: total issuance is 2,099,999,972,700,000 qubit."""
        total = sum(2_100_000 * (500_000_000 >> e) for e in range(64))
        self.assertEqual(total, 2_099_999_972_700_000)
        self.assertEqual(issued_through(60_900_000), 2_099_999_972_700_000)
        self.assertEqual(issued_through(2**63), 2_099_999_972_700_000)
        self.assertEqual(issued_through(2**64 - 1), 2_099_999_972_700_000)
        self.assertLess(2_099_999_972_700_000, MAX_SUPPLY)
        self.assertLess(MAX_SUPPLY - 2_099_999_972_700_000, COIN)

    def test_closed_form_matches_running_sum(self) -> None:
        s = 0
        for h in range(0, 5001):
            s += subsidy(h)
            self.assertEqual(issued_through(h), s)

    def test_closed_form_around_halvings(self) -> None:
        for e in range(0, 30):
            boundary = e * 2_100_000
            base = issued_through(boundary)
            self.assertEqual(issued_through(boundary + 1), base + subsidy(boundary + 1))
            self.assertEqual(issued_through(boundary + 2), base + 2 * subsidy(boundary + 1))
        self.assertEqual(issued_through(2_100_000), 10_500_000 * COIN)

    def test_block_inflow(self) -> None:
        self.assertEqual(block_inflow(1, [5, 7]), 500_000_012)
        self.assertRejects("overflow", block_inflow, 1, [2**64 - 1], exc=ValidationError)


class MulDiv(RefTestCase):
    def test_zero_divisor(self) -> None:
        self.assertEqual(mul_div(5, 7, 0), 0)
        self.assertEqual(mul_div(0, 0, 0), 0)

    def test_plain(self) -> None:
        self.assertEqual(mul_div(10, 3, 4), 7)
        self.assertEqual(mul_div(10, 4, 4), 10)
        self.assertEqual(mul_div(0, 3, 4), 0)
        self.assertEqual(mul_div(2**64 - 1, 2**63 - 1, 1), (2**64 - 1) * (2**63 - 1))

    def test_no_shift_just_below_2_63(self) -> None:
        self.assertEqual(mul_div(100, 2**63 - 1, 2**63 - 1), 100)
        self.assertEqual(mul_div(7, 2**63 - 1, 3), 7 * (2**63 - 1) // 3)

    def test_shift_at_2_63(self) -> None:
        # b = 2^63 forces one shift: b -> 2^62, c 3 -> 1.
        self.assertEqual(mul_div(7, 2**63, 3), 7 * 2**62)
        # c = 2^63 forces one shift: b 10 -> 5, c -> 2^62.
        self.assertEqual(mul_div(2**64 - 1, 10, 2**63), (2**64 - 1) * 5 // 2**62)
        self.assertEqual(mul_div(1000, 2**63, 2**63), 1000)

    def test_shifting_that_zeroes_c(self) -> None:
        self.assertEqual(mul_div(7, 2**63, 1), 0)  # c: 1 -> 0
        self.assertEqual(mul_div(7, 2**64, 3), 0)  # two shifts: c: 3 -> 1 -> 0
        self.assertEqual(mul_div(7, 2**127, 2**60), 0)  # 65 shifts
        self.assertEqual(mul_div(2**64 - 1, 2**128 - 1, 1), 0)

    def test_large_values(self) -> None:
        self.assertEqual(mul_div(1000, 2**128 - 1, 2**128 - 1), 1000)
        self.assertEqual(mul_div(1000, 2**127, 2**128 - 1), 1000 * (2**62) // (2**63 - 1))
        # b and c are shifted together until both are below 2^63.
        b, c = 3 * 2**100, 5 * 2**100
        shift = (5 * 2**100).bit_length() - 63
        self.assertEqual(mul_div(1000, b, c), 1000 * (b >> shift) // (c >> shift))

    def test_shift_rule_property(self) -> None:
        rng = random.Random(0x1001)
        for _ in range(2000):
            a = rng.randint(0, 2**64 - 1)
            b = rng.randint(0, 2 ** rng.randint(1, 128) - 1)
            c = rng.randint(0, 2 ** rng.randint(1, 128) - 1)
            bb, cc = b, c
            while bb >= 2**63 or cc >= 2**63:
                bb >>= 1
                cc >>= 1
            expected = 0 if c == 0 or cc == 0 else a * bb // cc
            self.assertEqual(mul_div(a, b, c), expected)
            if cc:
                self.assertLess(a * bb, 2**128)  # the 128-bit product cannot overflow

    def test_argument_ranges(self) -> None:
        self.assertRejects("int-out-of-range", mul_div, 2**64, 1, 1)
        self.assertRejects("int-out-of-range", mul_div, 1, 2**128, 1)
        self.assertRejects("int-out-of-range", mul_div, 1, 1, 2**128)


class Apply(RefTestCase):
    def test_single_own_share(self) -> None:
        """Own header with weight d earns pool * d / (8 * 32 * d) = pool / 256."""
        fx = apply_rewards(RewardState(), 1, 1000, subsidy(1), [(owner(1), 1000)], IV)
        self.assertEqual(fx.credited, 500_000_000 // 256)
        self.assertEqual(fx.pool, 500_000_000 - 500_000_000 // 256)
        self.assertEqual(fx.accounts, ((owner(1), Account(amount=500_000_000 // 256, since=1)),))
        self.assertEqual(fx.payouts, ())

    def test_weight_is_capped_at_four_times_difficulty(self) -> None:
        d = 1000
        base = apply_rewards(RewardState(pool=10**12), 1, d, 0, [(owner(1), 4 * d)], IV)
        more = apply_rewards(RewardState(pool=10**12), 1, d, 0, [(owner(1), 400 * d)], IV)
        self.assertEqual(base.credited, more.credited)
        self.assertEqual(base.credited, 10**12 * 4 // 256)

    def test_difficulty_zero_counts_as_one(self) -> None:
        a = apply_rewards(RewardState(pool=10**9), 1, 0, 0, [(owner(1), 1)], IV)
        b = apply_rewards(RewardState(pool=10**9), 1, 1, 0, [(owner(1), 1)], IV)
        self.assertEqual(a, b)

    def test_zero_credit_does_not_create_an_account(self) -> None:
        fx = apply_rewards(RewardState(pool=100), 5, 1000, 0, [(owner(1), 1000)], IV)
        self.assertEqual(fx.credited, 0)  # 100 / 256 = 0
        self.assertEqual(fx.accounts, ())
        self.assertEqual(fx.pool, 100)

    def test_credits_scaled_when_they_exceed_the_pool(self) -> None:
        d = 1000
        shares = [(owner(i + 1), 4 * d) for i in range(100)]  # 100 * pool/64 > pool
        pool = 64_000_000
        fx = apply_rewards(RewardState(pool=pool), 1, d, 0, shares, IV)
        raw = [mul_div(pool, 4 * d, 256 * d)] * 100
        total = sum(raw)
        scaled = [mul_div(pool, r, total) for r in raw]
        self.assertEqual(fx.credited, sum(scaled))
        self.assertLessEqual(fx.credited, pool)
        self.assertEqual(fx.pool + fx.credited, pool)

    def test_same_owner_credits_accumulate(self) -> None:
        d = 1000
        fx = apply_rewards(RewardState(pool=256_000), 7, d, 0, [(owner(1), d), (owner(2), d), (owner(1), d)], IV)
        self.assertEqual(dict(fx.accounts)[owner(1)], Account(amount=2000, since=7))
        self.assertEqual(dict(fx.accounts)[owner(2)], Account(amount=1000, since=7))

    def test_existing_account_keeps_since(self) -> None:
        state = RewardState(pool=256_000, accounts={owner(1): Account(amount=5, since=3)})
        fx = apply_rewards(state, 7, 1000, 0, [(owner(1), 1000)], IV)
        self.assertEqual(dict(fx.accounts)[owner(1)], Account(amount=1005, since=3))

    def test_payout_when_due(self) -> None:
        state = RewardState(pool=0, accounts={owner(1): Account(amount=50, since=10), owner(2): Account(amount=60, since=11)})
        early = apply_rewards(state, 10 + IV - 1, 1000, 0, [], IV)
        self.assertEqual(early.payouts, ())
        due = apply_rewards(state, 10 + IV, 1000, 0, [], IV)
        self.assertEqual(due.payouts, (Payout(owner=owner(1), value=50),))
        self.assertEqual(due.accounts, ((owner(1), None),))
        after = commit_effects(state, due)
        self.assertEqual(after.accounts, {owner(2): Account(amount=60, since=11)})

    def test_no_payout_before_the_first_interval(self) -> None:
        state = RewardState(pool=0, accounts={owner(1): Account(amount=50, since=0)})
        self.assertEqual(apply_rewards(state, IV - 1, 1000, 0, [], IV).payouts, ())
        self.assertEqual(len(apply_rewards(state, IV, 1000, 0, [], IV).payouts), 1)

    def test_payout_includes_credit_of_the_same_block(self) -> None:
        state = RewardState(pool=256_000, accounts={owner(1): Account(amount=50, since=10)})
        fx = apply_rewards(state, 10 + IV, 1000, 0, [(owner(1), 1000)], IV)
        self.assertEqual(fx.payouts, (Payout(owner=owner(1), value=1050),))
        self.assertEqual(fx.accounts, ((owner(1), None),))

    def test_payouts_are_bounded_and_ordered(self) -> None:
        accounts: Dict[bytes, Account] = {}
        for i in range(200):
            accounts[i.to_bytes(4, "big") + bytes(28)] = Account(amount=1 + i, since=i % 3)
        state = RewardState(pool=0, accounts=accounts)
        fx = apply_rewards(state, IV + 5, 1000, 0, [], IV)
        self.assertEqual(len(fx.payouts), 64)
        self.assertTrue(all(a is None for _, a in fx.accounts))
        keys = [(accounts[p.owner].since, p.owner) for p in fx.payouts]
        self.assertEqual(keys, sorted(keys))
        expected = sorted(((a.since, o) for o, a in accounts.items()))[:64]
        self.assertEqual(keys, expected)
        self.assertTrue(all(since == 0 for since, _ in keys))  # 67 accounts have since = 0

    def test_excluding_other_shares_does_not_raise_own_credit(self) -> None:
        d = 1_000_000
        state = RewardState(pool=40 * 500_000_000)
        me = (owner(9), d)
        others = [(owner(20 + i), d) for i in range(31)]
        alone = apply_rewards(state, 10, d, 0, [me], IV)
        shared = apply_rewards(state, 10, d, 0, [me] + others, IV)
        self.assertEqual(dict(alone.accounts)[owner(9)].amount, dict(shared.accounts)[owner(9)].amount)

    def test_extreme_difficulties_do_not_overflow(self) -> None:
        pool = (2**64 - 1) // 2
        d = (2**128 - 1) // 64
        fx = apply_rewards(RewardState(pool=pool), 1, d, 0, [(owner(1), d), (owner(2), 2**128 - 1)], IV)
        self.assertLessEqual(fx.credited, pool)
        self.assertEqual(fx.pool + fx.credited, pool)
        d = 2**128 - 1
        fx = apply_rewards(RewardState(pool=pool), 1, d, 0, [(owner(1), d), (owner(2), d), (owner(3), 1)], IV)
        self.assertEqual(fx.pool + fx.credited, pool)

    def test_pool_overflow_is_invalid(self) -> None:
        self.assertRejects(
            "reward-pool-overflow", apply_rewards, RewardState(pool=2**64 - 1), 1, 1, 1, [], IV, exc=ValidationError
        )

    def test_rewards_follow_hashrate(self) -> None:
        """Port of the upstream simulation: payouts are proportional to hashrate and nothing is lost."""
        fractions = [880, 100, 10, 10]
        d = 1_000_000
        owners = [owner(i + 1) for i in range(len(fractions))]
        total = sum(fractions)
        carry = [0] * len(fractions)
        state = RewardState()
        paid = [0] * len(fractions)
        minted = 0
        for h in range(1, 3 * IV + 1):
            shares: List[Tuple[bytes, int]] = []
            for i, f in enumerate(fractions):
                carry[i] += f * 32
                while carry[i] >= total:
                    carry[i] -= total
                    shares.append((owners[i], share_difficulty(d) * 32))
            inflow = subsidy(h)
            minted += inflow
            fx = apply_rewards(state, h, d, inflow, shares, IV)
            for p in fx.payouts:
                paid[owners.index(p.owner)] += p.value
            state = commit_effects(state, fx)
        total_paid = sum(paid)
        self.assertEqual(total_paid + state.pool + state.total_accounts(), minted)
        for i, f in enumerate(fractions):
            # |paid_i / total_paid - f / 1000| < 0.004, in integers
            self.assertLess(abs(paid[i] * 1000 - f * total_paid), 4 * total_paid)
        self.assertGreater(paid[2], 0)


class SupplyInvariant(RefTestCase):
    """Section 10.2: issued(h) = pool + sum(accounts) + sum(unspent outputs)."""

    def run_chain(self, seed: int, blocks: int, payout_interval: int) -> None:
        rng = random.Random(seed)
        state = RewardState()
        utxo: dict = {}
        owners = [owner(i + 1) for i in range(12)]
        parent = bytes(32)
        d = 1
        for h in range(1, blocks + 1):
            d = min(2**128 - 1, max(1, d * rng.choice([1, 1, 2, 3]) // rng.choice([1, 1, 2])))
            if rng.random() < 0.02:
                d = rng.choice([1, 2**64, 2**100, 2**127, 2**128 - 1])
            # Fees: some spends of existing outputs move value from the UTXO set to the pool.
            fees: List[int] = []
            for op in list(utxo):
                if rng.random() < 0.15:
                    entry = utxo.pop(op)
                    fee = rng.randint(0, entry.output.value)
                    fees.append(fee)
                    if entry.output.value - fee:
                        change = PayOut(entry.output.value - fee, entry.output.commitment)
                        utxo[(rng.randbytes(32), 0)] = UtxoEntry(change, h)
            shares = [(rng.choice(owners), d)]
            for _ in range(rng.choice([0, 0, 1, 3, 40, 256])):
                w = rng.choice([d, d, max(1, d // 2), 4 * d if 4 * d < 2**128 else d, 2**128 - 1, 1])
                shares.append((rng.choice(owners), w))
            fx = apply_rewards(state, h, d, block_inflow(h, fees), shares, payout_interval)
            state = commit_effects(state, fx)
            utxo = apply_payouts(utxo, parent, h, fx.payouts)
            parent = hand_hp("test/parent", parent, le(h, 8))
            self.assertEqual(
                state.pool + state.total_accounts() + utxo_total(utxo),
                issued_through(h),
                msg=f"height {h}",
            )
            self.assertTrue(all(a.amount > 0 for a in state.accounts.values()))
            self.assertLessEqual(len(fx.payouts), 64)

    def test_supply_invariant_devnet_interval(self) -> None:
        self.run_chain(seed=0x1002, blocks=400, payout_interval=4)

    def test_supply_invariant_mainnet_interval(self) -> None:
        self.run_chain(seed=0x1003, blocks=900, payout_interval=360)

    def test_supply_invariant_across_a_halving(self) -> None:
        """Start just before the first halving with the exact issued amount in the pool."""
        rng = random.Random(0x1004)
        start = 2_100_000 - 20
        state = RewardState(pool=issued_through(start))
        paid = 0
        for h in range(start + 1, start + 60):
            shares = [(owner(rng.randint(1, 5)), 1000) for _ in range(rng.randint(1, 20))]
            fx = apply_rewards(state, h, 1000, subsidy(h), shares, 4)
            paid += sum(p.value for p in fx.payouts)
            state = commit_effects(state, fx)
            self.assertEqual(state.pool + state.total_accounts() + paid, issued_through(h))


class PayoutOutpoints(RefTestCase):
    def test_payout_txid_layout(self) -> None:
        p = b"\x33" * 32
        self.assertEqual(payout_txid(p, 77), hand_hp("Qubiqoin/payout/v1", p, le(77, 8)))

    def test_outpoints_are_indexed_from_zero(self) -> None:
        p = b"\x33" * 32
        ops = payout_outpoints(p, 77, 3)
        self.assertEqual(ops, [(payout_txid(p, 77), 0), (payout_txid(p, 77), 1), (payout_txid(p, 77), 2)])

    def test_outpoint_differs_per_branch_and_height(self) -> None:
        self.assertNotEqual(payout_txid(b"\x33" * 32, 77), payout_txid(b"\x34" * 32, 77))
        self.assertNotEqual(payout_txid(b"\x33" * 32, 77), payout_txid(b"\x33" * 32, 78))

    def test_reward_outputs_enter_the_utxo_set(self) -> None:
        p = b"\x33" * 32
        utxo = apply_payouts({}, p, 77, [Payout(owner(1), 5), Payout(owner(2), 6)])
        entry = utxo[(payout_txid(p, 77), 1)]
        self.assertTrue(entry.is_reward)
        self.assertEqual(entry.height, 77)
        self.assertEqual(entry.output.encode(), b"\x00" + le(6, 8) + owner(2))
        self.assertEqual(utxo_total(utxo), 11)
