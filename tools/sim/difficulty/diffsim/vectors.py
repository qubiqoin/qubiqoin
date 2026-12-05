"""Test vectors of the proposed rules.

    python -m diffsim vectors

writes docs/research/difficulty-adjustment-vectors.json. Every expected
value is computed by `diffsim.recommended` (the reference implementation of
the proposed specification text). The file is deterministic: the same code
gives the same bytes.

Format. Integers that can exceed 2^53 are decimal strings. For proposal A a
case is `{name, initial, history: [[timestamp, difficulty], ...], expected}`
where `history` ends with the parent and `expected` is the next difficulty,
or `"invalid"` for a history no valid chain can contain. For proposal B a
case is `{name, initial, parent_height, parent_timestamp, block1_timestamp,
expected}`. For the timestamp rule a case is `{name, timestamps,
min_valid}`: the smallest timestamp rules 2 and 2a of section 8.2 allow for
the next block. `chains` are whole chains replayed block by block.
"""

from __future__ import annotations

import json
import os
import random
from typing import List, Optional

from . import recommended as R
from .experiments import OUT_DIR

VECTORS = os.path.normpath(os.path.join(OUT_DIR, "..", "difficulty-adjustment-vectors.json"))
U64_MAX = R.U64_MAX
U128_MAX = R.U128_MAX
G = 1_796_342_400  # genesis time of the test networks


def _s(x: int) -> str:
    return str(x)


def _ema_case(name: str, history: List[List[int]], initial: int) -> dict:
    try:
        exp = R.next_difficulty_ema([(t, d) for t, d in history], initial)
        u = R.next_difficulty_ema_u128([(t, d) for t, d in history], initial)
        assert exp == u, (name, exp, u)
        expected = _s(exp)
    except R.InvalidHistory:
        expected = "invalid"
    return {"name": name, "initial": _s(initial), "history": [[_s(t), _s(d)] for t, d in history], "expected": expected}


def ema_cases() -> List[dict]:
    out = []
    add = lambda *a: out.append(_ema_case(*a))  # noqa: E731
    d0 = 6_000_000_000
    # heights 0, 1, 2
    add("block 1: only the genesis block in the history", [[G, d0]], d0)
    add("block 1: the genesis difficulty is not read", [[G, 5]], 777)
    add("block 2: genesis and block 1; a first block after a day changes nothing", [[G, d0], [G + 86_400, d0]], d0)
    add("block 2: initial difficulty 1", [[G, 1], [G + 1, 1]], 1)
    add("block 2: initial difficulty 2^128 - 1", [[G, U128_MAX], [G + 1, U128_MAX]], U128_MAX)
    add("block 3: block 2 found 60 s after block 1", [[G, d0], [G + 500, d0], [G + 560, d0]], d0)
    add("block 3: the genesis timestamp is not read", [[0, d0], [G + 500, d0], [G + 560, d0]], d0)
    add("block 3: the initial difficulty is not read", [[G, d0], [G + 500, d0], [G + 560, d0]], 1)
    # the solve time
    base = [G, d0]
    for s, label in (
        (0, "same timestamp as the parent's parent (the largest rise)"),
        (1, "1 s"),
        (30, "30 s"),
        (59, "59 s"),
        (61, "61 s"),
        (90, "90 s"),
        (120, "120 s"),
        (360, "360 s (the clamp of the old rule)"),
        (361, "361 s"),
        (3_540, "3,540 s"),
        (3_600, "one hour"),
        (3_660, "3,660 s (exactly half)"),
        (86_400, "one day"),
        (10_000_000, "116 days"),
    ):
        add(f"solve time {label}", [base, [G + 100, d0], [G + 100 + s, d0]], 1)
    # rounding up
    add("rounding: 59 * 3600 / 3540 is exactly 60", [base, [G, 59], [G, 59]], 1)
    add("rounding: 58 * 3600 / 3540 = 58.98 rounds up to 59", [base, [G, 58], [G, 58]], 1)
    add("rounding: 60 * 3600 / 3540 = 61.02 rounds up to 62", [base, [G, 60], [G, 60]], 1)
    add("rounding: difficulty 1 rises to 2 (no value is a trap)", [base, [G, 1], [G, 1]], 1)
    add("rounding: difficulty 1 stays 1 at 60 s", [base, [G, 1], [G + 60, 1]], 1)
    add("rounding: difficulty 1 stays 1 at any longer solve time", [base, [G, 1], [G + 10**6, 1]], 9)
    add("rounding: difficulty 2 at 61 s stays 2 (7200 / 3601 = 1.9994 rounds up)", [base, [G, 2], [G + 61, 2]], 1)
    add("rounding: difficulty 2 falls to 1 only from 3,660 s on", [base, [G, 2], [G + 3_660, 2]], 1)
    add("rounding: difficulty 2 at 3,659 s is still 2", [base, [G, 2], [G + 3_659, 2]], 1)
    add("rounding: 200 at 77 s stays 200", [base, [G, 200], [G + 77, 200]], 1)
    add("rounding: 200 at 79 s is 199", [base, [G, 200], [G + 79, 200]], 1)
    add("rounding: exact quotient is not raised (3601 * 3600 / 3600)", [base, [G, 3_601], [G + 60, 3_601]], 1)
    add("floor would give 0: the minimum is 1", [base, [G, 3], [G + 10**9, 3]], 1)
    # wide values
    add("2^128 - 1 at 60 s is unchanged", [base, [G, U128_MAX], [G + 60, U128_MAX]], 1)
    add("2^128 - 1 at 0 s saturates", [base, [G, U128_MAX], [G, U128_MAX]], 1)
    add("2^128 - 1 at 61 s (the product needs 140 bits)", [base, [G, U128_MAX], [G + 61, U128_MAX]], 1)
    lim = U128_MAX * 3_540 // 3_600
    add("largest difficulty that does not saturate at 0 s", [base, [G, lim], [G, lim]], 1)
    add("one above it saturates", [base, [G, lim + 1], [G, lim + 1]], 1)
    add("2^127 at 0 s", [base, [G, 2**127], [G, 2**127]], 1)
    add("2^100 + 1 at 3,541 s", [base, [G, 2**100 + 1], [G + 3_541, 2**100 + 1]], 1)
    add("largest timestamps", [base, [U64_MAX - 60, 10**18], [U64_MAX, 10**18]], 1)
    add("equal largest timestamps", [base, [U64_MAX, 10**18], [U64_MAX, 10**18]], 1)
    add("solve time 2^64 - 1 (the denominator needs 65 bits)", [base, [0, U128_MAX], [U64_MAX, U128_MAX]], 1)
    add("solve time 2^64 - 1, small difficulty", [base, [0, 10**9], [U64_MAX, 10**9]], 1)
    # only the last two entries are read
    rng = random.Random(20261204)
    junk = [[rng.randrange(U64_MAX), rng.getrandbits(128)] for _ in range(89)]
    add("91 entries: only the last two are read", junk + [[G, 123_456_789], [G + 45, 987_654_321]], 5)
    add("the same last two entries alone (plus one)", [[0, 0], [G, 123_456_789], [G + 45, 987_654_321]], 5)
    # invalid
    add("parent's timestamp below its parent's: not a valid chain (rule 2a of 8.2)", [base, [G + 100, d0], [G + 99, d0]], 1)
    # random
    for i in range(40):
        d = rng.choice([rng.randrange(1, 10**4), rng.randrange(1, 10**12), rng.getrandbits(100), rng.getrandbits(128)])
        s = rng.choice([0, rng.randrange(0, 200), rng.randrange(0, 5_000), rng.randrange(0, 10**7)])
        t = rng.randrange(10**9, 2 * 10**9)
        add(f"random {i + 1}", [[t - 7, 1], [t, rng.getrandbits(64)], [t + s, d]], rng.randrange(1, 10**9))
    return out


def _chain(name: str, initial: int, genesis_ts: int, stamps: List[int]) -> dict:
    """A whole chain: the difficulty of every block from the timestamps."""
    hist = [(genesis_ts, initial)]
    ds = []
    for t in stamps:
        assert R.timestamp_valid([x for x, _ in hist], t), (name, t)
        d = R.next_difficulty_ema(hist, initial)
        assert d == R.next_difficulty_ema_u128(hist, initial)
        hist.append((t, d))
        ds.append(d)
    return {
        "name": name,
        "initial": _s(initial),
        "genesis_timestamp": _s(genesis_ts),
        "timestamps": [_s(t) for t in stamps],
        "difficulties": [_s(d) for d in ds],
        "next": _s(R.next_difficulty_ema(hist, initial)),
    }


def ema_chains() -> List[dict]:
    out = []
    # every block carries the lowest valid timestamp (the attack of finding QBQ-C-2), devnet initial difficulty
    ts, stamps = [G], []
    for _ in range(40):
        t = R.min_timestamp(ts)
        ts.append(t)
        stamps.append(t)
    out.append(_chain("40 blocks, each with the lowest valid timestamp, initial 200", 200, G, stamps))
    out.append(_chain("40 blocks exactly 60 s apart", 20_000_000, G, [G + 60 * (i + 1) for i in range(40)]))
    # initial difficulty a thousand times too high for the hashrate: blocks at their expected times
    hist, stamps, t, init = [(G, 6_000_000_000)], [], G, 6_000_000_000
    for _ in range(60):
        d = R.next_difficulty_ema(hist, init)
        t += max(1, d // 100_000)  # 100,000 hashes per second
        hist.append((t, d))
        stamps.append(t)
    out.append(_chain("a hashrate of 100,000 on an initial difficulty of 6,000,000,000: 60 blocks at their expected times", init, G, stamps))
    rng = random.Random(8_4)
    t, stamps = G, []
    for _ in range(120):
        t += rng.choice([0, 0, 1, 7, 30, 60, 60, 61, 95, 180, 600, 4_000])
        stamps.append(max(t, G + 1))
    out.append(_chain("120 blocks with irregular spacing, initial 6,000,000,000", 6_000_000_000, G, stamps))
    return out


def ts_cases() -> List[dict]:
    out = []

    def add(name: str, ts: List[int], probes: Optional[List[int]] = None):
        lo = R.min_timestamp(ts)
        case = {"name": name, "timestamps": [_s(t) for t in ts], "min_valid": _s(lo)}
        case["checks"] = [{"timestamp": _s(p), "valid": R.timestamp_valid(ts, p)} for p in (probes or [lo - 1, lo, lo + 1])]
        out.append(case)

    add("genesis only: above the genesis timestamp", [G])
    add("regular chain: the parent's timestamp is the bound", [G + 60 * i for i in range(12)])
    add("two blocks: the median is the later one", [G, G + 60])
    add("short history: the median of four is the third, so three equal timestamps need one more second", [G, G + 5, G + 5, G + 5])
    add("five blocks share a timestamp: a sixth may too", [G + i for i in range(6)] + [G + 9] * 5)
    add("six blocks share a timestamp: the seventh needs one more second (the median rule)", [G + i for i in range(5)] + [G + 9] * 6)
    add("eleven equal timestamps", [G + 9] * 11)
    add("a parent stamped 300 s ahead: the next block may repeat its timestamp, not go below", [G + 60 * i for i in range(11)] + [G + 660 + 300], [G + 660, G + 959, G + 960, G + 961])
    add("largest timestamp", [U64_MAX - 5] * 3 + [U64_MAX], [U64_MAX - 1, U64_MAX])
    return out


def asert_cases() -> List[dict]:
    out = []
    d0 = 6_000_000_000
    t1 = G + 777

    def add(name: str, h: int, tp: int, t_one: Optional[int], initial: int):
        try:
            expected = _s(R.next_difficulty_asert(h, tp, t_one, initial))
        except R.InvalidHistory:
            expected = "invalid"
        out.append(
            {
                "name": name,
                "initial": _s(initial),
                "parent_height": _s(h),
                "parent_timestamp": _s(tp),
                "block1_timestamp": None if t_one is None else _s(t_one),
                "expected": expected,
            }
        )

    add("block 1", 0, G, None, d0)
    add("block 2: the first block's own time is not counted", 1, t1, t1, d0)
    add("block 3: block 2 found 60 s after block 1", 2, t1 + 60, t1, d0)
    add("block 3: 0 s (exponent 1,092 of 65,536)", 2, t1, t1, d0)
    add("block 3: 61 s (exponent -19: floor, not truncation)", 2, t1 + 61, t1, d0)
    add("block 3: 59 s (exponent 18)", 2, t1 + 59, t1, d0)
    add("block 3: 3,660 s (one half-life behind: halves)", 2, t1 + 3_660, t1, d0)
    add("block 3: one day", 2, t1 + 86_400, t1, d0)
    add("on schedule at height 1,000,000", 1_000_000, t1 + 60 * 999_999, t1, d0)
    add("one half-life ahead of schedule (doubles)", 1_000, t1 + 60 * 999 - 3_600, t1, d0)
    add("ten half-lives ahead", 1_000, t1 + 60 * 999 - 36_000, t1, d0)
    add("one half-life behind", 1_000, t1 + 60 * 999 + 3_600, t1, d0)
    add("half a half-life ahead (frac 32,768)", 1_000, t1 + 60 * 999 - 1_800, t1, d0)
    add("largest frac (one second short of a half-life behind)", 1_000, t1 + 60 * 999 + 3_599, t1, d0)
    add("40 half-lives behind: the minimum is 1", 1_000, t1 + 60 * 999 + 40 * 3_600, t1, d0)
    add("33 half-lives behind: 6,000,000,000 / 2^33 rounds down to 0, so 1", 1_000, t1 + 60 * 999 + 33 * 3_600, t1, d0)
    add("32 half-lives behind: 1", 1_000, t1 + 60 * 999 + 32 * 3_600, t1, d0)
    add("96 half-lives ahead: saturates at 2^128 - 1", 10_000, t1 + 60 * 9_999 - 96 * 3_600, t1, d0)
    add("95 half-lives ahead", 10_000, t1 + 60 * 9_999 - 95 * 3_600, t1, d0)
    add("initial 2^128 - 1 on schedule", 500, t1 + 60 * 499, t1, U128_MAX)
    add("initial 2^128 - 1, one second ahead: saturates", 500, t1 + 60 * 499 - 1, t1, U128_MAX)
    add("initial 2^128 - 1, one second behind (the product needs 145 bits)", 500, t1 + 60 * 499 + 1, t1, U128_MAX)
    add("initial 1, behind: 1", 500, t1 + 60 * 499 + 7, t1, 1)
    add("initial 1, one half-life ahead: 2", 500, t1 + 60 * 499 - 3_600, t1, 1)
    add("largest height and timestamps", U64_MAX, U64_MAX, 0, d0)
    add("largest height, block 1 and parent at the same second", U64_MAX, U64_MAX, U64_MAX, d0)
    add("parent's timestamp below block 1's: not a valid chain", 5, t1 - 1, t1, d0)
    rng = random.Random(20261205)
    for i in range(30):
        h = rng.randrange(2, 10**7)
        drift = rng.choice([rng.randrange(-20_000, 20_000), rng.randrange(-400_000, 400_000)])
        tp = max(t1, t1 + 60 * (h - 1) + drift)
        add(f"random {i + 1}", h, tp, t1, rng.choice([200, 20_000_000, d0, rng.getrandbits(90)]))
    return out


def build() -> dict:
    return {
        "about": "Test vectors of the difficulty rules proposed in docs/research/difficulty-adjustment.md, section 9. Generated by `python -m diffsim vectors` (tools/sim/difficulty) from diffsim/recommended.py. Not consensus until the owner decides.",
        "constants": {"target_spacing": R.TARGET_SPACING, "median_window": R.MTP_WINDOW, "max_future_drift": 300},
        "timestamp_rule": {
            "text": "timestamp > median of the last min(11, len) timestamps (upper median) AND timestamp >= parent.timestamp",
            "cases": ts_cases(),
        },
        "proposal_a_ema": {
            "text": "fewer than 3 history entries: initial; else ceil(D * 3600 / (3540 + s)) limited to [1, 2^128 - 1], D = parent difficulty, s = parent timestamp - grandparent timestamp",
            "N": R.EMA_N,
            "cases": ema_cases(),
            "chains": ema_chains(),
        },
        "proposal_b_asert": {
            "text": "parent height below 2: initial; else initial * 2^(((h - 1) * 60 - (t_h - t_1)) / 3600) in the integer arithmetic of section 9.3",
            "half_life": R.ASERT_HALF_LIFE,
            "cases": asert_cases(),
        },
    }


def main(out: Optional[str] = None) -> int:
    path = out or VECTORS
    doc = build()
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(doc, fh, indent=1)
        fh.write("\n")
    n = len(doc["proposal_a_ema"]["cases"]) + len(doc["proposal_a_ema"]["chains"]) + len(doc["proposal_b_asert"]["cases"]) + len(doc["timestamp_rule"]["cases"])
    print(f"{n} vectors -> {path}")
    return 0


__all__ = ["build", "main", "VECTORS"]
