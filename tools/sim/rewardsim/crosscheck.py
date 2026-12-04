"""Independent closed-loop models (floating point, no network, no templates).

They share no code with the simulator and exist to cross-check two results:

* `private_model`: the audit's R-1 behaviour (shares kept private and included
  only in the miner's own blocks). With `exact_shares=True` every block carries
  exactly 32 shares split in exact proportion to hashrate, which is how the
  upstream test harness draws shares (`reward.rs:251-252`: "shares are drawn in
  exact proportion ... to isolate the accounting from luck"). With
  `exact_shares=False` the number of shares per block is geometric, as it is
  when every share-target header is a block with probability 1/32.
* `timing_model`: a miner of negligible size that broadcasts a share only when
  the pool is at least theta times its mean (or after max_age blocks).

Units: one block subsidy.
"""

from __future__ import annotations

import numpy as np

WINDOW = 32
BUDGET = 256.0


def private_model(alpha: float, exact_shares: bool, blocks: int, seed: int) -> float:
    """Attacker revenue share / hashrate share when it credits its shares only in its own blocks."""
    rng = np.random.default_rng([seed, 1])
    if exact_shares:
        n_att = np.full(blocks, alpha * 31.0)
        n_hon = np.full(blocks, (1 - alpha) * 31.0)
    else:
        n = rng.geometric(1.0 / 32.0, blocks) - 1            # shares besides the block itself
        n_att = rng.binomial(n, alpha).astype(float)
        n_hon = n - n_att
    att_block = (rng.random(blocks) < alpha).tolist()
    n_att = n_att.tolist()
    n_hon = n_hon.tolist()
    pool = 0.0
    a_rev = tot = 0.0
    hoard = []           # (height, count) of attacker shares not yet credited
    for h in range(blocks):
        p = pool + 1.0
        hoard.append((h, n_att[h]))
        if att_block[h]:
            k = 1.0 + sum(c for hh, c in hoard if hh + WINDOW > h)
            hoard = []
            units_a, units_h = k, n_hon[h]
        else:
            if len(hoard) > WINDOW:
                hoard = hoard[-WINDOW:]
            units_a, units_h = 0.0, n_hon[h] + 1.0
        ca = p * units_a / BUDGET
        ch = p * units_h / BUDGET
        if ca + ch > p:
            s = p / (ca + ch)
            ca *= s
            ch *= s
        if h >= 1000:
            a_rev += ca
            tot += ca + ch
        pool = p - ca - ch
    return a_rev / tot / alpha


def timing_model(theta: float, blocks: int, seed: int, max_age: int = 30) -> float:
    """Credit per share of a negligible miner that times the pool / credit per honest share."""
    rng = np.random.default_rng([seed, 2])
    n = np.minimum(rng.geometric(1.0 / 32.0, blocks), 256).tolist()
    pools = []
    pool = 0.0
    for h in range(blocks):
        p = pool + 1.0
        pools.append(p)
        pool = p * (1.0 - n[h] / BUDGET)
    lo, hi = 1000, blocks - max_age - 2
    honest = sum(pools[h] * n[h] for h in range(lo, hi))
    timed = 0.0
    level = theta * 8.0
    for h in range(lo, hi):
        j = h
        while pools[j] < level and j - h < max_age:
            j += 1
        timed += pools[j] * n[h]
    return timed / honest


def timing_rule_prediction(window: int, q: float, rounds: int, seed: int) -> float:
    """What the model behind `policy.timing_policy` predicts for a small miner that follows
    the rule: expected credit of its shares / expected credit of shares released at once,
    averaged over the honest pool process (no simulator involved)."""
    from .policy import NP, P_STEP, timing_value

    value, at_once = timing_value(window, q, 1.0 / 32.0)
    rng = np.random.default_rng([seed, 3])
    n = np.minimum(rng.geometric(1.0 / 32.0, rounds), 256).tolist()     # headers per round, the block included
    pool = 0.0
    num = den = 0.0
    for h in range(rounds):
        p = pool + 1.0
        k = n[h] - 1                                                     # shares found before the block
        if h >= 1000 and k:
            i = min(int(p / P_STEP + 0.5), NP - 1)
            num += float(value[i, :k].sum())
            den += float(at_once[i, :k].sum())
        pool = p * (1.0 - n[h] / BUDGET)
    return num / den


def _task(args):
    kind, a, b, blocks, seed = args
    if kind == "private":
        return private_model(a, b, blocks, seed)
    return timing_model(a, blocks, seed)


def run_crosscheck(pool, runs=None, blocks=None) -> dict:
    from .stats import mean_ci

    runs = runs or 16
    blocks = blocks or 200_000
    out = {"experiment": "crosscheck", "runs": runs, "blocks_per_run": blocks,
           "description": "Independent floating-point models: (1) own-blocks-only withholding with shares in "
                          "exact proportion (the upstream test harness) and with random share counts; "
                          "(2) pool timing by a negligible miner.", "private": [], "timing": []}
    for alpha in (0.05, 0.10, 0.20, 0.33, 0.45):
        row = {"alpha": alpha}
        for label, exact in (("exact_shares", True), ("random_shares", False)):
            vals = pool.map(_task, [("private", alpha, exact, blocks, 100 + r) for r in range(runs)])
            row[label] = mean_ci(vals)
        out["private"].append(row)
    for theta in (1.0, 1.1, 1.2, 1.35, 1.5):
        vals = pool.map(_task, [("timing", theta, None, blocks, 100 + r) for r in range(runs)])
        out["timing"].append({"theta": theta, "advantage": mean_ci(vals)})
    return out
