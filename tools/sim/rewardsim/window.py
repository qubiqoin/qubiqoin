"""Experiments on option B: a shorter share inclusion window (SHARE_WINDOW).

    python -m rewardsim run window                 # all of them, in order (about 40 minutes on 32 threads)
    python -m rewardsim run window_tune window_attack

Every experiment sets `share_window` and nothing else; 32 is the present rule.

Attack side (the simulator of the first report, same delays, same seeds):
  window_tune      candidate strategies re-tuned for each window, ranked on seeds
                   that are not used for any reported number
  window_attack    the best-ranked candidates, the reference strategies and block
                   withholding, measured on the reporting seeds
  window_drop      holding shares through a fall in difficulty (real LWMA rule)
  window_weightcap option F on top of a window, only where stuffing still pays

Honest side (nobody attacks):
  window_honest    shares that expire, by propagation delay and number of miners
  window_slow      one miner on a slow link
  window_burst     rounds forced to hold more shares than a block can carry
  window_prop      proportionality for miners of very different sizes
  window_partition a network split that lasts longer than the window
  window_launch    share difficulty 1: one miner, then a second
"""

from __future__ import annotations

import json
import os
import time

from .experiments import BASE_SEED, D0, S0, WARMUP, _metrics, hashrates
from .params import SHARE_WINDOW
from .sim import SimConfig, run
from .stats import mean_ci
from .strategies import make

WINDOWS = [2, 3, 4, 6, 8, 16, 32]
ATT_ALPHAS = [0.10, 0.20, 0.33, 0.45]
TUNE_SEED = BASE_SEED + 5000          # tuning never sees a reporting seed
H0 = D0 / 60.0


def _conserved(res) -> bool:
    return res["minted"] == res["pool_end"] + res["unpaid_end"] + sum(res["paid"])


# --------------------------------------------------------------------------- candidate strategies
def candidates(w: int, a: float) -> list:
    """(label, spec) of every strategy tried at window w for a miner with hashrate share a.

    A share of height s can be credited by blocks s .. s + w - 1. A share that is
    broadcast when it is w - 2 blocks old still has two blocks to be credited in;
    broadcast at w - 1 it has one, and misses it about one time in ten.
    """
    k = w - 2
    out = []

    def add(label, spec):
        out.append((label, spec))

    # timing on the pool balance: the dynamic-programming rule for this window
    # (q: assumed chance that a released share misses the block being mined; "own size": the
    # rule computed for rounds that fill more slowly because this miner's shares are held back)
    for q in (0.05, 0.10, 0.17):
        add(f"opt_timing(q={q:g})", ["opt_timing", {"q": q, "alpha": 0.0}])
        add(f"opt_timing(q={q:g}, own size)", ["opt_timing", {"q": q, "alpha": a}])
    add("opt_timing(q=0.1) + omit_last", ["opt_timing", {"q": 0.10, "alpha": 0.0, "omit": "last"}])
    add("opt_timing(q=0.1) + omit_all", ["opt_timing", {"q": 0.10, "alpha": 0.0, "omit": "all"}])
    # omission (new with a short window: what is left out may expire)
    add("omit_all", "omit")
    add("omit_last", ["omit_last", {}])
    if w >= 3:
        add("omit_last_2", ["omit_last", {"slack": 1}])
    # own blocks only (R-1 as the audit words it)
    add("private", ["private", {}])
    add(f"delay({w - 1})", ["delay", {"d": w - 1}])
    if k >= 1:
        add(f"private(release at {k})", ["private", {"release_age": k}])
        add(f"private(release at {k}) + omit_all", ["private", {"release_age": k, "omit": True}])
        for th in (1.0, 1.1, 1.2, 1.35):
            add(f"pool_timing({th:g}, wait<={k})", ["pool_timing", {"theta": th, "max_age": k}])
        for d in sorted({1, k}):
            if d != w - 1:
                add(f"delay({d})", ["delay", {"d": d}])
        for b in sorted({k, max(2, k // 2)}):
            if 2 <= b <= k:
                add(f"batch({b})", ["batch", {"k": b}])
        # stuffing with as many hoarded shares as the window allows
        for f in (0.5, 0.9):
            u = int(min(256, max(8, round(f * a * 32 * w))))
            add(f"dump({u} shares, wait<={k}) own blocks", ["dump", {"units": u, "max_age": k, "own_blocks": True}])
        u = int(min(256, max(8, round(0.9 * a * 32 * w))))
        add(f"dump({u} shares, wait<={k})", ["dump", {"units": u, "max_age": k}])
        add(f"stuff_own_block(wait<={k})", ["stuff_own_block", {"max_age": k}])
        for th in (1.1, 1.25):
            add(f"combo({th:g}, {u} shares, wait<={k})", ["combo", {"theta": th, "units": u, "max_age": k}])
    return out


REFERENCES = ["opt_timing(q=0.1)", "omit_all", "omit_last", "private"]
WITHHOLD = [
    ("withhold(gamma=0) + omit_all", ["withhold", {"gamma": 0, "omit": "all"}]),
    ("withhold(gamma=1) + omit_all", ["withhold", {"gamma": 1, "omit": "all"}]),
    ("withhold(gamma=1)", ["withhold", {"gamma": 1, "omit": "none"}]),
]
STUFFING = ("dump(", "stuff_own_block(", "combo(", "batch(")


def _spec(spec):
    return spec if isinstance(spec, str) else (spec[0], spec[1])


# --------------------------------------------------------------------------- tuning
def _tune_task(args):
    w, a, seed, blocks = args
    kw = dict(hashrates=hashrates(a, 5), blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w)
    base = _metrics(run(SimConfig(**kw)), [0])["rs"]
    out = {}
    for label, spec in candidates(w, a):
        res = run(SimConfig(strategies={0: make(_spec(spec))}, **kw))
        if not _conserved(res):
            raise AssertionError(f"supply not conserved: {label}, window {w}")
        out[label] = _metrics(res, [0])["rs"] / base
    return out


def run_tune(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 6)
    blocks = blocks or (3000 if quick else 10_000)
    t0 = time.time()
    cells = [(w, a) for w in WINDOWS for a in ATT_ALPHAS]
    res = pool.map(_tune_task, [(w, a, TUNE_SEED + r, blocks) for (w, a) in cells for r in range(runs)], chunksize=1)
    out = {"experiment": "window_tune", "runs": runs, "blocks_per_run": blocks, "seed": TUNE_SEED,
           "description": "Ranking of the candidate strategies for every window and attacker size, on seeds that "
                          "no reported number uses. Advantage = revenue share / revenue share when honest, same seed.",
           "cells": []}
    for i, (w, a) in enumerate(cells):
        rows = res[i * runs:(i + 1) * runs]
        specs = dict(candidates(w, a))
        adv = {label: sum(r[label] for r in rows) / runs for label in specs}
        order = sorted(adv, key=lambda x: -adv[x])
        out["cells"].append({"window": w, "alpha": a, "order": order,
                             "advantage": {x: adv[x] for x in order}, "specs": specs})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- measurement of the attack side
def _attack_task(args):
    w, a, seed, blocks, strategies, extra = args
    kw = dict(hashrates=hashrates(a, 5), blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w)
    kw.update(extra)
    out = {"honest": _metrics(run(SimConfig(**kw)), [0])}
    for label, spec in strategies:
        res = run(SimConfig(strategies={0: make(_spec(spec))}, **kw))
        if not _conserved(res):
            raise AssertionError(f"supply not conserved: {label}, window {w}")
        m = _metrics(res, [0])
        m["withheld_lost"] = res["n_withheld_lost"] / res["n_withheld"] if res["n_withheld"] else None
        m["att_blocks"] = res["blocks_found"][0] / res["blocks"]
        out[label] = m
    return out


def _agg_attack(rows: list) -> dict:
    base = [r["honest"] for r in rows]
    out = {}
    for label in rows[0]:
        xs = [r[label] for r in rows]
        d = {
            "advantage": mean_ci([x["rs"] / b["rs"] for x, b in zip(xs, base)]),
            "honest_effect": mean_ci([(1 - x["rs"]) / (1 - b["rs"]) for x, b in zip(xs, base)]),
            "honest_expired": mean_ci([x["hon_expired"] for x in xs]),
            "attacker_expired": mean_ci([x["expired"] for x in xs]),
            "raw_rs": [x["rs"] for x in xs],
        }
        for key in ("pool_mean", "pool_sd", "scaled_per_1000", "full_per_1000", "lag_att", "lag_hon",
                    "withheld_lost", "att_blocks"):
            vals = [x[key] for x in xs if x.get(key) is not None]
            d[key] = sum(vals) / len(vals) if vals else None
        nph = len(xs[0]["phases"])
        if nph > 1:
            d["advantage_phase"] = [
                mean_ci([x["phases"][p]["rs"] / b["phases"][p]["rs"] for x, b in zip(xs, base)]) for p in range(nph)]
        out[label] = d
    return out


def run_attack(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (3 if quick else 20)
    blocks = blocks or (3000 if quick else 20_000)
    path = os.path.join(out_dir, "window_tune.json")
    if not os.path.exists(path):
        raise SystemExit("window_attack needs window_tune.json in the output directory: run window_tune first")
    with open(path, encoding="utf-8") as f:
        tune = json.load(f)
    t0 = time.time()
    cells, tasks = [], []
    for c in tune["cells"]:
        w, a = c["window"], c["alpha"]
        specs = c["specs"]
        chosen = list(c["order"][:4])
        for ref in REFERENCES:
            if ref in specs and ref not in chosen:
                chosen.append(ref)
        best_stuff = next((x for x in c["order"] if x.startswith(STUFFING)), None)
        if best_stuff and best_stuff not in chosen:
            chosen.append(best_stuff)
        strategies = [(x, specs[x]) for x in chosen] + WITHHOLD
        cells.append((w, a, c["order"][0], best_stuff, strategies))
        tasks += [(w, a, BASE_SEED + r, blocks, strategies, {}) for r in range(runs)]
    res = pool.map(_attack_task, tasks, chunksize=1)
    out = {"experiment": "window_attack", "runs": runs, "blocks_per_run": blocks,
           "measured_heights": [WARMUP + 1, blocks - 33], "base_seed": BASE_SEED, "honest_miners": 5,
           "description": "Constant difficulty, 5 honest miners, delays and templates as in the first report. For "
                          "every window and attacker size: the four candidates ranked best on the tuning seeds, the "
                          "reference strategies, the best-ranked stuffing strategy and block withholding. 'best' is "
                          "the candidate ranked first on the tuning seeds; its numbers here are from the reporting seeds.",
           "cells": []}
    for i, (w, a, best, best_stuff, strategies) in enumerate(cells):
        out["cells"].append({"window": w, "alpha": a, "best": best, "best_stuffing": best_stuff,
                             "specs": {x: s for x, s in strategies},
                             "strategies": _agg_attack(res[i * runs:(i + 1) * runs])})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- difficulty drop (LWMA)
DROP_CYCLES = {"half": [(300, 1.0), (300, 0.5)], "tenth": [(300, 1.0), (300, 0.1)]}


def drop_strategies(w: int, a: float) -> list:
    k = max(w - 2, 1)
    out = [(f"delay({k})", ["delay", {"d": k}]),
           (f"hoard_falling(wait<={k})", ["hoard_falling", {"max_age": k}]),
           (f"hoard_falling_lb8(wait<={k})", ["hoard_falling", {"max_age": k, "lookback": 8, "eps": 0.02}]),
           ("opt_timing(q=0.1)", ["opt_timing", {"q": 0.10, "alpha": a}])]
    if w >= 3:
        out.append((f"pool_timing(1.2, wait<={w - 2})", ["pool_timing", {"theta": 1.2, "max_age": w - 2}]))
        out.append((f"value_timing(1.2, wait<={w - 2})", ["value_timing", {"theta": 1.2, "max_age": w - 2}]))
    return out


def run_drop(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    blocks = blocks or (3600 if quick else 24_000)
    t0 = time.time()
    cells, tasks = [], []
    for name, cyc in DROP_CYCLES.items():
        for w in WINDOWS:
            for a in (0.10, 0.33):
                strategies = drop_strategies(w, a)
                cells.append((name, w, a))
                tasks += [(w, a, BASE_SEED + r, blocks, strategies, {"mode": "lwma", "cycle": cyc})
                          for r in range(runs)]
    res = pool.map(_attack_task, tasks, chunksize=1)
    out = {"experiment": "window_drop", "runs": runs, "blocks_per_run": blocks, "honest_miners": 5,
           "description": "Real LWMA rule; every miner's hashrate alternates between 100 % (300 blocks) and 50 % "
                          "('half') or 10 % ('tenth') (300 blocks). advantage_phase[1]: headers mined after the "
                          "drop; advantage_phase[0]: after the rise.", "cells": []}
    for i, (name, w, a) in enumerate(cells):
        out["cells"].append({"cycle": name, "window": w, "alpha": a,
                             "strategies": _agg_attack(res[i * runs:(i + 1) * runs])})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- option F on top of a window
def run_weightcap(pool, runs=None, blocks=None, quick=False, out_dir=None, window=None, caps=(64, 128)) -> dict:
    """Stuffing strategies under a cap on the share weight one block may credit (option F)."""
    runs = runs or (3 if quick else 16)
    blocks = blocks or (3000 if quick else 20_000)
    with open(os.path.join(out_dir, "window_tune.json"), encoding="utf-8") as f:
        tune = json.load(f)
    t0 = time.time()
    windows = [window] if window else WINDOWS
    cells, tasks = [], []
    for c in tune["cells"]:
        w, a = c["window"], c["alpha"]
        if w not in windows:
            continue
        specs = c["specs"]
        strategies = [(x, specs[x]) for x in c["order"] if x.startswith(STUFFING)][:3]
        for cap in (None,) + tuple(caps):
            cells.append((w, a, cap))
            tasks += [(w, a, BASE_SEED + r, blocks, strategies, {"max_block_weight": cap}) for r in range(runs)]
    res = pool.map(_attack_task, tasks, chunksize=1)
    out = {"experiment": "window_weightcap", "runs": runs, "blocks_per_run": blocks,
           "description": "Option F (a block may credit shares of at most `cap` block difficulties, its own header "
                          "not counted; honest templates take the oldest shares that fit) combined with a window.",
           "cells": []}
    for i, (w, a, cap) in enumerate(cells):
        out["cells"].append({"window": w, "alpha": a, "cap": cap,
                             "strategies": _agg_attack(res[i * runs:(i + 1) * runs])})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- honest network: expiry by delay
DELAYS = [0.0, 2.0, 5.0, 15.0, 60.0]
MINERS = [2, 5, 20, 200]


def _expiry(res, blocks) -> dict:
    nb = (blocks - SHARE_WINDOW - 1) - WARMUP              # blocks in the measured heights
    found = sum(res["shares_found"]) - nb                  # shares, the blocks themselves not counted
    lh = res["lag_hist"]
    tot = sum(lh) or 1
    return {
        "expired": sum(res["shares_expired"]) / found,
        "own_block": lh[0] / tot, "next_block": lh[1] / tot, "later": sum(lh[2:]) / tot,
        "pool_mean": res["pool_before_mean"] / S0,
        "credited": sum(res["credited"]) / res["minted"],
        "block_time": res["time"] / res["blocks"],
        "shares_per_block": found / nb,
    }


def _honest_task(args):
    delay, n, seed, blocks = args
    out = {}
    for w in WINDOWS:
        kw = dict(hashrates=[H0 / n] * n, blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w,
                  awareness="chain")
        if delay is not None:
            kw.update(block_delay=delay, share_delay=delay)
        res = run(SimConfig(**kw))
        if not _conserved(res):
            raise AssertionError("supply not conserved")
        out[w] = _expiry(res, blocks)
    return out


def _agg(rows: list, keys) -> dict:
    return {k: mean_ci([r[k] for r in rows]) for k in keys}


def run_honest(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    blocks = blocks or (3000 if quick else 20_000)
    t0 = time.time()
    cells = [(d, n) for n in MINERS for d in [None] + DELAYS]
    res = pool.map(_honest_task, [(d, n, BASE_SEED + r, blocks) for (d, n) in cells for r in range(runs)], chunksize=1)
    out = {"experiment": "window_honest", "runs": runs, "blocks_per_run": blocks,
           "description": "All miners honest and of equal size, constant difficulty, per-miner chain knowledge. "
                          "delay: seconds for a block and for a share to reach the other miners (null: 2 s for "
                          "blocks, 1 s for shares, as in the first report). Templates are rebuilt every 10 s. "
                          "expired: shares no block credited / shares found.", "cells": []}
    keys = ("expired", "own_block", "next_block", "later", "pool_mean", "credited", "block_time", "shares_per_block")
    for i, (d, n) in enumerate(cells):
        rows = res[i * runs:(i + 1) * runs]
        out["cells"].append({"delay": d, "miners": n,
                             "windows": {str(w): _agg([r[w] for r in rows], keys) for w in WINDOWS}})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- one miner on a slow link
SLOW_CASES = [(0.05, 0.0), (0.05, 30.0), (0.05, 120.0), (0.01, 30.0), (0.01, 120.0)]


def _slow_task(args):
    frac, extra, seed, blocks = args
    n = 20
    rates = [frac * H0] + [(1 - frac) * H0 / (n - 1)] * (n - 1)
    out = {}
    for w in WINDOWS:
        res = run(SimConfig(hashrates=rates, blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w,
                            awareness="chain", link_extra=[extra] + [0.0] * (n - 1)))
        sc, fo, ex = res["share_credit"], res["shares_found"], res["shares_expired"]
        scale = res["blocks"] / ((blocks - SHARE_WINDOW - 1) - WARMUP)
        rec0 = fo[0] - ex[0]
        rec1 = sum(fo[1:]) - sum(ex[1:])
        out[w] = {
            "rel_revenue": sc[0] / sum(sc) / frac,
            "expired": ex[0] / max(fo[0], 1),
            "others_expired": sum(ex[1:]) / sum(fo[1:]),
            "wasted": res["wasted"][0] / max(res["wasted"][0] + fo[0] * scale, 1),
            "credit_per_recorded": (sc[0] / rec0) / (sum(sc[1:]) / rec1) if rec0 else None,
            "blocks": res["blocks_found"][0] / res["blocks"] / frac,
        }
    return out


def run_slow(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 16)
    blocks = blocks or (3000 if quick else 20_000)
    t0 = time.time()
    res = pool.map(_slow_task, [(f, e, BASE_SEED + r, blocks) for (f, e) in SLOW_CASES for r in range(runs)],
                   chunksize=1)
    out = {"experiment": "window_slow", "runs": runs, "blocks_per_run": blocks, "miners": 20,
           "description": "20 honest miners; miner 0 has a link that adds `extra` seconds each way to every block "
                          "and share it sends or receives (the others: 2 s / 1 s). rel_revenue: its revenue share / "
                          "hashrate share. expired: its shares no block credited. wasted: its headers mined on a "
                          "block of its own that lost the race. blocks: its blocks on the chain / expected.",
           "cells": []}
    keys = ("rel_revenue", "expired", "others_expired", "wasted", "blocks")
    for i, (f, e) in enumerate(SLOW_CASES):
        rows = res[i * runs:(i + 1) * runs]
        cell = {"fraction": f, "extra": e, "windows": {}}
        for w in WINDOWS:
            d = _agg([r[w] for r in rows], keys)
            d["credit_per_recorded"] = mean_ci([r[w]["credit_per_recorded"] for r in rows
                                                if r[w]["credit_per_recorded"] is not None])
            cell["windows"][str(w)] = d
        out["cells"].append(cell)
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- rounds beyond the 256-share limit
BURSTS = [None, 300, 600, 1200]
BURST_PERIOD = 200


def _burst_task(args):
    nshares, seed, blocks = args
    out = {}
    for w in WINDOWS:
        kw = dict(hashrates=[H0 / 10] * 10, blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w)
        if nshares:
            kw["burst"] = (BURST_PERIOD, nshares)
        res = run(SimConfig(**kw))
        if not _conserved(res):
            raise AssertionError("supply not conserved")
        out[w] = {"expired": sum(res["shares_expired"]), "found": sum(res["shares_found"]),
                  "full": res["n_full"], "pool_mean": res["pool_before_mean"] / S0}
    return out


def run_burst(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    blocks = blocks or (3000 if quick else 20_000)
    t0 = time.time()
    res = pool.map(_burst_task, [(b, BASE_SEED + r, blocks) for b in BURSTS for r in range(runs)], chunksize=1)
    m_to = blocks - SHARE_WINDOW - 1
    n_bursts = m_to // BURST_PERIOD - WARMUP // BURST_PERIOD
    out = {"experiment": "window_burst", "runs": runs, "blocks_per_run": blocks, "bursts_per_run": n_bursts,
           "description": "10 honest miners. Every 200th round is forced to hold at least n shares before its "
                          "block is found (a block carries 256 at most). lost_per_burst: shares that expire per "
                          "forced round, beyond those that expire without forced rounds in the same run length.",
           "cells": []}
    base = res[:runs]
    for i, b in enumerate(BURSTS):
        rows = res[i * runs:(i + 1) * runs]
        cell = {"shares": b, "windows": {}}
        for w in WINDOWS:
            d = {"expired": mean_ci([r[w]["expired"] / r[w]["found"] for r in rows]),
                 "pool_mean": mean_ci([r[w]["pool_mean"] for r in rows])}
            if b:
                d["lost_per_burst"] = mean_ci([(r[w]["expired"] - b0[w]["expired"]) / n_bursts
                                               for r, b0 in zip(rows, base)])
            cell["windows"][str(w)] = d
        out["cells"].append(cell)
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- proportionality
PROP_FRACTIONS = [0.001, 0.01, 0.10, 0.50, 0.389]
PROP_CASES = [("default", None), ("delay15", 15.0)]


def _prop_task(args):
    delay, seed, blocks = args
    out = {}
    for w in WINDOWS:
        kw = dict(hashrates=[f * H0 for f in PROP_FRACTIONS], blocks=blocks, seed=seed, measure_from=WARMUP + 1,
                  share_window=w)
        if delay is not None:
            kw.update(block_delay=delay, share_delay=delay, awareness="chain")
        res = run(SimConfig(**kw))
        sc, fo, ex = res["share_credit"], res["shares_found"], res["shares_expired"]
        tot = sum(sc)
        cps = [sc[i] / max(fo[i], 1) for i in range(len(PROP_FRACTIONS))]
        out[w] = {"rel": [sc[i] / tot / f for i, f in enumerate(PROP_FRACTIONS)],
                  "work": [fo[i] / sum(fo) / f for i, f in enumerate(PROP_FRACTIONS)],
                  "per_share": [c / cps[3] for c in cps],
                  "expired": [ex[i] / max(fo[i], 1) for i in range(len(PROP_FRACTIONS))]}
    return out


def run_prop(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    t0 = time.time()
    out = {"experiment": "window_prop", "fractions": PROP_FRACTIONS,
           "description": "All miners honest, sizes 0.1 %, 1 %, 10 %, 50 % and 38.9 %. rel: revenue share / "
                          "hashrate share. per_share: credit per share-target header found, relative to the 50 % "
                          "miner in the same run (this removes the luck of how many shares a miner found). "
                          "'default': delays of the first report (2 s / 1 s); 'delay15': blocks and shares take "
                          "15 s to reach the other miners.", "cases": {}}
    for name, delay in PROP_CASES:
        r = runs or (2 if quick else (32 if delay is None else 16))
        b = blocks or (14_400 if quick else (288_000 if delay is None else 144_000))
        res = pool.map(_prop_task, [(delay, BASE_SEED + i, b) for i in range(r)], chunksize=1)
        case = {"runs": r, "blocks_per_run": b, "windows": {}}
        for w in WINDOWS:
            case["windows"][str(w)] = {
                key: [mean_ci([x[w][key][i] for x in res]) for i in range(len(PROP_FRACTIONS))]
                for key in ("rel", "work", "per_share", "expired")}
        out["cases"][name] = case
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- partition longer than the window
PART_LENGTHS = [10, 60]
PART_PERIOD = 400


def _partition_task(args):
    length, seed, blocks = args
    out = {}
    side_b = [5, 6, 7, 8, 9]
    for w in WINDOWS:
        res = run(SimConfig(hashrates=[H0 / 10] * 10, blocks=blocks, seed=seed, measure_from=WARMUP + 1,
                            share_window=w, partition=(PART_PERIOD, length, side_b)))
        if not _conserved(res):
            raise AssertionError("supply not conserved")
        p = res["partition"]
        sc, fo, ex = res["share_credit"], res["shares_found"], res["shares_expired"]
        normal = sum(sc) / (sum(fo) - sum(ex))                 # credit of an average recorded share
        n = max(p["n"], 1)
        out[w] = {
            "partitions": p["n"],
            "headers": p["found"] / n,                         # mined by the losing side per partition
            "valid": p["valid"] / n,                           # of those, valid shares on the winning chain
            "recorded": p["recorded"] / n,                     # of those, credited
            "paid_fraction": p["credit"] / (p["found"] * normal) if p["found"] else 0.0,
            "credit_qbq": p["credit"] / n / 1e8,
            "lost_qbq": (p["found"] * normal - p["credit"]) / n / 1e8,
            "winner_rel": sum(sc[:5]) / sum(sc) / 0.5,
            "loser_rel": sum(sc[5:]) / sum(sc) / 0.5,
            "winner_expired": sum(ex[:5]) / sum(fo[:5]),
        }
    return out


def run_partition(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    blocks = blocks or (4000 if quick else 20_000)
    t0 = time.time()
    res = pool.map(_partition_task, [(length, BASE_SEED + r, blocks) for length in PART_LENGTHS for r in range(runs)],
                   chunksize=1)
    out = {"experiment": "window_partition", "runs": runs, "blocks_per_run": blocks, "period": PART_PERIOD,
           "description": "10 honest miners of equal size. Every 400 blocks the network splits into two halves "
                          "until the winning half has mined `length` blocks; the other half's chain is then "
                          "dropped. Of what the losing half mined during the split, only headers built on the "
                          "last common block are valid shares on the winning chain, and they become known to it "
                          "only at the merge. paid_fraction: what the losing half is credited for that work / "
                          "what the same number of shares earns normally.", "cells": []}
    keys = ("headers", "valid", "recorded", "paid_fraction", "credit_qbq", "lost_qbq", "winner_rel", "loser_rel",
            "winner_expired")
    for i, length in enumerate(PART_LENGTHS):
        rows = res[i * runs:(i + 1) * runs]
        out["cells"].append({"length": length, "partitions_per_run": rows[0][WINDOWS[0]]["partitions"],
                             "windows": {str(w): _agg([r[w] for r in rows], keys) for w in WINDOWS}})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- launch at share difficulty 1
LAUNCH_D = [1, 4, 16, 31]
LAUNCH_JOIN = 300
LAUNCH_WINDOWS = [8, 32, 100, 500]


def _launch_task(args):
    d, seed = args
    h = d / 60.0
    blocks = LAUNCH_JOIN + 500
    out = {}
    for w in WINDOWS:
        res = run(SimConfig(hashrates=[h, 0.0], blocks=blocks, seed=seed, initial_difficulty=d, share_window=w,
                            awareness="chain", schedule=[(LAUNCH_JOIN, [h, h])], measure_from=1, measure_to=blocks,
                            series=True))
        if not _conserved(res):
            raise AssertionError("supply not conserved")
        cr = res["series"]["credit"]
        row = {"second_rel": []}
        for k in LAUNCH_WINDOWS:
            a = sum(cr[0][LAUNCH_JOIN:LAUNCH_JOIN + k])
            b = sum(cr[1][LAUNCH_JOIN:LAUNCH_JOIN + k])
            row["second_rel"].append(b / (a + b) / 0.5 if a + b else None)
        fo, ex = res["shares_found"], res["shares_expired"]
        row["second_expired"] = ex[1] / max(fo[1], 1)
        row["first_expired"] = ex[0] / max(fo[0], 1)
        row["shares_per_block"] = sum(res["series"]["shares"][LAUNCH_JOIN:]) / 500.0
        row["first_alone_credited"] = sum(cr[0][:LAUNCH_JOIN]) / (LAUNCH_JOIN * S0)
        out[w] = row
    return out


def run_launch(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (8 if quick else 400)
    t0 = time.time()
    res = pool.map(_launch_task, [(d, BASE_SEED + r) for d in LAUNCH_D for r in range(runs)], chunksize=1)
    out = {"experiment": "window_launch", "runs": runs, "join_after_block": LAUNCH_JOIN,
           "blocks_after_join": LAUNCH_WINDOWS,
           "description": "Constant difficulty 1, 4, 16 and 31 (share difficulty 1), hashrate set for 60 s blocks. "
                          "One miner alone for 300 blocks, then a second with the same hashrate. second_rel: the "
                          "second miner's share of the credits / 50 %, over the first 8, 32, 100 and 500 blocks "
                          "after it joined. expired: share-target headers that no block credited.", "cells": []}
    for i, d in enumerate(LAUNCH_D):
        rows = res[i * runs:(i + 1) * runs]
        cell = {"difficulty": d, "windows": {}}
        for w in WINDOWS:
            cell["windows"][str(w)] = {
                "second_rel": [mean_ci([r[w]["second_rel"][j] for r in rows if r[w]["second_rel"][j] is not None])
                               for j in range(len(LAUNCH_WINDOWS))],
                "second_expired": mean_ci([r[w]["second_expired"] for r in rows]),
                "first_expired": mean_ci([r[w]["first_expired"] for r in rows]),
                "shares_per_block": mean_ci([r[w]["shares_per_block"] for r in rows]),
                "first_alone_credited": mean_ci([r[w]["first_alone_credited"] for r in rows]),
            }
        out["cells"].append(cell)
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- several miners time the pool
CROWD_WINDOWS = [3, 4, 6, 32]
CROWD_FRACTIONS = [0.5, 0.9]
CROWD_STRATEGY = ("opt_timing(q=0.1)", ["opt_timing", {"q": 0.10, "alpha": 0.0}])


def _crowd_task(args):
    w, frac, seed, blocks = args
    rates = [frac * H0 / 5] * 5 + [(1 - frac) * H0 / 5] * 5
    who = [0, 1, 2, 3, 4]
    kw = dict(hashrates=rates, blocks=blocks, seed=seed, measure_from=WARMUP + 1, share_window=w)
    out = {"honest": _metrics(run(SimConfig(**kw)), who)}
    label, spec = CROWD_STRATEGY
    res = run(SimConfig(strategies={i: make(_spec(spec)) for i in who}, **kw))
    if not _conserved(res):
        raise AssertionError("supply not conserved")
    out[label] = _metrics(res, who)
    return out


def run_crowd(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    blocks = blocks or (3000 if quick else 20_000)
    t0 = time.time()
    cells = [(w, f) for f in CROWD_FRACTIONS for w in CROWD_WINDOWS]
    res = pool.map(_crowd_task, [(w, f, BASE_SEED + r, blocks) for (w, f) in cells for r in range(runs)], chunksize=1)
    out = {"experiment": "window_crowd", "runs": runs, "blocks_per_run": blocks,
           "description": "Five miners of equal size with `fraction` of the hashrate between them all follow the "
                          "timing rule; five honest miners share the rest. advantage: the five's revenue share / "
                          "their share when honest; honest_effect: the same for the five honest miners.",
           "cells": []}
    for i, (w, f) in enumerate(cells):
        out["cells"].append({"window": w, "fraction": f, "strategies": _agg_attack(res[i * runs:(i + 1) * runs])})
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


# --------------------------------------------------------------------------- the timing rule: model against simulator
def _model_task(args):
    from .crosscheck import timing_rule_prediction
    w, q, rounds, seed = args
    return timing_rule_prediction(w, q, rounds, seed)


def run_model(pool, runs=None, blocks=None, quick=False, out_dir=None) -> dict:
    runs = runs or (2 if quick else 12)
    rounds = blocks or (20_000 if quick else 400_000)
    t0 = time.time()
    res = pool.map(_model_task, [(w, 0.10, rounds, 100 + r) for w in WINDOWS for r in range(runs)], chunksize=1)
    out = {"experiment": "window_model", "runs": runs, "rounds_per_run": rounds, "q": 0.10,
           "description": "Advantage of the timing rule opt_timing(q=0.1) as predicted by the model the rule is "
                          "computed from (policy.py: honest pool process, a miner too small to move the pool), "
                          "without the simulator.",
           "windows": {str(w): mean_ci(res[i * runs:(i + 1) * runs]) for i, w in enumerate(WINDOWS)}}
    out["elapsed_s"] = round(time.time() - t0, 1)
    return out


EXPERIMENTS = {
    "window_tune": run_tune,
    "window_attack": run_attack,
    "window_drop": run_drop,
    "window_honest": run_honest,
    "window_slow": run_slow,
    "window_burst": run_burst,
    "window_prop": run_prop,
    "window_partition": run_partition,
    "window_launch": run_launch,
    "window_crowd": run_crowd,
    "window_model": run_model,
    "window_weightcap": run_weightcap,
}
# window_weightcap is run only if stuffing still pays at the window under consideration
ALL = [x for x in EXPERIMENTS if x != "window_weightcap"]
