"""One simulated run of each scenario; returns a dictionary of metrics.

Conventions used by every scenario:

- The steady ("honest") miners have hashrate `H_UNIT` (1 MH/s) unless a
  scenario says otherwise; the difficulty that hashrate justifies is
  `D_UNIT = H_UNIT * 60`. Difficulties are reported as multiples of it.
- "Settled" means: the first block that begins a run of `SETTLE_RUN` (20)
  consecutive blocks whose difficulty is within 20 percent of the level the
  hashrate then mining justifies. The time reported is the true time at
  which the parent of that block was found (the moment from which blocks
  come at 48 to 72 seconds in expectation).
- A metric is `None` when the event did not happen within the horizon of the
  run; the summaries count these separately (`missing`).
"""

from __future__ import annotations

import math
from typing import Dict, List, Optional

from .consts import D_UNIT, GENESIS_TS, H_UNIT, T
from .engine import Miner, Sim
from .rules import parse_candidate
from .strategies import make_strategy, true_time

SETTLE_RUN = 20
BAND_LO, BAND_HI = 0.8, 1.2
DAY = 86_400.0
MAX_BLOCKS = 60_000  # guard: a run that produces more blocks than this is cut and flagged


def settle_index(d: List[int], start: int, level: float, run: int = SETTLE_RUN) -> Optional[int]:
    """Height of the first block at or after `start` that begins `run`
    consecutive blocks with difficulty within 20 percent of `level`."""
    lo, hi = BAND_LO * level, BAND_HI * level
    streak = 0
    for i in range(start, len(d)):
        if lo <= d[i] <= hi:
            streak += 1
            if streak >= run:
                return i - run + 1
        else:
            streak = 0
    return None


def fastest_stretch(found: List[float], start: int, n: int = 20) -> Optional[float]:
    """Mean seconds per block of the fastest `n` consecutive blocks from height `start`."""
    best = None
    for i in range(start, len(found) - n):
        v = found[i + n] - found[i]
        if best is None or v < best:
            best = v
    return None if best is None else best / n


def blocks_within(found: List[float], start_height: int, t0: float, seconds: float) -> int:
    """Blocks with height > start_height found in (t0, t0 + seconds]."""
    end = t0 + seconds
    n = 0
    for i in range(start_height + 1, len(found)):
        if found[i] <= end:
            n += 1
        else:
            break
    return n


def _run_until_settled(sim: Sim, miners, level: float, start_height: int, min_blocks: int, max_days: int) -> Optional[int]:
    """Extend the run day by day until settled (and `min_blocks` found after
    `start_height`), up to `max_days` further days."""
    for _ in range(max_days):
        idx = settle_index(sim.d, start_height + 1, level)
        if idx is not None and sim.height - start_height >= min_blocks:
            return idx
        if sim.height - start_height > MAX_BLOCKS:
            return idx
        sim.run(miners, seconds=DAY, blocks=MAX_BLOCKS)
    return settle_index(sim.d, start_height + 1, level)


# ---------------------------------------------------------------------------
# (a) steady state
# ---------------------------------------------------------------------------


def steady(cand: str, seed: int, blocks: int = 6_000, skip: int = 1_000) -> Dict[str, Optional[float]]:
    rule, tsr = parse_candidate(cand)
    sim = Sim(rule, tsr, D_UNIT, seed)
    sim.run([Miner(0, H_UNIT, true_time)], blocks=blocks)
    f, d = sim.found, sim.d
    iv = [f[i] - f[i - 1] for i in range(skip + 1, len(f))]
    n = len(iv)
    mean = math.fsum(iv) / n
    sd = math.sqrt(math.fsum((x - mean) ** 2 for x in iv) / (n - 1))
    lg = [math.log(d[i] / D_UNIT) for i in range(skip + 1, len(d))]
    lm = math.fsum(lg) / len(lg)
    lsd = math.sqrt(math.fsum((x - lm) ** 2 for x in lg) / (len(lg) - 1))
    out20 = sum(1 for i in range(skip + 1, len(d)) if not (BAND_LO * D_UNIT <= d[i] <= BAND_HI * D_UNIT)) / len(lg)
    siv = sorted(iv)
    return {
        "mean_interval": mean,
        "sd_interval": sd,
        "bias_pct": (mean / T - 1) * 100,
        "sd_log_d_pct": lsd * 100,
        "mean_d": math.fsum(d[skip + 1 :]) / len(lg) / D_UNIT,
        "out20_pct": out20 * 100,
        "p99_interval": siv[int(0.99 * (n - 1))],
        "max_interval": siv[-1],
    }


# ---------------------------------------------------------------------------
# (b) launch
# ---------------------------------------------------------------------------

GROW = [(3600.0, 1.0), (7200.0, 2.0), (18000.0, 5.0)]  # (duration, hashrate multiple); then 20x
GROW_FINAL = 20.0


def launch(cand: str, k_num: int, k_den: int, variant: str, seed: int) -> Dict[str, Optional[float]]:
    """A new chain whose initial difficulty is `k_num / k_den` times what the
    first miner's hashrate justifies.

    Variants: `one` (one miner, constant); `gap6h` and `gap3d` (as `one`, but
    mining starts 6 hours or 3 days after the genesis timestamp; initial
    difficulty as given); `grow` (the hashrate doubles after 1 hour, is 5
    times after 3 hours and 20 times after 8 hours)."""
    rule, tsr = parse_candidate(cand)
    initial = max(1, D_UNIT * k_num // k_den)
    gap = {"gap6h": 6 * 3600.0, "gap3d": 3 * DAY}.get(variant, 0.0)
    t0 = GENESIS_TS + gap
    sim = Sim(rule, tsr, initial, seed, start=t0)
    out: Dict[str, Optional[float]] = {}
    if variant == "grow":
        for dur, mult in GROW:
            sim.run([Miner(0, H_UNIT * mult, true_time)], seconds=dur, blocks=MAX_BLOCKS)
        final = [Miner(0, H_UNIT * GROW_FINAL, true_time)]
        t_final = sim.now
        h_final = sim.height
        sim.run(final, seconds=3 * DAY - (sim.now - t0), blocks=MAX_BLOCKS)
        level = D_UNIT * GROW_FINAL
        idx = _run_until_settled(sim, final, level, h_final, SETTLE_RUN, 60)
        out["settle_h"] = None if idx is None else (sim.found[idx - 1] - t_final) / 3600.0
    else:
        miners = [Miner(0, H_UNIT, true_time)]
        sim.run(miners, seconds=3 * DAY, blocks=MAX_BLOCKS)
        level = D_UNIT
        idx = _run_until_settled(sim, miners, level, 0, SETTLE_RUN, 87)
        if idx is None:
            out["settle_h"] = None
            out["surplus_settle"] = None
        else:
            t_s = sim.found[idx - 1] - t0
            out["settle_h"] = t_s / 3600.0
            out["surplus_settle"] = (idx - 1) - t_s / T
    f = sim.found
    out["first_block_h"] = (f[1] - t0) / 3600.0 if len(f) > 1 else None
    out["surplus_24h"] = blocks_within(f, 0, t0, DAY) - DAY / T
    out["surplus_72h"] = blocks_within(f, 0, t0, 3 * DAY) - 3 * DAY / T
    out["fastest20_s"] = fastest_stretch(f, 1)
    out["slowest_block_h"] = max(f[i] - f[i - 1] for i in range(1, len(f))) / 3600.0 if len(f) > 1 else None
    if len(sim.d) > 3:
        out["min_d"] = min(sim.d[3:]) / level
        out["max_d"] = max(sim.d[3:]) / level
        out["min_d_abs"] = float(min(sim.d[3:]))
    out["cut"] = 1.0 if sim.height > MAX_BLOCKS else 0.0
    return out


# ---------------------------------------------------------------------------
# (c), (d), (e) a large miner joins and leaves
# ---------------------------------------------------------------------------


def join_leave(
    cand: str,
    m: float,
    hours: float,
    stamps: str,
    seed: int,
    warm: int = 300,
) -> Dict[str, Optional[float]]:
    """Honest hashrate `H_UNIT` mines `warm` blocks from genesis (initial
    difficulty right for it). Then a miner with `m` times that hashrate joins
    for `hours` of true time, stamping its blocks by `stamps`; the honest
    miners keep stamping the true time. Then it leaves.

    The honest miners' random draws are the same for every candidate and
    every `stamps` with the same seed and `m`."""
    rule, tsr = parse_candidate(cand)
    sim = Sim(rule, tsr, D_UNIT, seed)
    honest = Miner(0, H_UNIT, true_time)
    if warm:
        sim.run([honest], blocks=warm)
    h0, t_start = sim.height, sim.now
    big = Miner(1, H_UNIT * m, make_strategy(stamps))
    sim.run([honest, big], seconds=hours * 3600.0, blocks=MAX_BLOCKS)
    h1, t_leave = sim.height, sim.now
    sim.run([honest], seconds=DAY, blocks=MAX_BLOCKS)
    idx = _run_until_settled(sim, [honest], D_UNIT, h1, 90 + SETTLE_RUN, 60)
    f, d, who = sim.found, sim.d, sim.who
    out: Dict[str, Optional[float]] = {}
    n_att = h1 - h0
    peak = max(d[h0 + 1 : min(len(d), h1 + 91)]) if len(d) > h0 + 1 else None
    out["peak"] = None if peak is None else peak / D_UNIT
    out["peak_over_justified"] = None if peak is None else peak / D_UNIT / (m + 1)
    if len(d) > h1 + 1:
        out["d_leave"] = d[h1 + 1] / D_UNIT
        out["first_expected_h"] = d[h1 + 1] / H_UNIT / 3600.0
        out["first_h"] = (f[h1 + 1] - t_leave) / 3600.0
    else:
        out["d_leave"] = out["first_expected_h"] = out["first_h"] = None
    out["next90_h"] = (f[h1 + 90] - t_leave) / 3600.0 if len(f) > h1 + 90 else None
    out["back20_h"] = None if idx is None else max(0.0, (f[idx - 1] - t_leave) / 3600.0)
    out["surplus_24h"] = blocks_within(f, h1, t_leave, DAY) - DAY / T
    out["attack_blocks_per_h"] = n_att / hours
    out["attacker_share_pct"] = 100.0 * sum(1 for i in range(h0 + 1, h1 + 1) if who[i] == 1) / n_att if n_att else None
    low = min(d[h1 + 1 :]) if len(d) > h1 + 1 else None
    out["min_d_after"] = None if low is None else low / D_UNIT
    out["fastest20_after_s"] = fastest_stretch(f, h1)
    return out


# ---------------------------------------------------------------------------
# (g) hopping
# ---------------------------------------------------------------------------

HOP_SKIP = 2_000


def hop(cand: str, m: float, theta: float, seed: int, blocks: int = 12_000, stamps: str = "true") -> Dict[str, Optional[float]]:
    """Steady miners (`H_UNIT`, true time) and a miner with `m` times that
    hashrate that mines a block only when its difficulty is at most `theta`
    times the level the steady miners alone justify."""
    rule, tsr = parse_candidate(cand)
    sim = Sim(rule, tsr, D_UNIT, seed)
    steady_m = Miner(0, H_UNIT, true_time)
    sim.run([steady_m], blocks=300)
    thr = theta * D_UNIT
    hopper = Miner(1, H_UNIT * m, make_strategy(stamps), gate=lambda dn, s: dn <= thr)
    # the first HOP_SKIP blocks with the hopper present are not measured: the
    # average difficulty moves to a new level, which under an absolute rule
    # shifts the chain against its schedule once
    sim.run([steady_m, hopper], blocks=HOP_SKIP)
    h0, t0 = sim.height, sim.now
    sim.run([steady_m, hopper], blocks=blocks)
    f, d, who = sim.found, sim.d, sim.who
    n = sim.height - h0
    total = sim.now - t0
    on_time = 0.0
    b_hop = 0
    iv = []
    for i in range(h0 + 1, sim.height + 1):
        dt = f[i] - f[i - 1]
        iv.append(dt)
        if d[i] <= thr:
            on_time += dt
        if who[i] == 1:
            b_hop += 1
    b_st = n - b_hop
    siv = sorted(iv)
    out: Dict[str, Optional[float]] = {
        "mean_interval": total / n,
        "issuance": n / (total / T),
        "p95_interval": siv[int(0.95 * (n - 1))],
        "p99_interval": siv[int(0.99 * (n - 1))],
        "max_interval_min": siv[-1] / 60.0,
        "hop_on_pct": 100.0 * on_time / total,
        "hop_block_share_pct": 100.0 * b_hop / n,
        "steady_income": b_st / (total / T),
    }
    if on_time > 0 and b_st > 0:
        out["hop_advantage"] = (b_hop / (m * on_time)) / (b_st / total)
    else:
        out["hop_advantage"] = None
    return out


# ---------------------------------------------------------------------------
# (h) split and rejoin
# ---------------------------------------------------------------------------


def split(cand: str, a: float, hours: float, seed: int) -> Dict[str, Optional[float]]:
    """A network of hashrate `H_UNIT` splits into a part with share `a` and a
    part with `1 - a` for `hours`, then rejoins. The side with more
    cumulative work wins; the other side's blocks are lost."""
    rule, tsr = parse_candidate(cand)
    base = Sim(rule, tsr, D_UNIT, seed)
    base.run([Miner(0, H_UNIT, true_time)], blocks=300)
    h0, t0 = base.height, base.now
    sides = []
    for j, share in enumerate((a, 1.0 - a)):
        s = Sim(rule, tsr, D_UNIT, seed * 2 + 1 + j)
        s.copy_chain_from(base)
        s.work = 0
        s.run([Miner(0, H_UNIT * share, true_time)], seconds=hours * 3600.0, blocks=MAX_BLOCKS)
        sides.append(s)
    small, large = sides
    winner = small if small.work > large.work else large
    loser = large if winner is small else small
    out: Dict[str, Optional[float]] = {
        "blocks_small": small.height - h0,
        "blocks_large": large.height - h0,
        "small_wins": 1.0 if winner is small else 0.0,
        "reorg_depth": loser.height - h0,
        "work_ratio": small.work / large.work if large.work else None,
        "small_blocks_per_h": (small.height - h0) / hours,
        "large_blocks_per_h": (large.height - h0) / hours,
        "small_d_end": small.d[-1] / (D_UNIT * a),
        "large_d_end": large.d[-1] / (D_UNIT * (1 - a)),
    }
    idx_small = settle_index(small.d, h0 + 1, D_UNIT * a)
    out["small_settle_h"] = None if idx_small is None else max(0.0, (small.found[idx_small - 1] - t0) / 3600.0)
    h1, t1 = winner.height, winner.now
    full = [Miner(0, H_UNIT, true_time)]
    winner.run(full, seconds=DAY, blocks=MAX_BLOCKS)
    idx = _run_until_settled(winner, full, D_UNIT, h1, SETTLE_RUN, 30)
    out["rejoin_settle_h"] = None if idx is None else max(0.0, (winner.found[idx - 1] - t1) / 3600.0)
    out["rejoin_surplus_24h"] = blocks_within(winner.found, h1, t1, DAY) - DAY / T
    span = hours * 3600.0 + DAY
    out["episode_surplus"] = (h1 - h0) + blocks_within(winner.found, h1, t1, DAY) - span / T
    out["fastest20_after_s"] = fastest_stretch(winner.found, h1)
    return out


# ---------------------------------------------------------------------------
# honest clocks under each timestamp rule
# ---------------------------------------------------------------------------

SKEWS = [-200.0, -60.0, -20.0, -5.0, 0.0, 0.0, 5.0, 20.0, 60.0, 200.0]


def clocks(cand: str, scenario: str, seed: int, blocks: int = 5_000) -> Dict[str, Optional[float]]:
    """Ten equal honest miners whose clocks are off by `SKEWS` seconds.

    Scenarios: `skew` (only them); `skew+future30` (in addition a miner with
    30 percent of the total hashrate that always stamps the latest valid
    time); `skew+low30` (the same miner stamps the lowest valid time)."""
    rule, tsr = parse_candidate(cand)
    sim = Sim(rule, tsr, D_UNIT, seed)
    miners = [Miner(j, H_UNIT / 10, true_time, off) for j, off in enumerate(SKEWS)]
    if scenario == "skew+future30":
        for mm in miners:
            mm.hashrate *= 0.7
        miners.append(Miner(99, H_UNIT * 0.3, make_strategy("latest")))
    elif scenario == "skew+low30":
        for mm in miners:
            mm.hashrate *= 0.7
        miners.append(Miner(99, H_UNIT * 0.3, make_strategy("lowest")))
    sim.run(miners, blocks=blocks)
    skip = 1_000
    f, d, who, ts = sim.found, sim.d, sim.who, sim.ts
    n = sim.height - skip
    honest_blocks = sum(1 for i in range(1, sim.height + 1) if who[i] != 99)
    lg = [math.log(d[i] / D_UNIT) for i in range(skip + 1, len(d))]
    lm = math.fsum(lg) / len(lg)
    off_by = [abs(ts[i] - f[i]) for i in range(skip + 1, len(ts)) if who[i] != 99]
    return {
        "mean_interval": (f[-1] - f[skip]) / n,
        "sd_log_d_pct": 100 * math.sqrt(math.fsum((x - lm) ** 2 for x in lg) / (len(lg) - 1)),
        "raised_pct": 100.0 * sim.adjusted_stamps / honest_blocks,
        "held_per_1000": 1000.0 * sim.held_blocks / sim.height,
        "held_mean_s": sim.held_seconds / sim.held_blocks if sim.held_blocks else 0.0,
        "honest_stamp_error_s": math.fsum(off_by) / len(off_by),
    }


__all__ = ["steady", "launch", "join_leave", "hop", "split", "clocks", "settle_index", "SETTLE_RUN"]
