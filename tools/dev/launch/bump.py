"""Sets the release version of a QUBIQOIN source tree after the mainnet launch
(tools/dev/launch.ps1 -Release, step "bump").

    python -B tools/dev/launch/bump.py --root <tree> --version 1.0.1 --time T
                                       [--summary "one line for the Debian changelog"]

Changes the workspace version in Cargo.toml, the workspace packages' entries in
Cargo.lock and adds the Debian changelog entry, with freeze.py's exact-replacement
rules: if one does not match, nothing is written and the script names the file and
the rule. Refuses a version that is not above the tree's. Prints the files it
changed, one per line, after "changed:". Standard library only.
"""
import argparse
import datetime
import pathlib
import re
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from freeze import MAINTAINER, Tree  # noqa: E402


def parse(v):
    return tuple(int(x) for x in v.split("."))


def bump(tr, new, when, summary):
    m = re.search(r'(?ms)^\[workspace\.package\]\s*$.*?^version = "([^"]+)"', tr.text("Cargo.toml") or "")
    if not m:
        tr.problems.append("Cargo.toml: no version in [workspace.package]")
        return
    old = m.group(1)
    if parse(new) <= parse(old):
        tr.problems.append(f"Cargo.toml: version {new} is not above the tree's {old}")
        return
    tr.replace("Cargo.toml", f'[workspace.package]\nversion = "{old}"', f'[workspace.package]\nversion = "{new}"',
               "workspace version")
    lock = tr.text("Cargo.lock")
    if lock is not None:
        nl = tr.eol("Cargo.lock")
        blocks = lock.split(nl + nl)
        count = 0
        for i, b in enumerate(blocks):
            if b.startswith("[[package]]") and "source = " not in b and re.search(r'(?m)^name = "qubiqoin', b) \
                    and f'version = "{old}"' in b:
                blocks[i] = b.replace(f'version = "{old}"', f'version = "{new}"', 1)
                count += 1
        if count == 0:
            tr.problems.append("Cargo.lock: no workspace package carries the old version")
        tr.set("Cargo.lock", (nl + nl).join(blocks))
    changelog = tr.text("deploy/packaging/deb/changelog")
    if changelog is not None and not changelog.startswith(f"qubiqoin ({new})"):
        nl = tr.eol("deploy/packaging/deb/changelog")
        date = datetime.datetime.fromtimestamp(when, datetime.timezone.utc).strftime("%a, %d %b %Y %H:%M:%S +0000")
        entry = (f"qubiqoin ({new}) unstable; urgency=medium\n\n"
                 f"  * {summary}\n\n"
                 f" -- {MAINTAINER}  {date}\n\n").replace("\n", nl)
        tr.set("deploy/packaging/deb/changelog", entry + changelog)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--time", type=int, required=True)
    ap.add_argument("--summary", default="")
    a = ap.parse_args(argv)
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", a.version):
        print(f"bad --version {a.version}", file=sys.stderr)
        return 2
    summary = a.summary.strip() or f"Release {a.version}."
    tr = Tree(a.root)
    bump(tr, a.version, a.time, summary)
    if tr.problems:
        print("NOT APPLIED:", file=sys.stderr)
        for p in tr.problems:
            print("  " + p, file=sys.stderr)
        return 1
    print("changed:")
    for rel in tr.write():
        print(rel)
    return 0


if __name__ == "__main__":
    sys.exit(main())
