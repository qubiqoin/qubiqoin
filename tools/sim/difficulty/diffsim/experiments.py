"""Experiment definitions, the parallel runner and the result files.

Every experiment is a list of cells (plain dictionaries). A cell is one
candidate in one setting; it is run `runs` times with seeds that depend only
on the experiment, the setting and the run number (not on the candidate, so
all candidates see the same random draws, and not on the number of worker
processes). The result of a cell is the summary of each metric over its
runs: mean, 95 % Student-t interval, standard deviation, median, 5 % and
95 % quantiles, minimum, maximum, and the number of runs in which the metric
was undefined (`missing`).

    python -m diffsim run <experiment> [--quick] [--procs N] [--out DIR]

writes `<experiment>.json` to `docs/research/difficulty-adjustment/`.
"""

from __future__ import annotations

import json
import math
import multiprocessing
import os
import random
import time
from typing import Callable, Dict, List, Optional

from . import auditmodel, scenarios, workfork
from .consts import D_UNIT, H_UNIT, T
from .engine import Miner, Sim
from .rules import all_rules, parse_candidate
from .stats import stable_seed, summarize, wilson
from .strategies import auditor_53, make_strategy, search_family, true_time

MAX_PROCS = 6
OUT_DIR = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..", "docs", "research", "difficulty-adjustment"))

# ---------------------------------------------------------------------------
# Candidate sets
# ---------------------------------------------------------------------------


def screen_candidates() -> List[str]:
    """Every difficulty rule under the current timestamp rule and under
    "not below the parent", and three rules under the two other timestamp
    rules."""
    out = []
    for r in all_rules():
        out.append(f"{r.name}|mtp")
        out.append(f"{r.name}|nondec")
    for r in ("current", "lwma-cnone", "asert-b1-3600", "wtema-60"):
        out.append(f"{r}|strict")
        out.append(f"{r}|back300")
    return out


# The candidates that go through the full battery. Chosen after the screening
# experiments (`screen`, `steady`, `lower`, `work`); section 5 of the report
# gives the reason for each.
SHORTLIST = [
    "current|mtp",
    "lwma-c600|mtp",
    "lwma-cnone|nondec",
    "lwma-cnone-pad|nondec",
    "lwma-cnone-f4-pad|nondec",
    "asert-b1-1800|nondec",
    "asert-b1-3600|nondec",
    "wtema-45|nondec",
    "wtema-60|nondec",
    "wtema-90|nondec",
]
# Only the launch experiment: the same rule anchored at the genesis timestamp.
LAUNCH_EXTRA = ["asert-g-1800|nondec"]

# ---------------------------------------------------------------------------
# Workers (module level: they run in worker processes)
# ---------------------------------------------------------------------------


def _summ(rows: List[Dict[str, Optional[float]]]) -> Dict[str, dict]:
    keys: List[str] = []
    for r in rows:
        for k in r:
            if k not in keys:
                keys.append(k)
    return {k: summarize(r.get(k) for r in rows) for k in keys}


def _w_steady(cell):
    rows = [scenarios.steady(cell["cand"], stable_seed("steady", r), cell["blocks"]) for r in range(cell["runs"])]
    return _summ(rows)


def _w_launch(cell):
    rows = [
        scenarios.launch(cell["cand"], cell["k_num"], cell["k_den"], cell["variant"], stable_seed("launch", cell["k_num"], cell["k_den"], cell["variant"], r))
        for r in range(cell["runs"])
    ]
    return _summ(rows)


def _w_join(cell):
    rows = [
        scenarios.join_leave(cell["cand"], cell["m"], cell["hours"], cell["stamps"], stable_seed("join", cell["m"], cell["hours"], cell["warm"], r), cell["warm"])
        for r in range(cell["runs"])
    ]
    return _summ(rows)


def _w_hop(cell):
    rows = [
        scenarios.hop(cell["cand"], cell["m"], cell["theta"], stable_seed("hop", cell["m"], r), cell["blocks"], cell.get("stamps", "true"))
        for r in range(cell["runs"])
    ]
    return _summ(rows)


def _w_split(cell):
    rows = [scenarios.split(cell["cand"], cell["a"], cell["hours"], stable_seed("split", cell["a"], cell["hours"], r)) for r in range(cell["runs"])]
    out = _summ(rows)
    out["small_wins"] = wilson(int(sum(r["small_wins"] for r in rows)), len(rows))
    return out


def _w_clocks(cell):
    rows = [scenarios.clocks(cell["cand"], cell["scenario"], stable_seed("clocks", cell["scenario"], r), cell["blocks"]) for r in range(cell["runs"])]
    return _summ(rows)


# --- expectation model -------------------------------------------------------

SCREEN_ROWS = [(10, 6, False), (10, 6, True), (20, 6, True), (100, 2, False), (100, 2, True)]


def _w_screen(cell):
    rule, tsr = parse_candidate(cell["cand"])
    out: Dict[str, object] = {}
    for m, hours, back in SCREEN_ROWS:
        peak, first, ninety = auditmodel.join_and_leave(rule, tsr, m, hours, back)
        key = f"m{m}_h{hours}_{'low' if back else 'true'}"
        out[key] = {"peak": peak, "first_h": first, "next90_h": ninety}
    just = out["m10_h6_true"]["peak"]
    reached = out["m10_h6_low"]["peak"]
    out["qbq_c_2_ratio"] = reached / just
    out["qbq_c_2_passes"] = bool(reached <= 2.0 * just)
    # the chain of lowest timestamps from genesis (initial difficulty 200, as the audit test)
    ds = auditmodel.backdated_from_genesis(rule, tsr, 400, initial=200)
    out["ladder"] = {str(k): ds[k - 1] / 200 for k in (7, 14, 20, 60, 90, 200, 400)}
    out["max_step"] = max(ds[i] / ds[i - 1] for i in range(1, len(ds)))
    cum, blocks_to_1000 = 0, None
    for i, x in enumerate(ds):
        if x >= 200_000:
            blocks_to_1000 = i + 1
            break
        cum += x
    out["blocks_to_1000x"] = blocks_to_1000
    out["work_to_1000x"] = cum / 200 if blocks_to_1000 is not None else None
    return out


def _w_repro(cell):
    rule, tsr = parse_candidate("current|mtp")
    out: Dict[str, object] = {"table": [], "from_genesis": auditmodel.backdated_from_genesis(rule, tsr, 20)}
    for m, hours in auditmodel.AUDIT_ROWS:
        for back in (False, True):
            peak, first, ninety = auditmodel.join_and_leave(rule, tsr, m, hours, back)
            out["table"].append(
                {"m": m, "hours": hours, "backdated": back, "peak": peak, "first_h": first, "next90_h": ninety, "audit": auditmodel.AUDIT_TABLE.get((m, hours, back))}
            )
    res = [(auditmodel.mean_interval(rule, tsr, make_strategy(spec)), name) for name, spec in auditor_53()]
    honest = res[0][0]
    fastest = min(res)
    out["strategies"] = {
        "count": len(res),
        "honest": honest,
        "fastest": fastest[0],
        "fastest_name": fastest[1],
        "slower_than_honest": sum(1 for v, _ in res if v > honest * 1.02),
    }
    return out


# --- (f) lowering -------------------------------------------------------------


def _period(spec: str) -> int:
    p = spec.split(":")
    if p[0] == "hold":
        return int(p[1]) + 1 + int(p[2])
    if p[0] == "blocks":
        return int(p[1]) + int(p[3])
    if p[0] in ("every", "saw"):
        return int(p[1])
    if p[0] == "alt" or spec == "alt":
        return 2
    return 1


LOWER_WARM = 300  # blocks with true timestamps before the strategy starts


def det_interval(cand: str, spec: str) -> float:
    """True seconds per block of one miner with all of the hashrate that
    stamps by `spec`, in the expectation model (a block takes exactly
    `difficulty / hashrate`). Infinity if the difficulty passes a million
    times the honest level.

    How it is measured matters. The chain first runs `LOWER_WARM` blocks
    with true timestamps, so the window of the rule is full and the chain is
    on its schedule. Then the strategy starts, and the mean is taken over
    everything from its first block on: a whole number of periods, at least
    9,000 blocks and 9 periods. Nothing is skipped, so a strategy that
    stalls the chain first and collects a burst of blocks afterwards (which
    a rule that repays lost time allows) is charged for the stall. The
    one-off gain of stamping 300 seconds ahead (5 blocks, ever) shows as at
    most 0.06 percent."""
    rule, tsr = parse_candidate(cand)
    per = _period(spec)
    n = max(math.ceil(9000 / per), 9) * per
    sim = Sim(rule, tsr, D_UNIT, 0, luck=False)
    sim.run([Miner(0, H_UNIT, true_time)], blocks=LOWER_WARM)
    blow = D_UNIT * 1_000_000
    sim.run([Miner(0, H_UNIT, make_strategy(spec))], blocks=n, until=lambda s: s.dn > blow)
    if sim.height < LOWER_WARM + n:
        return float("inf")
    return (sim.found[LOWER_WARM + n] - sim.found[LOWER_WARM]) / n


def _perturb(spec: str, rng: random.Random) -> str:
    p = spec.split(":")

    def jig(v: int, lo: int = 0) -> int:
        step = max(1, abs(v) // 5)
        return max(lo, v + rng.randint(-step, step))

    if p[0] == "hold":
        p[1], p[2] = str(jig(int(p[1]), 1)), str(jig(int(p[2])))
    elif p[0] == "blocks":
        p[1], p[3] = str(jig(int(p[1]), 1)), str(jig(int(p[3]), 1))
    elif p[0] == "saw":
        p[1] = str(jig(int(p[1]), 2))
        p[2] = str(jig(int(p[2]), -10**6))
        p[3] = str(min(300, jig(int(p[3]), -10**6)))
    elif p[0] == "every":
        p[1] = str(jig(int(p[1]), 2))
    elif p[0] == "smooth":
        p[1] = str(jig(int(p[1]), 1))
    elif p[0] == "offset":
        p[1] = str(min(299, jig(int(p[1]), -10**6)))
    return ":".join(p)


def _poisson_interval(cand: str, spec: str, seed: int, blocks: int, share: float) -> float:
    # as det_interval: a warm-up with true timestamps, then everything is counted
    rule, tsr = parse_candidate(cand)
    sim = Sim(rule, tsr, D_UNIT, seed)
    sim.run([Miner(0, H_UNIT, true_time)], blocks=LOWER_WARM)
    if share >= 1.0:
        miners = [Miner(0, H_UNIT, make_strategy(spec))]
    else:
        miners = [Miner(0, H_UNIT * (1 - share), true_time), Miner(1, H_UNIT * share, make_strategy(spec))]
    blow = D_UNIT * 1_000_000
    sim.run(miners, blocks=blocks, until=lambda x: x.dn > blow)
    if sim.height < LOWER_WARM + blocks:
        return float("inf")
    return (sim.found[LOWER_WARM + blocks] - sim.found[LOWER_WARM]) / blocks


def _paired(cand: str, spec: str, seeds: List[int], blocks: int, share: float = 1.0, cache: Optional[dict] = None) -> Dict[str, dict]:
    """Poisson runs of strategy `spec` against the same draws with true
    timestamps: `gain_pct` is how many percent more blocks per hour the
    chain produces. `share` is the strategist's part of the hashrate; the
    rest stamps the true time."""
    gains, means, honests = [], [], []
    cache = cache if cache is not None else {}
    for seed in seeds:
        key = (seed, blocks, share)
        if key not in cache:
            cache[key] = _poisson_interval(cand, "true", seed, blocks, share)
        honest = cache[key]
        strat = _poisson_interval(cand, spec, seed, blocks, share)
        honests.append(honest)
        means.append(strat if math.isfinite(strat) else None)
        gains.append((honest / strat - 1) * 100 if math.isfinite(strat) else -100.0)
    return {"interval": summarize(means), "gain_pct": summarize(gains), "honest_interval": summarize(honests)}


LOWER_FIXED = ("smooth:60", "smooth:61", "smooth:63", "latest", "alt", "greedy", "look2")
SLOW_SPECS = ("greedy", "look2")


def _w_lower(cell):
    """Scenario (f) for one candidate.

    1. Expectation model: every strategy of `search_family()`, then ten
       random variations of each of the best three.
    2. Poisson, selection (seed set A): the best five of step 1 and the
       fixed strategies of `LOWER_FIXED`, then eight random variations of
       the best of them.
    3. Poisson, confirmation (seed set B, not used for any choice): the best
       two of step 2. `best_poisson` is the better of these two; its
       interval is not inflated by the search.
    4. The same strategy with half of the hashrate, the other half honest.
    """
    cand = cell["cand"]
    specs = cell["specs"]
    quick = bool(cell.get("quick"))
    found = [(det_interval(cand, s), s) for s in specs]
    honest = det_interval(cand, "true")
    found.sort()
    rng = random.Random(stable_seed("perturb", cand))
    tried = len(found)
    if not quick:
        for _, base_s in list(found[:3]):
            for _ in range(10):
                s = _perturb(base_s, rng)
                if s == base_s:
                    continue
                found.append((det_interval(cand, s), s))
                tried += 1
        found.sort()
    best_det = found[0]
    stage_a: List[str] = []
    for _, s in found:
        if s not in stage_a and s != "true":
            stage_a.append(s)
        if len(stage_a) >= (2 if quick else 5):
            break
    for s in LOWER_FIXED:
        if s not in stage_a:
            stage_a.append(s)
    runs_a, runs_b, blocks = cell["runs_a"], cell["runs_b"], cell["blocks"]
    seeds_a = [stable_seed("lowerA", r) for r in range(runs_a)]
    seeds_b = [stable_seed("lowerB", r) for r in range(runs_b)]
    cache: dict = {}

    def evaluate(s: str, seeds: List[int]) -> Dict[str, dict]:
        if s in SLOW_SPECS:
            return _paired(cand, s, seeds[: max(2, len(seeds) // 2)], blocks // 2, cache=cache)
        return _paired(cand, s, seeds, blocks, cache=cache)

    sel: Dict[str, Dict[str, dict]] = {s: evaluate(s, seeds_a) for s in stage_a}
    gain = lambda s: sel[s]["gain_pct"].get("mean", -1e9)  # noqa: E731
    top = max(sel, key=gain)
    if not quick and ":" in top:
        for _ in range(8):
            s = _perturb(top, rng)
            if s not in sel:
                sel[s] = evaluate(s, seeds_a)
                tried += 1
    ranked = sorted(sel, key=gain, reverse=True)
    confirm = {s: evaluate(s, seeds_b) for s in ranked[:2]}
    best = max(confirm, key=lambda s: confirm[s]["gain_pct"].get("mean", -1e9))
    out: Dict[str, object] = {
        "honest_det": honest,
        "tried": tried,
        "best_det": {"spec": best_det[1], "interval": best_det[0], "gain_pct": (honest / best_det[0] - 1) * 100 if math.isfinite(best_det[0]) else None},
        "top_det": [{"spec": s, "interval": v} for v, s in found[:8]],
        "selection": {s: {"gain_pct": sel[s]["gain_pct"].get("mean"), "interval": sel[s]["interval"].get("mean")} for s in ranked},
        "confirm": confirm,
        "best_poisson": {"spec": best, **confirm[best]},
        "half_share": {"spec": best, **_paired(cand, best, seeds_b, blocks, share=0.5)},
    }
    return out


# --- (i) cumulative work --------------------------------------------------------


def _w_work(cell):
    rule, tsr = parse_candidate(cell["cand"])
    initial = D_UNIT
    out: Dict[str, object] = {}
    bases = {"genesis": ([1_796_342_400], [initial]), "tip": workfork.steady_base(initial)}
    for fork, (bts, bd) in bases.items():
        for z in cell["zs"]:
            chains = workfork.ladders(rule, tsr, bts, bd, initial, initial, z)
            for f in cell["fs"]:
                res = workfork.best_ladder(chains, f * z * initial, cell["samples"], stable_seed("work", fork, z, f))
                out[f"{fork}_z{z}_f{f}"] = res
    return out


def _w_workhash(cell):
    """Work per hash of a private miner over a fixed number of hashes."""
    rule, tsr = parse_candidate(cell["cand"])
    seconds = cell["hours"] * 3600.0
    ratios = []
    for r in range(cell["runs"]):
        sim = Sim(rule, tsr, D_UNIT, stable_seed("workhash", r))
        sim.run([Miner(0, H_UNIT, true_time)], blocks=300)
        sim.work = 0
        sim.run([Miner(0, H_UNIT, make_strategy(cell["stamps"]))], seconds=seconds, blocks=scenarios.MAX_BLOCKS)
        ratios.append(sim.work / (H_UNIT * seconds))
    return {"work_per_hash": summarize(ratios)}


WORKERS: Dict[str, Callable] = {
    "repro": _w_repro,
    "screen": _w_screen,
    "steady": _w_steady,
    "lower": _w_lower,
    "work": _w_work,
    "workhash": _w_workhash,
    "launch": _w_launch,
    "joinleave": _w_join,
    "launchattack": _w_join,
    "shares": _w_join,
    "hop": _w_hop,
    "split": _w_split,
    "clocks": _w_clocks,
    "d0": _w_launch,
    "tau": _w_join,
    "extreme": _w_join,
}

# ---------------------------------------------------------------------------
# Cells
# ---------------------------------------------------------------------------

K_FACTORS = [(1, 1000), (1, 100), (1, 10), (1, 1), (10, 1), (100, 1), (1000, 1)]


def cells(name: str, quick: bool) -> List[dict]:
    q = quick
    if name == "repro":
        return [{}]
    if name == "screen":
        return [{"cand": c} for c in screen_candidates()]
    if name == "steady":
        return [{"cand": c, "runs": 4 if q else 40, "blocks": 3_000 if q else 6_000} for c in screen_candidates()]
    if name == "lower":
        specs = search_family()
        if q:
            specs = specs[::9]
        return [{"cand": c, "specs": specs, "runs_a": 2 if q else 4, "runs_b": 2 if q else 12, "blocks": 3_000 if q else 9_000, "quick": q} for c in screen_candidates()]
    if name == "work":
        return [{"cand": c, "zs": [10, 100, 1000], "fs": [0.1, 0.3, 0.5], "samples": 2_000 if q else 20_000} for c in screen_candidates()]
    if name == "workhash":
        return [
            {"cand": c, "stamps": s, "hours": 24, "runs": 3 if q else 30}
            for c in SHORTLIST
            for s in ("true", "lowest", "latest", "alt", "hold:89:0:hi", "smooth:60")
        ]
    if name == "launch":
        out = []
        runs = 4 if q else 100
        for c in SHORTLIST + LAUNCH_EXTRA:
            for kn, kd in K_FACTORS:
                out.append({"cand": c, "k_num": kn, "k_den": kd, "variant": "one", "runs": runs})
            for kn, kd in ((1, 10), (1, 1), (10, 1)):
                out.append({"cand": c, "k_num": kn, "k_den": kd, "variant": "grow", "runs": runs})
            for v in ("gap6h", "gap3d"):
                out.append({"cand": c, "k_num": 1, "k_den": 1, "variant": v, "runs": runs})
        return out
    if name == "joinleave":
        out = []
        for c in SHORTLIST:
            for m in (2, 5, 10, 20, 100):
                for hours in (1, 2, 6, 12):
                    for stamps in ("true", "lowest"):
                        out.append({"cand": c, "m": m, "hours": hours, "stamps": stamps, "warm": 300, "runs": 4 if q else 100})
        return out
    if name == "launchattack":
        out = []
        for c in SHORTLIST:
            for warm in (0, 12):
                for m in (5, 10, 20, 100):
                    for hours in (1, 2, 6):
                        for stamps in ("true", "lowest"):
                            out.append({"cand": c, "m": m, "hours": hours, "stamps": stamps, "warm": warm, "runs": 4 if q else 100})
        return out
    if name == "shares":
        out = []
        for c in SHORTLIST:
            for share in (0.50, 0.55, 0.60, 0.667, 0.70, 0.75, 0.80, 0.84, 0.90):
                m = round(share / (1 - share), 4)
                for hours, stamps in ((6, "true"), (6, "lowest"), (24, "lowest")):
                    out.append({"cand": c, "share": share, "m": m, "hours": hours, "stamps": stamps, "warm": 300, "runs": 4 if q else 100})
        return out
    if name == "hop":
        out = []
        for c in SHORTLIST:
            for m, thetas in ((1, (1.02, 1.1, 1.25, 1.5)), (3, (1.02, 1.1, 1.25, 1.5, 2.0, 3.0)), (10, (1.02, 1.1, 1.25, 1.5, 2.0, 3.0, 5.0, 8.0))):
                for th in thetas:
                    out.append({"cand": c, "m": m, "theta": th, "runs": 2 if q else 24, "blocks": 1_500 if q else 10_000})
        return out
    if name == "split":
        out = []
        for c in SHORTLIST:
            for a in (0.1, 0.3, 0.5):
                for hours in (1, 6, 24):
                    out.append({"cand": c, "a": a, "hours": hours, "runs": 4 if q else 100})
        return out
    if name == "clocks":
        out = []
        for r in ("current", "asert-b1-3600", "wtema-60"):
            for t in ("mtp", "nondec", "strict", "back300"):
                for sc in ("skew", "skew+future30", "skew+low30"):
                    out.append({"cand": f"{r}|{t}", "scenario": sc, "runs": 3 if q else 16, "blocks": 3_000 if q else 5_000})
        return out
    if name == "d0":
        # the mainnet placeholder (6,000,000,000) against the project's own measured hashrates
        from .consts import CPU32_HS, MAINNET_PLACEHOLDER_D0, RTX4090_HS

        out = []
        for label, hs in (("one 32-thread CPU", CPU32_HS), ("one RTX 4090", RTX4090_HS), ("three RTX 4090", 3 * RTX4090_HS), ("ten RTX 4090", 10 * RTX4090_HS)):
            for c in D0_CANDIDATES:
                out.append({"cand": c, "who": label, "k_num": MAINNET_PLACEHOLDER_D0, "k_den": hs * T, "variant": "one", "runs": 6 if q else 100})
        return out
    if name == "tau":
        out = []
        for c in TAU_CANDIDATES:
            for m, hours in ((10, 6), (100, 2), (100, 6), (1000, 1)):
                for stamps in ("true", "lowest"):
                    out.append({"cand": c, "m": m, "hours": hours, "stamps": stamps, "warm": 300, "runs": 4 if q else 100})
        return out
    if name == "extreme":
        # a miner with 300 or 1,000 times the rest for one hour: the stall after it leaves and what follows
        out = []
        for c in SHORTLIST:
            for m in (300, 1000):
                for stamps in ("true", "lowest"):
                    out.append({"cand": c, "m": m, "hours": 1, "stamps": stamps, "warm": 300, "runs": 4 if q else 100})
        return out
    raise KeyError(name)


D0_CANDIDATES = ["current|mtp", "asert-b1-3600|nondec", "wtema-60|nondec", "wtema-90|nondec"]
TAU_CANDIDATES = [f"asert-b1-{tau}|nondec" for tau in (900, 1800, 2700, 3600, 7200)] + [f"wtema-{n}|nondec" for n in (30, 45, 60, 90, 120)]

SCREENING = ["repro", "screen", "steady", "lower", "work"]
BATTERY = ["launch", "joinleave", "launchattack", "shares", "extreme", "hop", "split", "clocks", "workhash", "d0", "tau"]
ALL = SCREENING + BATTERY

# ---------------------------------------------------------------------------
# Runner
# ---------------------------------------------------------------------------


def _clean(o):
    """Replace non-finite floats (JSON has none) by None."""
    if isinstance(o, float):
        return o if math.isfinite(o) else None
    if isinstance(o, dict):
        return {k: _clean(v) for k, v in o.items()}
    if isinstance(o, (list, tuple)):
        return [_clean(v) for v in o]
    return o


def _task(args):
    name, cell = args
    t0 = time.time()
    res = WORKERS[name](cell)
    return _clean(res), time.time() - t0


def run(name: str, quick: bool = False, procs: int = MAX_PROCS, out_dir: Optional[str] = None, echo: bool = True) -> str:
    procs = max(1, min(int(procs), MAX_PROCS))
    out_dir = out_dir or OUT_DIR
    os.makedirs(out_dir, exist_ok=True)
    cs = cells(name, quick)
    t0 = time.time()
    tasks = [(name, c) for c in cs]
    if procs == 1 or len(tasks) == 1:
        results = [_task(t) for t in tasks]
    else:
        # heaviest cells first would need a cost model; chunks of one keep the workers balanced
        with multiprocessing.Pool(procs) as pool:
            results = pool.map(_task, tasks, chunksize=1)
    doc = {
        "experiment": name,
        "command": f"python -m diffsim run {name}" + (" --quick" if quick else ""),
        "quick": quick,
        "cells": [],
        "seconds": round(time.time() - t0, 1),
    }
    for c, (res, secs) in zip(cs, results):
        params = {k: v for k, v in c.items() if k not in ("specs",)}
        doc["cells"].append({"params": params, "result": res, "cell_seconds": round(secs, 2)})
    path = os.path.join(out_dir, f"{name}.json")
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(doc, fh, indent=1, sort_keys=True, allow_nan=False, default=_json_default)
        fh.write("\n")
    if echo:
        print(f"{name}: {len(cs)} cells, {doc['seconds']} s -> {path}")
    return path


def _json_default(o):
    raise TypeError(f"not JSON serialisable: {o!r}")


__all__ = ["run", "cells", "SHORTLIST", "ALL", "SCREENING", "BATTERY", "screen_candidates", "det_interval", "OUT_DIR", "MAX_PROCS"]
