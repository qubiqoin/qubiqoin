#!/usr/bin/env python3
"""Numbers for the soak report, from the files tools/devnet/soak.py writes.

    python tools/devnet/soak/analyze.py .local/soak/x

Reads samples.jsonl, events.jsonl, violations.jsonl, summary.json and
chain.jsonl (the final main chain) and writes analysis.json next to them;
prints the main tables as Markdown. Standard library only.
"""

from __future__ import annotations

import json
import statistics
import sys
from datetime import datetime
from pathlib import Path

TARGET = 60.0
P_ = "qbq-soak-x-"


def load_jsonl(p: Path) -> list[dict]:
    if not p.is_file():
        return []
    out = []
    for ln in p.read_text(encoding="utf-8").splitlines():
        ln = ln.strip()
        if ln:
            try:
                out.append(json.loads(ln))
            except ValueError:
                pass
    return out


def ts(iso: str) -> float:
    return datetime.fromisoformat(iso).timestamp()


def slope_per_hour(points: list[tuple[float, float]]) -> float | None:
    """Least-squares slope of (time s, value) in value per hour."""
    if len(points) < 3:
        return None
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    mx, my = statistics.mean(xs), statistics.mean(ys)
    den = sum((x - mx) ** 2 for x in xs)
    if den == 0:
        return None
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den * 3600


def main() -> int:
    d = Path(sys.argv[1] if len(sys.argv) > 1 else ".local/soak/x")
    samples = load_jsonl(d / "samples.jsonl")
    events = load_jsonl(d / "events.jsonl")
    viols = load_jsonl(d / "violations.jsonl")
    chain = load_jsonl(d / "chain.jsonl")
    summary = json.loads((d / "summary.json").read_text(encoding="utf-8")) if (d / "summary.json").is_file() else {}
    res = summary.get("results", {})
    out: dict = {}

    # Phases as time windows.
    starts = [(ts(e["t"]), e["phase"]) for e in events if e["event"] == "phase-start"]
    end_t = ts(summary["ended"]) if summary.get("ended") else (ts(samples[-1]["t"]) if samples else 0)
    windows = []
    for k, (t, name) in enumerate(starts):
        t2 = starts[k + 1][0] if k + 1 < len(starts) else end_t
        windows.append((name, t, t2))
    out["phases"] = [{"phase": n, "start": datetime.fromtimestamp(a).isoformat(timespec="seconds"),
                      "minutes": round((b - a) / 60, 1)} for n, a, b in windows]

    # The chain: intervals and difficulty per phase.
    if chain:
        times = [c["time"] for c in chain]
        diffs = [int(c["difficulty"]) for c in chain]
        out["chain"] = {"height": chain[-1]["height"], "txs": sum(c.get("txs", 0) for c in chain),
                        "blocks_with_txs": sum(1 for c in chain if c.get("txs", 0) > 0),
                        "max_txs_in_block": max((c.get("txs", 0) for c in chain), default=0),
                        "first_time": times[0], "last_time": times[-1]}
        per = []
        for name, a, b in windows:
            idx = [i for i in range(1, len(chain)) if a <= times[i] < b]
            if not idx:
                continue
            gaps = [times[i] - times[i - 1] for i in idx]
            per.append({"phase": name, "blocks": len(idx), "mean_interval": round(statistics.mean(gaps), 1),
                        "median_interval": statistics.median(gaps), "max_interval": max(gaps),
                        "difficulty_first": diffs[idx[0]], "difficulty_last": diffs[idx[-1]]})
        out["per_phase"] = per

        # Phase 2 under rule A.
        tx = res.get("10x")
        if tx:
            tj, tl = tx["t_join"], tx["t_leave"]
            before = [diffs[i] for i in range(len(chain)) if tj - 1800 <= times[i] < tj]
            base = statistics.median(before) if before else tx.get("baseline_difficulty")
            bins = []
            t = tj - 600
            while t < (times[-1] if times else tj):
                idx = [i for i in range(1, len(chain)) if t <= times[i] < t + 600]
                if idx:
                    gaps = [times[i] - times[i - 1] for i in idx]
                    span = times[idx[-1]] - times[idx[0] - 1]
                    reported = [((s.get("hashrates") or {}).get(f"{P_}miner1") or 0)
                                + ((s.get("hashrates") or {}).get(f"{P_}miner2") or 0)
                                for s in samples if t <= ts(s["t"]) < t + 600]
                    if t >= tj and t < tl:
                        reported = []  # the strong miner's share is not in these two numbers
                    bins.append({"minutes_from_join": round((t - tj) / 60), "blocks": len(idx),
                                 "mean_interval": round(statistics.mean(gaps), 1),
                                 "difficulty_end": diffs[idx[-1]],
                                 "ratio_to_baseline": round(diffs[idx[-1]] / base, 2) if base else None,
                                 "implied_hs": round(sum(diffs[i] for i in idx) / span) if span > 0 else None,
                                 "miners_reported_hs": round(statistics.mean(reported)) if reported else None})
                t += 600
            peak_i = max((i for i in range(len(chain)) if tj <= times[i] <= tl + 120), key=lambda i: diffs[i],
                         default=None)
            ret = {}
            for thr in (2.0, 1.5, 1.2):
                hit = next((i for i in range(len(chain)) if times[i] >= tl and diffs[i] <= thr * base), None)
                ret[f"{thr}x"] = None if hit is None else {
                    "seconds_after_leave": times[hit] - tl, "height": chain[hit]["height"],
                    "blocks_after_leave": sum(1 for i in range(len(chain)) if tl <= times[i] <= times[hit])}
            # The 60 s target: a rolling mean of 20 intervals within 20 %.
            roll = None
            for i in range(len(chain)):
                if times[i] < tl or i < 20:
                    continue
                m = (times[i] - times[i - 20]) / 20
                if 0.8 * TARGET <= m <= 1.2 * TARGET and times[i - 20] >= tl:
                    roll = {"seconds_after_leave": times[i] - tl, "height": chain[i]["height"],
                            "rolling_mean_20": round(m, 1)}
                    break
            during = [times[i] - times[i - 1] for i in range(1, len(chain)) if tj <= times[i] < tl]

            def implied(a: float, b: float) -> float | None:
                """Hashes per second the chain itself shows between two times:
                the difficulty of the blocks found, over the time they took."""
                idx = [i for i in range(1, len(chain)) if a <= times[i] < b]
                if len(idx) < 3:
                    return None
                span = times[idx[-1]] - times[idx[0] - 1]
                return sum(diffs[i] for i in idx) / span if span > 0 else None

            h_base, h_during = implied(tj - 1800, tj), implied(tj, tl)
            multiple = h_during / h_base if h_base and h_during else None
            # Rule A as a continuous model: x(t) = k - (k - 1) e^(-t/3600) while a
            # multiple k of the hashrate mines, from x = 1.
            import math
            model_peak = (multiple - (multiple - 1) * math.exp(-(tl - tj) / 3600)) if multiple else None
            out["tenfold"] = {"baseline_difficulty": base, "baseline_blocks": len(before),
                              "peak_difficulty": diffs[peak_i] if peak_i is not None else None,
                              "peak_ratio": round(diffs[peak_i] / base, 2) if peak_i is not None and base else None,
                              "blocks_during": len(during),
                              "mean_interval_during": round(statistics.mean(during), 1) if during else None,
                              "implied_hashrate_before": round(h_base) if h_base else None,
                              "implied_hashrate_during": round(h_during) if h_during else None,
                              "implied_multiple": round(multiple, 1) if multiple else None,
                              "rule_a_model_peak_ratio": round(model_peak, 2) if model_peak else None,
                              "returns": ret, "rolling_20_within_20pct": roll, "bins_10min": bins,
                              "hashrates": tx.get("hashrates_during")}

    # Memory and disk per container / node.
    mem: dict[str, list[tuple[float, float]]] = {}
    disk: dict[str, list[tuple[float, float, int]]] = {}
    t0 = ts(samples[0]["t"]) if samples else 0
    for s in samples:
        t = ts(s["t"]) - t0
        for name, st in (s.get("stats") or {}).items():
            if st.get("mem"):
                mem.setdefault(name, []).append((t, st["mem"]))
        for k, n in (s.get("nodes") or {}).items():
            if n.get("disk") and n.get("info"):
                disk.setdefault(k, []).append((t, n["disk"]["data_dir"], n["info"]["height"]))
    out["memory"] = {}
    for name, pts in sorted(mem.items()):
        last_hour = [v for t, v in pts if t >= pts[-1][0] - 3600]
        out["memory"][name] = {"first_mib": round(pts[0][1] / 2**20, 1), "last_mib": round(pts[-1][1] / 2**20, 1),
                               "max_mib": round(max(v for _, v in pts) / 2**20, 1),
                               "last_hour_mean_mib": round(statistics.mean(last_hour) / 2**20, 1),
                               "slope_mib_per_hour": round((slope_per_hour(pts) or 0) / 2**20, 2),
                               "samples": len(pts)}
    out["disk"] = {}
    for k, pts in sorted(disk.items()):
        first, last = pts[0], pts[-1]
        blocks = last[2] - first[2]
        hours = (last[0] - first[0]) / 3600 or 1
        out["disk"][k] = {"first_kib": first[1] // 1024, "last_kib": last[1] // 1024,
                          "kib_per_hour": round((last[1] - first[1]) / 1024 / hours, 1),
                          "bytes_per_block": round((last[1] - first[1]) / blocks) if blocks > 0 else None,
                          "height_first": first[2], "height_last": last[2]}
    out["violations"] = [v for v in viols if not v.get("cleared")]
    out["violations_cleared"] = [v for v in viols if v.get("cleared")]
    warn = summary.get("warn_error", {})
    out["warn_error"] = {c: dict(sorted(v.items(), key=lambda kv: -kv[1])[:15]) for c, v in warn.items() if v}
    out["api_totals"] = summary.get("api_totals")
    out["txgen_counters"] = (summary.get("txgen_last") or {}).get("counters")
    out["txgen_events"] = summary.get("txgen_events")
    lat = [s["api"]["last"] for s in samples if s.get("api", {}).get("last", {}).get("p50_ms") is not None]
    if lat:
        out["api_latency"] = {"p50_ms_median": statistics.median(x["p50_ms"] for x in lat),
                              "p95_ms_median": statistics.median(x["p95_ms"] for x in lat),
                              "p95_ms_max": max(x["p95_ms"] for x in lat), "max_ms": max(x["max_ms"] for x in lat)}
    (d / "analysis.json").write_text(json.dumps(out, indent=1, default=str), encoding="utf-8")

    print("| Phase | Minutes |\n|---|---:|")
    for p in out["phases"]:
        print(f"| {p['phase']} | {p['minutes']} |")
    if out.get("per_phase"):
        print("\n| Phase | Blocks | Mean interval (s) | Median | Max | Difficulty first | last |\n|---|---:|---:|---:|---:|---:|---:|")
        for p in out["per_phase"]:
            print(f"| {p['phase']} | {p['blocks']} | {p['mean_interval']} | {p['median_interval']} | "
                  f"{p['max_interval']} | {p['difficulty_first']:,} | {p['difficulty_last']:,} |")
    if out.get("tenfold"):
        tf = out["tenfold"]
        print(f"\n10x: baseline {tf['baseline_difficulty']}, peak {tf['peak_difficulty']} ({tf['peak_ratio']}x), "
              f"returns {json.dumps(tf['returns'])}, rolling {tf['rolling_20_within_20pct']}")
        print("\n| Minutes from join | Blocks | Mean interval (s) | Difficulty at end | Ratio | Implied H/s | miner1+2 reported H/s |"
              "\n|---:|---:|---:|---:|---:|---:|---:|")
        for b in tf["bins_10min"]:
            print(f"| {b['minutes_from_join']} | {b['blocks']} | {b['mean_interval']} | {b['difficulty_end']:,} | "
                  f"{b['ratio_to_baseline']} | {b['implied_hs']} | {b['miners_reported_hs']} |")
    print("\n| Container | First MiB | Last MiB | Max MiB | Slope MiB/h |\n|---|---:|---:|---:|---:|")
    for k, m in out["memory"].items():
        print(f"| {k} | {m['first_mib']} | {m['last_mib']} | {m['max_mib']} | {m['slope_mib_per_hour']} |")
    print("\n| Node | Data dir first KiB | last KiB | KiB/h | bytes/block |\n|---|---:|---:|---:|---:|")
    for k, m in out["disk"].items():
        print(f"| {k} | {m['first_kib']:,} | {m['last_kib']:,} | {m['kib_per_hour']} | {m['bytes_per_block']} |")
    print(f"\nviolations (open episodes): {len(out['violations'])}")
    for v in out["violations"]:
        print(f"- {v.get('t')} {v.get('phase')} {v.get('key')}: {v.get('what')}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
