"""Tables of section 9 of the report (option B measured), built from the window_*.json files."""

from __future__ import annotations

import json
import os

from .report import _table, ci, pct

WINDOWS = [2, 3, 4, 6, 8, 16, 32]
ALPHAS = [0.10, 0.20, 0.33, 0.45]
RECOMMENDED = 4          # the window value section 9 recommends (used for the summary tables only)


def _load(d, name):
    path = os.path.join(d, f"{name}.json")
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def pci(x, nd=2):
    """mean [lo, hi] in percent"""
    if x is None or x.get("mean") is None:
        return "n/a"
    if x.get("lo") is None:
        return f"{x['mean'] * 100:.{nd}f} %"
    return f"{x['mean'] * 100:.{nd}f} % [{x['lo'] * 100:.{nd}f}, {x['hi'] * 100:.{nd}f}]"


def wname(w):
    return f"{w} (present rule)" if w == 32 else str(w)


def _cell(exp, w, a):
    for c in exp["cells"]:
        if c["window"] == w and abs(c["alpha"] - a) < 1e-9:
            return c
    raise KeyError((w, a))


# --------------------------------------------------------------------------- attack side
def _by_window(exp, fn, alphas=ALPHAS):
    header = ["window (blocks)"] + [pct(a) for a in alphas]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w)] + [fn(_cell(exp, w, a)) for a in alphas])
    return _table(header, rows)


def best_table(exp):
    return _by_window(exp, lambda c: ci(c["strategies"][c["best"]]["advantage"]))


def best_names_table(exp):
    return _by_window(exp, lambda c: f"`{c['best']}`")


def strat_table(exp, label, key="advantage", fmt=ci):
    def fn(c):
        s = c["strategies"].get(label)
        return fmt(s[key]) if s else "n/a"
    return _by_window(exp, fn)


def best_key_table(exp, key, fmt=ci):
    return _by_window(exp, lambda c: fmt(c["strategies"][c["best"]][key]))


def stuffing_table(exp):
    def fn(c):
        lab = c["best_stuffing"]
        if not lab:
            return "none possible"
        s = c["strategies"][lab]
        return f"{ci(s['advantage'])}; {s['scaled_per_1000']:.1f}"
    return _by_window(exp, fn)


def stuffing_names_table(exp):
    return _by_window(exp, lambda c: f"`{c['best_stuffing']}`" if c["best_stuffing"] else "none")


def all_attack_table(exp, a):
    """Every strategy measured on the reporting seeds for one attacker size (appendix)."""
    header = ["window", "strategy", "advantage", "honest miners' revenue", "honest shares expired",
              "attacker shares expired", "blocks with scaled credits per 1000"]
    rows = []
    for w in WINDOWS:
        c = _cell(exp, w, a)
        for label, s in c["strategies"].items():
            if label == "honest":
                continue
            mark = " (ranked first on the tuning seeds)" if label == c["best"] else ""
            rows.append([wname(w), f"`{label}`{mark}", ci(s["advantage"]), ci(s["honest_effect"]),
                         pci(s["honest_expired"]), pci(s["attacker_expired"]), f"{s['scaled_per_1000']:.1f}"])
    return _table(header, rows)


def drop_table(exp, cycle):
    header = ["window (blocks)", "10 %: after the drop", "strategy", "10 %: after the rise (same strategy)",
              "33 %: after the drop", "strategy", "33 %: after the rise (same strategy)"]
    rows = []
    for w in WINDOWS:
        row = [wname(w)]
        for a in (0.10, 0.33):
            c = next(x for x in exp["cells"] if x["cycle"] == cycle and x["window"] == w and abs(x["alpha"] - a) < 1e-9)
            best = max((k for k in c["strategies"] if k != "honest"),
                       key=lambda k: c["strategies"][k]["advantage_phase"][1]["mean"])
            s = c["strategies"][best]
            row += [ci(s["advantage_phase"][1]), f"`{best}`", ci(s["advantage_phase"][0])]
        rows.append(row)
    return _table(header, rows)


# --------------------------------------------------------------------------- honest side
def _dname(d):
    return "2 s / 1 s (first report)" if d is None else f"{d:g} s"


def expiry_table(exp, n):
    cells = [c for c in exp["cells"] if c["miners"] == n]
    header = ["window (blocks)"] + [_dname(c["delay"]) for c in cells]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w)] + [pci(c["windows"][str(w)]["expired"], 3) for c in cells])
    return _table(header, rows)


def expiry_miners_table(exp, delays=(2.0, 15.0)):
    header = ["window (blocks)"] + [f"{n} miners, {d:g} s" for d in delays for n in (2, 5, 20, 200)]
    rows = []
    for w in WINDOWS:
        row = [wname(w)]
        for d in delays:
            for n in (2, 5, 20, 200):
                c = next(x for x in exp["cells"] if x["miners"] == n and x["delay"] == d)
                row.append(pci(c["windows"][str(w)]["expired"], 3))
        rows.append(row)
    return _table(header, rows)


def lag_table(exp, n=20):
    cells = [c for c in exp["cells"] if c["miners"] == n]
    header = ["quantity (present rule, window 32)"] + [_dname(c["delay"]) for c in cells]
    rows = []
    for key, label in (("own_block", "shares credited by the block of their own round"),
                       ("next_block", "by the next block"), ("later", "two or more blocks later"),
                       ("shares_per_block", "shares per block"), ("block_time", "seconds per block"),
                       ("pool_mean", "pool before credits (subsidies)")):
        f = (lambda x: pci(x, 1)) if key in ("own_block", "next_block", "later") else (lambda x: ci(x, 2))
        rows.append([label] + [f(c["windows"]["32"][key]) for c in cells])
    return _table(header, rows)


def _slow_name(c):
    return f"{pct(c['fraction'])} miner, link +{c['extra']:g} s"


def slow_table(exp, key, fmt):
    cells = exp["cells"]
    header = ["window (blocks)"] + [_slow_name(c) for c in cells]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w)] + [fmt(c["windows"][str(w)][key]) for c in cells])
    return _table(header, rows)


def slow_fixed_table(exp):
    header = ["quantity (the same under every window)"] + [_slow_name(c) for c in exp["cells"]]
    rows = []
    for key, label, f in (("blocks", "its blocks on the chain / expected", lambda x: ci(x, 2)),
                          ("wasted", "its work spent on own blocks that lost the race", lambda x: pci(x, 1))):
        rows.append([label] + [f(c["windows"]["32"][key]) for c in exp["cells"]])
    return _table(header, rows)


def burst_table(exp):
    cells = [c for c in exp["cells"] if c["shares"]]
    header = ["window (blocks)"] + [f"round of {c['shares']} shares: shares lost" for c in cells]
    rows = []
    for w in WINDOWS:
        row = [wname(w)]
        for c in cells:
            x = c["windows"][str(w)]["lost_per_burst"]
            row.append(f"{ci(x, 1)} ({x['mean'] / c['shares'] * 100:.0f} %)")
        rows.append(row)
    return _table(header, rows)


def prop_table(exp, case, key, nd=4):
    fr = exp["fractions"]
    order = [0, 1, 2, 4, 3]
    header = ["window (blocks)"] + [pct(fr[i]) for i in order]
    rows = []
    for w in WINDOWS:
        x = exp["cases"][case]["windows"][str(w)][key]
        rows.append([wname(w)] + [(pci(x[i], 2) if key == "expired" else ci(x[i], nd)) for i in order])
    return _table(header, rows)


def partition_table(exp):
    header = ["window (blocks)"]
    for c in exp["cells"]:
        L = c["length"]
        header += [f"{L} blocks: its shares that are valid on the winning chain", f"{L} blocks: of those, credited",
                   f"{L} blocks: paid for its work", f"{L} blocks: lost (QBQ)"]
    rows = []
    for w in WINDOWS:
        row = [wname(w)]
        for c in exp["cells"]:
            x = c["windows"][str(w)]
            row += [ci(x["valid"], 1), ci(x["recorded"], 1), pci(x["paid_fraction"], 2), ci(x["lost_qbq"], 1)]
        rows.append(row)
    return _table(header, rows)


def partition_fixed_table(exp):
    header = ["quantity"] + [f"split of {c['length']} blocks" for c in exp["cells"]]
    rows = [["headers mined by the losing half per split"] + [ci(c["windows"]["32"]["headers"], 0) for c in exp["cells"]],
            ["winning half: shares expired, window 32"] + [pci(c["windows"]["32"]["winner_expired"], 3) for c in exp["cells"]],
            [f"winning half: shares expired, window {RECOMMENDED}"]
            + [pci(c["windows"][str(RECOMMENDED)]["winner_expired"], 3) for c in exp["cells"]],
            ["winning half: shares expired, window 2"] + [pci(c["windows"]["2"]["winner_expired"], 3) for c in exp["cells"]]]
    return _table(header, rows)


def launch_table(exp, j):
    k = exp["blocks_after_join"][j]
    header = ["window (blocks)"] + [f"difficulty {c['difficulty']}" for c in exp["cells"]]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w)] + [ci(c["windows"][str(w)]["second_rel"][j]) for c in exp["cells"]])
    return _table(header, rows), k


def launch_expiry_table(exp):
    header = ["window (blocks)"] + [f"difficulty {c['difficulty']}" for c in exp["cells"]]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w)] + [pci(c["windows"][str(w)]["second_expired"], 2) for c in exp["cells"]])
    return _table(header, rows)


def launch_fixed_table(exp):
    header = ["quantity (window 32)"] + [f"difficulty {c['difficulty']}" for c in exp["cells"]]
    rows = [["share-target headers per block besides the block, after the join"]
            + [ci(c["windows"]["32"]["shares_per_block"], 2) for c in exp["cells"]],
            ["minted coins credited to the first miner while alone (300 blocks)"]
            + [pci(c["windows"]["32"]["first_alone_credited"], 1) for c in exp["cells"]]]
    return _table(header, rows)


def weightcap_table(exp):
    header = ["window", "attacker", "cap (block difficulties)", "strategy", "advantage", "honest miners' revenue",
              "honest shares expired", "blocks with scaled credits per 1000"]
    rows = []
    for c in exp["cells"]:
        for label, s in c["strategies"].items():
            if label == "honest":
                continue
            rows.append([wname(c["window"]), pct(c["alpha"]), "none" if c["cap"] is None else f"{c['cap']:g}",
                         f"`{label}`", ci(s["advantage"]), ci(s["honest_effect"]), pci(s["honest_expired"]),
                         f"{s['scaled_per_1000']:.1f}"])
    return _table(header, rows)


def summary_table(d):
    """One row per window: the figures the decision turns on."""
    att = _load(d, "window_attack")
    hon = _load(d, "window_honest")
    slow = _load(d, "window_slow")
    if not att or not hon or not slow:
        return None
    header = ["window (blocks)", "best attack found, 10 % miner", "33 % miner", "45 % miner",
              "honest shares that expire, 2 s delay", "15 s delay", "revenue of a miner whose link is 30 s slow"]
    s30 = next(c for c in slow["cells"] if c["fraction"] == 0.05 and c["extra"] == 30.0)
    rows = []
    for x in WINDOWS:
        e2 = next(c for c in hon["cells"] if c["miners"] == 20 and c["delay"] == 2.0)["windows"][str(x)]["expired"]
        e15 = next(c for c in hon["cells"] if c["miners"] == 20 and c["delay"] == 15.0)["windows"][str(x)]["expired"]
        best = [ci(_cell(att, x, a)["strategies"][_cell(att, x, a)["best"]]["advantage"]) for a in (0.10, 0.33, 0.45)]
        rows.append([wname(x)] + best + [pci(e2, 3), pci(e15, 3), ci(s30["windows"][str(x)]["rel_revenue"])])
    return _table(header, rows)


def model_table(d):
    mo = _load(d, "window_model")
    att = _load(d, "window_attack")
    if not mo or not att:
        return None
    header = ["window (blocks)", "predicted by the model the rule is computed from", "simulator, 10 % miner",
              "simulator, 33 % miner"]
    rows = []
    for w in WINDOWS:
        rows.append([wname(w), ci(mo["windows"][str(w)])] +
                    [ci(_cell(att, w, a)["strategies"]["opt_timing(q=0.1)"]["advantage"]) for a in (0.10, 0.33)])
    return _table(header, rows)


def crowd_table(exp):
    header = ["hashrate of the five miners that time the pool", "window (blocks)",
              "their revenue / revenue when honest", "the five honest miners' revenue / revenue when all are honest",
              "pool before credits, mean (subsidies)"]
    rows = []
    for c in exp["cells"]:
        s = c["strategies"]["opt_timing(q=0.1)"]
        rows.append([pct(c["fraction"]), wname(c["window"]), ci(s["advantage"]), ci(s["honest_effect"]),
                     f"{s['pool_mean']:.2f}"])
    return _table(header, rows)


# --------------------------------------------------------------------------- assembly
def window_tables(d) -> dict:
    t = {}
    tune = _load(d, "window_tune")
    if tune:
        t["w_meta_tune"] = (f"{tune['runs']} runs of {tune['blocks_per_run']:,} blocks per window and attacker size, "
                            f"seeds {tune['seed']} onward (the reporting seeds start at 20261204).")
    att = _load(d, "window_attack")
    if att:
        lo, hi = att["measured_heights"]
        t["w_meta_attack"] = (f"{att['runs']} independent runs of {att['blocks_per_run']:,} blocks per cell "
                              f"(headers mined at heights {lo:,} to {hi:,} are counted), constant difficulty, "
                              f"{att['honest_miners']} honest miners; mean and 95 % confidence interval.")
        t["w_best"] = best_table(att)
        t["w_best_names"] = best_names_table(att)
        t["w_best_honest"] = best_key_table(att, "honest_effect")
        t["w_timing"] = strat_table(att, "opt_timing(q=0.1)")
        t["w_private"] = strat_table(att, "private")
        t["w_omit_all"] = strat_table(att, "omit_all")
        t["w_omit_all_expired"] = strat_table(att, "omit_all", "honest_expired", pci)
        t["w_omit_all_honest"] = strat_table(att, "omit_all", "honest_effect")
        t["w_omit_last"] = strat_table(att, "omit_last")
        t["w_omit_last_expired"] = strat_table(att, "omit_last", "honest_expired", pci)
        t["w_withhold0"] = strat_table(att, "withhold(gamma=0) + omit_all")
        t["w_withhold1"] = strat_table(att, "withhold(gamma=1) + omit_all")
        t["w_withhold1_expired"] = strat_table(att, "withhold(gamma=1) + omit_all", "honest_expired", pci)
        t["w_withhold1_honest"] = strat_table(att, "withhold(gamma=1) + omit_all", "honest_effect")
        t["w_withhold1_plain"] = strat_table(att, "withhold(gamma=1)")
        t["w_stuffing"] = stuffing_table(att)
        t["w_stuffing_names"] = stuffing_names_table(att)
        t["w_honest_baseline_expired"] = strat_table(att, "honest", "honest_expired", lambda x: pci(x, 3))
        for a in ALPHAS:
            t[f"w_all_{int(round(a * 100))}"] = all_attack_table(att, a)
    dr = _load(d, "window_drop")
    if dr:
        t["w_meta_drop"] = (f"{dr['runs']} independent runs of {dr['blocks_per_run']:,} blocks per cell, real LWMA rule, "
                            "5 honest miners; mean and 95 % confidence interval. The strategy shown is the one with "
                            "the largest advantage after the drop among those measured (4 to 6 per cell, same seeds).")
        t["w_drop_half"] = drop_table(dr, "half")
        t["w_drop_tenth"] = drop_table(dr, "tenth")
    ho = _load(d, "window_honest")
    if ho:
        t["w_meta_honest"] = (f"{ho['runs']} independent runs of {ho['blocks_per_run']:,} blocks per cell, all miners "
                              "honest and of equal size; mean and 95 % confidence interval.")
        for n in (2, 5, 20, 200):
            t[f"w_expiry_{n}"] = expiry_table(ho, n)
        t["w_expiry_miners"] = expiry_miners_table(ho)
        t["w_lag"] = lag_table(ho)
    sl = _load(d, "window_slow")
    if sl:
        t["w_meta_slow"] = (f"{sl['runs']} independent runs of {sl['blocks_per_run']:,} blocks per cell, 20 honest "
                            "miners; mean and 95 % confidence interval.")
        t["w_slow_revenue"] = slow_table(sl, "rel_revenue", ci)
        t["w_slow_expired"] = slow_table(sl, "expired", lambda x: pci(x, 1))
        t["w_slow_fixed"] = slow_fixed_table(sl)
    bu = _load(d, "window_burst")
    if bu:
        t["w_meta_burst"] = (f"{bu['runs']} independent runs of {bu['blocks_per_run']:,} blocks, "
                             f"{bu['bursts_per_run']} forced rounds per run; mean and 95 % confidence interval.")
        t["w_burst"] = burst_table(bu)
    pr = _load(d, "window_prop")
    if pr:
        for case in ("default", "delay15"):
            c = pr["cases"][case]
            t[f"w_meta_prop_{case}"] = (f"{c['runs']} independent runs of {c['blocks_per_run']:,} blocks; "
                                        "mean and 95 % confidence interval.")
            t[f"w_prop_{case}"] = prop_table(pr, case, "rel")
            t[f"w_prop_pershare_{case}"] = prop_table(pr, case, "per_share")
            t[f"w_prop_expired_{case}"] = prop_table(pr, case, "expired")
    pa = _load(d, "window_partition")
    if pa:
        t["w_meta_partition"] = (f"{pa['runs']} independent runs of {pa['blocks_per_run']:,} blocks, "
                                 f"{pa['cells'][0]['partitions_per_run']} splits per run; mean and 95 % confidence "
                                 "interval, per split.")
        t["w_partition"] = partition_table(pa)
        t["w_partition_fixed"] = partition_fixed_table(pa)
    la = _load(d, "window_launch")
    if la:
        t["w_meta_launch"] = f"{la['runs']} independent runs; mean and 95 % confidence interval."
        t["w_launch_32"], _ = launch_table(la, 1)
        t["w_launch_500"], _ = launch_table(la, 3)
        t["w_launch_expired"] = launch_expiry_table(la)
        t["w_launch_fixed"] = launch_fixed_table(la)
    wc = _load(d, "window_weightcap")
    if wc:
        t["w_meta_weightcap"] = (f"{wc['runs']} independent runs of {wc['blocks_per_run']:,} blocks per cell; "
                                 "mean and 95 % confidence interval.")
        t["w_weightcap"] = weightcap_table(wc)
    s = summary_table(d)
    if s:
        t["w_summary"] = s
    m = model_table(d)
    if m:
        mo = _load(d, "window_model")
        t["w_model"] = m
        t["w_meta_model"] = (f"Model: {mo['runs']} runs of {mo['rounds_per_run']:,} rounds of the honest pool "
                             "process; simulator: as in the table above. Mean and 95 % confidence interval.")
    cr = _load(d, "window_crowd")
    if cr:
        t["w_meta_crowd"] = (f"{cr['runs']} independent runs of {cr['blocks_per_run']:,} blocks per cell; "
                             "mean and 95 % confidence interval.")
        t["w_crowd"] = crowd_table(cr)
    return t
