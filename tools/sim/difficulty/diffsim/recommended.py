"""Reference implementation of the proposed specification text.

Written from the proposed sections 8.2 and 8.4 of
docs/research/difficulty-adjustment.md (section 9 there), not from the
simulator's rule classes in `rules.py`: the two are compared on random
histories in tests/test_vectors.py, which is the "implemented twice" check
the proposal asks for. The functions here generate
docs/research/difficulty-adjustment-vectors.json.

Only unsigned integers of at most 128 bits are used in the `_u128`
variants, with explicit saturation, to show that the rules need nothing
wider. The plain variants use Python's unbounded integers and are the
definition; the tests require both to agree.
"""

from __future__ import annotations

from typing import Optional, Sequence, Tuple

U64_MAX = 2**64 - 1
U128_MAX = 2**128 - 1

TARGET_SPACING = 60  # T
MTP_WINDOW = 11

# Proposal A (recommended): relative EMA.
EMA_N = 60  # the averaging constant N
EMA_NT = EMA_N * TARGET_SPACING  # 3,600
EMA_BASE = (EMA_N - 1) * TARGET_SPACING  # 3,540

# Proposal B (alternative): absolute ASERT anchored at block 1.
ASERT_HALF_LIFE = 3_600  # tau, seconds
ASERT_RADIX = 65_536


class InvalidHistory(Exception):
    """The history breaks a rule that every valid chain satisfies."""


# ---------------------------------------------------------------------------
# Section 8.2, rules 2 and 2a
# ---------------------------------------------------------------------------


def median_time_past(timestamps: Sequence[int]) -> int:
    """Rule 2: the upper median of the last `min(11, len)` timestamps."""
    if not timestamps:
        raise InvalidHistory("empty history")
    window = sorted(timestamps[-min(MTP_WINDOW, len(timestamps)) :])
    return window[len(window) // 2]


def min_timestamp(timestamps: Sequence[int]) -> int:
    """The smallest timestamp rules 2 and 2a allow for the next block:
    `max(mtp + 1, parent.timestamp)`."""
    return max(median_time_past(timestamps) + 1, timestamps[-1])


def timestamp_valid(timestamps: Sequence[int], timestamp: int) -> bool:
    """Rules 2 and 2a (rule 3, the wall clock, is not a property of the chain)."""
    return 0 <= timestamp <= U64_MAX and timestamp >= min_timestamp(timestamps)


# ---------------------------------------------------------------------------
# Section 8.4, proposal A
# ---------------------------------------------------------------------------


def next_difficulty_ema(history: Sequence[Tuple[int, int]], initial: int) -> int:
    """Proposal A. `history` holds (timestamp, difficulty) of recent blocks,
    oldest first, ending with the parent; the genesis block is an entry like
    any other. Only the last two entries are read.

    - fewer than 3 entries: `initial` (blocks 1 and 2);
    - otherwise, with `D` the parent's difficulty and `s` the parent's
      timestamp minus its parent's timestamp (`s >= 0` on a valid chain, by
      rule 2a of section 8.2; a negative `s` is an invalid history):

          next = ceil( D * 3600 / (3540 + s) ), limited to [1, 2^128 - 1].
    """
    _check(history)
    if len(history) < 3:
        return initial
    (t_gp, _), (t_p, d) = history[-2], history[-1]
    if t_p < t_gp:
        raise InvalidHistory("timestamp below the parent's")
    den = EMA_BASE + (t_p - t_gp)
    nxt = -((-d * EMA_NT) // den)  # ceiling of an exact quotient
    return max(1, min(nxt, U128_MAX))


def next_difficulty_ema_u128(history: Sequence[Tuple[int, int]], initial: int) -> int:
    """The same in arithmetic that never exceeds 128 bits.

    `D * 3600` can need 140 bits, so the division is split:
    `D = q * den + r` with `r < den`; then
    `D * 3600 / den = q * 3600 + r * 3600 / den`, and `r * 3600 < 2^77`.
    """
    _check(history)
    if len(history) < 3:
        return initial
    (t_gp, _), (t_p, d) = history[-2], history[-1]
    if t_p < t_gp:
        raise InvalidHistory("timestamp below the parent's")
    den = EMA_BASE + (t_p - t_gp)  # below 2^65
    q, r = divmod(d, den)
    part = r * EMA_NT  # below 2^77
    assert part <= U128_MAX and den <= U128_MAX
    tail = part // den + (1 if part % den else 0)  # ceil; at most 3600
    if q > (U128_MAX - tail) // EMA_NT:  # q * 3600 + tail would pass 2^128 - 1
        return U128_MAX
    nxt = q * EMA_NT + tail
    return nxt if nxt > 1 else 1


# ---------------------------------------------------------------------------
# Section 8.4, proposal B
# ---------------------------------------------------------------------------


def asert_factor(frac: int) -> int:
    """`65536 * 2^(frac / 65536)` for `0 <= frac <= 65535`, by the cubic of
    aserti3-2d; between 65,536 and 131,071. The intermediate sum is below
    2^64."""
    assert 0 <= frac < ASERT_RADIX
    return ASERT_RADIX + ((195_766_423_245_049 * frac + 971_821_376 * frac * frac + 5_127 * frac * frac * frac + (1 << 47)) >> 48)


def next_difficulty_asert(parent_height: int, parent_timestamp: int, block1_timestamp: Optional[int], initial: int) -> int:
    """Proposal B. The difficulty of the block at height `parent_height + 1`.

    - `parent_height` 0 or 1: `initial` (blocks 1 and 2);
    - otherwise, with `t_1` the timestamp of the block at height 1:

          x        = (parent_height - 1) * 60 - (parent_timestamp - t_1)      (signed)
          exponent = floor( x * 65536 / 3600 )                                (floor, also for x < 0)
          shifts   = floor( exponent / 65536 ),  frac = exponent - shifts * 65536
          next     = floor( initial * asert_factor(frac) * 2^shifts / 65536 ), limited to [1, 2^128 - 1].
    """
    if not (0 <= parent_height <= U64_MAX and 0 <= parent_timestamp <= U64_MAX and 0 <= initial <= U128_MAX):
        raise InvalidHistory("out of range")
    if parent_height < 2:
        return initial
    if block1_timestamp is None or not 0 <= block1_timestamp <= U64_MAX:
        raise InvalidHistory("timestamp of block 1 missing")
    if parent_timestamp < block1_timestamp:
        raise InvalidHistory("timestamp below that of block 1")
    x = (parent_height - 1) * TARGET_SPACING - (parent_timestamp - block1_timestamp)
    exponent = (x * ASERT_RADIX) // ASERT_HALF_LIFE
    shifts = exponent // ASERT_RADIX
    frac = exponent - shifts * ASERT_RADIX
    value = initial * asert_factor(frac)
    s = shifts - 16
    if s >= 0:
        value = value << s if s <= 128 else (U128_MAX + 1 if value else 0)
    else:
        value = value >> (-s) if -s <= 160 else 0
    return max(1, min(value, U128_MAX))


def _check(history: Sequence[Tuple[int, int]]) -> None:
    if not history:
        raise InvalidHistory("empty history")
    for ts, d in history[-2:]:
        if not 0 <= ts <= U64_MAX or not 0 <= d <= U128_MAX:
            raise InvalidHistory("out of range")


__all__ = [
    "InvalidHistory",
    "median_time_past",
    "min_timestamp",
    "timestamp_valid",
    "next_difficulty_ema",
    "next_difficulty_ema_u128",
    "next_difficulty_asert",
    "asert_factor",
    "EMA_N",
    "ASERT_HALF_LIFE",
]
