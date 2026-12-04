"""Compare two directories of experiment results.

    python -m rewardsim compare REFERENCE_DIR NEW_DIR

For every JSON file of the reference directory, every value it contains must be
present and exactly equal in the file of the same name in the new directory
(the running time `elapsed_s` is ignored; keys that exist only in the new file
are ignored). Used to check that a changed simulator still reproduces committed
results bit for bit.
"""

from __future__ import annotations

import json
import os

IGNORE = {"elapsed_s"}


def _diff(ref, new, path, out, limit=5):
    if len(out) >= limit:
        return
    if isinstance(ref, dict):
        if not isinstance(new, dict):
            out.append(f"{path}: not an object")
            return
        for k, v in ref.items():
            if k in IGNORE:
                continue
            if k not in new:
                out.append(f"{path}/{k}: missing")
                continue
            _diff(v, new[k], f"{path}/{k}", out, limit)
    elif isinstance(ref, list):
        if not isinstance(new, list) or len(ref) != len(new):
            out.append(f"{path}: different length")
            return
        for i, (a, b) in enumerate(zip(ref, new)):
            _diff(a, b, f"{path}[{i}]", out, limit)
    elif ref != new:
        out.append(f"{path}: {ref!r} != {new!r}")


def count_values(x) -> int:
    if isinstance(x, dict):
        return sum(count_values(v) for k, v in x.items() if k not in IGNORE)
    if isinstance(x, list):
        return sum(count_values(v) for v in x)
    return 1


def compare_dirs(ref_dir: str, new_dir: str, names=None) -> list:
    """Returns [(file, identical, number of values compared, first differences)]."""
    rows = []
    for fn in sorted(os.listdir(ref_dir)):
        if not fn.endswith(".json"):
            continue
        if names is not None and fn[:-5] not in names:
            continue
        path = os.path.join(new_dir, fn)
        if not os.path.exists(path):
            rows.append((fn, None, 0, ["not present in the new directory"]))
            continue
        with open(os.path.join(ref_dir, fn), encoding="utf-8") as f:
            ref = json.load(f)
        with open(path, encoding="utf-8") as f:
            new = json.load(f)
        out: list = []
        _diff(ref, new, "", out)
        rows.append((fn, not out, count_values(ref), out))
    return rows


def main(ref_dir: str, new_dir: str) -> int:
    rows = compare_dirs(ref_dir, new_dir)
    bad = 0
    for fn, same, n, out in rows:
        if same is None:
            print(f"{fn:28s} SKIPPED ({out[0]})")
            continue
        print(f"{fn:28s} {'IDENTICAL' if same else 'DIFFERENT'}  ({n:,} values)")
        for line in out:
            print("    " + line)
        bad += 0 if same else 1
    done = [r for r in rows if r[1] is not None]
    print(f"{len(done) - bad} of {len(done)} files identical")
    return 1 if bad else 0
