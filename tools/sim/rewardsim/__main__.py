"""Command line: python -m rewardsim {run,report,plots,demo,compare} ..."""

from __future__ import annotations

import argparse
import sys


def main(argv=None):
    p = argparse.ArgumentParser(prog="rewardsim", description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)

    r = sub.add_parser("run", help="run experiments and write their JSON results")
    r.add_argument("names", nargs="+", help="experiment names, 'all' (the first report) or 'window' (option B)")
    r.add_argument("--out", default=None, help="output directory (default: docs/research/reward-economics)")
    r.add_argument("--procs", type=int, default=None, help="worker processes (default: CPUs - 2)")
    r.add_argument("--runs", type=int, default=None, help="override the number of independent runs")
    r.add_argument("--blocks", type=int, default=None, help="override the blocks per run")
    r.add_argument("--quick", action="store_true", help="small smoke run (wide intervals)")

    t = sub.add_parser("report", help="print the result tables (markdown) from the JSON files")
    t.add_argument("--dir", default=None, help="directory with the JSON files")
    t.add_argument("--out", default=None, help="write to this file instead of standard output")
    t.add_argument("--template", default=None, help="fill the {{table:NAME}} placeholders of this file")

    g = sub.add_parser("plots", help="draw the PNG figures from the JSON files (needs matplotlib)")
    g.add_argument("--dir", default=None)

    d = sub.add_parser("demo", help="one short paired run, printed")
    d.add_argument("--alpha", type=float, default=0.10)
    d.add_argument("--blocks", type=int, default=5000)
    d.add_argument("--seed", type=int, default=1)

    c = sub.add_parser("compare", help="check that NEW reproduces every value of the JSON files in REFERENCE")
    c.add_argument("reference")
    c.add_argument("new")

    a = p.parse_args(argv)
    if a.cmd == "compare":
        from .compare import main as compare_main
        raise SystemExit(compare_main(a.reference, a.new))
    if a.cmd == "run":
        from . import experiments as ex
        names = []
        for nm in a.names:
            if nm == "all":
                names += ex.ALL
            elif nm == "window":
                from . import window
                names += window.ALL
            else:
                names.append(nm)
        ex.run_experiments(names, out_dir=a.out or ex.DEFAULT_OUT, procs=a.procs, runs=a.runs,
                           blocks=a.blocks, quick=a.quick)
    elif a.cmd == "report":
        from . import experiments as ex
        from .report import build_report, render
        if a.template:
            with open(a.template, encoding="utf-8") as f:
                text = render(f.read(), a.dir or ex.DEFAULT_OUT)
        else:
            text = build_report(a.dir or ex.DEFAULT_OUT)
        if a.out:
            with open(a.out, "w", encoding="utf-8", newline="\n") as f:
                f.write(text)
        else:
            sys.stdout.reconfigure(encoding="utf-8")
            sys.stdout.write(text)
    elif a.cmd == "plots":
        from . import experiments as ex
        from .plots import make_plots
        for path in make_plots(a.dir or ex.DEFAULT_OUT):
            print(path)
    elif a.cmd == "demo":
        from .experiments import hashrates
        from .sim import SimConfig, run
        from .strategies import make
        specs = ["honest", ("private", {}), ("delay", {"d": 1}), ("pool_timing", {"theta": 1.2}), "omit",
                 ("dump", {"own_blocks": True})]
        base = None
        print(f"attacker {a.alpha:.0%}, 5 honest miners, {a.blocks} blocks, seed {a.seed}")
        for spec in specs:
            st = make(spec)
            res = run(SimConfig(hashrates=hashrates(a.alpha, 5), blocks=a.blocks, seed=a.seed,
                                strategies={0: st}, measure_from=301, validate=True))
            rs = res["share_credit"][0] / sum(res["share_credit"])
            if base is None:
                base = rs
            print(f"  {st.name:22s} revenue share / hashrate share = {rs / a.alpha:.4f}   "
                  f"against honest, same seed = {rs / base:.4f}")


if __name__ == "__main__":
    main()
