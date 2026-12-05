"""Difficulty (section 8.4): a relative exponential moving average.

Written from the text of section 8.4 (decision 0004), not from the simulator
or the Rust code. Target spacing ``T = 60``, averaging constant ``N = 60``:

- blocks 1 and 2 (a history of fewer than 3 entries): the initial difficulty;
- otherwise ``next = ceil(D * 3600 / (3540 + s))`` limited to
  ``[F, 2^128 - 1]``, with ``D`` the parent's difficulty,
  ``s = parent.timestamp - grandparent.timestamp`` and
  ``F = MIN_INITIAL_DIFFICULTY`` if ``initial >= MIN_INITIAL_DIFFICULTY``, else 1.

A history with ``s < 0`` is invalid (rule 2a of section 8.2 rules it out on a
valid chain). ``next_difficulty_u128`` performs the split division of the
text in arithmetic that never exceeds 128 bits; ``next_difficulty`` uses
unbounded integers and is the definition. The tests require both to agree.
"""

from __future__ import annotations

from typing import Optional, Sequence, Tuple

from .codec import U64_MAX, U128_MAX
from .errors import SpecError
from .params import EMA_N, MIN_INITIAL_DIFFICULTY, TARGET_SPACING

MIN_DIFFICULTY = 1
MIN_HISTORY = 3
NT = EMA_N * TARGET_SPACING  # 3600
BASE = (EMA_N - 1) * TARGET_SPACING  # 3540


def difficulty_floor(initial: int) -> int:
    """Section 8.4: ``F = MIN_INITIAL_DIFFICULTY`` if ``initial >= MIN_INITIAL_DIFFICULTY``,
    otherwise 1 (by section 2: 1,000,000 on mainnet and testnet, 1 on devnet)."""
    return MIN_INITIAL_DIFFICULTY if initial >= MIN_INITIAL_DIFFICULTY else MIN_DIFFICULTY


def _inputs(history: Sequence[Tuple[int, int]], initial: int) -> Optional[Tuple[int, int]]:
    """``(D, s)``, or ``None`` for blocks 1 and 2. Raises on an invalid history."""
    if not 0 <= initial <= U128_MAX:
        raise SpecError("int-out-of-range", "initial difficulty must be u128")
    for ts, d in history:
        if not 0 <= ts <= U64_MAX:
            raise SpecError("int-out-of-range", "timestamp must be u64")
        if not 0 <= d <= U128_MAX:
            raise SpecError("int-out-of-range", "difficulty must be u128")
    if len(history) < MIN_HISTORY:
        return None
    (t_grandparent, _), (t_parent, d) = history[-2], history[-1]
    s = t_parent - t_grandparent
    if s < 0:
        raise SpecError("history-goes-back", "parent timestamp below the grandparent's")
    return d, s


def next_difficulty(history: Sequence[Tuple[int, int]], initial: int, floor: Optional[int] = None) -> int:
    """Section 8.4: the difficulty of the block that follows ``history``.

    ``history`` holds ``(timestamp, difficulty)`` of recent blocks, oldest
    first, ending with the parent; the genesis block is an entry like any
    other. ``floor`` overrides ``F`` (the research vectors use 1); ``None``
    is the rule.
    """
    inputs = _inputs(history, initial)
    if inputs is None:
        return initial
    d, s = inputs
    f = difficulty_floor(initial) if floor is None else floor
    quotient = -((-d * NT) // (BASE + s))  # exact quotient rounded up
    return max(f, min(quotient, U128_MAX))


def next_difficulty_u128(history: Sequence[Tuple[int, int]], initial: int, floor: Optional[int] = None) -> int:
    """The procedure of section 8.4 in 128-bit arithmetic: ``den = 3540 + s``,
    ``q = D / den``, ``r = D mod den``, ``tail = ceil(r * 3600 / den)``; if
    ``q > (2^128 - 1 - tail) / 3600`` the result is ``2^128 - 1``, otherwise
    ``max(F, q * 3600 + tail)``."""
    inputs = _inputs(history, initial)
    if inputs is None:
        return initial
    d, s = inputs
    f = difficulty_floor(initial) if floor is None else floor
    den = BASE + s
    assert den < 2**65
    q, r = d // den, d % den
    part = r * NT
    assert part < 2**77
    tail = part // den + (1 if part % den else 0)
    assert tail <= NT
    if q > (U128_MAX - tail) // NT:
        return U128_MAX
    return max(f, q * NT + tail)
