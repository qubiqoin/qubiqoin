"""After the release is published (docs/operations/mainnet-launch.md, F.11): switches the README
to "mainnet launched" and writes the launch record docs/evidence/mainnet-launch-record.md.

    python -B tools/dev/launch/launched.py --root <tree> --state <launch-state.json>

Edits files of --root only. The README is changed at its LAUNCH marker; if the marker or the
status badge is not found exactly once, nothing is written. The record holds values only (no
secret exists in the state file). Standard library only.
"""
import argparse
import datetime
import json
import pathlib
import re
import sys

FP_RELEASE = "1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009"
FP_ROOT = "ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94"

BADGE_OLD = '<img alt="Status: pre-launch" src="https://img.shields.io/badge/status-pre--launch-b45309?style=flat-square">'
BADGE_NEW = '<img alt="Status: mainnet launched" src="https://img.shields.io/badge/status-mainnet%20launched-15803d?style=flat-square">'
BLOCK = re.compile(r"(?ms)^> \*\*Status: pre-launch\.\*\* <!-- LAUNCH: replace this sentence at mainnet launch\. -->.*?independently audited\*\*\.[ \t]*(?=\r?$)")


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", required=True)
    ap.add_argument("--state", required=True)
    a = ap.parse_args(argv)
    root = pathlib.Path(a.root)
    s = json.loads(pathlib.Path(a.state).read_text(encoding="utf-8-sig"))
    v, g, h, btc = s["Version"], s["Genesis"], int(s["AnchorHeight"]), s["AnchorHash"]
    when = datetime.datetime.fromtimestamp(int(s["GenesisTime"]), datetime.timezone.utc)
    freeze_date = when.strftime("%Y-%m-%d %H:%M")

    readme = root / "README.md"
    with open(readme, "r", encoding="utf-8", newline="") as f:
        text = f.read()
    nl = "\r\n" if "\r\n" in text else "\n"
    problems = []
    if text.count(BADGE_OLD) != 1:
        problems.append(f"README.md: the pre-launch badge is found {text.count(BADGE_OLD)} times, not once")
    found = BLOCK.findall(text)
    if len(found) != 1:
        problems.append(f"README.md: the LAUNCH status block is found {len(found)} times, not once")
    if problems:
        for p in problems:
            print("FAIL", p)
        print("launched: nothing was written")
        return 1
    status = (f"> **Status: mainnet launched on {freeze_date} UTC.** Genesis block `{g}`, anchored to Bitcoin block "
              f"{h} (`{btc}`). Release [v{v}](https://github.com/qubiqoin/qubiqoin/releases/tag/v{v}). Release key "
              f"fingerprint `{FP_RELEASE}`, root key fingerprint `{FP_ROOT}`.{nl}"
              f"> QUBIQOIN is **internally reviewed, not independently audited**.")
    text = text.replace(BADGE_OLD, BADGE_NEW)
    text = BLOCK.sub(lambda _m: status, text, count=1)
    with open(readme, "w", encoding="utf-8", newline="") as f:
        f.write(text)

    lines = [
        "# Mainnet launch record",
        "",
        "Values recorded by `tools/dev/launch.ps1 -Launch` (docs/operations/mainnet-launch.md). No secret is recorded here.",
        "",
        "| Item | Value |",
        "|---|---|",
        f"| Release | v{v} |",
        f"| Freeze commit | `{s.get('Commit', '')}` |",
        f"| Bitcoin anchor | block {h}, `{btc}` |",
        f"| Anchor block time | {s.get('AnchorBlockTime', '')} |",
        f"| Genesis time | {s['GenesisTime']} ({when.strftime('%Y-%m-%d %H:%M:%S')} UTC) |",
        f"| Genesis block hash | `{g}` |",
        f"| Initial difficulty | {int(s.get('Difficulty', 6000000000)):,} |",
        f"| Manifest sequence | {s.get('Sequence', '')} |",
        f"| Manifest SHA3-256 | `{s.get('ManifestSha3', '')}` |",
        f"| Release key fingerprint | `{FP_RELEASE}` |",
        f"| Root key fingerprint | `{FP_ROOT}` |",
        f"| Published | {s.get('PublishedUtc', '')} |",
        f"| Linux packages rebuilt byte for byte | {s.get('Reproducible', 'not checked')} |",
        "",
        "## Release files (SHA-256)",
        "",
        "```text",
    ] + [ln if isinstance(ln, str) else str(ln.get("value", "")) for ln in s.get("Sums", [])] + ["```", ""]
    rec = root / "docs" / "evidence" / "mainnet-launch-record.md"
    rec.parent.mkdir(parents=True, exist_ok=True)
    with open(rec, "w", encoding="utf-8", newline="") as f:
        f.write("\n".join(lines))
    print("changed:")
    print("README.md")
    print("docs/evidence/mainnet-launch-record.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
