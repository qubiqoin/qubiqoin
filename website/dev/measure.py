"""Weight of the two landing pages: every stylesheet and every script a landing loads, with
the modules they import, in bytes as stored and as gzip would send them.

    python website/build.py && python website/dev/measure.py

It reads the built sites (website/dist by default), follows `import` statements from the
module scripts of each landing page, and prints one table per site. Fonts and images are
listed apart: they are not CSS or JavaScript. Python standard library only.
"""
import argparse
import gzip
import pathlib
import re
import sys

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
IMPORT = re.compile(r"""(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)["'](\.{0,2}/[^"']+)["']""")


def sizes(f):
    data = f.read_bytes()
    return len(data), len(gzip.compress(data, 9))


def module_graph(root, entry, seen):
    """The module at URL path `entry` and everything it imports, depth first."""
    path = entry.split("?")[0]
    if path in seen:
        return
    f = root / path.lstrip("/")
    if not f.is_file():
        raise SystemExit(f"measure: {path} is referenced and does not exist")
    seen[path] = f
    for m in IMPORT.finditer(f.read_text(encoding="utf-8")):
        ref = m.group(1).split("?")[0]
        target = ref if ref.startswith("/") else "/" + (f.parent / ref).resolve().relative_to(root.resolve()).as_posix()
        module_graph(root, target, seen)


def landing(dist, site):
    root = dist / site
    page = (root / "index.html").read_text(encoding="utf-8")
    css = [m.group(1).split("?")[0] for m in re.finditer(r'<link rel="stylesheet" href="([^"]+)"', page)]
    classic = [m.group(1).split("?")[0] for m in re.finditer(r'<script src="([^"]+)"', page)]
    modules = {}
    for m in re.finditer(r'<script type="module" src="([^"]+)"', page):
        module_graph(root, m.group(1), modules)
    rows, totals = [], {"CSS": [0, 0], "JavaScript": [0, 0]}
    for kind, paths in (("CSS", css), ("JavaScript", classic + list(modules))):
        for p in paths:
            raw, gz = sizes(root / p.lstrip("/"))
            rows.append((kind, p, raw, gz))
            totals[kind][0] += raw
            totals[kind][1] += gz
    html = sizes(root / "index.html")
    sprite = sizes(root / "s" / "icons.svg") if (root / "s" / "icons.svg").is_file() else (0, 0)
    return rows, totals, html, sprite


def main(argv=None):
    ap = argparse.ArgumentParser(description="CSS and JavaScript weight of both landing pages.")
    ap.add_argument("--dist", default=str(WEBSITE / "dist"))
    ap.add_argument("--files", action="store_true", help="list every file")
    args = ap.parse_args(argv)
    dist = pathlib.Path(args.dist).resolve()
    for site in ("com", "org"):
        if not (dist / site / "index.html").is_file():
            raise SystemExit(f"measure: {dist / site} is not built. Run python website/build.py first.")
        rows, totals, html, sprite = landing(dist, site)
        print(f"qubiqoin.{site} landing page")
        if args.files:
            for kind, p, raw, gz in rows:
                print(f"  {kind:<10} {p:<34} {raw:>8,} B  {gz:>7,} B gzip")
        for kind in ("CSS", "JavaScript"):
            n = sum(1 for r in rows if r[0] == kind)
            print(f"  {kind:<10} {n:>2} files  {totals[kind][0]:>8,} B  {totals[kind][1]:>7,} B gzip")
        print(f"  {'HTML':<10}           {html[0]:>8,} B  {html[1]:>7,} B gzip")
        print(f"  {'icons.svg':<10}           {sprite[0]:>8,} B  {sprite[1]:>7,} B gzip")
    return 0


if __name__ == "__main__":
    sys.exit(main())
