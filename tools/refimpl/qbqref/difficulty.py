"""LWMA-1 difficulty adjustment (section 8.4).

INDEPENDENCE NOTE: this module was first written as a port of the upstream
source (krypton-core ``difficulty.rs``), read-only, because the first draft
of section 8.4 did not give the integer behaviour in full. The revised
section 8.4 writes it out step by step (sum over ``i = 1..n``, saturating sum
and products, rejection of a timestamp overflow); the code was checked
against that text (tests/test_difficulty.py ``by_the_text``) and matches it.

Target spacing ``T = 60``, window ``N = 90``, minimum difficulty 1.
"""

from __future__ import annotations

from typing import Sequence, Tuple

from .codec import U64_MAX, U128_MAX
from .errors import SpecError
from .params import LWMA_WINDOW as WINDOW
from .params import TARGET_SPACING

MIN_DIFFICULTY = 1
MIN_HISTORY = 7
MAX_SOLVE_TIME = 6 * TARGET_SPACING  # 360


def next_difficulty(history: Sequence[Tuple[int, int]], initial: int) -> int:
    """Section 8.4: difficulty of the block that follows ``history``.

    ``history`` holds ``(timestamp, difficulty)`` of recent blocks, oldest
    first, ending with the parent. With fewer than 7 entries the result is
    ``initial``. Otherwise, over the last ``n + 1`` entries with
    ``n = min(len - 1, 90)``, entries indexed ``0 .. n``:

    - timestamps are made strictly increasing: ``t_i = max(t_i, t_{i-1} + 1)``;
    - ``solve_i = min(t_i - t_{i-1}, 360)`` for ``i = 1 .. n``;
    - ``weighted = max(sum(solve_i * i), n*n*T/20, 1)``;
    - ``sum_d`` = sum of ``difficulty_i`` for ``i = 1 .. n`` (entry 0 excluded),
      saturating at ``2^128 - 1`` as upstream;
    - ``next = max(1, sum_d * T * (n + 1) / (2 * weighted))`` with saturating
      128-bit multiplications as upstream.
    """
    for ts, d in history:
        if not 0 <= ts <= U64_MAX:
            raise SpecError("int-out-of-range", "timestamp must be u64")
        if not 0 <= d <= U128_MAX:
            raise SpecError("int-out-of-range", "difficulty must be u128")
    if len(history) < MIN_HISTORY:
        return initial
    n = min(len(history) - 1, WINDOW)
    h = history[len(history) - n - 1 :]
    t = TARGET_SPACING
    weighted = 0
    sum_d = 0
    prev_ts = h[0][0]
    for i in range(1, len(h)):
        ts, d = h[i]
        if prev_ts + 1 > U64_MAX:
            # Section 8.4: an implementation must reject this rather than wrap or
            # panic. The condition is "t_{i-1} + 1 does not fit in u64", which a
            # raw timestamp within n of 2^64 - 1 can reach (SPEC-QUESTIONS.md Q29).
            raise SpecError("overflow", "timestamp + 1 exceeds u64")
        this_ts = max(ts, prev_ts + 1)
        solve = min(this_ts - prev_ts, MAX_SOLVE_TIME)
        prev_ts = this_ts
        weighted += solve * i
        sum_d = min(sum_d + d, U128_MAX)
    floor = n * n * t // 20
    weighted = max(weighted, floor, 1)
    num = min(sum_d * t, U128_MAX)
    num = min(num * (n + 1), U128_MAX)
    return max(num // (2 * weighted), MIN_DIFFICULTY)
