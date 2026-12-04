"""Deterministic discrete-event simulator of the share reward scheme.

What is exact
-------------
* The reward arithmetic (`reward.apply`, `reward.mul_div`), the share window,
  the 256-share body limit, the 4x weight cap, the proportional scaling, the
  payout rule and (in LWMA mode) the difficulty rule and the timestamp rule
  are the upstream integer algorithms.
* The honest template policy is the upstream one (`consensus.rs:477-492`,
  `node.rs:183-187`): of the pending shares a node knows, the oldest first
  (by height, then hash), at most 256; the block body is ordered by hash.

What is modelled
----------------
* Mining is a Poisson process. Every "event" is a header that meets the share
  target; it is a block with probability share_difficulty / difficulty.
* A block found at time t is known to its finder at t and to everybody else at
  t + block_delay. A header found by a miner that does not know the new tip
  yet is a share of the old height (upstream: "a block that lost a race still
  earns as a share", `rpc.rs:1112`); the earliest block always wins the race.
* A released share is known to its owner when found and to everybody else
  share_delay seconds after its release.
* An honest miner's template is rebuilt when it learns of a new tip and then
  every `template_refresh` seconds (upstream rebuilds a cached template only
  after 10 s, `rpc.rs:924-926`); a block carries the template that was current
  when its nonce was found. Strategic miners run their own software and use
  an up-to-date template.

The event stream (times, which miner, whether a header is a block, the hash
order of shares, fees) depends only on the seed and the hashrates, never on
the strategies. Two runs with the same seed therefore see the same headers and
the same blocks, and differ only in who includes what and when (common random
numbers), which is what makes the paired comparisons tight.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field

import numpy as np

from .difficulty import median_time_past, next_difficulty
from .params import (
    LWMA_WINDOW,
    MAX_FUTURE_DRIFT,
    MAX_SHARES_PER_BLOCK,
    MAX_SHARE_WEIGHT,
    PAYOUT_INTERVAL,
    POOL_SPREAD,
    SHARE_WINDOW,
    subsidy,
)
from .reward import Ledger, apply, share_difficulty

INF = float("inf")
_CHUNK = 1 << 16


class Share:
    """A header that meets the share target and is not a main-chain block."""

    __slots__ = ("height", "owner", "weight", "key", "found", "release", "done")

    def __init__(self, height, owner, weight, key, found):
        self.height = height    # height the header was mined for
        self.owner = owner      # miner index
        self.weight = weight    # difficulty of the main chain at that height
        self.key = key          # stands in for the header hash (ordering only)
        self.found = found      # time found
        self.release = found    # time broadcast (INF: withheld)
        self.done = False       # credited or expired


def _order_oldest(s):
    return (s.height, s.key)


def _order_hash(s):
    return s.key


def honest_pick(cands):
    """Upstream template policy: oldest first, at most 256."""
    if len(cands) > MAX_SHARES_PER_BLOCK:
        cands = sorted(cands, key=_order_oldest)[:MAX_SHARES_PER_BLOCK]
    return cands


@dataclass
class SimConfig:
    hashrates: list                       # hashes per second of every miner
    blocks: int                           # main-chain blocks to simulate
    seed: int = 1
    mode: str = "constant"                # "constant" or "lwma"
    initial_difficulty: int = 3_200_000
    block_delay: float = 2.0              # seconds until others learn of a block
    share_delay: float = 1.0              # seconds until others learn of a share
    template_refresh: float = 10.0        # honest template rebuild interval (0: instant)
    fee_mean: int = 0                     # mean fees per block (qubit)
    fee_dist: str = "const"               # "const" or "exp"
    payout_interval: int = PAYOUT_INTERVAL
    strategies: dict = field(default_factory=dict)   # miner index -> Strategy
    schedule: list = field(default_factory=list)     # [(height, hashrates)] applied after that block
    cycle: list = field(default_factory=list)        # [(blocks, hashrate multiplier)] repeated
    measure_from: int = 1                 # first mined height counted in share credits
    measure_to: int | None = None         # last mined height counted (default: blocks - 33)
    daily: bool = False                   # per-day credit and block counts
    day_blocks: int = 1440
    series: bool = False                  # per-block pool / difficulty / credit series
    validate: bool = False                # check every template against the consensus rules


class Simulator:
    def __init__(self, cfg: SimConfig):
        self.cfg = cfg
        n = len(cfg.hashrates)
        self.n = n
        self.rng = np.random.default_rng([cfg.seed, 0xB10C])
        self.fee_rng = np.random.default_rng([cfg.seed, 0xFEE])
        self.ledger = Ledger()
        self.pending: list = []
        self.block_delay = cfg.block_delay
        self.share_delay = cfg.share_delay
        self.template_refresh = cfg.template_refresh
        if cfg.mode not in ("constant", "lwma"):
            raise ValueError("mode must be 'constant' or 'lwma'")
        self.lwma = cfg.mode == "lwma"

        # chain state
        self.t = 0.0
        self.tip_height = 0
        self.tip_time = 0.0
        self.tip_finder = -1
        self.aware_time = 0.0
        self.d_tip = cfg.initial_difficulty
        self.hist = [(0, cfg.initial_difficulty)]       # (timestamp, difficulty), genesis first
        self.next_d = self._expected_difficulty()
        self.diffs = {0: cfg.initial_difficulty}        # height -> difficulty (recent heights)

        # hashrates
        self.base_rates = [float(x) for x in cfg.hashrates]
        self.mult = 1.0
        self.phase = 0
        self.cycle = list(cfg.cycle)
        self.cycle_len = sum(b for b, _ in self.cycle) if self.cycle else 0
        if self.cycle:
            self.mult = self.cycle[0][1]
        self._set_rates()
        self.schedule = sorted(cfg.schedule, key=lambda x: x[0])
        self._sched_i = 0

        # strategies
        self.strats = [None] * n
        for i, st in cfg.strategies.items():
            if st is not None and not st.is_honest:
                self.strats[i] = st
                st.bind(self, i)
        self._active = [st for st in self.strats if st is not None]

        # measurement
        self.m_from = cfg.measure_from
        self.m_to = cfg.measure_to if cfg.measure_to is not None else max(cfg.blocks - SHARE_WINDOW - 1, 0)
        nph = max(len(self.cycle), 1)
        self.share_credit = [[0] * n for _ in range(nph)]   # credit of headers mined in the window, by phase
        self.shares_found = [[0] * n for _ in range(nph)]   # share-target headers mined in the window (blocks included)
        self.shares_expired = [0] * n
        self.blocks_found = [0] * n
        self.credited = [0] * n          # all credits booked, by owner
        self.paid = [0] * n
        self.payout_count = [0] * n
        self.payouts: list = [[] for _ in range(n)]
        self.lag_sum = [0] * n
        self.lag_cnt = [0] * n
        self.n_scaled = 0
        self.n_full = 0
        self.n_capped_shares = 0         # credited shares whose weight exceeded 4 difficulties
        self.max_weight_ratio = 1.0      # largest weight / block difficulty among credited shares
        self.future_violations = 0
        self.minted = 0
        self.pool_sum = 0.0              # pool before credits (after inflow)
        self.pool_sq = 0.0
        self.pool_after_sum = 0.0
        self.pool_max = 0
        self.pool_min = None
        self.n_stat = 0
        self.unpaid_sum = [0.0] * n
        self.daily_credit = [[] for _ in range(n)] if cfg.daily else None
        self.daily_blocks = [[] for _ in range(n)] if cfg.daily else None
        self.series = None
        if cfg.series:
            self.series = {
                "pool_before": [], "pool_after": [], "shares": [], "difficulty": [],
                "time": [], "finder": [], "scaled": [], "credit": [[] for _ in range(n)],
            }

    # ------------------------------------------------------------------ helpers
    def _expected_difficulty(self) -> int:
        if not self.lwma:
            return self.cfg.initial_difficulty
        return next_difficulty(self.hist[-(LWMA_WINDOW + 1):], self.cfg.initial_difficulty)

    def _set_rates(self):
        rates = [r * self.mult for r in self.base_rates]
        self.total_rate = sum(rates)
        if self.total_rate <= 0:
            raise ValueError("total hashrate must be positive")
        cum = np.cumsum(np.array(rates, dtype=np.float64) / self.total_rate)
        cum[-1] = 2.0   # guard against rounding at the top
        self.cum = cum
        self.fractions = [r / self.total_rate for r in rates]

    def pool_before_next(self) -> int:
        """Pool the next block will credit against, its fees excluded (public state)."""
        return self.ledger.pool() + subsidy(self.tip_height + 1)

    def reference_pool(self) -> int:
        """Long-run mean of that pool under honest behaviour: 8 block inflows."""
        return POOL_SPREAD * (subsidy(self.tip_height + 1) + self.cfg.fee_mean)

    def _phase_of(self, height: int) -> int:
        """Cycle segment during which a header of this height was mined."""
        pos = (height - 1) % self.cycle_len
        acc = 0
        for i, (b, _) in enumerate(self.cycle):
            acc += b
            if pos < acc:
                return i
        return 0

    def _fee(self) -> int:
        cfg = self.cfg
        if cfg.fee_mean <= 0:
            return 0
        if cfg.fee_dist == "exp":
            return int(self.fee_rng.exponential(cfg.fee_mean))
        return cfg.fee_mean

    # ------------------------------------------------------------------ block
    def _make_block(self, m: int, t: float) -> bool:
        """Miner m finds block tip+1 at time t. Returns True if hashrates changed."""
        cfg = self.cfg
        h = self.tip_height + 1
        d = self.next_d
        st = self.strats[m]
        snap = t
        if st is None:
            r = self.template_refresh
            if r > 0:
                a = self.tip_time
                if m != self.tip_finder and self.tip_height > 0:
                    a += self.block_delay
                snap = a + math.floor((t - a) / r) * r
        sd = self.share_delay
        cands = [s for s in self.pending if (s.found if s.owner == m else s.release + sd) <= snap]
        if st is None:
            picked = honest_pick(cands)
        else:
            picked = st.select(cands, h, d)
        if len(picked) >= MAX_SHARES_PER_BLOCK:
            self.n_full += 1
        picked = sorted(picked, key=_order_hash)
        if cfg.validate:
            self._validate(picked, cands, h, d)

        shares = [(m, d)]
        shares.extend([(s.owner, s.weight) for s in picked])
        inflow = subsidy(h) + self._fee()
        self.minted += inflow
        fx = apply(self.ledger, h, d, inflow, shares, cfg.payout_interval)
        self.ledger.commit(fx)

        # ---- measurement
        credited = self.credited
        for o, c in fx.per_owner.items():
            credited[o] += c
        if fx.scaled:
            self.n_scaled += 1
        self.blocks_found[m] += 1
        m_from, m_to = self.m_from, self.m_to
        credits = fx.share_credits
        cyc = self.cycle
        sc = self.share_credit
        if m_from <= h <= m_to:
            sc[self.phase][m] += credits[0]
            self.shares_found[self.phase][m] += 1
        lag_sum, lag_cnt = self.lag_sum, self.lag_cnt
        cap_w = MAX_SHARE_WEIGHT * d
        i = 0
        for s in picked:
            i += 1
            s.done = True
            sh = s.height
            w = s.weight
            if w != d and h >= m_from:
                if w > cap_w:
                    self.n_capped_shares += 1
                if w > self.max_weight_ratio * d:
                    self.max_weight_ratio = w / d
            if m_from <= sh <= m_to:
                p = self._phase_of(sh) if cyc else 0
                o = s.owner
                sc[p][o] += credits[i]
                lag_sum[o] += h - sh
                lag_cnt[o] += 1
        for o, v in fx.payouts:
            self.paid[o] += v
            self.payout_count[o] += 1
            self.payouts[o].append((h, v))
        if h >= m_from:
            pb = float(fx.pool_before)
            self.pool_sum += pb
            self.pool_sq += pb * pb
            self.pool_after_sum += fx.pool
            if fx.pool > self.pool_max:
                self.pool_max = fx.pool
            if self.pool_min is None or fx.pool < self.pool_min:
                self.pool_min = fx.pool
            self.n_stat += 1
            us = self.unpaid_sum
            for o, a in self.ledger.accounts.items():
                us[o] += a.amount
        if self.daily_credit is not None:
            day = (h - 1) // cfg.day_blocks
            dc, db = self.daily_credit, self.daily_blocks
            if len(dc[0]) <= day:
                for j in range(self.n):
                    dc[j].append(0)
                    db[j].append(0)
            for o, c in fx.per_owner.items():
                dc[o][day] += c
            db[m][day] += 1
        if self.series is not None:
            se = self.series
            se["pool_before"].append(fx.pool_before)
            se["pool_after"].append(fx.pool)
            se["shares"].append(len(shares))
            se["difficulty"].append(d)
            se["time"].append(t)
            se["finder"].append(m)
            se["scaled"].append(1 if fx.scaled else 0)
            for j in range(self.n):
                se["credit"][j].append(fx.per_owner.get(j, 0))

        # ---- prune: a share of height s can enter block h+1 only if s + 32 > h + 1
        lo = h + 1 - SHARE_WINDOW
        keep = []
        expired = self.shares_expired
        for s in self.pending:
            if s.done:
                continue
            if s.height <= lo:
                s.done = True
                if m_from <= s.height <= m_to:
                    expired[s.owner] += 1
                continue
            keep.append(s)
        self.pending = keep

        # ---- chain state
        if self.lwma:
            ts = max(int(t), median_time_past(self.hist) + 1)
            if ts > int(t) + MAX_FUTURE_DRIFT:
                self.future_violations += 1
            self.hist.append((ts, d))
            if len(self.hist) > LWMA_WINDOW + 8:
                del self.hist[: len(self.hist) - (LWMA_WINDOW + 8)]
        self.tip_height = h
        self.tip_time = t
        self.tip_finder = m
        self.aware_time = t + self.block_delay
        self.d_tip = d
        self.diffs[h] = d
        self.diffs.pop(h - SHARE_WINDOW - 2, None)
        self.next_d = self._expected_difficulty()

        # ---- hashrate changes take effect for the round on top of block h
        changed = False
        if cyc:
            p = self._phase_of(h + 1)
            if p != self.phase:
                self.phase = p
                self.mult = cyc[p][1]
                changed = True
        while self._sched_i < len(self.schedule) and self.schedule[self._sched_i][0] <= h:
            self.base_rates = [float(x) for x in self.schedule[self._sched_i][1]]
            self._sched_i += 1
            changed = True
        if changed:
            self._set_rates()

        # ---- strategic miners react to the new tip when they learn of it
        for a in self._active:
            a.on_tip(t if a.me == m else t + self.block_delay)
        return changed

    def _validate(self, picked, cands, h, d):
        """Consensus checks on a template (check_share_context, consensus.rs:150-194)."""
        assert len(picked) <= MAX_SHARES_PER_BLOCK, "too many shares"
        known = set(map(id, cands))
        seen = set()
        last = -1
        for s in picked:
            assert id(s) in known, "share not known to the finder"
            assert not s.done, "share already credited"
            assert 1 <= s.height <= h and s.height + SHARE_WINDOW > h, "share outside the inclusion window"
            assert s.weight == (d if s.height == h else self.diffs[s.height]), "wrong share difficulty"
            assert id(s) not in seen, "duplicate share"
            assert s.key > last, "shares must be strictly ordered by hash"
            last = s.key
            seen.add(id(s))

    # ------------------------------------------------------------------ run
    def run(self) -> dict:
        cfg = self.cfg
        target = cfg.blocks
        rng = self.rng
        strats = self.strats
        any_strat = bool(self._active)
        cyc = bool(self.cycle)
        m_from, m_to = self.m_from, self.m_to
        found = self.shares_found
        t = self.t
        while self.tip_height < target:
            E = rng.standard_exponential(_CHUNK).tolist()
            um = rng.random(_CHUNK)
            UB = rng.random(_CHUNK).tolist()
            K = rng.integers(0, 1 << 62, _CHUNK).tolist()
            M = np.searchsorted(self.cum, um, side="right").tolist()
            k = 0
            # local copies of the round state
            tip_height = self.tip_height
            tip_finder = self.tip_finder
            aware_time = self.aware_time
            d_tip = self.d_tip
            next_d = self.next_d
            sdiff = share_difficulty(next_d)
            inv_rate = sdiff / self.total_rate
            p_block = sdiff / next_d
            pending = self.pending
            phase = self.phase
            while k < _CHUNK:
                t += E[k] * inv_rate
                m = M[k]
                if t < aware_time and m != tip_finder and tip_height > 0:
                    # still mining on the previous tip: a share of the old height
                    s = Share(tip_height, m, d_tip, K[k], t)
                    pending.append(s)
                    if m_from <= tip_height <= m_to:
                        found[self._phase_of(tip_height) if cyc else 0][m] += 1
                    if any_strat and strats[m] is not None:
                        strats[m].on_share(s)
                elif UB[k] < p_block:
                    if self._make_block(m, t):
                        M[k + 1:] = np.searchsorted(self.cum, um[k + 1:], side="right").tolist()
                    tip_height = self.tip_height
                    tip_finder = self.tip_finder
                    aware_time = self.aware_time
                    d_tip = self.d_tip
                    next_d = self.next_d
                    sdiff = share_difficulty(next_d)
                    inv_rate = sdiff / self.total_rate
                    p_block = sdiff / next_d
                    pending = self.pending
                    phase = self.phase
                    if tip_height >= target:
                        break
                else:
                    hh = tip_height + 1
                    s = Share(hh, m, next_d, K[k], t)
                    pending.append(s)
                    if m_from <= hh <= m_to:
                        found[phase][m] += 1
                    if any_strat and strats[m] is not None:
                        strats[m].on_share(s)
                k += 1
        self.t = t
        return self.result()

    # ------------------------------------------------------------------ output
    def result(self) -> dict:
        n = self.n
        nph = len(self.share_credit)
        share_credit = [sum(self.share_credit[p][i] for p in range(nph)) for i in range(n)]
        shares_found = [sum(self.shares_found[p][i] for p in range(nph)) for i in range(n)]
        ns = max(self.n_stat, 1)
        mean_pool = self.pool_sum / ns
        var_pool = max(self.pool_sq / ns - mean_pool * mean_pool, 0.0)
        res = {
            "blocks": self.tip_height,
            "time": self.t,
            "minted": self.minted,
            "pool_end": self.ledger.pool(),
            "unpaid_end": self.ledger.unpaid(),
            "paid": self.paid,
            "credited": self.credited,
            "share_credit": share_credit,
            "share_credit_phase": self.share_credit,
            "shares_found": shares_found,
            "shares_found_phase": self.shares_found,
            "shares_expired": self.shares_expired,
            "blocks_found": self.blocks_found,
            "payout_count": self.payout_count,
            "payouts": self.payouts,
            "lag_mean": [self.lag_sum[i] / self.lag_cnt[i] if self.lag_cnt[i] else None for i in range(n)],
            "n_scaled": self.n_scaled,
            "n_full": self.n_full,
            "n_capped_shares": self.n_capped_shares,
            "max_weight_ratio": self.max_weight_ratio,
            "future_violations": self.future_violations,
            "pool_before_mean": mean_pool,
            "pool_before_sd": math.sqrt(var_pool),
            "pool_after_mean": self.pool_after_sum / ns,
            "pool_after_max": self.pool_max,
            "pool_after_min": self.pool_min if self.pool_min is not None else 0,
            "unpaid_mean": [u / ns for u in self.unpaid_sum],
            "final_difficulty": self.next_d,
        }
        if self.daily_credit is not None:
            res["daily_credit"] = self.daily_credit
            res["daily_blocks"] = self.daily_blocks
        if self.series is not None:
            res["series"] = self.series
        return res


def run(cfg: SimConfig) -> dict:
    return Simulator(cfg).run()
