"""Build every table of the report from the result files.

    python -m diffsim report

reads `docs/research/difficulty-adjustment/*.json`, fills the placeholders of
`tools/sim/difficulty/report_template.md` and writes
`docs/research/difficulty-adjustment.md`, and writes all tables (also the
ones the report only summarises) to
`docs/research/difficulty-adjustment/tables.md`.

Placeholders:

    {{table:NAME}}                                  a table of TABLES
    {{num EXP; key=value; ...; METRIC; FIELD; FMT}}  one number

`METRIC` is a dotted path into the result of the cell selected by the
`key=value` filters; `FIELD` is `mean`, `lo`, `hi`, `median`, `p95`, `max`,
`ci` (mean with its 95 % interval) or `raw` (the value itself); `FMT` is a
Python format such as `.1f`.
"""

from __future__ import annotations

import json
import os
import re
import sys
from typing import Callable, Dict, List, Optional

from . import auditmodel
from .consts import SUBSIDY_QBQ
from .experiments import LAUNCH_EXTRA, OUT_DIR, SHORTLIST
from .rules import make_rule, make_tsrule

HERE = os.path.dirname(os.path.abspath(__file__))
TEMPLATE = os.path.normpath(os.path.join(HERE, "..", "report_template.md"))
REPORT = os.path.normpath(os.path.join(OUT_DIR, "..", "difficulty-adjustment.md"))


class Results:
    def __init__(self, directory: str):
        self.dir = directory
        self.docs: Dict[str, dict] = {}

    def doc(self, exp: str) -> dict:
        if exp not in self.docs:
            path = os.path.join(self.dir, f"{exp}.json")
            with open(path, encoding="utf-8") as fh:
                self.docs[exp] = json.load(fh)
        return self.docs[exp]

    def has(self, exp: str) -> bool:
        return os.path.exists(os.path.join(self.dir, f"{exp}.json"))

    def cells(self, exp: str) -> List[dict]:
        return self.doc(exp)["cells"]

    def find(self, exp: str, **filters) -> Optional[dict]:
        for c in self.cells(exp):
            p = c["params"]
            if all(_same(p.get(k), v) for k, v in filters.items()):
                return c["result"]
        return None

    def runs(self, exp: str) -> int:
        return max((c["params"].get("runs", 0) for c in self.cells(exp)), default=0)


def _same(a, b) -> bool:
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return abs(a - b) < 1e-9
    return str(a) == str(b)


# --- formatting ---------------------------------------------------------------


def num(x, fmt: str = ".1f") -> str:
    if x is None:
        return "n/a"
    return format(x, fmt)


def ci(s: Optional[dict], fmt: str = ".1f", note_missing: bool = True) -> str:
    """`mean [lo, hi]`; with a note when the metric was undefined in some runs."""
    if not s or s.get("n", 0) == 0:
        if s and s.get("missing"):
            return f"never ({s['missing']} runs)"
        return "n/a"
    out = format(s["mean"], fmt)
    if "lo" in s:
        out += f" [{format(s['lo'], fmt)}, {format(s['hi'], fmt)}]"
    if note_missing and s.get("missing"):
        out += f" ({s['missing']} of {s['n'] + s['missing']} never)"
    return out


def mean(s: Optional[dict], fmt: str = ".1f") -> str:
    if not s or s.get("n", 0) == 0:
        return "n/a"
    out = format(s["mean"], fmt)
    if s.get("missing"):
        out += "*"
    return out


def table(headers: List[str], rows: List[List[str]], align: Optional[str] = None) -> str:
    align = align or ("l" + "r" * (len(headers) - 1))
    line = "|" + "|".join("---" if a == "l" else "---:" for a in align) + "|"
    out = ["| " + " | ".join(headers) + " |", line]
    for r in rows:
        out.append("| " + " | ".join(str(x) for x in r) + " |")
    return "\n".join(out)


def cand_cell(c: str) -> str:
    return f"`{c}`"


def prob(res: Optional[dict]) -> str:
    """A probability of the work experiment: the estimate when it could be
    sampled, otherwise the Chernoff upper bound as a power of ten."""
    if not res or res.get("best_j") is None:
        return "n/a"
    p, se, lb = res.get("p"), res.get("p_se"), res.get("log10_bound")
    if p is not None and se is not None and p > 0 and p > 3 * se and p >= 1e-5:
        if p >= 0.001:
            return f"{100 * p:.2f} % (±{100 * 1.96 * se:.2f})"
        return f"{p:.1e}"
    if lb is None:
        return "n/a"
    if lb > -5:
        return f"< {10 ** lb:.0e}"
    return f"< 1e{int(lb)}"


# --- tables -------------------------------------------------------------------


def t_repro(R: Results) -> str:
    res = R.cells("repro")[0]["result"]
    rows = []
    for row in res["table"]:
        a = row["audit"]
        stamps = "backdated" if row["backdated"] else "true"
        p = R.find("joinleave", cand="current|mtp", m=row["m"], hours=row["hours"], stamps="lowest" if row["backdated"] else "true") if R.has("joinleave") else None
        rows.append(
            [
                row["m"],
                row["hours"],
                stamps,
                f"{a[0]:.1f} x" if a else "not printed",
                f"{a[1]:.2f} h" if a else "",
                f"{a[2]:.1f} h" if a else "",
                f"{row['peak']:.1f} x",
                f"{row['first_h']:.2f} h",
                f"{row['next90_h']:.1f} h",
                ci(p["peak"], ".1f") if p else "n/a",
                ci(p["first_expected_h"], ".2f") if p else "n/a",
                ci(p["next90_h"], ".1f") if p else "n/a",
            ]
        )
    head = ["m", "hours", "timestamps", "audit: peak", "audit: first block", "audit: next 90", "expectation model here: peak", "first block", "next 90", "Poisson: peak", "Poisson: first block (h)", "Poisson: next 90 (h)"]
    return table(head, rows, "rrl" + "r" * 9)


def t_repro_misc(R: Results) -> str:
    res = R.cells("repro")[0]["result"]
    s = res["strategies"]
    rows = [
        ["difficulties of blocks 1 to 14 stamped \"median plus one\" from the devnet genesis", ", ".join(f"{x:,}" for x in auditmodel.BACKDATED_FROM_GENESIS), ", ".join(f"{x:,}" for x in res["from_genesis"][:14])],
        ["blocks 16 and 20 as multiples of the initial difficulty", "4,567 and 26,086", f"{res['from_genesis'][15] // 200:,} and {res['from_genesis'][19] // 200:,}"],
        ["53 timestamp strategies: honest, fastest", "60.00 s, 59.97 s", f"{s['honest']:.2f} s, {s['fastest']:.2f} s ({s['fastest_name']})"],
    ]
    return table(["quantity", "audit report", "this simulator"], rows, "lll")


def _rules_in(R: Results, exp: str) -> List[str]:
    seen, out = set(), []
    for c in R.cells(exp):
        k = c["params"]["cand"]
        if k not in seen:
            seen.add(k)
            out.append(k)
    return out


def t_candidates(R: Results) -> str:
    rows = []
    seen = set()
    for c in _rules_in(R, "screen"):
        r = c.split("|")[0]
        if r in seen:
            continue
        seen.add(r)
        rows.append([f"`{r}`", make_rule(r).label])
    return table(["difficulty rule", "definition in short (exact text in section 4)"], rows, "ll")


def t_tsrules(R: Results) -> str:
    rows = [[f"`{t}`", make_tsrule(t).label] for t in ("mtp", "nondec", "strict", "back300")]
    return table(["timestamp rule", "a block's timestamp must satisfy"], rows, "ll")


def t_screen(R: Results) -> str:
    rows = []
    for c in R.cells("screen"):
        r = c["result"]
        a, b = r["m10_h6_true"], r["m10_h6_low"]
        e, t = r["m100_h2_low"], r["m100_h2_true"]
        rows.append(
            [
                cand_cell(c["params"]["cand"]),
                f"{a['peak']:.1f}",
                f"{b['peak']:.1f}",
                f"{r['qbq_c_2_ratio']:.2f}",
                "yes" if r["qbq_c_2_passes"] else "**no**",
                f"{b['next90_h']:.1f}",
                f"{t['first_h']:.2f}",
                f"{t['next90_h']:.1f}",
                f"{e['peak']:.0f}",
                f"{e['first_h']:.2f}",
                f"{e['next90_h']:.1f}",
                f"{r['ladder']['14']:,.2f}" if r["ladder"]["14"] < 100 else f"{r['ladder']['14']:,.0f}",
                f"{r['ladder']['20']:,.2f}" if r["ladder"]["20"] < 100 else f"{r['ladder']['20']:,.0f}",
                f"{r['max_step']:.2f}",
            ]
        )
    head = [
        "candidate",
        "m=10, 6 h: peak, true",
        "peak, lowest stamps",
        "ratio",
        "QBQ-C-2 test passes",
        "next 90 after (h)",
        "m=100, 2 h, true: first block (h)",
        "next 90 (h)",
        "m=100, 2 h, lowest: peak",
        "first block (h)",
        "next 90 (h)",
        "from genesis, lowest stamps: block 14 / initial",
        "block 20 / initial",
        "largest step",
    ]
    return table(head, rows)


def t_steady(R: Results) -> str:
    rows = []
    for c in R.cells("steady"):
        cand = c["params"]["cand"]
        if not cand.endswith("|mtp"):
            continue
        r = c["result"]
        rows.append(
            [
                f"`{cand.split('|')[0]}`",
                ci(r["mean_interval"], ".2f"),
                ci(r["bias_pct"], ".2f"),
                ci(r["sd_interval"], ".1f"),
                ci(r["sd_log_d_pct"], ".1f"),
                ci(r["out20_pct"], ".1f"),
                ci(r["p99_interval"], ".0f"),
            ]
        )
    head = ["difficulty rule", "mean block time (s)", "bias against 60 s (%)", "sd of block time (s)", "sd of log difficulty (%)", "blocks with difficulty off by more than 20 % (%)", "99th percentile of block time (s)"]
    return table(head, rows)


def lower_verdict(r: dict) -> str:
    """The criterion of the task: timestamps must not speed up issuance by
    more than about one percent. Decided on the Poisson runs with fresh
    seeds; the expectation model is named when only it shows a gain."""
    det = r["best_det"]["gain_pct"]
    pm = r["best_poisson"]["gain_pct"].get("mean", 0.0)
    if pm > 1.1:
        return "**disqualified**"
    if det is not None and det > 1.0:
        return "above 1 % in the expectation model only"
    if pm > 0.9:
        return "at the limit"
    if pm > 0.5:
        return "holds (below 1 %)"
    return "holds"


def _gain(x: Optional[float]) -> str:
    if x is None:
        return "n/a"
    if abs(x) >= 1e4:
        return "more than 100 times"
    return f"{x:+.2f}"


def _gain_ci(s: dict) -> str:
    if abs(s.get("mean", 0.0)) >= 1e4:
        return "more than 100 times"
    return ci(s, "+.2f")


def t_lower(R: Results) -> str:
    rows = []
    for c in R.cells("lower"):
        r = c["result"]
        bd, bp = r["best_det"], r["best_poisson"]
        smooth = [v["gain_pct"] for k, v in r["selection"].items() if k.startswith("smooth:") and v["gain_pct"] is not None]
        rows.append(
            [
                cand_cell(c["params"]["cand"]),
                r["tried"],
                f"`{bd['spec']}`",
                num(bd["interval"], ".2f"),
                _gain(bd["gain_pct"]),
                f"`{bp['spec']}`",
                _gain_ci(bp["gain_pct"]),
                _gain(max(smooth)) if smooth else "n/a",
                _gain_ci(r["half_share"]["gain_pct"]),
                lower_verdict(r),
            ]
        )
    head = [
        "candidate",
        "strategies tried",
        "best in the expectation model",
        "its block time (s)",
        "gain (% more blocks per hour)",
        "best of the Poisson runs",
        "its gain on fresh seeds (%)",
        "best constant reported spacing, selection runs (%)",
        "the best strategy with half of the hashrate (%)",
        "\"timestamps cannot speed up issuance\"",
    ]
    return table(head, rows, "lrlrrlrrrl")


def t_lower_short(R: Results) -> str:
    """The same for the shortlist and the candidates the text discusses."""
    keep = list(SHORTLIST) + ["lwma-c1800|mtp", "lwma-c3600|mtp", "lwma-cnone|mtp", "lwma-cnone-ms30|nondec", "wtema-60|mtp", "wtema-30|nondec", "asert-b1-3600|mtp"]
    rows = []
    for cand in keep:
        r = R.find("lower", cand=cand)
        if r is None:
            continue
        bd, bp = r["best_det"], r["best_poisson"]
        rows.append([cand_cell(cand), f"`{bd['spec']}`", _gain(bd["gain_pct"]), f"`{bp['spec']}`", _gain_ci(bp["gain_pct"]), _gain_ci(r["half_share"]["gain_pct"]), lower_verdict(r)])
    head = ["candidate", "best strategy, expectation model", "gain (% more blocks per hour)", "best strategy, Poisson", "gain on fresh seeds (%)", "the same with half of the hashrate (%)", "verdict"]
    return table(head, rows, "llrlrrl")


def t_work(R: Results) -> str:
    rows = []
    for c in R.cells("work"):
        cand = c["params"]["cand"]
        r = c["result"]
        rows.append(
            [
                cand_cell(cand),
                prob(r.get("genesis_z1000_f0.1")),
                prob(r.get("genesis_z1000_f0.3")),
                prob(r.get("genesis_z1000_f0.5")),
                prob(r.get("tip_z10_f0.3")),
                prob(r.get("tip_z10_f0.5")),
                prob(r.get("tip_z100_f0.5")),
                prob(r.get("tip_z1000_f0.5")),
                (r.get("genesis_z1000_f0.3") or {}).get("best_j", "n/a"),
            ]
        )
    head = [
        "candidate",
        "fork at genesis, 1,000 blocks, 10 % of the work",
        "30 %",
        "50 %",
        "fork at the tip, 10 blocks, 30 %",
        "50 %",
        "100 blocks, 50 %",
        "1,000 blocks, 50 %",
        "low stamps used (genesis, 30 %)",
    ]
    return table(head, rows)


def t_work_short(R: Results) -> str:
    """The shortlist: chance that a private chain with a fraction of the
    honest work out-works the honest chain (best ladder found)."""
    rows = []
    for cand in SHORTLIST:
        r = R.find("work", cand=cand)
        if r is None:
            continue
        rows.append(
            [
                cand_cell(cand),
                prob(r.get("genesis_z100_f0.3")),
                prob(r.get("genesis_z1000_f0.1")),
                prob(r.get("genesis_z1000_f0.3")),
                prob(r.get("genesis_z1000_f0.5")),
                prob(r.get("tip_z10_f0.5")),
                prob(r.get("tip_z100_f0.5")),
                prob(r.get("tip_z1000_f0.5")),
            ]
        )
    head = [
        "candidate",
        "fork at genesis, 100 honest blocks, 30 % of their work",
        "1,000 blocks, 10 %",
        "1,000 blocks, 30 %",
        "1,000 blocks, 50 %",
        "fork at the tip, 10 blocks, 50 %",
        "100 blocks, 50 %",
        "1,000 blocks, 50 %",
    ]
    return table(head, rows)


K_LABEL = {(1, 1000): "1/1000", (1, 100): "1/100", (1, 10): "1/10", (1, 1): "1", (10, 1): "10", (100, 1): "100", (1000, 1): "1000"}


def _launch_matrix(R: Results, metric: str, fmt: str, with_ci: bool = True, variant: str = "one", ks=None, field: Optional[str] = None) -> str:
    ks = ks or list(K_LABEL)
    rows = []
    for cand in SHORTLIST + LAUNCH_EXTRA:
        row = [cand_cell(cand)]
        for kn, kd in ks:
            r = R.find("launch", cand=cand, k_num=kn, k_den=kd, variant=variant)
            if r is None or metric not in r:
                row.append("n/a")
            elif field:
                row.append(num(r[metric].get(field), fmt))
            else:
                row.append(ci(r[metric], fmt) if with_ci else mean(r[metric], fmt))
        rows.append(row)
    head = ["candidate \\ initial difficulty as a multiple of the right one"] + [K_LABEL[k] for k in ks]
    return table(head, rows)


def t_launch_settle(R: Results) -> str:
    return _launch_matrix(R, "settle_h", ".1f")


def t_launch_surplus(R: Results) -> str:
    return _launch_matrix(R, "surplus_24h", ".0f")


def t_launch_first(R: Results) -> str:
    return _launch_matrix(R, "slowest_block_h", ".2f", ks=[(1, 1), (10, 1), (100, 1), (1000, 1)])


def t_launch_fastest(R: Results) -> str:
    return _launch_matrix(R, "fastest20_s", ".2f", field="median")


def t_launch_mind(R: Results) -> str:
    return _launch_matrix(R, "min_d", ".4f", field="min", ks=[(1, 1), (10, 1), (100, 1), (1000, 1)])


def t_launch_grow(R: Results) -> str:
    rows = []
    for cand in SHORTLIST + LAUNCH_EXTRA:
        row = [cand_cell(cand)]
        for kn, kd in ((1, 10), (1, 1), (10, 1)):
            r = R.find("launch", cand=cand, k_num=kn, k_den=kd, variant="grow")
            row.append(ci(r["surplus_24h"], ".0f") if r else "n/a")
        r = R.find("launch", cand=cand, k_num=1, k_den=1, variant="grow")
        row.append(ci(r["settle_h"], ".1f") if r else "n/a")
        row.append(num(r["fastest20_s"].get("median"), ".1f") if r else "n/a")
        for v in ("gap6h", "gap3d"):
            r = R.find("launch", cand=cand, k_num=1, k_den=1, variant=v)
            row.append(ci(r["surplus_24h"], ".0f") if r else "n/a")
            row.append(num(r["fastest20_s"].get("median"), ".2f") if r else "n/a")
        rows.append(row)
    head = [
        "candidate",
        "growing hashrate, initial 1/10: blocks ahead of schedule after 24 h",
        "initial right",
        "initial 10 times",
        "hours to settle after the last increase (initial right)",
        "fastest 20 blocks (s per block, median)",
        "first block 6 h after the genesis timestamp: blocks ahead after 24 h",
        "fastest 20 blocks (s)",
        "first block 3 days after: blocks ahead after 24 h",
        "fastest 20 blocks (s)",
    ]
    return table(head, rows)


def _join_table(R: Results, exp: str, cands: List[str], **flt) -> str:
    rows = []
    for cand in cands:
        t = R.find(exp, cand=cand, stamps="true", **flt)
        lo = R.find(exp, cand=cand, stamps="lowest", **flt)
        if t is None and lo is None:
            continue
        row = [cand_cell(cand)]
        for key, fmt in (("peak", ".1f"), ("first_expected_h", ".2f"), ("next90_h", ".1f"), ("back20_h", ".1f")):
            row.append(ci(t[key], fmt) if t else "n/a")
            row.append(ci(lo[key], fmt) if lo else "n/a")
        rows.append(row)
    head = [
        "candidate",
        "peak difficulty (x honest level), true stamps",
        "lowest stamps",
        "first block after it left (h, expected), true",
        "lowest",
        "next 90 blocks (h), true",
        "lowest",
        "hours until settled within 20 %, true",
        "lowest",
    ]
    return table(head, rows)


def _join_factory(exp: str, **flt) -> Callable[[Results], str]:
    def f(R: Results) -> str:
        return _join_table(R, exp, _rules_in(R, exp), **flt)

    return f


def t_join_ratio(R: Results) -> str:
    cols = [(m, h) for h in (2, 12) for m in (2, 5, 10, 20, 100)]
    rows = []
    for cand in SHORTLIST:
        row = [cand_cell(cand)]
        for m, h in cols:
            t = R.find("joinleave", cand=cand, m=m, hours=h, stamps="true")
            lo = R.find("joinleave", cand=cand, m=m, hours=h, stamps="lowest")
            row.append(f"{lo['d_leave']['mean'] / t['d_leave']['mean']:.2f}" if t and lo else "n/a")
        rows.append(row)
    head = ["candidate \\ (m, hours)"] + [f"m={m}, {h} h" for m, h in cols]
    return table(head, rows)


def t_join_all(R: Results) -> str:
    out = []
    for exp, title in (("joinleave", "after 300 blocks"), ("launchattack", "at launch")):
        if not R.has(exp):
            continue
        rows = []
        for c in R.cells(exp):
            p, r = c["params"], c["result"]
            rows.append(
                [
                    cand_cell(p["cand"]),
                    p.get("warm", ""),
                    p["m"],
                    p["hours"],
                    p["stamps"],
                    ci(r["peak"], ".1f"),
                    ci(r["d_leave"], ".1f"),
                    ci(r["first_expected_h"], ".2f"),
                    num(r["first_h"].get("p95"), ".2f"),
                    ci(r["next90_h"], ".1f"),
                    ci(r["back20_h"], ".1f"),
                    ci(r["surplus_24h"], ".0f"),
                    ci(r["attack_blocks_per_h"], ".0f"),
                    num(r["min_d_after"].get("median"), ".3f"),
                    num(r["fastest20_after_s"].get("median"), ".1f"),
                ]
            )
        head = [
            "candidate",
            "blocks before it joins",
            "m",
            "hours",
            "stamps",
            "peak (x)",
            "difficulty when it leaves (x)",
            "first block, expected (h)",
            "first block, 95th percentile of the runs (h)",
            "next 90 (h)",
            "settled (h)",
            "blocks against schedule in the 24 h after",
            "blocks per hour while it mines",
            "lowest difficulty afterwards (x, median)",
            "fastest 20 blocks afterwards (s per block, median)",
        ]
        out.append(f"#### {title}\n\n" + table(head, rows, "lrrrl" + "r" * 10))
    return "\n\n".join(out)


def t_shares(R: Results) -> str:
    shares = sorted({c["params"]["share"] for c in R.cells("shares")})
    out = []
    for hours, stamps, metric, fmt, title in (
        (24, "lowest", "peak_over_justified", ".2f", "Peak difficulty divided by what the total hashrate justifies; lowest stamps for 24 hours"),
        (24, "lowest", "next90_h", ".1f", "Hours for the first 90 blocks after the miner leaves; lowest stamps for 24 hours"),
        (6, "true", "next90_h", ".1f", "The same with true timestamps for 6 hours (what the hashrate change alone costs)"),
        (6, "lowest", "next90_h", ".1f", "Lowest stamps for 6 hours"),
    ):
        rows = []
        for cand in SHORTLIST:
            row = [cand_cell(cand)]
            for sh in shares:
                r = R.find("shares", cand=cand, share=sh, hours=hours, stamps=stamps)
                row.append(ci(r[metric], fmt) if r else "n/a")
            rows.append(row)
        head = ["candidate \\ share of the hashrate"] + [f"{100 * s:.0f} %" if abs(s - 0.667) > 1e-9 else "66.7 %" for s in shares]
        out.append(f"{title}:\n\n" + table(head, rows))
    return "\n\n".join(out)


def _best_hop(R: Results, cand: str, m: float) -> Optional[dict]:
    best = None
    for c in R.cells("hop"):
        p = c["params"]
        if p["cand"] == cand and _same(p["m"], m):
            adv = c["result"]["hop_advantage"].get("mean")
            if adv is not None and (best is None or adv > best["result"]["hop_advantage"]["mean"]):
                best = c
    return best


def t_hop(R: Results) -> str:
    rows = []
    for cand in SHORTLIST:
        row = [cand_cell(cand)]
        for m in (1, 3, 10):
            b = _best_hop(R, cand, m)
            if b is None:
                row += ["n/a"] * 4
                continue
            r = b["result"]
            row += [f"{b['params']['theta']}", ci(r["hop_advantage"], ".3f"), ci(r["p99_interval"], ".0f"), ci(r["issuance"], ".3f")]
        rows.append(row)
    head = ["candidate"]
    for m in (1, 3, 10):
        head += [f"hopper {m} x the steady miners: its best threshold", "blocks per hash against the steady miners", "99th percentile of block time (s)", "blocks per scheduled block"]
    return table(head, rows)


def t_hop_all(R: Results) -> str:
    rows = []
    for c in R.cells("hop"):
        p, r = c["params"], c["result"]
        rows.append(
            [
                cand_cell(p["cand"]),
                p["m"],
                p["theta"],
                ci(r["hop_advantage"], ".3f"),
                ci(r["hop_on_pct"], ".0f"),
                ci(r["hop_block_share_pct"], ".0f"),
                ci(r["steady_income"], ".3f"),
                ci(r["mean_interval"], ".1f"),
                ci(r["p99_interval"], ".0f"),
                ci(r["max_interval_min"], ".0f"),
                ci(r["issuance"], ".3f"),
            ]
        )
    head = ["candidate", "m", "threshold", "hopper's blocks per hash against the steady miners'", "time the hopper mines (%)", "its share of the blocks (%)", "steady miners' blocks per scheduled block", "mean block time (s)", "99th percentile (s)", "longest block (min)", "blocks per scheduled block"]
    return table(head, rows, "lrr" + "r" * 8)


def t_split(R: Results) -> str:
    out = []
    for a, hours in ((0.3, 6), (0.5, 6), (0.1, 24), (0.5, 24)):
        rows = []
        for cand in SHORTLIST:
            r = R.find("split", cand=cand, a=a, hours=hours)
            if r is None:
                continue
            rows.append(
                [
                    cand_cell(cand),
                    ci(r["small_blocks_per_h"], ".1f"),
                    ci(r["large_blocks_per_h"], ".1f"),
                    ci(r["small_settle_h"], ".1f"),
                    f"{100 * r['small_wins']['mean']:.0f} % [{100 * r['small_wins']['lo']:.0f}, {100 * r['small_wins']['hi']:.0f}]",
                    ci(r["reorg_depth"], ".0f"),
                    ci(r["rejoin_settle_h"], ".1f"),
                    ci(r["episode_surplus"], ".0f"),
                    num(r["fastest20_after_s"].get("median"), ".1f"),
                ]
            )
        head = [
            "candidate",
            "smaller side: blocks per hour during the split",
            "larger side",
            "smaller side settled after (h)",
            "smaller side has more work at the end",
            "blocks lost by the losing side",
            "settled after rejoining (h)",
            "blocks against schedule, split plus 24 h (winning chain)",
            "fastest 20 blocks after rejoining (s per block, median)",
        ]
        out.append(f"Smaller side {100 * a:.0f} % of the hashrate, split for {hours} hours:\n\n" + table(head, rows))
    return "\n\n".join(out)


def t_clocks(R: Results) -> str:
    rows = []
    for c in R.cells("clocks"):
        p, r = c["params"], c["result"]
        rows.append(
            [
                cand_cell(p["cand"]),
                p["scenario"],
                ci(r["mean_interval"], ".2f"),
                ci(r["raised_pct"], ".1f"),
                ci(r["honest_stamp_error_s"], ".0f"),
                ci(r["held_per_1000"], ".2f"),
                ci(r["held_mean_s"], ".2f"),
                ci(r["sd_log_d_pct"], ".1f"),
            ]
        )
    head = ["candidate", "scenario", "mean block time (s)", "honest blocks whose timestamp had to be raised (%)", "honest timestamp against true time (s, mean absolute)", "blocks held as too early (per 1,000)", "mean hold (s)", "sd of log difficulty (%)"]
    return table(head, rows, "ll" + "r" * 6)


def t_workhash(R: Results) -> str:
    strategies = []
    for c in R.cells("workhash"):
        if c["params"]["stamps"] not in strategies:
            strategies.append(c["params"]["stamps"])
    rows = []
    for cand in SHORTLIST:
        row = [cand_cell(cand)]
        for s in strategies:
            r = R.find("workhash", cand=cand, stamps=s)
            row.append(ci(r["work_per_hash"], ".3f") if r else "n/a")
        rows.append(row)
    return table(["candidate \\ timestamps of the private miner"] + [f"`{s}`" for s in strategies], rows)


def t_d0(R: Results) -> str:
    rows = []
    for c in R.cells("d0"):
        p, r = c["params"], c["result"]
        k = p["k_num"] / p["k_den"]
        rows.append(
            [
                p["who"],
                f"{k:.2f}",
                cand_cell(p["cand"]),
                ci(r["first_block_h"], ".2f"),
                ci(r["settle_h"], ".1f"),
                ci(r["surplus_24h"], ".0f"),
                f"{r['surplus_24h']['mean'] * SUBSIDY_QBQ:+,.0f}",
                num(r["fastest20_s"].get("median"), ".1f"),
                ci(r["slowest_block_h"], ".2f"),
            ]
        )
    head = ["launch hashrate", "6,000,000,000 is this multiple of the right value", "candidate", "first block after (h)", "settled within 20 % after (h)", "blocks against schedule after 24 h", "the same in QBQ", "fastest 20 blocks (s per block, median)", "slowest block (h)"]
    return table(head, rows, "lrl" + "r" * 6)


def t_tau(R: Results) -> str:
    rows = []
    cands = _rules_in(R, "tau")
    for cand in cands:
        st = R.find("steady", cand=cand) if R.has("steady") else None
        row = [cand_cell(cand), ci(st["sd_log_d_pct"], ".1f") if st else "n/a", ci(st["bias_pct"], ".2f") if st else "n/a"]
        for m, hours in ((10, 6), (100, 2), (100, 6)):
            t = R.find("tau", cand=cand, m=m, hours=hours, stamps="true")
            lo = R.find("tau", cand=cand, m=m, hours=hours, stamps="lowest")
            row.append(ci(t["first_expected_h"], ".2f"))
            row.append(ci(lo["first_expected_h"], ".2f"))
            row.append(ci(t["next90_h"], ".1f"))
        t = R.find("tau", cand=cand, m=1000, hours=1, stamps="true")
        row.append(ci(t["next90_h"], ".1f"))
        row.append(num(t["min_d_after"].get("p05"), ".4f"))
        row.append(num(t["fastest20_after_s"].get("p05"), ".2f"))
        rows.append(row)
    head = ["candidate", "sd of log difficulty, steady (%)", "bias (%)"]
    for m, hours in ((10, 6), (100, 2), (100, 6)):
        head += [f"m={m}, {hours} h: first block after, true stamps (h)", "lowest stamps (h)", "next 90, true (h)"]
    head += ["m=1000, 1 h, true: next 90 (h)", "lowest difficulty afterwards (x honest level, 5th percentile of runs)", "fastest 20 blocks afterwards (s per block, 5th percentile)"]
    return table(head, rows)


def t_extreme(R: Results) -> str:
    rows = []
    for c in R.cells("extreme"):
        p, r = c["params"], c["result"]
        rows.append(
            [
                cand_cell(p["cand"]),
                p["m"],
                p["stamps"],
                ci(r["d_leave"], ".0f"),
                ci(r["first_expected_h"], ".1f"),
                ci(r["next90_h"], ".1f"),
                ci(r["back20_h"], ".1f"),
                num(r["min_d_after"].get("median"), ".3f"),
                num(r["min_d_after"].get("p05"), ".5f"),
                num(r["fastest20_after_s"].get("median"), ".1f"),
                num(r["fastest20_after_s"].get("p05"), ".2f"),
                ci(r["surplus_24h"], ".0f"),
            ]
        )
    head = [
        "candidate",
        "m",
        "stamps",
        "difficulty when it leaves (x honest level)",
        "first block, expected (h)",
        "next 90 (h)",
        "settled (h)",
        "lowest difficulty afterwards (x, median)",
        "5th percentile",
        "fastest 20 blocks afterwards (s per block, median)",
        "5th percentile",
        "blocks against schedule in the 24 h after",
    ]
    return table(head, rows, "lrl" + "r" * 9)


def t_launchattack(R: Results) -> str:
    out = []
    for warm, m, hours in ((0, 10, 2), (0, 100, 2), (12, 100, 2), (12, 20, 6)):
        title = f"A miner with {m} times the first miner's hashrate, from " + ("the first block" if warm == 0 else f"block {warm + 1}") + f", for {hours} hours"
        out.append(f"{title}:\n\n" + _join_table(R, "launchattack", SHORTLIST, warm=warm, m=m, hours=hours))
    return "\n\n".join(out)


def t_runs(R: Results) -> str:
    rows = []
    for exp in ("repro", "screen", "steady", "lower", "work", "launch", "joinleave", "launchattack", "shares", "extreme", "hop", "split", "clocks", "workhash", "d0", "tau"):
        if not R.has(exp):
            continue
        d = R.doc(exp)
        rows.append([f"`{exp}`", len(d["cells"]), R.runs(exp) or "expectation", f"{d['seconds']:.0f}", f"`{d['command']}`"])
    return table(["experiment", "cells", "runs per cell", "seconds on this machine (6 processes)", "command"], rows, "lrrrl")


TABLES: Dict[str, Callable[[Results], str]] = {
    "repro": t_repro,
    "repro_misc": t_repro_misc,
    "candidates": t_candidates,
    "tsrules": t_tsrules,
    "screen": t_screen,
    "steady": t_steady,
    "lower": t_lower,
    "lower_short": t_lower_short,
    "work": t_work,
    "work_short": t_work_short,
    "launch_settle": t_launch_settle,
    "launch_surplus": t_launch_surplus,
    "launch_first": t_launch_first,
    "launch_fastest": t_launch_fastest,
    "launch_mind": t_launch_mind,
    "launch_grow": t_launch_grow,
    "join_ratio": t_join_ratio,
    "join_m10_h6": _join_factory("joinleave", m=10, hours=6),
    "join_m20_h6": _join_factory("joinleave", m=20, hours=6),
    "join_m100_h2": _join_factory("joinleave", m=100, hours=2),
    "join_m100_h12": _join_factory("joinleave", m=100, hours=12),
    "join_m5_h6": _join_factory("joinleave", m=5, hours=6),
    "join_m2_h12": _join_factory("joinleave", m=2, hours=12),
    "join_all": t_join_all,
    "launchattack": t_launchattack,
    "shares": t_shares,
    "extreme": t_extreme,
    "hop": t_hop,
    "hop_all": t_hop_all,
    "split": t_split,
    "clocks": t_clocks,
    "workhash": t_workhash,
    "d0": t_d0,
    "tau": t_tau,
    "runs": t_runs,
}

_TABLE_RE = re.compile(r"\{\{table:([a-z0-9_]+)\}\}")
_NUM_RE = re.compile(r"\{\{num ([^}]+)\}\}")


def _number(R: Results, spec: str) -> str:
    parts = [p.strip() for p in spec.split(";")]
    exp = parts[0]
    filters = {}
    rest = []
    for p in parts[1:]:
        if "=" in p and not rest:
            k, v = p.split("=", 1)
            filters[k.strip()] = v.strip()
        else:
            rest.append(p)
    metric, field, fmt = rest[0], rest[1], rest[2]
    res = R.find(exp, **{k: _coerce(v) for k, v in filters.items()})
    if res is None:
        raise KeyError(f"no cell for {spec!r}")
    node = res
    for key in metric.split("."):
        node = node[key]
    if field == "raw":
        return format(node, fmt)
    if field == "ci":
        return ci(node, fmt, note_missing=False)
    return format(node[field], fmt)


def _coerce(v: str):
    try:
        return int(v)
    except ValueError:
        try:
            return float(v)
        except ValueError:
            return v


def fill(R: Results, text: str) -> str:
    def tab(mo):
        name = mo.group(1)
        if name not in TABLES:
            raise KeyError(f"unknown table {name}")
        return TABLES[name](R)

    text = _TABLE_RE.sub(tab, text)
    return _NUM_RE.sub(lambda mo: _number(R, mo.group(1)), text)


def all_tables(R: Results) -> str:
    out = [
        "# Difficulty adjustment: all tables",
        "",
        "Generated by `python -m diffsim report` from the JSON files in this directory. Do not edit.",
        "Intervals are 95 % Student-t confidence intervals of the mean over the runs of a cell.",
        "",
    ]
    for name, fn in TABLES.items():
        try:
            body = fn(R)
        except FileNotFoundError:
            continue
        out += [f"## {name}", "", body, ""]
    return "\n".join(out)


def main(results: Optional[str] = None, template: Optional[str] = None, out: Optional[str] = None, tables_only: Optional[str] = None) -> int:
    R = Results(results or OUT_DIR)
    tables_path = tables_only or os.path.join(R.dir, "tables.md")
    with open(tables_path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(all_tables(R) + "\n")
    print(f"tables -> {tables_path}")
    if tables_only:
        return 0
    with open(template or TEMPLATE, encoding="utf-8") as fh:
        text = fh.read()
    text = fill(R, text)
    path = out or REPORT
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)
    print(f"report -> {path}")
    return 0


def _strip(o):
    if isinstance(o, dict):
        return {k: _strip(v) for k, v in o.items() if k not in ("seconds", "cell_seconds")}
    if isinstance(o, list):
        return [_strip(v) for v in o]
    return o


def compare(a: str, b: str, echo: bool = True) -> int:
    """0 if every result file of `a` that also exists in `b` holds the same
    numbers (running times excepted), 1 otherwise."""
    bad = 0
    names = sorted(n for n in os.listdir(a) if n.endswith(".json"))
    for n in names:
        pb = os.path.join(b, n)
        if not os.path.exists(pb):
            continue
        with open(os.path.join(a, n), encoding="utf-8") as fh:
            da = _strip(json.load(fh))
        with open(pb, encoding="utf-8") as fh:
            db = _strip(json.load(fh))
        same = da == db
        bad += 0 if same else 1
        if echo:
            print(f"{n}: {'identical' if same else 'DIFFERENT'}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
