"""Markdown tables from the experiment JSON files.

    python -m rewardsim report                      # all tables to standard output
    python -m rewardsim report --out tables.md      # ... to a file
    python -m rewardsim report --template T --out F # fill {{table:NAME}} placeholders of T

Every number in docs/research/reward-economics.md tables is produced here from
the JSON files; nothing is typed by hand.
"""

from __future__ import annotations

import json
import os
import re

ALPHAS = [0.01, 0.05, 0.10, 0.20, 0.33, 0.45]


def _load(d, name):
    path = os.path.join(d, f"{name}.json")
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def ci(x, nd=3):
    """mean [lo, hi]"""
    if x is None or x.get("mean") is None:
        return "n/a"
    if x.get("lo") is None:
        return f"{x['mean']:.{nd}f}"
    return f"{x['mean']:.{nd}f} [{x['lo']:.{nd}f}, {x['hi']:.{nd}f}]"


def pct(a):
    return f"{a * 100:g} %"


def _table(header, rows):
    out = ["| " + " | ".join(header) + " |", "|" + "|".join(["---"] + ["---:"] * (len(header) - 1)) + "|"]
    for r in rows:
        out.append("| " + " | ".join(str(c) for c in r) + " |")
    return "\n".join(out) + "\n"


def _cfg(exp, alpha, nh=5):
    for c in exp["configs"]:
        if abs(c["alpha"] - alpha) < 1e-9 and c["nh"] == nh and "variant" not in c:
            return c
    return None


def _meta(exp):
    lo, hi = exp["measured_heights"]
    return (f"{exp['runs']} independent runs of {exp['blocks_per_run']:,} blocks per cell "
            f"(headers mined at heights {lo:,} to {hi:,} are counted); mean and 95 % confidence interval.")


# --------------------------------------------------------------------------- strategy tables
def strategy_table(exp, names, nh=5, key="advantage", alphas=ALPHAS, nd=3):
    header = ["strategy"] + [pct(a) for a in alphas]
    rows = []
    for nm in names:
        row = [f"`{nm}`"]
        for a in alphas:
            c = _cfg(exp, a, nh)
            s = c["strategies"].get(nm) if c else None
            row.append(ci(s[key], nd) if s else "n/a")
        rows.append(row)
    return _table(header, rows)


def phase_table(exp, names, phase, nh=5, alphas=ALPHAS):
    header = ["strategy"] + [pct(a) for a in alphas]
    rows = []
    for nm in names:
        row = [f"`{nm}`"]
        for a in alphas:
            s = _cfg(exp, a, nh)["strategies"][nm]
            row.append(ci(s["advantage_phase"][phase]))
        rows.append(row)
    return _table(header, rows)


def scalar_table(exp, names, key, nh=5, alphas=ALPHAS, nd=2):
    header = ["strategy"] + [pct(a) for a in alphas]
    rows = []
    for nm in names:
        row = [f"`{nm}`"]
        for a in alphas:
            v = _cfg(exp, a, nh)["strategies"][nm].get(key)
            row.append("n/a" if v is None else f"{v:.{nd}f}")
        rows.append(row)
    return _table(header, rows)


def baseline_table(exp):
    header = ["honest miners"] + [pct(a) for a in ALPHAS]
    rows = []
    for nh in (2, 5, 20):
        rows.append([str(nh)] + [ci(_cfg(exp, a, nh)["strategies"]["honest"]["rel_revenue"]) for a in ALPHAS])
    return _table(header, rows)


def nh_table(exp, names):
    """Advantage for 2 / 5 / 20 honest miners side by side at 10 % and 33 %."""
    header = ["strategy", "10 %, 2 honest", "10 %, 5 honest", "10 %, 20 honest",
              "33 %, 2 honest", "33 %, 5 honest", "33 %, 20 honest"]
    rows = []
    for nm in names:
        row = [f"`{nm}`"]
        for a in (0.10, 0.33):
            for nh in (2, 5, 20):
                row.append(ci(_cfg(exp, a, nh)["strategies"][nm]["advantage"]))
        rows.append(row)
    return _table(header, rows)


def effects_table(exp, names, alpha, nh=5):
    header = ["strategy", "pool before credits, mean (subsidies)", "sd", "blocks with scaled credits per 1000",
              "attacker shares expired", "attacker lag (blocks)", "honest lag (blocks)",
              "honest payouts per miner per 1000 blocks", "honest payout size, cv", "honest unpaid balance (subsidies)"]
    rows = []
    c = _cfg(exp, alpha, nh)
    for nm in names:
        s = c["strategies"][nm]

        def f(key, nd=2):
            v = s.get(key)
            return "n/a" if v is None else f"{v:.{nd}f}"

        rows.append([f"`{nm}`", f("pool_mean"), f("pool_sd"), f("scaled_per_1000", 1),
                     f"{s['expired'] * 100:.1f} %", f("lag_att"), f("lag_hon"),
                     f("hon_payouts_per_1000"), f("hon_payout_cv", 3), f("hon_unpaid_mean", 1)])
    return _table(header, rows)


def delay_table(exp):
    header = ["delay d (blocks)", "10 %: advantage", "10 %: expired", "33 %: advantage", "33 %: expired"]
    rows = []
    for d in range(1, 32):
        row = [str(d)]
        for a in (0.10, 0.33):
            s = _cfg(exp, a)["strategies"][f"delay{d}"]
            row += [ci(s["advantage"]), f"{s['expired'] * 100:.1f} %"]
        rows.append(row)
    return _table(header, rows)


def sensitivity_table(exp, alpha):
    names = [n for n in exp["configs"][0]["strategies"] if n != "honest"]
    header = ["variant"] + [f"`{n}`" for n in names]
    rows = []
    for c in exp["configs"]:
        if abs(c["alpha"] - alpha) > 1e-9:
            continue
        rows.append([c["variant"]] + [ci(c["strategies"][n]["advantage"]) for n in names])
    return _table(header, rows)


def crowd_table(exp):
    header = ["setting", "strategy", "strategic miners: revenue / honest-run revenue",
              "remaining honest miners: revenue / honest-run revenue", "pool mean (subsidies)", "pool sd",
              "scaled blocks per 1000"]
    rows = []
    for c in exp["configs"]:
        for nm, s in c["strategies"].items():
            if nm == "honest":
                continue
            rows.append([c["label"], f"`{nm}`", ci(s["advantage"]), ci(s["honest_effect"]),
                         f"{s['pool_mean']:.2f}", f"{s['pool_sd']:.2f}", f"{s['scaled_per_1000']:.1f}"])
    return _table(header, rows)


def cycle_stats_table(exp, names, nh=5, alphas=(0.10, 0.33, 0.45)):
    header = ["strategy"] + [f"{pct(a)}: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio"
                             for a in alphas]
    rows = []
    for nm in names:
        row = [f"`{nm}`"]
        for a in alphas:
            s = _cfg(exp, a, nh)["strategies"][nm]
            row.append(f"{s['scaled_per_1000']:.1f} / {s['capped_shares_per_1000']:.1f} / {s['max_weight_ratio']:.2f}")
        rows.append(row)
    return _table(header, rows)


# --------------------------------------------------------------------------- other tables
def proportionality_table(exp, mode):
    header = ["hashrate share", "revenue share / hashrate share", "shares found / expected",
              "credit per share against the 50 % miner"]
    rows = []
    for m in exp["modes"][mode]["miners"]:
        rows.append([pct(m["fraction"]), ci(m["rel_revenue"], 4), ci(m["rel_work"], 4),
                     ci(m["credit_per_share_vs_50pct"], 4)])
    return _table(header, rows)


def variance_table(exp, mode):
    header = ["hashrate share", "days", "mean per day (QBQ)", "share scheme: cv of credits per day",
              "5 % / median / 95 % day (QBQ)", "share scheme: cv of coins paid out per day", "payout notes per day",
              "winner-takes-block: cv", "5 % / median / 95 % day (QBQ)", "days with nothing"]
    rows = []
    for m in exp["modes"][mode]["miners"]:
        s, c, p = m["daily_scheme"], m["daily_classic"], m["daily_paid"]
        rows.append([
            pct(m["fraction"]), m["days"], f"{s['mean_qbq']:.2f}", f"{s['cv']:.3f}",
            f"{s['p05_qbq']:.2f} / {s['median_qbq']:.2f} / {s['p95_qbq']:.2f}",
            f"{p['cv']:.3f}", f"{m['payouts_per_day']:.2f}", f"{c['cv']:.3f}",
            f"{c['p05_qbq']:.2f} / {c['median_qbq']:.2f} / {c['p95_qbq']:.2f}",
            f"{c['zero_days'] * 100:.1f} %",
        ])
    return _table(header, rows)


def lowd_table(exp):
    header = ["difficulty", "share difficulty", "shares per block (rule)", "shares per block (measured)",
              "pool after a block, subsidies (rule)", "pool (measured)", "credited in the first 100 blocks",
              f"credited after {exp['constant_grid'][0]['blocks']:,} blocks", "10 % miner: revenue / hashrate"]
    rows = []
    for g in exp["constant_grid"]:
        rows.append([f"{g['difficulty']:,}", f"{g['share_difficulty']:,}", f"{g['expected_shares_per_block']:.1f}",
                     ci(g["shares_per_block"], 1), f"{g['expected_pool_s']:.1f}", ci(g["pool_after_mean_s"], 1),
                     f"{g['credited_frac_first_100']['mean'] * 100:.1f} %",
                     f"{g['credited_frac_all']['mean'] * 100:.1f} %", ci(g["small_miner_rel"], 3)])
    return _table(header, rows)


def launch_table(exp):
    out = []
    for l in exp["launch"]:
        header = ["height", "hours since genesis", "difficulty", "pool (subsidies)", "share of minted coins credited"]
        rows = []
        for r in l["rows"]:
            rows.append([r["height"], ci(r["time_h"], 2), f"{r['difficulty']['mean']:,.0f}", ci(r["pool_s"], 1),
                         f"{r['credited_frac']['mean'] * 100:.1f} %"])
        out.append(f"Initial difficulty {l['label']}; one miner at {l['hashrate']:,.0f} H/s; first payout at height "
                   f"{', '.join(str(x) for x in l['first_payout_height'])}; blocks delayed by the timestamp rule: "
                   f"{l['future_violations']}.\n\n" + _table(header, rows))
    return "\n".join(out)


def join_table(exp):
    out = []
    for c in exp["cases"]:
        header = ["blocks after the join", "second miner: credits / (hashrate share x minted)",
                  "second miner: share of credits / hashrate share", "first miner: credits / (hashrate share x minted)",
                  "second miner under winner-takes-block: blocks / expected", "hours"]
        rows = []
        for w in c["windows"]:
            rows.append([w["blocks_after_join"], ci(w["second_rel"]), ci(w["second_share_of_credits_rel"]),
                         ci(w["first_rel"]), ci(w["second_classic_rel"]), ci(w["time_h"], 2)])
        out.append(
            f"Second miner with {c['second_miner_hashrate_multiple']:g}x the first miner's hashrate "
            f"({c['second_miner_fraction'] * 100:.0f} % of the total). Pool when it joins: "
            f"{ci(c['pool_at_join_s'], 2)} subsidies; first payout to the first miner at height "
            f"{', '.join(str(x) for x in c['first_payout_height_first_miner'])}, to the second at height "
            f"{ci(c['first_payout_height_second_miner'], 1)}.\n\n" + _table(header, rows))
    c = exp["cases"][0]
    header = ["blocks since genesis", "1", "8", "32", "100", "360"]
    rows = [["share of minted coins credited to the only miner"] +
            [f"{x['mean'] * 100:.1f} %" for x in c["solo_credited_frac_at_1_8_32_100_360"]]]
    out.append(_table(header, rows))
    return "\n".join(out)


def crosscheck_tables(exp):
    header = ["hashrate share", "shares in exact proportion (upstream test harness)", "random share counts"]
    rows = [[pct(r["alpha"]), ci(r["exact_shares"]), ci(r["random_shares"])] for r in exp["private"]]
    t1 = _table(header, rows)
    header = ["threshold (x mean pool)", "credit per share against an honest share"]
    rows = [[f"{r['theta']:g}", ci(r["advantage"])] for r in exp["timing"]]
    return t1, _table(header, rows)


def worded_table(d):
    """R-2 exactly as the audit words it (omit others' shares when credits are scaled)."""
    header = ["setting", "blocks with scaled credits per 1000 when all are honest"] + [pct(a) for a in ALPHAS]
    rows = []
    for label, name, phase in (("constant difficulty", "main_constant", None),
                               ("LWMA, constant hashrate", "lwma_constant", None),
                               ("LWMA, headers mined after hashrate halves", "cycle_half", 1),
                               ("LWMA, headers mined after hashrate falls by 90 %", "cycle_tenth", 1)):
        exp = _load(d, name)
        if not exp:
            continue
        row = [label, f"{_cfg(exp, 0.10)['strategies']['honest']['scaled_per_1000']:.2f}"]
        for a in ALPHAS:
            s = _cfg(exp, a)["strategies"]["omit_when_scaled"]
            row.append(ci(s["advantage"] if phase is None else s["advantage_phase"][phase], 4))
        rows.append(row)
    return _table(header, rows)


HEADLINE = [
    ("R-1 as the audit words it: own blocks only, never broadcast", "main_constant", "private", None),
    ("R-1 as worded, but broadcast before the share expires", "main_constant", "private_release30", None),
    ("R-1, same cause: broadcast when the pool is high", "main_constant", "pool_timing_1.2", None),
    ("R-1, same cause, real difficulty rule", "lwma_constant", "pool_timing_1.2", None),
    ("Omission: leave out others' shares always", "main_constant", "omit", None),
    ("R-2 as the audit words it: leave out others' shares when credits are scaled", "main_constant",
     "omit_when_scaled", None),
    ("R-2 constructed, finder only: fill own block with hoarded shares", "main_constant", "stuff_own_block", None),
    ("R-2 constructed, with broadcast dumps as well", "main_constant", "dump256_age30_own", None),
    ("Weight: hold shares while difficulty falls, constant hashrate", "lwma_constant", "hoard_falling_lb8", None),
    ("Weight: the same, headers mined after hashrate halves", "cycle_half", "hoard_falling_lb8", 1),
    ("Weight: the same, headers mined after hashrate falls by 90 %", "cycle_tenth", "hoard_falling_lb8", 1),
]


def headline_table(d):
    header = ["behaviour of the strategic miner", "strategy", "10 % of hashrate", "33 % of hashrate"]
    rows = []
    for label, name, strat, phase in HEADLINE:
        exp = _load(d, name)
        if not exp:
            continue
        row = [label, f"`{strat}`"]
        for a in (0.10, 0.33):
            s = _cfg(exp, a)["strategies"].get(strat)
            if s is None:
                row.append("n/a")
            else:
                row.append(ci(s["advantage"] if phase is None else s["advantage_phase"][phase]))
        rows.append(row)
    return _table(header, rows)


def timing_wait_table(exp):
    from .experiments import WAITS
    c = exp["configs"][0]
    header = ["longest wait (blocks)", "threshold 1.0 x mean", "1.1 x mean", "1.2 x mean"]
    rows = []
    for k in WAITS:
        row = [str(k)]
        for th in ("1", "1.1", "1.2"):
            nm = f"pool_timing_{th}" + (f"_wait{k}" if k != 30 else "")
            row.append(ci(c["strategies"][nm]["advantage"]))
        rows.append(row)
    return _table(header, rows)


def pool_stats_table(exp):
    header = ["quantity", "constant difficulty", "LWMA"]
    ms = [exp["modes"]["constant"], exp["modes"]["lwma"]]
    rows = []

    def add(label, f, nd=3):
        rows.append([label] + [ci(f(m), nd) for m in ms])

    add("pool before credits: mean (subsidies)", lambda m: m["mean"])
    add("pool before credits: standard deviation", lambda m: m["sd"])
    for i, q in enumerate(("1 %", "5 %", "25 %", "50 %", "75 %", "95 %", "99 %")):
        add(f"pool quantile {q}", lambda m, i=i: m["quantiles_1_5_25_50_75_95_99"][i], 2)
    for i, k in enumerate((1, 2, 4, 8, 16, 32)):
        add(f"pool autocorrelation at lag {k} blocks", lambda m, i=i: m["autocorr_lag_1_2_4_8_16_32"][i])
    add("shares per block (own header included): mean", lambda m: m["shares_mean"], 2)
    add("shares per block: standard deviation", lambda m: m["shares_sd"], 2)
    add("blocks with more than 64 shares", lambda m: m["over_64"], 4)
    add("blocks with more than 128 shares", lambda m: m["over_128"], 4)
    add("blocks at the 256-share limit", lambda m: m["over_256"], 5)
    add("pool seen by a share credited one block late / mean pool", lambda m: m["next_pool_size_biased"])
    for i, th in enumerate(("1.0", "1.1", "1.2")):
        add(f"share of blocks with pool >= {th} x mean", lambda m, i=i: m["hop_theta_1.0_1.1_1.2"][i]["time_fraction"])
        add(f"mean pool in those blocks / overall mean", lambda m, i=i: m["hop_theta_1.0_1.1_1.2"][i]["credit_per_share_rel"])
    return _table(header, rows)


# --------------------------------------------------------------------------- assembly
R1_NAMES = ["private", "private_release30", "delay1", "delay2", "delay4", "delay8", "delay16", "delay24", "delay30",
            "delay31", "batch16", "batch31", "pool_timing_1.1", "pool_timing_1.2", "pool_timing_1.35"]
OMIT_NAMES = ["omit", "private_release30_omit", "omit_when_scaled"]
R2_NAMES = ["dump256_age30", "dump256_age30_own", "stuff_own_block"]
COMBO_NAMES = ["combo_1.25", "combo_1.4"]
EFFECT_NAMES = ["honest", "private", "private_release30", "delay1", "delay30", "pool_timing_1.2", "omit",
                "dump256_age30_own", "stuff_own_block", "combo_1.25"]
LWMA_NAMES = ["private", "private_release30", "delay1", "delay30", "pool_timing_1.2", "omit", "omit_when_scaled",
              "dump256_age30", "dump256_age30_own", "stuff_own_block", "hoard_falling", "hoard_falling_lb8",
              "value_timing_1.2", "value_timing_1.3", "combo_1.25"]
CYCLE_NAMES = ["delay1", "delay30", "hoard_falling", "hoard_falling_lb8", "pool_timing_1.2", "value_timing_1.2",
               "value_timing_1.3", "omit", "omit_when_scaled", "dump256_age30_own", "stuff_own_block", "combo_1.25"]


def tables(d) -> dict:
    """All tables by name."""
    t = {}
    t["headline"] = headline_table(d)
    t["r2_worded"] = worded_table(d)
    main = _load(d, "main_constant")
    if main:
        t["meta_main"] = _meta(main)
        t["baseline"] = baseline_table(main)
        t["r1"] = strategy_table(main, R1_NAMES)
        t["omit"] = strategy_table(main, OMIT_NAMES)
        t["r2"] = strategy_table(main, R2_NAMES)
        t["combo"] = strategy_table(main, COMBO_NAMES)
        t["honest_effect"] = strategy_table(
            main, ["private", "pool_timing_1.2", "omit", "dump256_age30_own", "combo_1.25"], key="honest_effect")
        t["nh"] = nh_table(main, ["private", "delay1", "pool_timing_1.2", "omit", "dump256_age30_own",
                                  "stuff_own_block", "combo_1.25"])
        t["unpaired"] = strategy_table(main, ["honest", "private", "pool_timing_1.2", "omit", "dump256_age30_own"],
                                       key="rel_revenue")
        t["effects_10"] = effects_table(main, EFFECT_NAMES, 0.10)
        t["effects_33"] = effects_table(main, EFFECT_NAMES, 0.33)
        t["scaled_main"] = scalar_table(main, ["honest", "omit_when_scaled", "dump256_age30", "dump256_age30_own",
                                               "stuff_own_block"], "scaled_per_1000", nd=2)
    sweep = _load(d, "delay_sweep")
    if sweep:
        t["meta_delay"] = _meta(sweep)
        t["delay"] = delay_table(sweep)
    lw = _load(d, "lwma_constant")
    if lw:
        t["meta_lwma"] = _meta(lw)
        t["lwma"] = strategy_table(lw, LWMA_NAMES)
    for nm in ("cycle_half", "cycle_tenth"):
        cy = _load(d, nm)
        if cy:
            t[f"meta_{nm}"] = _meta(cy)
            t[f"{nm}_all"] = strategy_table(cy, CYCLE_NAMES)
            t[f"{nm}_rise"] = phase_table(cy, CYCLE_NAMES, 0)
            t[f"{nm}_drop"] = phase_table(cy, CYCLE_NAMES, 1)
            t[f"{nm}_stats"] = cycle_stats_table(cy, ["honest", "delay30", "omit_when_scaled", "dump256_age30_own",
                                                      "stuff_own_block"])
    se = _load(d, "sensitivity")
    if se:
        t["meta_sensitivity"] = _meta(se)
        t["sensitivity_10"] = sensitivity_table(se, 0.10)
        t["sensitivity_33"] = sensitivity_table(se, 0.33)
    cr = _load(d, "crowd")
    if cr:
        t["meta_crowd"] = _meta(cr)
        t["crowd"] = crowd_table(cr)
    pr = _load(d, "proportionality")
    if pr:
        t["meta_prop"] = (f"{pr['runs']} independent runs of {pr['blocks_per_run']:,} blocks "
                          f"({pr['blocks_per_run'] // 1440} days) each; mean and 95 % confidence interval.")
        for mode in ("constant", "lwma"):
            t[f"prop_{mode}"] = proportionality_table(pr, mode)
            t[f"variance_{mode}"] = variance_table(pr, mode)
    lo = _load(d, "low_difficulty")
    if lo:
        t["meta_lowd"] = f"{lo['runs']} independent runs per row; mean and 95 % confidence interval."
        t["lowd"] = lowd_table(lo)
        t["launch"] = launch_table(lo)
    jo = _load(d, "join")
    if jo:
        t["meta_join"] = f"{jo['runs']} independent runs; mean and 95 % confidence interval."
        t["join"] = join_table(jo)
    tw = _load(d, "timing_wait")
    if tw:
        t["meta_timing_wait"] = _meta(tw)
        t["timing_wait"] = timing_wait_table(tw)
    ps = _load(d, "pool_stats")
    if ps:
        t["meta_pool_stats"] = (f"{ps['runs']} independent all-honest runs of {ps['blocks_per_run']:,} blocks; "
                                "mean and 95 % confidence interval across runs.")
        t["pool_stats"] = pool_stats_table(ps)
    cc = _load(d, "crosscheck")
    if cc:
        t["meta_crosscheck"] = (f"{cc['runs']} independent runs of {cc['blocks_per_run']:,} blocks; "
                                "mean and 95 % confidence interval.")
        t["crosscheck_private"], t["crosscheck_timing"] = crosscheck_tables(cc)
    from .report_window import window_tables
    t.update(window_tables(d))
    return t


def build_report(d) -> str:
    t = tables(d)
    out = ["# Reward simulation: all result tables\n",
           "Generated by `python -m rewardsim report` from the JSON files in this directory. "
           "Strategy names are explained in `../reward-economics.md` section 4.\n"]
    for name, text in t.items():
        out.append(f"## {name}\n\n{text}\n")
    return "\n".join(out)


def render(template: str, d) -> str:
    """Replaces {{table:NAME}} placeholders."""
    t = tables(d)

    def sub(m):
        name = m.group(1)
        if name not in t:
            raise KeyError(f"no table named {name!r}")
        return t[name].rstrip("\n")

    return re.sub(r"\{\{table:([a-z0-9_.]+)\}\}", sub, template)
