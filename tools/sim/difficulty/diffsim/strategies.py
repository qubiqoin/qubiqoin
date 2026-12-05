"""Timestamp strategies of a miner.

A strategy is a callable `f(lo, hi, clock, sim) -> int`:

- `lo` is the smallest timestamp the validity rule allows for this block;
- `hi` is the largest timestamp every honest node accepts now (the true
  time plus 300 seconds);
- `clock` is the miner's own clock (the true time plus the miner's offset);
- `sim` is the running simulation (`sim.ts`, `sim.d`, `sim.dn` the difficulty
  of the block being stamped, `sim.i` the index of this block in the run,
  `sim.rng`, `sim.rule`, `sim.initial`).

The engine limits whatever is returned to `[lo, hi]`, so no strategy can
produce an invalid block. Strategies are built from text specifications by
`make_strategy`, so that experiment cells stay plain data.
"""

from __future__ import annotations

from typing import Callable

from .consts import T

Strategy = Callable[[int, int, int, object], int]


def true_time(lo, hi, clock, sim):
    """The honest miner: its own clock."""
    return clock


def lowest(lo, hi, clock, sim):
    """The lowest valid timestamp: "median of the last eleven plus one" under
    the current rule, the parent's timestamp (or that plus one) under the
    stricter rules."""
    return lo


def parent_plus_one(lo, hi, clock, sim):
    return sim.ts[-1] + 1


def latest(lo, hi, clock, sim):
    """As far in the future as the rules allow."""
    return hi


def alternating(lo, hi, clock, sim):
    return hi if sim.i % 2 == 0 else lo


def uniform(lo, hi, clock, sim):
    return lo + sim.rng.randrange(hi - lo + 1) if hi >= lo else lo


def _kind(name: str) -> Strategy:
    return {"lo": lowest, "hi": latest, "true": true_time, "p1": parent_plus_one}[name]


class Offset:
    """The clock plus a fixed offset."""

    def __init__(self, a: int):
        self.a = a

    def __call__(self, lo, hi, clock, sim):
        return clock + self.a


class Every:
    """Kind `a` on every k-th block, kind `b` otherwise."""

    def __init__(self, k: int, a: str, b: str):
        self.k, self.a, self.b = k, _kind(a), _kind(b)

    def __call__(self, lo, hi, clock, sim):
        return (self.a if sim.i % self.k == 0 else self.b)(lo, hi, clock, sim)


class Blocks:
    """`a` blocks of kind `ka`, then `b` blocks of kind `kb`, repeated."""

    def __init__(self, a: int, ka: str, b: int, kb: str):
        self.a, self.b, self.ka, self.kb = a, b, _kind(ka), _kind(kb)

    def __call__(self, lo, hi, clock, sim):
        return (self.ka if sim.i % (self.a + self.b) < self.a else self.kb)(lo, hi, clock, sim)


class Hold:
    """Hold the timestamps back for `k` blocks (lowest valid), release once
    (`rel`: the latest or the true time), then `g` blocks of kind `rest`."""

    def __init__(self, k: int, g: int, rel: str, rest: str = "true"):
        self.k, self.g, self.rel, self.rest = k, g, _kind(rel), _kind(rest)

    def __call__(self, lo, hi, clock, sim):
        j = sim.i % (self.k + 1 + self.g)
        if j < self.k:
            return lo
        if j == self.k:
            return self.rel(lo, hi, clock, sim)
        return self.rest(lo, hi, clock, sim)


class Smooth:
    """Report a constant spacing: the parent's timestamp plus `s`."""

    def __init__(self, s: int):
        self.s = s

    def __call__(self, lo, hi, clock, sim):
        return sim.ts[-1] + self.s


class Saw:
    """The clock plus an offset that runs linearly from `a0` to `a1` over `p`
    blocks and then jumps back."""

    def __init__(self, p: int, a0: int, a1: int):
        self.p, self.a0, self.a1 = p, a0, a1

    def __call__(self, lo, hi, clock, sim):
        j = sim.i % self.p
        return clock + self.a0 + (self.a1 - self.a0) * j // max(1, self.p - 1)


class Greedy:
    """One step ahead: of the lowest, the true, the latest timestamp and the
    parent's plus 60, the one that makes the next difficulty lowest (`sign =
    1`) or highest (`sign = -1`)."""

    def __init__(self, sign: int = 1):
        self.sign = sign

    def __call__(self, lo, hi, clock, sim):
        best_t, best_v = lo, None
        ts, d = sim.ts, sim.d
        seen = set()
        for cand in (lo, clock, hi, ts[-1] + T):
            if cand < lo:
                cand = lo
            if cand > hi and hi >= lo:
                cand = hi
            if cand in seen:
                continue
            seen.add(cand)
            ts.append(cand)
            d.append(sim.dn)
            v = sim.rule.next(ts, d, sim.initial) * self.sign
            ts.pop()
            d.pop()
            if best_v is None or v < best_v:
                best_t, best_v = cand, v
        return best_t


class Lookahead:
    """Two steps ahead under the expectation model: for each first stamp of
    {lowest, true, latest} and each second stamp of the same set (the second
    block assumed to take its expected time at hashrate `sim.rate`), the
    first stamp of the pair that minimises the expected time of blocks two
    and three."""

    def __call__(self, lo, hi, clock, sim):
        ts, d = sim.ts, sim.d
        rule, initial, tsr = sim.rule, sim.initial, sim.tsrule
        rate = getattr(sim, "rate", None) or 1.0
        best_t, best_v = lo, None
        for c1 in {lo, min(max(clock, lo), max(hi, lo)), max(hi, lo)}:
            ts.append(c1)
            d.append(sim.dn)
            d2 = rule.next(ts, d, initial)
            dt2 = d2 / rate
            lo2 = tsr.lo(ts)
            now2 = sim.now + dt2
            v_best2 = None
            for c2 in {lo2, max(int(now2), lo2), max(int(now2) + 300, lo2)}:
                ts.append(c2)
                d.append(d2)
                d3 = rule.next(ts, d, initial)
                ts.pop()
                d.pop()
                if v_best2 is None or d3 < v_best2:
                    v_best2 = d3
            ts.pop()
            d.pop()
            v = d2 + v_best2
            if best_v is None or v < best_v:
                best_t, best_v = c1, v
        return best_t


class Ladder:
    """Lowest valid timestamps for the first `j` blocks, then a constant
    spacing of 60 seconds (which holds the difficulty where it is)."""

    def __init__(self, j: int):
        self.j = j

    def __call__(self, lo, hi, clock, sim):
        return lo if sim.i < self.j else sim.ts[-1] + T


def make_strategy(spec: str) -> Strategy:
    """Build a strategy from its text specification.

    true | lowest | parent+1 | latest | alt | random | greedy | greedy-up | look2
    offset:A | every:K:a:b | blocks:A:ka:B:kb | hold:K:G:rel[:rest] | smooth:S
    saw:P:A0:A1 | ladder:J            (kinds: lo, hi, true, p1)
    """
    simple = {
        "true": true_time,
        "lowest": lowest,
        "parent+1": parent_plus_one,
        "latest": latest,
        "alt": alternating,
        "random": uniform,
    }
    if spec in simple:
        return simple[spec]
    if spec == "greedy":
        return Greedy(1)
    if spec == "greedy-up":
        return Greedy(-1)
    if spec == "look2":
        return Lookahead()
    p = spec.split(":")
    if p[0] == "offset":
        return Offset(int(p[1]))
    if p[0] == "every":
        return Every(int(p[1]), p[2], p[3])
    if p[0] == "blocks":
        return Blocks(int(p[1]), p[2], int(p[3]), p[4])
    if p[0] == "hold":
        return Hold(int(p[1]), int(p[2]), p[3], p[4] if len(p) > 4 else "true")
    if p[0] == "smooth":
        return Smooth(int(p[1]))
    if p[0] == "saw":
        return Saw(int(p[1]), int(p[2]), int(p[3]))
    if p[0] == "ladder":
        return Ladder(int(p[1]))
    raise KeyError(f"unknown strategy {spec!r}")


def auditor_53() -> list:
    """The 53 strategies of `timestamps_cannot_talk_the_difficulty_down`
    (crates/qubiqoin-core/tests/audit_structures.rs), in its order, as
    (name, specification)."""
    out = [
        ("honest", "true"),
        ("always the latest", "latest"),
        ("always the earliest", "lowest"),
        ("alternating", "alt"),
        ("random", "random"),
    ]
    for k in (2, 3, 5, 6, 7, 11, 12, 45, 89, 90, 91, 180):
        out.append((f"honest, the latest every {k} blocks", f"every:{k}:hi:true"))
        out.append((f"the latest every {k} blocks, else the earliest", f"every:{k}:hi:lo"))
        out.append((f"the earliest every {k} blocks, else the latest", f"every:{k}:lo:hi"))
        out.append((f"{k} latest then {k} earliest", f"blocks:{k}:hi:{k}:lo"))
    return out


def search_family() -> list:
    """The fixed part of the lowering search of experiment `lower`: the
    auditor's 53 strategies and the parametric families added here."""
    specs = [s for _, s in auditor_53()]
    specs += ["parent+1", "greedy", "greedy-up", "look2"]
    specs += [f"offset:{a}" for a in (-3600, -600, -300, -60, 60, 150, 299)]
    specs += [f"smooth:{s}" for s in (30, 45, 55, 58, 59, 60, 61, 62, 65, 75, 90, 120)]
    for k in (1, 2, 3, 5, 8, 12, 20, 45, 80, 89, 90, 91, 180, 400):
        for g in (0, 1, 10, 45, 90):
            for rel in ("hi", "true"):
                specs.append(f"hold:{k}:{g}:{rel}")
        specs.append(f"hold:{k}:90:hi:hi")
        specs.append(f"hold:{k}:10:hi:hi")
    for a, b in ((1, 5), (1, 10), (1, 44), (1, 89), (2, 88), (5, 85), (10, 80), (30, 60), (45, 45), (60, 30), (85, 5), (89, 1), (10, 170), (170, 10), (300, 60), (60, 300)):
        specs.append(f"blocks:{a}:hi:{b}:lo")
        specs.append(f"blocks:{a}:hi:{b}:true")
        specs.append(f"blocks:{a}:lo:{b}:true")
    for p in (6, 12, 30, 90, 91, 180, 360):
        for a0, a1 in ((-600, 300), (-3600, 300), (-7200, 300), (300, -600), (300, -3600), (-43200, 300), (0, 300), (-300, 0)):
            specs.append(f"saw:{p}:{a0}:{a1}")
    # ramps whose reported solve time stays just under a clamp of c seconds
    for c in (360, 600, 1800, 3600):
        for p in (12, 27, 36, 60, 90):
            specs.append(f"saw:{p}:{285 - (c - 64) * (p - 1)}:285")
    seen, out = set(), []
    for s in specs:
        if s not in seen:
            seen.add(s)
            out.append(s)
    return out


__all__ = [
    "make_strategy",
    "auditor_53",
    "search_family",
    "true_time",
    "lowest",
    "latest",
    "parent_plus_one",
]
