"""Command line of the difficulty simulator.

    python -m diffsim list
    python -m diffsim run <experiment | screening | battery | all> [--quick] [--procs N] [--out DIR]
    python -m diffsim report [--results DIR] [--template FILE] [--out FILE]
    python -m diffsim vectors [--out FILE]
    python -m diffsim compare DIR_A DIR_B
"""

from __future__ import annotations

import argparse
import sys


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="python -m diffsim", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("list", help="list the experiments and the candidates")
    r = sub.add_parser("run", help="run one experiment or a group")
    r.add_argument("name")
    r.add_argument("--quick", action="store_true", help="few runs, wide intervals (smoke test)")
    r.add_argument("--procs", type=int, default=6, help="worker processes, at most 6")
    r.add_argument("--out", default=None, help="output directory")
    p = sub.add_parser("report", help="build the report and the table appendix from the result files")
    p.add_argument("--results", default=None)
    p.add_argument("--template", default=None)
    p.add_argument("--out", default=None)
    p.add_argument("--tables", default=None, help="write only the table appendix to this file")
    v = sub.add_parser("vectors", help="write the test vectors of the recommended rule")
    v.add_argument("--out", default=None)
    c = sub.add_parser("compare", help="check that two result directories hold the same numbers")
    c.add_argument("a")
    c.add_argument("b")
    args = ap.parse_args(argv)

    if args.cmd == "list":
        from . import experiments

        print("experiments:")
        for n in experiments.ALL:
            print(f"  {n:13} {len(experiments.cells(n, False)):5} cells")
        print("groups: screening =", " ".join(experiments.SCREENING))
        print("        battery   =", " ".join(experiments.BATTERY))
        print("shortlist:")
        for s in experiments.SHORTLIST:
            print("  ", s)
        return 0
    if args.cmd == "run":
        from . import experiments

        groups = {"all": experiments.ALL, "screening": experiments.SCREENING, "battery": experiments.BATTERY}
        names = groups.get(args.name, [args.name])
        for n in names:
            experiments.run(n, quick=args.quick, procs=args.procs, out_dir=args.out)
        return 0
    if args.cmd == "report":
        from . import report

        return report.main(args.results, args.template, args.out, args.tables)
    if args.cmd == "vectors":
        from . import vectors

        return vectors.main(args.out)
    if args.cmd == "compare":
        from . import report

        return report.compare(args.a, args.b)
    return 2


if __name__ == "__main__":
    sys.exit(main())
