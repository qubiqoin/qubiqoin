"""Block-template and share-release policies.

A strategy controls exactly what the consensus rules leave to a miner:

* when (and whether) it broadcasts a share it found (`on_share`, `on_tip`);
* which of the valid shares it knows go into a block it finds (`select`).

It cannot change a share's height, difficulty or owner after mining it, cannot
credit a share outside its 32-block window or twice, cannot put more than 256
shares in a block, and cannot reorder them (the body is sorted by hash).
The simulator checks these rules on every template when `validate=True`.

All strategies here use public information only: the chain tip, the reward pool
balance, the difficulty history and the miner's own unreleased shares.
"""

from __future__ import annotations

from .params import MAX_SHARE_WEIGHT, MAX_SHARES_PER_BLOCK, POOL_SPREAD, SHARE_RATIO
from .sim import INF, honest_pick

BUDGET_UNITS = POOL_SPREAD * SHARE_RATIO   # 256 weight units exhaust the pool


def _oldest(s):
    return (s.height, s.key)


class Strategy:
    """Honest behaviour: broadcast at once, include everything known."""

    is_honest = False
    name = "strategy"

    def bind(self, sim, me: int):
        self.sim = sim
        self.me = me
        self.held: list = []      # own shares not yet broadcast

    # -- hooks -------------------------------------------------------------
    def on_share(self, s):
        """Called when this miner finds a share. Default: broadcast (release = found)."""

    def on_tip(self, now: float):
        """Called when this miner learns of a new tip, at time `now`."""

    def select(self, cands, h: int, d: int):
        """Shares for a block this miner found at height h; `cands` are the shares it knows."""
        return honest_pick(cands)

    # -- helpers -----------------------------------------------------------
    def _hold(self, s):
        s.release = INF
        self.held.append(s)

    def _release(self, now: float, pred=None):
        """Broadcast held shares (all, or those matching pred)."""
        keep = []
        for s in self.held:
            if s.done:
                continue
            if pred is None or pred(s):
                s.release = now
            else:
                keep.append(s)
        self.held = keep

    def _public(self, cands):
        """Candidates without this miner's unreleased shares."""
        return [s for s in cands if s.release != INF]

    def _own_first(self, cands, own_only=False):
        """Own shares oldest first, then (unless own_only) the others oldest first."""
        me = self.me
        own = sorted((s for s in cands if s.owner == me), key=_oldest)
        if own_only:
            return own[:MAX_SHARES_PER_BLOCK]
        if len(cands) <= MAX_SHARES_PER_BLOCK:
            return cands
        rest = sorted((s for s in cands if s.owner != me), key=_oldest)
        return (own + rest)[:MAX_SHARES_PER_BLOCK]

    def _units(self, shares, d: int) -> float:
        """Summed weight of shares in units of the block difficulty (cap applied)."""
        cap = MAX_SHARE_WEIGHT * d
        return sum(min(s.weight, cap) for s in shares) / d

    def _stuff_select(self, cands, d: int, include_held: bool):
        """Own shares first (heaviest, then oldest); others' shares are added only
        while the summed weight stays within the pool budget, because beyond it
        every credit is scaled down and others' shares dilute the finder's own."""
        me = self.me
        cap = MAX_SHARE_WEIGHT * d
        pool = cands if include_held else self._public(cands)
        own = sorted(
            (s for s in pool if s.owner == me),
            key=lambda s: (-min(s.weight, cap), s.height, s.key),
        )[:MAX_SHARES_PER_BLOCK]
        units = 1.0 + self._units(own, d)
        if units > BUDGET_UNITS:
            return own
        rest = honest_pick([s for s in pool if s.owner != me])
        if units + self._units(rest, d) > BUDGET_UNITS:
            return own
        out = own + rest
        return out[:MAX_SHARES_PER_BLOCK] if len(out) > MAX_SHARES_PER_BLOCK else out


class Honest(Strategy):
    is_honest = True
    name = "honest"


class HonestInstant(Strategy):
    """Honest, but with an always up-to-date template (control for the template lag)."""

    name = "honest_instant"


class Private(Strategy):
    """R-1 as the audit words it: keep own shares private, include them in own blocks.

    release_age: broadcast a share once it is this many blocks old instead of
    letting it expire (None: never broadcast). omit: leave others' shares out.
    """

    def __init__(self, release_age=None, omit=False):
        self.release_age = release_age
        self.omit = omit
        self.name = "private" + (f"_release{release_age}" if release_age else "") + ("_omit" if omit else "")

    def on_share(self, s):
        self._hold(s)

    def on_tip(self, now):
        if self.release_age is not None:
            h = self.sim.tip_height + 1
            age = self.release_age
            self._release(now, lambda s: h - s.height >= age)
        elif len(self.held) > 4096:
            self.held = [s for s in self.held if not s.done]

    def select(self, cands, h, d):
        return self._own_first(cands, own_only=self.omit)


class Delay(Strategy):
    """Broadcast every share d blocks late: a share of height s is released when the
    next block is s + d, so s + d is the first block that can credit it (d <= 31)."""

    def __init__(self, d: int, own_blocks=False):
        self.d = d
        self.own_blocks = own_blocks
        self.name = f"delay{d}" + ("_own" if own_blocks else "")

    def on_share(self, s):
        if self.sim.tip_height + 1 - s.height >= self.d:
            return
        self._hold(s)

    def on_tip(self, now):
        h = self.sim.tip_height + 1
        d = self.d
        self._release(now, lambda s: h - s.height >= d)

    def select(self, cands, h, d):
        if self.own_blocks:
            return self._own_first(cands)
        return honest_pick(self._public(cands))


class Batch(Strategy):
    """Hold everything and broadcast all of it at once every k blocks."""

    def __init__(self, k: int, own_blocks=False):
        self.k = k
        self.own_blocks = own_blocks
        self.name = f"batch{k}" + ("_own" if own_blocks else "")

    def on_share(self, s):
        self._hold(s)

    def on_tip(self, now):
        h = self.sim.tip_height + 1
        if h % self.k == 0:
            self._release(now)

    def select(self, cands, h, d):
        if self.own_blocks:
            return self._own_first(cands)
        return honest_pick(self._public(cands))


class PoolTiming(Strategy):
    """Hold shares and broadcast them when the public pool balance is high.

    The pool the next block credits against is known as soon as the tip is known.
    Shares are released when it is at least theta times its long-run mean
    (8 block inflows), or when they are max_age blocks old.
    """

    def __init__(self, theta: float, max_age: int = 30):
        self.theta = theta
        self.max_age = max_age
        self.name = f"pool_timing_{theta:g}" + (f"_wait{max_age}" if max_age != 30 else "")

    def on_share(self, s):
        sim = self.sim
        if sim.pool_before_next() >= self.theta * sim.reference_pool():
            return                      # pool is high right now: broadcast at once
        self._hold(s)

    def on_tip(self, now):
        sim = self.sim
        if sim.pool_before_next() >= self.theta * sim.reference_pool():
            self._release(now)
        else:
            h = sim.tip_height + 1
            age = self.max_age
            self._release(now, lambda s: h - s.height >= age)

    def select(self, cands, h, d):
        return honest_pick(self._public(cands))


class ValueTiming(Strategy):
    """Pool timing and difficulty timing together.

    A share mined at difficulty w and credited by a block of difficulty d against
    a pool P receives P * w / (256 * d). Both P and d are public before the
    block is mined. Each share is released when that amount is at least theta
    times its long-run mean, or when it is max_age blocks old.
    """

    def __init__(self, theta: float, max_age: int = 30):
        self.theta = theta
        self.max_age = max_age
        self.name = f"value_timing_{theta:g}"

    def _good(self, s):
        sim = self.sim
        return sim.pool_before_next() * s.weight >= self.theta * sim.reference_pool() * sim.next_d

    def on_share(self, s):
        if not self._good(s):
            self._hold(s)

    def on_tip(self, now):
        h = self.sim.tip_height + 1
        age = self.max_age
        good = self._good
        self._release(now, lambda s: h - s.height >= age or good(s))

    def select(self, cands, h, d):
        return honest_pick(self._public(cands))


class Omit(Strategy):
    """Broadcast honestly, but leave every other miner's share out of own blocks."""

    name = "omit"

    def select(self, cands, h, d):
        return self._own_first(cands, own_only=True)


class OmitWhenScaled(Strategy):
    """R-2 as the audit words it: when the summed weights exceed the pool budget,
    leave out others' shares (heaviest first) until they no longer do."""

    name = "omit_when_scaled"

    def select(self, cands, h, d):
        picked = honest_pick(cands)
        units = 1.0 + self._units(picked, d)
        if units <= BUDGET_UNITS:
            return picked
        me = self.me
        cap = MAX_SHARE_WEIGHT * d
        own = [s for s in picked if s.owner == me]
        others = sorted((s for s in picked if s.owner != me), key=lambda s: min(s.weight, cap))
        while others and units > BUDGET_UNITS:
            s = others.pop()
            units -= min(s.weight, cap) / d
        return own + others


class Dump(Strategy):
    """Hold everything; broadcast all of it at once when it is enough to take
    `units` weight units (256 exhaust the pool), or when the oldest held share
    is max_age blocks old. Uses honest finders' blocks: needs no block of its own.

    own_blocks: additionally stuff own blocks under the same condition and leave
    others' shares out when credits would be scaled (R-2).
    """

    def __init__(self, units: float = BUDGET_UNITS, max_age: int = 30, own_blocks=False):
        self.units = units
        self.max_age = max_age
        self.own_blocks = own_blocks
        self.name = f"dump{units:g}_age{max_age}" + ("_own" if own_blocks else "")

    def on_share(self, s):
        self._hold(s)

    def _ready(self, h, d):
        held = [s for s in self.held if not s.done]
        self.held = held
        if not held:
            return False
        if self._units(held, d) >= self.units:
            return True
        oldest = min(s.height for s in held)
        return h - oldest >= self.max_age

    def on_tip(self, now):
        sim = self.sim
        if self._ready(sim.tip_height + 1, sim.next_d):
            self._release(now)

    def select(self, cands, h, d):
        if not self.own_blocks:
            return honest_pick(self._public(cands))
        return self._stuff_select(cands, d, include_held=self._ready(h, d))


class StuffOwnBlock(Strategy):
    """Finder-side stuffing only: keep shares private, and when a block of its own
    can carry more than the pool budget of own weight, fill it with own shares and
    leave the others out. Shares that would expire are broadcast at max_age."""

    def __init__(self, max_age: int = 30):
        self.max_age = max_age
        self.name = "stuff_own_block"

    def on_share(self, s):
        self._hold(s)

    def on_tip(self, now):
        h = self.sim.tip_height + 1
        age = self.max_age
        self._release(now, lambda s: h - s.height >= age)

    def select(self, cands, h, d):
        me = self.me
        cap = MAX_SHARE_WEIGHT * d
        own = sorted((s for s in cands if s.owner == me), key=lambda s: (-min(s.weight, cap), s.height, s.key))
        own = own[:MAX_SHARES_PER_BLOCK]
        if 1.0 + self._units(own, d) > BUDGET_UNITS:
            return own
        return honest_pick(self._public(cands))


class HoardFalling(Strategy):
    """R-2 by weight: a share's weight is the difficulty it was mined at, divided by
    the difficulty of the block that credits it. Hold shares while difficulty is
    falling and broadcast them when it stops falling or at max_age."""

    def __init__(self, max_age: int = 30, eps: float = 0.0, lookback: int = 1):
        self.max_age = max_age
        self.eps = eps
        self.lookback = lookback
        self.name = "hoard_falling" + (f"_lb{lookback}" if lookback != 1 else "")

    def _falling(self):
        """Difficulty of the next block is below that of `lookback` blocks earlier."""
        sim = self.sim
        ref = sim.diffs.get(sim.tip_height + 1 - self.lookback, sim.d_tip)
        return sim.next_d < ref * (1.0 - self.eps)

    def on_share(self, s):
        if self._falling():
            self._hold(s)

    def on_tip(self, now):
        if self._falling():
            h = self.sim.tip_height + 1
            age = self.max_age
            self._release(now, lambda s: h - s.height >= age)
        else:
            self._release(now)

    def select(self, cands, h, d):
        return honest_pick(self._public(cands))


class Combo(Strategy):
    """All of the above together.

    Hold every share. Broadcast everything at once when (a) the held weight can
    take `units` of the pool budget, or (b) the pool is at least theta times its
    mean and difficulty is not falling, or (c) the oldest held share is max_age
    old. In own blocks, include own shares under the same conditions and leave
    others' shares out whenever credits would otherwise be scaled.
    """

    def __init__(self, theta: float = 1.25, units: float = BUDGET_UNITS, max_age: int = 30):
        self.theta = theta
        self.units = units
        self.max_age = max_age
        self.name = f"combo_{theta:g}"

    def on_share(self, s):
        self._hold(s)

    def _trigger(self, h, d):
        sim = self.sim
        held = [s for s in self.held if not s.done]
        self.held = held
        if not held:
            return False
        if self._units(held, d) >= self.units:
            return True
        if h - min(s.height for s in held) >= self.max_age:
            return True
        falling = sim.next_d < sim.d_tip
        return (not falling) and sim.pool_before_next() >= self.theta * sim.reference_pool()

    def on_tip(self, now):
        sim = self.sim
        if self._trigger(sim.tip_height + 1, sim.next_d):
            self._release(now)

    def select(self, cands, h, d):
        return self._stuff_select(cands, d, include_held=self._trigger(h, d))


REGISTRY = {
    "honest": Honest,
    "honest_instant": HonestInstant,
    "private": Private,
    "delay": Delay,
    "batch": Batch,
    "pool_timing": PoolTiming,
    "value_timing": ValueTiming,
    "omit": Omit,
    "omit_when_scaled": OmitWhenScaled,
    "dump": Dump,
    "stuff_own_block": StuffOwnBlock,
    "hoard_falling": HoardFalling,
    "combo": Combo,
}


def make(spec):
    """Builds a strategy from ("name", {kwargs}) or "name"."""
    if isinstance(spec, str):
        return REGISTRY[spec]()
    name, kwargs = spec
    return REGISTRY[name](**kwargs)
