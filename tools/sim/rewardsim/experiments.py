"""Experiment definitions and runner.

Every experiment writes one JSON file with its parameters, the per-run raw
values and the aggregated means with 95 % confidence intervals.

    python -m rewardsim run all                 # everything (about 25 minutes on 32 cores)
    python -m rewardsim run main_constant       # one experiment
    python -m rewardsim run all --quick         # smoke run (minutes, wide intervals)

Strategy experiments are paired: for every seed the all-honest baseline and
every strategy see the same headers and the same blocks. The headline number
is the attacker's revenue share under the strategy divided by its revenue
share in the baseline run with the same seed ("advantage"); luck in how many
shares the attacker found cancels out of that ratio.
"""

from __future__ import annotations

import json
import math
import os
import time
from multiprocessing import Pool

from .params import INITIAL_SUBSIDY, PAYOUT_INTERVAL
from .sim import SimConfig, run
from .stats import mean_ci
from .strategies import make

S0 = INITIAL_SUBSIDY
D0 = 3_200_000            # constant-difficulty runs: share difficulty 100,000
ALPHAS = [0.01, 0.05, 0.10, 0.20, 0.33, 0.45]
HONEST_COUNTS = [2, 5, 20]
BASE_SEED = 20261204

DEFAULT_OUT = os.path.normpath(
    os.path.join(os.path.dirname(__file__), "..", "..", "..", "docs", "research", "reward-economics")
)


def hashrates(alpha: float, nh: int, d: int = D0) -> list:
    """Attacker (index 0) with fraction alpha, nh equal honest miners, 60 s blocks at difficulty d."""
    h = d / 60.0
    return [alpha * h] + [(1.0 - alpha) * h / nh] * nh


# --------------------------------------------------------------------------- strategy sets
MAIN_STRATEGIES = [
    ("private", {}),
    ("private", {"release_age": 30}),
    ("private", {"release_age": 30, "omit": True}),
    ("delay", {"d": 1}),
    ("delay", {"d": 2}),
    ("delay", {"d": 4}),
    ("delay", {"d": 8}),
    ("delay", {"d": 16}),
    ("delay", {"d": 24}),
    ("delay", {"d": 30}),
    ("delay", {"d": 31}),
    ("batch", {"k": 16}),
    ("batch", {"k": 31}),
    ("pool_timing", {"theta": 1.1}),
    ("pool_timing", {"theta": 1.2}),
    ("pool_timing", {"theta": 1.35}),
    "omit",
    "omit_when_scaled",
    ("dump", {}),
    ("dump", {"own_blocks": True}),
    "stuff_own_block",
    ("combo", {"theta": 1.25}),
    ("combo", {"theta": 1.4}),
]

LWMA_STRATEGIES = [
    ("private", {}),
    ("private", {"release_age": 30}),
    ("delay", {"d": 1}),
    ("delay", {"d": 30}),
    ("pool_timing", {"theta": 1.2}),
    "omit",
    "omit_when_scaled",
    ("dump", {}),
    ("dump", {"own_blocks": True}),
    "stuff_own_block",
    ("hoard_falling", {}),
    ("hoard_falling", {"lookback": 8, "eps": 0.02}),
    ("value_timing", {"theta": 1.2}),
    ("value_timing", {"theta": 1.3}),
    ("combo", {"theta": 1.25}),
]

SENS_STRATEGIES = [
    ("private", {}),
    ("private", {"release_age": 30}),
    ("delay", {"d": 1}),
    ("pool_timing", {"theta": 1.2}),
    "omit",
    ("dump", {"own_blocks": True}),
]


WAITS = [1, 2, 3, 4, 6, 8, 12, 16, 24, 30]


def _strat_configs_main():
    out = []
    for nh in HONEST_COUNTS:
        for a in ALPHAS:
            out.append({"label": f"a={a:g} nh={nh}", "alpha": a, "nh": nh, "attackers": [0],
                        "sim": {"hashrates": hashrates(a, nh)}})
    return out


def _strat_configs_alpha(sim_extra: dict, nh: int = 5, alphas=ALPHAS):
    out = []
    for a in alphas:
        sim = {"hashrates": hashrates(a, nh)}
        sim.update(sim_extra)
        out.append({"label": f"a={a:g} nh={nh}", "alpha": a, "nh": nh, "attackers": [0], "sim": sim})
    return out


def _sens_configs():
    out = []
    variants = [
        ("default (refresh 10 s, delays 2 s / 1 s, no fees)", {}),
        ("instant templates (refresh 0)", {"template_refresh": 0.0}),
        ("slow templates (refresh 30 s)", {"template_refresh": 30.0}),
        ("no network delay", {"block_delay": 0.0, "share_delay": 0.0}),
        ("slow network (5 s / 5 s)", {"block_delay": 5.0, "share_delay": 5.0}),
        ("ideal (no delay, instant templates)", {"block_delay": 0.0, "share_delay": 0.0, "template_refresh": 0.0}),
        ("fees: constant, 50 % of subsidy", {"fee_mean": S0 // 2, "fee_dist": "const"}),
        ("fees: exponential, mean 50 % of subsidy", {"fee_mean": S0 // 2, "fee_dist": "exp"}),
        ("fees: exponential, mean 200 % of subsidy", {"fee_mean": 2 * S0, "fee_dist": "exp"}),
    ]
    for a in (0.10, 0.33):
        for label, extra in variants:
            sim = {"hashrates": hashrates(a, 5)}
            sim.update(extra)
            out.append({"label": f"a={a:g} {label}", "alpha": a, "nh": 5, "variant": label,
                        "attackers": [0], "sim": sim})
    return out


def _crowd_configs():
    out = []
    for frac in (0.5, 0.9):
        h = D0 / 60.0
        rates = [frac * h / 5] * 5 + [(1 - frac) * h / 5] * 5
        out.append({"label": f"5 strategic miners with {frac:.0%} in total, 5 honest", "alpha": frac, "nh": 5,
                    "attackers": [0, 1, 2, 3, 4], "sim": {"hashrates": rates}})
    return out


STRATEGY_EXPERIMENTS = {
    "main_constant": {
        "description": "Constant difficulty. Attacker fraction x number of honest miners x strategy.",
        "configs": _strat_configs_main, "strategies": MAIN_STRATEGIES,
        "runs": 20, "blocks": 20_000, "sim": {},
    },
    "delay_sweep": {
        "description": "Constant difficulty. Fixed release delay d = 1..31 blocks.",
        "configs": lambda: _strat_configs_alpha({}, alphas=[0.10, 0.33]),
        "strategies": [("delay", {"d": d}) for d in range(1, 32)],
        "runs": 16, "blocks": 20_000, "sim": {},
    },
    "lwma_constant": {
        "description": "Real LWMA difficulty rule, constant hashrate.",
        "configs": lambda: _strat_configs_alpha({"mode": "lwma"}),
        "strategies": LWMA_STRATEGIES, "runs": 16, "blocks": 20_000, "sim": {},
    },
    "cycle_half": {
        "description": "LWMA. Every miner's hashrate alternates: 300 blocks at 100 %, 300 blocks at 50 %. "
                       "Phase 0 = headers mined while hashrate is high (difficulty rising after the return), "
                       "phase 1 = headers mined after the drop (difficulty falling).",
        "configs": lambda: _strat_configs_alpha({"mode": "lwma", "cycle": [(300, 1.0), (300, 0.5)]}),
        "strategies": LWMA_STRATEGIES, "runs": 16, "blocks": 24_000, "sim": {},
    },
    "cycle_tenth": {
        "description": "LWMA. Every miner's hashrate alternates: 300 blocks at 100 %, 300 blocks at 10 % "
                       "(a collapse large enough for the 4x weight cap to bind).",
        "configs": lambda: _strat_configs_alpha({"mode": "lwma", "cycle": [(300, 1.0), (300, 0.1)]}),
        "strategies": LWMA_STRATEGIES, "runs": 16, "blocks": 24_000, "sim": {},
    },
    "sensitivity": {
        "description": "Constant difficulty, 5 honest miners. Sensitivity to template refresh, network delay and fees.",
        "configs": _sens_configs, "strategies": SENS_STRATEGIES, "runs": 12, "blocks": 20_000, "sim": {},
    },
    "timing_wait": {
        "description": "Constant difficulty, 10 % attacker, 5 honest miners. Pool timing when the attacker waits "
                       "at most k blocks (what a shorter inclusion window would leave of the timing advantage).",
        "configs": lambda: _strat_configs_alpha({}, alphas=[0.10]),
        "strategies": [("pool_timing", {"theta": th, "max_age": k})
                       for k in WAITS for th in (1.0, 1.1, 1.2)],
        "runs": 16, "blocks": 20_000, "sim": {},
    },
    "crowd": {
        "description": "Constant difficulty. Several miners use the same strategy at once.",
        "configs": _crowd_configs,
        "strategies": [("pool_timing", {"theta": 1.2}), ("dump", {}), ("combo", {"theta": 1.25})],
        "runs": 12, "blocks": 20_000, "sim": {},
    },
}

WARMUP = 300   # blocks excluded from the measurement window at the start


# --------------------------------------------------------------------------- strategy task
def _cv(values):
    if len(values) < 2:
        return None
    m = sum(values) / len(values)
    if m == 0:
        return None
    return math.sqrt(sum((x - m) ** 2 for x in values) / (len(values) - 1)) / m


def _metrics(res: dict, attackers: list) -> dict:
    n = len(res["share_credit"])
    hon = [i for i in range(n) if i not in attackers]
    tot = sum(res["share_credit"])
    att = sum(res["share_credit"][a] for a in attackers)
    found_att = sum(res["shares_found"][a] for a in attackers)
    found_all = sum(res["shares_found"])
    phases = []
    for p, row in enumerate(res["share_credit_phase"]):
        tp = sum(row)
        fp = res["shares_found_phase"][p]
        phases.append({
            "rs": sum(row[a] for a in attackers) / tp if tp else None,
            "work": sum(fp[a] for a in attackers) / sum(fp) if sum(fp) else None,
        })

    def lag(group):
        num = den = 0.0
        for i in group:
            if res["lag_mean"][i] is not None:
                w = res["shares_found"][i]
                num += res["lag_mean"][i] * w
                den += w
        return num / den if den else None

    blocks = res["blocks"]
    hon_pay = [v for i in hon for (_, v) in res["payouts"][i][1:]]
    att_pay = [v for i in attackers for (_, v) in res["payouts"][i][1:]]
    return {
        "rs": att / tot,
        "att_credit": att,
        "total_credit": tot,
        "work_share": found_att / found_all,
        "phases": phases,
        "expired": sum(res["shares_expired"][a] for a in attackers) / max(found_att, 1),
        "hon_expired": sum(res["shares_expired"][i] for i in hon) / max(found_all - found_att, 1),
        "lag_att": lag(attackers),
        "lag_hon": lag(hon),
        "pool_mean": res["pool_before_mean"] / S0,
        "pool_sd": res["pool_before_sd"] / S0,
        "pool_after_mean": res["pool_after_mean"] / S0,
        "pool_after_max": res["pool_after_max"] / S0,
        "pool_after_min": res["pool_after_min"] / S0,
        "scaled_per_1000": 1000.0 * res["n_scaled"] / blocks,
        "capped_shares_per_1000": 1000.0 * res["n_capped_shares"] / blocks,
        "max_weight_ratio": res["max_weight_ratio"],
        "full_per_1000": 1000.0 * res["n_full"] / blocks,
        "hon_payouts_per_1000": 1000.0 * sum(res["payout_count"][i] for i in hon) / len(hon) / blocks if hon else None,
        "att_payouts_per_1000": 1000.0 * sum(res["payout_count"][a] for a in attackers) / len(attackers) / blocks,
        "hon_payout_cv": _cv(hon_pay),
        "att_payout_cv": _cv(att_pay),
        "hon_unpaid_mean": sum(res["unpaid_mean"][i] for i in hon) / S0,
        "att_unpaid_mean": sum(res["unpaid_mean"][a] for a in attackers) / S0,
        "undistributed": (res["minted"] - sum(res["credited"])) / S0,
    }


def _strat_task(args):
    cfg, specs, seed, blocks, sim_extra = args
    kw = dict(cfg["sim"])
    kw.update(sim_extra)
    attackers = cfg["attackers"]
    out = {}
    for spec in ["honest"] + list(specs):
        strategies = {}
        name = None
        for a in attackers:
            st = make(spec)
            name = st.name
            strategies[a] = st
        res = run(SimConfig(blocks=blocks, seed=seed, strategies=strategies, measure_from=WARMUP + 1, **kw))
        if res["minted"] != res["pool_end"] + res["unpaid_end"] + sum(res["paid"]):
            raise AssertionError(f"supply not conserved: {name}, seed {seed}")
        out[name] = _metrics(res, attackers)
    return out


def _aggregate_strategies(cfg, per_seed: list) -> dict:
    alpha = cfg["alpha"]
    base = [r["honest"] for r in per_seed]
    names = list(per_seed[0].keys())
    out = {}
    for nm in names:
        rows = [r[nm] for r in per_seed]
        d = {
            # attacker revenue share / hashrate share, not paired (includes share-count luck)
            "rel_revenue": mean_ci([x["rs"] / alpha for x in rows]),
            # attacker revenue share / its revenue share in the honest run with the same seed
            "advantage": mean_ci([x["rs"] / b["rs"] for x, b in zip(rows, base)]),
            # honest miners' revenue share / their share in the honest run with the same seed
            "honest_effect": mean_ci([(1 - x["rs"]) / (1 - b["rs"]) for x, b in zip(rows, base)]),
            "raw_rs": [x["rs"] for x in rows],
        }
        nph = len(rows[0]["phases"])
        if nph > 1:
            d["advantage_phase"] = []
            for p in range(nph):
                vals = [x["phases"][p]["rs"] / b["phases"][p]["rs"] for x, b in zip(rows, base)
                        if x["phases"][p]["rs"] is not None and b["phases"][p]["rs"]]
                d["advantage_phase"].append(mean_ci(vals))
        for key in ("expired", "hon_expired", "lag_att", "lag_hon", "pool_mean", "pool_sd", "pool_after_mean",
                    "scaled_per_1000", "full_per_1000", "hon_payouts_per_1000", "att_payouts_per_1000",
                    "hon_payout_cv", "att_payout_cv", "hon_unpaid_mean", "att_unpaid_mean", "undistributed"):
            vals = [x[key] for x in rows if x[key] is not None]
            d[key] = sum(vals) / len(vals) if vals else None
        d["capped_shares_per_1000"] = sum(x["capped_shares_per_1000"] for x in rows) / len(rows)
        d["max_weight_ratio"] = max(x["max_weight_ratio"] for x in rows)
        d["pool_after_max"] = max(x["pool_after_max"] for x in rows)
        d["pool_after_min"] = min(x["pool_after_min"] for x in rows)
        out[nm] = d
    return out


def run_strategy_experiment(name: str, pool: Pool, runs=None, blocks=None) -> dict:
    exp = STRATEGY_EXPERIMENTS[name]
    runs = runs or exp["runs"]
    blocks = blocks or exp["blocks"]
    configs = exp["configs"]()
    tasks = []
    for ci, cfg in enumerate(configs):
        for r in range(runs):
            tasks.append((cfg, exp["strategies"], BASE_SEED + r, blocks, exp["sim"]))
    t0 = time.time()
    results = pool.map(_strat_task, tasks, chunksize=1)
    out_cfgs = []
    for ci, cfg in enumerate(configs):
        per_seed = results[ci * runs:(ci + 1) * runs]
        c = {k: v for k, v in cfg.items() if k != "sim"}
        c["sim"] = {k: v for k, v in cfg["sim"].items() if k != "hashrates"}
        c["strategies"] = _aggregate_strategies(cfg, per_seed)
        out_cfgs.append(c)
    return {
        "experiment": name,
        "description": exp["description"],
        "runs": runs,
        "blocks_per_run": blocks,
        "measured_heights": [WARMUP + 1, blocks - 33],
        "base_seed": BASE_SEED,
        "defaults": {"block_delay": 2.0, "share_delay": 1.0, "template_refresh": 10.0,
                     "payout_interval": PAYOUT_INTERVAL, "subsidy": S0},
        "elapsed_s": round(time.time() - t0, 1),
        "configs": out_cfgs,
    }


# --------------------------------------------------------------------------- honest proportionality and variance
PROP_FRACTIONS = [0.001, 0.01, 0.10, 0.50, 0.389]


def _prop_task(args):
    seed, blocks, mode = args
    h = D0 / 60.0
    res = run(SimConfig(hashrates=[f * h for f in PROP_FRACTIONS], blocks=blocks, seed=seed, mode=mode,
                        measure_from=WARMUP + 1, daily=True))
    tot = sum(res["share_credit"])
    days = len(res["daily_credit"][0])
    full_days = range(1, blocks // 1440)       # skip day 0 (start-up) and a partial last day
    daily_paid = [[0] * days for _ in PROP_FRACTIONS]
    for i in range(len(PROP_FRACTIONS)):
        for hgt, v in res["payouts"][i]:
            daily_paid[i][(hgt - 1) // 1440] += v
    out = {
        "rel": [res["share_credit"][i] / tot / f for i, f in enumerate(PROP_FRACTIONS)],
        "work_rel": [res["shares_found"][i] / sum(res["shares_found"]) / f for i, f in enumerate(PROP_FRACTIONS)],
        "credit_per_share": [res["share_credit"][i] / max(res["shares_found"][i], 1) for i in range(len(PROP_FRACTIONS))],
        "daily_credit": [[res["daily_credit"][i][d] for d in full_days] for i in range(len(PROP_FRACTIONS))],
        "daily_blocks": [[res["daily_blocks"][i][d] for d in full_days] for i in range(len(PROP_FRACTIONS))],
        "daily_paid": [[daily_paid[i][d] for d in full_days] for i in range(len(PROP_FRACTIONS))],
        "payout_count": res["payout_count"],
        "blocks": res["blocks"],
    }
    return out


def run_proportionality(pool: Pool, runs=None, blocks=None) -> dict:
    runs = runs or 32
    blocks = blocks or 288_000        # 200 days
    t0 = time.time()
    out = {"experiment": "proportionality", "fractions": PROP_FRACTIONS, "runs": runs, "blocks_per_run": blocks,
           "description": "All miners honest, very different sizes. Revenue share / hashrate share, and the "
                          "distribution of income per day (1440 blocks) against winner-takes-block mining "
                          "with the same blocks.", "modes": {}}
    for mode in ("constant", "lwma"):
        res = pool.map(_prop_task, [(BASE_SEED + r, blocks, mode) for r in range(runs)], chunksize=1)
        m = {"miners": []}
        for i, f in enumerate(PROP_FRACTIONS):
            credit = [x for r in res for x in r["daily_credit"][i]]
            blk = [x * S0 for r in res for x in r["daily_blocks"][i]]
            paid = [x for r in res for x in r["daily_paid"][i]]
            cps = [r["credit_per_share"][i] for r in res]
            # revenue per share-target header found, relative to the largest miner in the same run
            ref = [r["credit_per_share"][3] for r in res]
            m["miners"].append({
                "fraction": f,
                "rel_revenue": mean_ci([r["rel"][i] for r in res]),
                "rel_work": mean_ci([r["work_rel"][i] for r in res]),
                "credit_per_share_vs_50pct": mean_ci([a / b for a, b in zip(cps, ref)]),
                "days": len(credit),
                "daily_scheme": _dist(credit),
                "daily_classic": _dist(blk),
                "daily_paid": _dist(paid),
                "payouts_per_day": sum(r["payout_count"][i] for r in res) / (runs * blocks / 1440.0),
            })
        out["modes"][mode] = m
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


def _dist(values) -> dict:
    v = sorted(values)
    n = len(v)
    m = sum(v) / n
    sd = math.sqrt(sum((x - m) ** 2 for x in v) / (n - 1)) if n > 1 else 0.0

    def q(p):
        return v[min(n - 1, int(p * n))]

    return {"mean_qbq": m / 1e8, "sd_qbq": sd / 1e8, "cv": sd / m if m else None,
            "p05_qbq": q(0.05) / 1e8, "median_qbq": q(0.5) / 1e8, "p95_qbq": q(0.95) / 1e8,
            "zero_days": sum(1 for x in v if x == 0) / n}


# --------------------------------------------------------------------------- low difficulty
LOW_D = [1, 2, 8, 16, 31, 32, 48, 63, 64, 100, 1000, 3_200_000]


def _lowd_task(args):
    d, seed, blocks = args
    h = d / 60.0
    res = run(SimConfig(hashrates=[0.9 * h, 0.1 * h], blocks=blocks, seed=seed, initial_difficulty=d,
                        measure_from=1, measure_to=blocks, series=True))
    se = res["series"]
    half = blocks // 2
    credited = sum(res["credited"])
    return {
        "shares_per_block": sum(se["shares"][half:]) / (blocks - half),
        "pool_after_mean": sum(se["pool_after"][half:]) / (blocks - half) / S0,
        "credited_frac_100": sum(se["credit"][0][:100] + se["credit"][1][:100]) / (100 * S0),
        "credited_frac_all": credited / res["minted"],
        "small_miner_rel": res["credited"][1] / credited / 0.1 if credited else None,
        "scaled": res["n_scaled"],
    }


def _launch_task(args):
    d0, hashrate, seed, blocks = args
    res = run(SimConfig(hashrates=[hashrate], blocks=blocks, seed=seed, mode="lwma", initial_difficulty=d0,
                        measure_from=1, measure_to=blocks, series=True))
    se = res["series"]
    marks = [1, 7, 8, 10, 20, 50, 100, 200, 360, 500]
    rows = []
    cum = 0
    j = 0
    for i in range(blocks):
        cum += se["credit"][0][i]
        if j < len(marks) and i + 1 == marks[j]:
            rows.append({"height": i + 1, "time_h": se["time"][i] / 3600.0, "difficulty": se["difficulty"][i],
                         "pool_s": se["pool_after"][i] / S0, "credited_frac": cum / ((i + 1) * S0),
                         "shares": se["shares"][i]})
            j += 1
    return {"rows": rows, "future_violations": res["future_violations"],
            "first_payout": res["payouts"][0][0][0] if res["payouts"][0] else None}


def run_low_difficulty(pool: Pool, runs=None, blocks=None) -> dict:
    runs = runs or 16
    blocks = blocks or 3000
    t0 = time.time()
    out = {"experiment": "low_difficulty", "runs": runs,
           "description": "(a) constant difficulty from 1 upward, two honest miners (90 % / 10 %): shares per "
                          "block, pool balance, share of the minted coins credited. (b) a single miner starting "
                          "a chain under LWMA with the initial difficulty set too low, right and too high."}
    grid = []
    for d in LOW_D:
        res = pool.map(_lowd_task, [(d, BASE_SEED + r, blocks) for r in range(runs)], chunksize=1)
        sd = max(d // 32, 1)
        grid.append({
            "difficulty": d, "share_difficulty": sd, "expected_shares_per_block": d / sd,
            "expected_pool_s": 256.0 / (d / sd) - 1,
            "shares_per_block": mean_ci([r["shares_per_block"] for r in res]),
            "pool_after_mean_s": mean_ci([r["pool_after_mean"] for r in res]),
            "credited_frac_first_100": mean_ci([r["credited_frac_100"] for r in res]),
            "credited_frac_all": mean_ci([r["credited_frac_all"] for r in res]),
            "small_miner_rel": mean_ci([r["small_miner_rel"] for r in res]),
            "blocks": blocks,
        })
    out["constant_grid"] = grid
    launches = []
    hashrate = 1000.0                       # equilibrium difficulty 60,000
    for label, d0 in (("1 (minimum)", 1), ("200 (upstream devnet)", 200), ("600 (100x too low)", 600),
                      ("60,000 (matches the hashrate)", 60_000), ("6,000,000 (100x too high)", 6_000_000)):
        res = pool.map(_launch_task, [(d0, hashrate, BASE_SEED + r, 500) for r in range(runs)], chunksize=1)
        rows = []
        for k in range(len(res[0]["rows"])):
            rows.append({
                "height": res[0]["rows"][k]["height"],
                "time_h": mean_ci([r["rows"][k]["time_h"] for r in res]),
                "difficulty": mean_ci([r["rows"][k]["difficulty"] for r in res]),
                "pool_s": mean_ci([r["rows"][k]["pool_s"] for r in res]),
                "credited_frac": mean_ci([r["rows"][k]["credited_frac"] for r in res]),
            })
        launches.append({"initial_difficulty": d0, "label": label, "hashrate": hashrate, "rows": rows,
                         "future_violations": sum(r["future_violations"] for r in res),
                         "first_payout_height": sorted(set(r["first_payout"] for r in res))})
    out["launch"] = launches
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- a second miner joins
JOIN_AT = 500
JOIN_WINDOWS = [1, 8, 32, 100, 500]


def _join_task(args):
    mult, seed = args
    h = 1000.0
    blocks = JOIN_AT + 500
    res = run(SimConfig(hashrates=[h, 0.0], blocks=blocks, seed=seed, mode="lwma", initial_difficulty=60_000,
                        schedule=[(JOIN_AT, [h, mult * h])], measure_from=1, measure_to=blocks, series=True))
    se = res["series"]
    fb = mult / (1.0 + mult)
    out = {"windows": [], "fb": fb}
    for w in JOIN_WINDOWS:
        a = sum(se["credit"][0][JOIN_AT:JOIN_AT + w])
        b = sum(se["credit"][1][JOIN_AT:JOIN_AT + w])
        blocks_b = sum(1 for x in se["finder"][JOIN_AT:JOIN_AT + w] if x == 1)
        out["windows"].append({
            "a_credit_s": a / S0, "b_credit_s": b / S0,
            "b_rel": b / (fb * w * S0), "a_rel": a / ((1 - fb) * w * S0),
            "b_share_rel": (b / (a + b) / fb) if a + b else None,
            "b_classic_rel": blocks_b / (fb * w),
            "time_h": (se["time"][JOIN_AT + w - 1] - se["time"][JOIN_AT - 1]) / 3600.0,
        })
    # the first miner alone: credited against minted before the join
    a_before = sum(se["credit"][0][:JOIN_AT])
    out["a_before_shortfall_s"] = (JOIN_AT * S0 - a_before) / S0
    out["pool_at_join_s"] = se["pool_after"][JOIN_AT - 1] / S0
    out["first_payout_a"] = res["payouts"][0][0][0] if res["payouts"][0] else None
    out["first_payout_b"] = res["payouts"][1][0][0] if res["payouts"][1] else None
    out["solo_credited_frac"] = [sum(se["credit"][0][:k]) / (k * S0) for k in (1, 8, 32, 100, 360)]
    return out


def run_join(pool: Pool, runs=None, blocks=None) -> dict:
    runs = runs or 64
    t0 = time.time()
    out = {"experiment": "join", "runs": runs, "join_after_block": JOIN_AT,
           "description": "LWMA. One miner alone from genesis; after block 500 a second miner joins with the same "
                          "hashrate (x1) or nine times as much (x9). Credits in the first blocks after the join, "
                          "against winner-takes-block mining.", "cases": []}
    for mult in (1.0, 9.0):
        res = pool.map(_join_task, [(mult, BASE_SEED + r) for r in range(runs)], chunksize=1)
        case = {"second_miner_hashrate_multiple": mult, "second_miner_fraction": res[0]["fb"], "windows": []}
        for k, w in enumerate(JOIN_WINDOWS):
            case["windows"].append({
                "blocks_after_join": w,
                "second_rel": mean_ci([r["windows"][k]["b_rel"] for r in res]),
                "second_share_of_credits_rel": mean_ci([r["windows"][k]["b_share_rel"] for r in res
                                                        if r["windows"][k]["b_share_rel"] is not None]),
                "first_rel": mean_ci([r["windows"][k]["a_rel"] for r in res]),
                "second_classic_rel": mean_ci([r["windows"][k]["b_classic_rel"] for r in res]),
                "second_credit_s": mean_ci([r["windows"][k]["b_credit_s"] for r in res]),
                "first_credit_s": mean_ci([r["windows"][k]["a_credit_s"] for r in res]),
                "time_h": mean_ci([r["windows"][k]["time_h"] for r in res]),
            })
        case["first_miner_shortfall_before_join_s"] = mean_ci([r["a_before_shortfall_s"] for r in res])
        case["pool_at_join_s"] = mean_ci([r["pool_at_join_s"] for r in res])
        case["first_payout_height_first_miner"] = sorted(set(r["first_payout_a"] for r in res))
        case["first_payout_height_second_miner"] = mean_ci([r["first_payout_b"] for r in res])
        case["solo_credited_frac_at_1_8_32_100_360"] = [mean_ci([r["solo_credited_frac"][k] for r in res]) for k in range(5)]
        out["cases"].append(case)
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- driver
# --------------------------------------------------------------------------- the honest pool process
def _pool_task(args):
    seed, blocks, mode = args
    import numpy as np

    res = run(SimConfig(hashrates=hashrates(0.10, 5), blocks=blocks, seed=seed, mode=mode, series=True))
    p = np.array(res["series"]["pool_before"][WARMUP:], dtype=np.float64) / S0
    n = np.array(res["series"]["shares"][WARMUP:], dtype=np.float64)
    mean = float(p.mean())
    out = {
        "mean": mean, "sd": float(p.std()),
        "quantiles": [float(np.quantile(p, q)) for q in (0.01, 0.05, 0.25, 0.5, 0.75, 0.95, 0.99)],
        "autocorr": [float(np.corrcoef(p[:-k], p[k:])[0, 1]) for k in (1, 2, 4, 8, 16, 32)],
        "shares_mean": float(n.mean()), "shares_sd": float(n.std()),
        "shares_q": [float(np.quantile(n, q)) for q in (0.5, 0.95, 0.99)],
        "over_64": float((n > 64).mean()), "over_128": float((n > 128).mean()), "over_256": float((n > 256).mean()),
        # mining only while the public pool is at least theta times its mean
        "hop": [[float((p >= th * mean).mean()), float(p[p >= th * mean].mean() / mean)] for th in (1.0, 1.1, 1.2)],
        # correlation between a block's share count and the pool the next block credits against
        "corr_shares_next_pool": float(np.corrcoef(n[:-1], p[1:])[0, 1]),
        "next_pool_size_biased": float((n[:-1] * p[1:]).sum() / n[:-1].sum() / mean),
    }
    return out


def run_pool_stats(pool: Pool, runs=None, blocks=None) -> dict:
    runs = runs or 16
    blocks = blocks or 50_000
    t0 = time.time()
    out = {"experiment": "pool_stats", "runs": runs, "blocks_per_run": blocks,
           "description": "All miners honest. Distribution and memory of the reward pool (before a block's "
                          "credits, in subsidies) and of the number of shares per block.", "modes": {}}
    for mode in ("constant", "lwma"):
        res = pool.map(_pool_task, [(BASE_SEED + r, blocks, mode) for r in range(runs)], chunksize=1)
        m = {}
        for key in ("mean", "sd", "shares_mean", "shares_sd", "over_64", "over_128", "over_256",
                    "corr_shares_next_pool", "next_pool_size_biased"):
            m[key] = mean_ci([r[key] for r in res])
        m["quantiles_1_5_25_50_75_95_99"] = [mean_ci([r["quantiles"][i] for r in res]) for i in range(7)]
        m["autocorr_lag_1_2_4_8_16_32"] = [mean_ci([r["autocorr"][i] for r in res]) for i in range(6)]
        m["shares_q_50_95_99"] = [mean_ci([r["shares_q"][i] for r in res]) for i in range(3)]
        m["hop_theta_1.0_1.1_1.2"] = [{"time_fraction": mean_ci([r["hop"][i][0] for r in res]),
                                       "credit_per_share_rel": mean_ci([r["hop"][i][1] for r in res])}
                                      for i in range(3)]
        out["modes"][mode] = m
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- invariants
def _unique_specs():
    seen, out = set(), []
    for spec in MAIN_STRATEGIES + LWMA_STRATEGIES:
        key = repr(spec)
        if key not in seen:
            seen.add(key)
            out.append(spec)
    return out


def _invariant_task(args):
    alpha, variant, seed, blocks = args
    kw = {"hashrates": hashrates(alpha, 5)}
    if variant == "lwma_collapse_fees":
        kw.update(mode="lwma", cycle=[(300, 1.0), (300, 0.1)], fee_mean=S0 // 2, fee_dist="exp")
    rows = []
    for spec in ["honest"] + _unique_specs():
        st = make(spec)
        res = run(SimConfig(blocks=blocks, seed=seed, strategies={0: st}, validate=True, **kw))
        gap = res["minted"] - (res["pool_end"] + res["unpaid_end"] + sum(res["paid"]))
        rows.append({"strategy": st.name, "gap": gap, "blocks": res["blocks"],
                     "pool_after_max": res["pool_after_max"] / S0, "future_violations": res["future_violations"]})
    return rows


def run_invariants(pool: Pool, runs=None, blocks=None) -> dict:
    """Every strategy with `validate=True`: each template is checked against the consensus
    share rules (a violation raises), and supply conservation is checked at the end."""
    runs = runs or 2
    blocks = blocks or 10_000
    t0 = time.time()
    tasks = [(a, v, BASE_SEED + r, blocks) for a in (0.05, 0.33, 0.45)
             for v in ("constant", "lwma_collapse_fees") for r in range(runs)]
    res = pool.map(_invariant_task, tasks, chunksize=1)
    rows = [x for r in res for x in r]
    return {
        "experiment": "invariants",
        "description": "Every strategy, 5 %, 33 % and 45 % strategic miner, constant difficulty and LWMA with a "
                       "90 % hashrate cycle and random fees. Every block template is checked against the consensus "
                       "share rules; minted = pool + unpaid credits + paid out is checked at the end of each run.",
        "runs": len(rows), "blocks_per_run": blocks, "blocks_checked": sum(x["blocks"] for x in rows),
        "strategies": sorted({x["strategy"] for x in rows}),
        "supply_gap_max_abs": max(abs(x["gap"]) for x in rows),
        "template_rule_violations": 0,      # a violation aborts the run with an AssertionError
        "timestamp_rule_violations": sum(x["future_violations"] for x in rows),
        "pool_after_max_subsidies": max(x["pool_after_max"] for x in rows),
        "elapsed_s": round(time.time() - t0, 1),
    }


def _run_crosscheck(pool: Pool, runs=None, blocks=None) -> dict:
    from .crosscheck import run_crosscheck
    t0 = time.time()
    out = run_crosscheck(pool, runs, blocks)
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


OTHER_EXPERIMENTS = {
    "proportionality": run_proportionality,
    "low_difficulty": run_low_difficulty,
    "join": run_join,
    "pool_stats": run_pool_stats,
    "crosscheck": _run_crosscheck,
    "invariants": run_invariants,
}

ALL = list(STRATEGY_EXPERIMENTS) + list(OTHER_EXPERIMENTS)


def run_experiments(names, out_dir=DEFAULT_OUT, procs=None, runs=None, blocks=None, quick=False):
    os.makedirs(out_dir, exist_ok=True)
    procs = procs or max(1, (os.cpu_count() or 2) - 2)
    with Pool(procs) as pool:
        for name in names:
            t0 = time.time()
            r, b = runs, blocks
            if quick:
                r = r or 4
                if name in STRATEGY_EXPERIMENTS:
                    b = b or 4000
                elif name == "proportionality":
                    b = b or 14_400
                elif name == "crosscheck":
                    b = b or 20_000
                elif name == "pool_stats":
                    b = b or 5_000
                elif name == "invariants":
                    r, b = 1, b or 1_500
            if name in STRATEGY_EXPERIMENTS:
                res = run_strategy_experiment(name, pool, r, b)
            elif name in OTHER_EXPERIMENTS:
                res = OTHER_EXPERIMENTS[name](pool, r, b)
            else:
                from . import window
                if name not in window.EXPERIMENTS:
                    raise SystemExit(f"unknown experiment {name!r}; choose from "
                                     f"{', '.join(ALL + window.ALL)}")
                res = window.EXPERIMENTS[name](pool, r, b, quick=quick, out_dir=out_dir)
            res["quick"] = bool(quick)
            path = os.path.join(out_dir, f"{name}.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump(res, f, indent=1)
            print(f"{name}: {time.time() - t0:.0f} s -> {path}", flush=True)
