"""Scenario (i): can a private chain with chosen timestamps out-work the
honest chain with less hashrate?

Expected work per hash is 1 under every rule and every timestamp strategy:
a block of difficulty `d` takes `d` hashes on average and adds `d` to the
cumulative work (measured in experiment `workhash`). What a rule can change
is the variance. If timestamps let a private chain raise its own difficulty
steeply, most of the chain's work sits in its last few blocks, and a miner
with a fraction `f < 1` of the honest work has a real chance of finding them
early ("difficulty raising", Bahack 2013). Fork choice is by cumulative
work, so that chance is a chance of replacing the honest chain.

Model. The honest chain did `w = z * D` work since the fork point (`z`
blocks at the difficulty `D` of the fork point). The private miner has a
budget of `K = f * w` hashes. It stamps its first `j` blocks with the lowest
valid timestamp and all later ones 60 seconds apart ("ladder, then
plateau"). Such timestamps are fixed in advance, so the difficulties `d_1,
d_2, ...` of the private chain are known numbers and the hashes needed are
`sum(d_i * E_i)` with independent standard exponentials `E_i`. The miner
wins if its chain passes `w` within the budget:

    P_j = P( sum over i <= L of d_i * E_i <= K ),   L = first i with d_1 + .. + d_i > w.

By Markov's inequality no strategy at all can exceed `P = f` (the expected
work of `K` hashes is `K`); the question is how close timestamps get to it.

`P_j` is estimated by Monte Carlo with the largest term integrated out
exactly, and bounded from above by the Chernoff bound, which is rigorous and
is what the tables show when the probability is too small to sample.
"""

from __future__ import annotations

import math
import random
from typing import Dict, List, Optional, Tuple

from .consts import T
from .rules import Rule, TsRule


def ladder(rule: Rule, tsr: TsRule, base_ts: List[int], base_d: List[int], initial: int, j: int, w: int, max_len: int = 6000) -> Tuple[List[int], bool]:
    """Difficulties of a private chain on top of `base`: `j` lowest stamps,
    then stamps 60 s apart, until its work exceeds `w`. Returns the list and
    whether it got there within `max_len` blocks."""
    ts, d = list(base_ts), list(base_d)
    seq: List[int] = []
    cum = 0
    while cum <= w and len(seq) < max_len:
        dn = rule.next(ts, d, initial)
        lo = tsr.lo(ts)
        if len(seq) < j:
            stamp = lo
        else:
            stamp = ts[-1] + T
            if stamp < lo:
                stamp = lo
        ts.append(stamp)
        d.append(dn)
        seq.append(dn)
        cum += dn
    return seq, cum > w


def chernoff(seq: List[int], budget: float) -> float:
    """Upper bound of P(sum d_i E_i <= budget): min over s > 0 of
    exp(s * budget - sum ln(1 + s d_i))."""
    total = float(sum(seq))
    if total <= budget:
        return 1.0
    ds = [float(x) for x in seq]

    def grad(s: float) -> float:  # derivative of the exponent
        return budget - math.fsum(x / (1.0 + s * x) for x in ds)

    lo, hi = 0.0, 1.0 / max(ds)
    while grad(hi) < 0:
        hi *= 2.0
        if hi > 1e30:
            break
    for _ in range(200):
        mid = (lo + hi) / 2
        if grad(mid) < 0:
            lo = mid
        else:
            hi = mid
    s = (lo + hi) / 2
    expo = s * budget - math.fsum(math.log1p(s * x) for x in ds)
    return min(1.0, math.exp(expo)) if expo > -745 else 0.0


def chernoff_log10(seq: List[int], budget: float) -> float:
    """log10 of the Chernoff bound (finite also when the bound underflows)."""
    total = float(sum(seq))
    if total <= budget:
        return 0.0
    ds = [float(x) for x in seq]

    def grad(s: float) -> float:
        return budget - math.fsum(x / (1.0 + s * x) for x in ds)

    lo, hi = 0.0, 1.0 / max(ds)
    while grad(hi) < 0:
        hi *= 2.0
        if hi > 1e30:
            break
    for _ in range(200):
        mid = (lo + hi) / 2
        if grad(mid) < 0:
            lo = mid
        else:
            hi = mid
    s = (lo + hi) / 2
    expo = s * budget - math.fsum(math.log1p(s * x) for x in ds)
    return min(0.0, expo / math.log(10))


def mc_probability(seq: List[int], budget: float, samples: int, seed: int) -> Tuple[float, float]:
    """Monte Carlo estimate of P(sum d_i E_i <= budget) and its standard
    error. The largest term is integrated out: the estimate is the mean of
    `1 - exp(-(budget - rest) / d_max)` over samples of the other terms."""
    rng = random.Random(seed)
    k = max(range(len(seq)), key=lambda i: seq[i])
    dmax = float(seq[k])
    # group equal difficulties: a sum of c exponentials is a gamma variate
    groups: Dict[int, int] = {}
    for i, x in enumerate(seq):
        if i != k:
            groups[x] = groups.get(x, 0) + 1
    singles = [float(x) for x, c in groups.items() if c == 1]
    multi = [(float(x), c) for x, c in groups.items() if c > 1]
    expo, gam = rng.expovariate, rng.gammavariate
    acc = 0.0
    acc2 = 0.0
    for _ in range(samples):
        rest = 0.0
        for x in singles:
            rest += x * expo(1.0)
            if rest > budget:
                break
        if rest <= budget:
            for x, c in multi:
                rest += x * gam(c, 1.0)
                if rest > budget:
                    break
        v = 1.0 - math.exp(-(budget - rest) / dmax) if rest < budget else 0.0
        acc += v
        acc2 += v * v
    mean = acc / samples
    var = max(0.0, acc2 / samples - mean * mean)
    return mean, math.sqrt(var / samples)


J_GRID = list(range(0, 31)) + [35, 40, 45, 50, 60, 70, 80, 100, 125, 150, 200, 300, 500, 800]


def ladders(rule: Rule, tsr: TsRule, base_ts: List[int], base_d: List[int], initial: int, level: int, z: int) -> List[Tuple[int, List[int]]]:
    """The private chains of the search: one per `j` of `J_GRID` that reaches
    the work of `z` honest blocks of difficulty `level`; equal chains once."""
    w = z * level
    out: List[Tuple[int, List[int]]] = []
    seen = set()
    for j in J_GRID:
        seq, ok = ladder(rule, tsr, base_ts, base_d, initial, j, w)
        if not ok:
            continue
        key = tuple(seq)
        if key in seen:
            continue
        seen.add(key)
        out.append((j, seq))
    return out


def best_ladder(chains: List[Tuple[int, List[int]]], budget: float, samples: int, seed: int) -> Dict[str, Optional[float]]:
    """Of `chains`, the one with the highest chance of being completed with
    `budget` hashes. The three with the highest Chernoff bound are sampled
    (when the bound is above 1e-7); `p` is the highest estimate, `log10_bound`
    the Chernoff bound of the chain reported."""
    if not chains:
        return {"best_j": None, "log10_bound": None, "p": None, "p_se": None, "blocks": None, "top_share": None}
    scored = sorted(((chernoff_log10(seq, budget), j, seq) for j, seq in chains), key=lambda x: -x[0])
    best = None
    for lb, j, seq in scored[:3]:
        if lb > -7.0:
            p, se = mc_probability(seq, budget, samples, seed + j)
        else:
            p, se = None, None
        cand = {"best_j": j, "log10_bound": lb, "p": p, "p_se": se, "blocks": len(seq), "top_share": max(seq) / sum(seq)}
        if best is None or (p is not None and (best["p"] is None or p > best["p"])):
            best = cand
    return best


def steady_base(initial: int, blocks: int = 300, t0: int = 1_796_342_400) -> Tuple[List[int], List[int]]:
    """A perfectly regular chain at the initial difficulty: the fork point
    "at the tip" (every rule here keeps such a chain at `initial`)."""
    return [t0 + i * T for i in range(blocks + 1)], [initial] * (blocks + 1)


__all__ = ["ladder", "ladders", "chernoff", "chernoff_log10", "mc_probability", "best_ladder", "steady_base", "J_GRID"]
