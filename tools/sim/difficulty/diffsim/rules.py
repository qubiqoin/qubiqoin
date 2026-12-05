"""Difficulty rules and timestamp validity rules behind one interface.

Interface of a difficulty rule:

    rule.next(ts, d, initial) -> int

`ts` and `d` are the timestamps and difficulties of the whole chain so far,
indexed by height (index 0 is the genesis block), ending with the parent of
the block whose difficulty is wanted. `initial` is the network's initial
difficulty. Every rule reads only the entries its docstring names; the full
lists are passed so that all rules share one signature.

Interface of a timestamp rule:

    tsrule.lo(ts) -> int        the smallest valid timestamp of the next block

The upper bound (a node's clock plus 300 seconds, section 8.2 rule 3) is the
same under every rule and lives in the engine.

All arithmetic is on Python integers and mirrors what a u128 implementation
must do: every rule states where it saturates. No floating point.
"""

from __future__ import annotations

from typing import List, Optional, Sequence, Tuple

from .consts import MTP_N, T, U128_MAX, WINDOW
from .oldrule import old_next_difficulty
from .refrule import ref_median_time_past


# ---------------------------------------------------------------------------
# Timestamp validity rules (specification section 8.2, rule 2)
# ---------------------------------------------------------------------------


class TsRule:
    name = ""
    label = ""

    def lo(self, ts: Sequence[int]) -> int:
        raise NotImplementedError


class MtpRule(TsRule):
    """The current rule: `timestamp > mtp`, the upper median of the last
    `min(11, len)` timestamps. Computed by the reference implementation."""

    name = "mtp"
    label = "timestamp > median of last 11 (current)"

    def lo(self, ts):
        return ref_median_time_past(ts) + 1


class NonDecreasingRule(TsRule):
    """The current rule and, in addition, `timestamp >= parent.timestamp`."""

    name = "nondec"
    label = "current, and timestamp >= parent's"

    def lo(self, ts):
        m = ref_median_time_past(ts) + 1
        p = ts[-1]
        return m if m > p else p


class StrictRule(TsRule):
    """`timestamp > parent.timestamp` in place of the median rule (it implies it)."""

    name = "strict"
    label = "timestamp > parent's (replaces the median)"

    def lo(self, ts):
        return ts[-1] + 1


class BackRule(TsRule):
    """The current rule and, in addition, `timestamp >= parent.timestamp - B`."""

    def __init__(self, bound: int):
        self.bound = bound
        self.name = f"back{bound}"
        self.label = f"current, and timestamp >= parent's - {bound}"

    def lo(self, ts):
        m = ref_median_time_past(ts) + 1
        p = ts[-1] - self.bound
        return m if m > p else p


def make_tsrule(name: str) -> TsRule:
    if name == "mtp":
        return MtpRule()
    if name == "nondec":
        return NonDecreasingRule()
    if name == "strict":
        return StrictRule()
    if name.startswith("back"):
        return BackRule(int(name[4:]))
    raise KeyError(f"unknown timestamp rule {name!r}")


# ---------------------------------------------------------------------------
# Difficulty rules (specification section 8.4)
# ---------------------------------------------------------------------------


class Rule:
    name = ""
    label = ""
    family = ""

    def next(self, ts: List[int], d: List[int], initial: int) -> int:
        raise NotImplementedError


class Current(Rule):
    """Section 8.4 before decision 0004, the research's baseline, computed by
    the archived function `oldrule.old_next_difficulty`.

    Reads the last 91 entries (the store hands the core exactly these)."""

    name = "current"
    label = "current rule (LWMA-1, clamp 360 s, floor n*n*T/20)"
    family = "lwma"

    def next(self, ts, d, initial):
        return old_next_difficulty(list(zip(ts[-(WINDOW + 1) :], d[-(WINDOW + 1) :])), initial)


class Lwma(Rule):
    """The LWMA family, parametrised. With the default arguments it is the
    current rule (tests/test_rules.py checks that against oldrule.py on random
    histories).

    With `len` history entries: if `len < min_history` the result is
    `initial`. Otherwise `n = min(len - 1, 90)` and the last `n + 1` entries
    are numbered `0..n`.

    - `clamp`: upper bound of a solve time in seconds; `None` removes it.
    - `min_solve`: virtual timestamps are `t_i = max(t_i, t_{i-1} + min_solve)`;
      1 is "strictly increasing", the current rule.
    - `signed`: `(lo, hi)`; when given, solve times are the raw differences
      `t_i - t_{i-1}` clamped to `[lo, hi]` (`None` is no bound) and the
      timestamps are not made increasing. This is the handling of the older
      published LWMA versions.
    - `floor`: `(a, b)`; `weighted >= n*n*T*a/b`. `(1, 20)` is the current rule.
    - `step`: `(num, den)`; `next <= parent.difficulty * num / den`.
    - `pad`: the window always has 90 solve times. Entries before block 1,
      the genesis block included, are replaced by virtual blocks spaced
      exactly `T` apart that end `T` before block 1, with difficulty
      `initial`. With only the genesis block in the history the result is
      `initial`. `min_history` is ignored.

    `weighted = max(sum(solve_i * i), floor, 1)`, `sum_d` = sum of the
    difficulties of entries `1..n` saturating at `2^128 - 1`,
    `next = max(1, sat(sat(sum_d * T) * (n + 1)) / (2 * weighted))`.
    """

    family = "lwma"

    def __init__(
        self,
        name: str,
        label: str,
        *,
        clamp: Optional[int] = 6 * T,
        min_solve: int = 1,
        signed: Optional[Tuple[Optional[int], Optional[int]]] = None,
        floor: Tuple[int, int] = (1, 20),
        step: Optional[Tuple[int, int]] = None,
        pad: bool = False,
        min_history: int = 7,
        window: int = WINDOW,
    ):
        self.name = name
        self.label = label
        self.clamp = clamp
        self.min_solve = min_solve
        self.signed = signed
        self.floor = floor
        self.step = step
        self.pad = pad
        self.min_history = min_history
        self.window = window

    def next(self, ts, d, initial):
        ln = len(ts)
        w = self.window
        if self.pad:
            if ln < 2:
                return initial
            start = ln - (w + 1)
            if start < 1:
                start = 1
            hts = ts[start:]
            hd = d[start:]
            missing = w + 1 - len(hts)
            if missing > 0:
                first = hts[0]
                hts = [first - k * T for k in range(missing, 0, -1)] + hts
                hd = [initial] * missing + hd
            n = w
        else:
            if ln < self.min_history:
                return initial
            n = ln - 1
            if n > w:
                n = w
            hts = ts[ln - n - 1 :]
            hd = d[ln - n - 1 :]
        weighted = 0
        if self.signed is None:
            prev = hts[0]
            ms = self.min_solve
            c = self.clamp
            if c is None:
                for i in range(1, n + 1):
                    t = hts[i]
                    nx = prev + ms
                    if t < nx:
                        t = nx
                    weighted += (t - prev) * i
                    prev = t
            else:
                for i in range(1, n + 1):
                    t = hts[i]
                    nx = prev + ms
                    if t < nx:
                        t = nx
                    s = t - prev
                    if s > c:
                        s = c
                    weighted += s * i
                    prev = t
        else:
            lo, hi = self.signed
            prev = hts[0]
            for i in range(1, n + 1):
                t = hts[i]
                s = t - prev
                if lo is not None and s < lo:
                    s = lo
                if hi is not None and s > hi:
                    s = hi
                weighted += s * i
                prev = t
        sum_d = sum(hd[1:])
        if sum_d > U128_MAX:
            sum_d = U128_MAX
        a, b = self.floor
        fl = n * n * T * a // b
        if weighted < fl:
            weighted = fl
        if weighted < 1:
            weighted = 1
        num = sum_d * T
        if num > U128_MAX:
            num = U128_MAX
        num *= n + 1
        if num > U128_MAX:
            num = U128_MAX
        nxt = num // (2 * weighted)
        if self.step is not None:
            sn, sd = self.step
            cap = hd[-1] * sn // sd
            if nxt > cap:
                nxt = cap
        return nxt if nxt > 1 else 1


# 2^x for x in [0, 1) in 16-bit fixed point: the cubic of aserti3-2d (the rule
# Bitcoin Cash activated in November 2020). `frac` is x * 65536.
ASERT_RADIX_BITS = 16
ASERT_RADIX = 1 << ASERT_RADIX_BITS


def asert_factor(frac: int) -> int:
    """65536 * 2^(frac / 65536), approximated; 65536 <= result <= 131071."""
    return ASERT_RADIX + (
        (195_766_423_245_049 * frac + 971_821_376 * frac * frac + 5_127 * frac * frac * frac + (1 << 47)) >> 48
    )


def asert_scale(anchor: int, numerator: int, tau: int) -> int:
    """`anchor * 2^(numerator / tau)` in integers, in [1, 2^128 - 1].

    exponent = floor(numerator * 65536 / tau)      (floor, also when negative)
    shifts   = floor(exponent / 65536)
    frac     = exponent - shifts * 65536           (0 <= frac <= 65535)
    value    = anchor * asert_factor(frac)         (exact; below 2^145)
    result   = value * 2^(shifts - 16), rounded down, then limited to [1, 2^128 - 1]
    """
    exponent = (numerator * ASERT_RADIX) // tau
    shifts = exponent >> ASERT_RADIX_BITS
    frac = exponent - (shifts << ASERT_RADIX_BITS)
    value = anchor * asert_factor(frac)
    s = shifts - ASERT_RADIX_BITS
    if s >= 0:
        if s > 160:
            value = U128_MAX if value else 0
        else:
            value <<= s
    else:
        if -s > 160:
            value = 0
        else:
            value >>= -s
    if value > U128_MAX:
        value = U128_MAX
    return value if value > 1 else 1


class AsertGenesis(Rule):
    """Absolute ASERT anchored at the genesis block.

    With parent height `h` and parent timestamp `t_h`, genesis timestamp `t_0`:

        next = initial * 2^((h*T - (t_h - t_0)) / tau)

    by `asert_scale`. Reads the parent only, plus two network constants (the
    initial difficulty and the genesis timestamp). Block 1 has `initial`.
    """

    family = "asert"

    def __init__(self, tau: int):
        self.tau = tau
        self.name = f"asert-g-{tau}"
        self.label = f"ASERT, anchored at genesis, half-life {tau} s"

    def next(self, ts, d, initial):
        h = len(ts) - 1
        return asert_scale(initial, h * T - (ts[-1] - ts[0]), self.tau)


class AsertBlock1(Rule):
    """Absolute ASERT anchored at block 1.

    Blocks 1 and 2 have `initial`. For a parent at height `h >= 1` with
    timestamp `t_h`, and `t_1` the timestamp of the block at height 1:

        next = initial * 2^(((h - 1)*T - (t_h - t_1)) / tau)

    by `asert_scale`. Reads the parent and the timestamp of block 1; the
    genesis timestamp is not used.
    """

    family = "asert"

    def __init__(self, tau: int):
        self.tau = tau
        self.name = f"asert-b1-{tau}"
        self.label = f"ASERT, anchored at block 1, half-life {tau} s"

    def next(self, ts, d, initial):
        h = len(ts) - 1
        if h < 1:
            return initial
        return asert_scale(initial, (h - 1) * T - (ts[-1] - ts[1]), self.tau)


class Wtema(Rule):
    """Relative EMA in its rational form (WTEMA).

    Blocks 1 and 2 have `initial`. For a parent at height `h >= 2` with
    difficulty `D`, and `s = t_h - t_{h-1}` (limited to `cap` from above when
    a cap is given):

        den  = max((N - 1)*T + s, T)
        next = ceil(D * N * T / den), limited to [1, 2^128 - 1]

    The product is exact (it needs up to 141 bits). Reads the parent and the
    grandparent's timestamp.
    """

    family = "ema"

    def __init__(self, n: int, cap: Optional[int] = None):
        self.n = n
        self.cap = cap
        self.name = f"wtema-{n}" + (f"-cap{cap}" if cap is not None else "")
        self.label = f"WTEMA, N = {n}" + (f", solve time at most {cap} s" if cap is not None else "")

    def next(self, ts, d, initial):
        h = len(ts) - 1
        if h < 2:
            return initial
        s = ts[-1] - ts[-2]
        if self.cap is not None and s > self.cap:
            s = self.cap
        den = (self.n - 1) * T + s
        if den < T:
            den = T
        num = d[-1] * self.n * T
        nxt = (num + den - 1) // den
        if nxt > U128_MAX:
            nxt = U128_MAX
        return nxt if nxt > 1 else 1


def _lwma_rules() -> List[Rule]:
    out: List[Rule] = []
    for c in (600, 1800, 3600):
        out.append(Lwma(f"lwma-c{c}", f"LWMA, clamp {c} s", clamp=c))
    out.append(Lwma("lwma-cnone", "LWMA, no upper clamp", clamp=None))
    for ms in (15, 30):
        out.append(Lwma(f"lwma-cnone-ms{ms}", f"LWMA, no clamp, solve time at least {ms} s", clamp=None, min_solve=ms))
    out.append(Lwma("lwma-c3600-ms30", "LWMA, clamp 3600 s, solve time at least 30 s", clamp=3600, min_solve=30))
    out.append(Lwma("lwma-cnone-f8", "LWMA, no clamp, floor n*n*T/8", clamp=None, floor=(1, 8)))
    out.append(Lwma("lwma-cnone-f4", "LWMA, no clamp, floor n*n*T/4", clamp=None, floor=(1, 4)))
    out.append(Lwma("lwma-cnone-s1.5", "LWMA, no clamp, at most 1.5 times the parent", clamp=None, step=(3, 2)))
    out.append(Lwma("lwma-cnone-s2", "LWMA, no clamp, at most 2 times the parent", clamp=None, step=(2, 1)))
    out.append(Lwma("lwma-cnone-s3", "LWMA, no clamp, at most 3 times the parent", clamp=None, step=(3, 1)))
    out.append(Lwma("lwma-c360-pad", "LWMA, clamp 360 s, padded window", pad=True))
    out.append(Lwma("lwma-c3600-pad", "LWMA, clamp 3600 s, padded window", clamp=3600, pad=True))
    out.append(Lwma("lwma-cnone-pad", "LWMA, no clamp, padded window", clamp=None, pad=True))
    out.append(Lwma("lwma-cnone-f4-pad", "LWMA, no clamp, floor n*n*T/4, padded window", clamp=None, floor=(1, 4), pad=True))
    out.append(Lwma("lwma1-guess90", "LWMA-1 as published: initial difficulty for the first 90 blocks", min_history=WINDOW + 1))
    out.append(Lwma("lwma-signed-pm6T", "LWMA, signed solve times clamped to +-360 s", signed=(-6 * T, 6 * T)))
    out.append(Lwma("lwma-signed", "LWMA, signed solve times, no clamp", signed=(None, None)))
    return out


def all_rules() -> List[Rule]:
    out: List[Rule] = [Current()]
    out.extend(_lwma_rules())
    for tau in (900, 1800, 3600, 7200):
        out.append(AsertGenesis(tau))
    for tau in (900, 1800, 2700, 3600, 7200):
        out.append(AsertBlock1(tau))
    for n in (30, 45, 60, 90, 120):
        out.append(Wtema(n))
    out.append(Wtema(60, cap=3600))
    return out


_RULES = None


def make_rule(name: str) -> Rule:
    global _RULES
    if _RULES is None:
        _RULES = {r.name: r for r in all_rules()}
    if name in _RULES:
        return _RULES[name]
    if name.startswith("asert-g-"):
        return AsertGenesis(int(name[8:]))
    if name.startswith("asert-b1-"):
        return AsertBlock1(int(name[9:]))
    if name.startswith("wtema-"):
        parts = name.split("-")
        cap = int(parts[2][3:]) if len(parts) > 2 else None
        return Wtema(int(parts[1]), cap)
    raise KeyError(f"unknown difficulty rule {name!r}")


def parse_candidate(cand: str):
    """`"rule|tsrule"` -> (Rule, TsRule). The timestamp rule defaults to `mtp`."""
    if "|" in cand:
        r, t = cand.split("|", 1)
    else:
        r, t = cand, "mtp"
    return make_rule(r), make_tsrule(t)


def mtp(ts: Sequence[int]) -> int:
    """Median time past of the next block's history (reference implementation)."""
    return ref_median_time_past(ts)


__all__ = [
    "Rule",
    "TsRule",
    "Current",
    "Lwma",
    "AsertGenesis",
    "AsertBlock1",
    "Wtema",
    "asert_factor",
    "asert_scale",
    "all_rules",
    "make_rule",
    "make_tsrule",
    "parse_candidate",
    "mtp",
    "MTP_N",
]
