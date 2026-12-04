"""Exact integer port of upstream `crates/krypton-core/src/difficulty.rs` (LWMA-1)
and of `median_time_past` (`consensus.rs:87-92`)."""

from __future__ import annotations

from .params import LWMA_WINDOW, MEDIAN_TIME_WINDOW, MIN_DIFFICULTY, TARGET_SPACING, U128_MAX


def next_difficulty(history, initial: int) -> int:
    """difficulty.rs:10-33.

    `history` holds (timestamp, difficulty) of the most recent blocks, oldest
    first, ending with the parent of the block being created.
    """
    if len(history) < 7:
        return initial
    n = min(len(history) - 1, LWMA_WINDOW)
    h = history[len(history) - n - 1:]
    t = TARGET_SPACING
    weighted = 0
    sum_d = 0
    prev_ts = h[0][0]
    for i in range(1, len(h)):
        ts, d = h[i]
        this_ts = ts if ts > prev_ts + 1 else prev_ts + 1
        solve = this_ts - prev_ts
        if solve > 6 * TARGET_SPACING:
            solve = 6 * TARGET_SPACING
        prev_ts = this_ts
        weighted += solve * i
        sum_d += d
        if sum_d > U128_MAX:          # saturating_add
            sum_d = U128_MAX
    floor = n * n * t // 20
    weighted = max(weighted, floor, 1)
    num = min(min(sum_d * t, U128_MAX) * (n + 1), U128_MAX)  # two saturating_mul
    nxt = num // (2 * weighted)
    return max(nxt, MIN_DIFFICULTY)


def median_time_past(history) -> int:
    """consensus.rs:87-92: upper median of the last min(11, len) timestamps."""
    n = min(len(history), MEDIAN_TIME_WINDOW)
    ts = sorted(x[0] for x in history[len(history) - n:])
    return ts[len(ts) // 2] if ts else 0
