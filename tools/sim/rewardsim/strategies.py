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
from .policy import NP, P_STEP, timing_policy
from .sim import INF, honest_pick

BUDGET_UNITS = POOL_SPREAD * SHARE_RATIO   # 256 weight units exhaust the pool


def _oldest(s):
    return (s.height, s.key)


class Strategy:
    """Honest behaviour: broadcast at once, include everything known."""

    is_honest = False
    name = "strategy"
    watch = False       # wants on_public() for every share any miner finds
    withhold = False    # keeps the blocks it finds to itself (see sim._special_event)
    gamma = 0           # withholding: 1 if every miner adopts its block in a tie, 0 if none does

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

    def on_public(self, t: float, s):
        """Called (if `watch`) when any miner finds a share, at the time it is found."""

    def _others(self, cands, h: int, omit: str):
        """Other miners' shares for an own block at height h under an omission mode:
        "none" (all of them), "last" (all but those this block is the last to be able
        to credit: left out, they expire) or "all" (none)."""
        me = self.me
        if omit == "all":
            return []
        if omit == "last":
            last = h - self.sim.W + 1
            return [s for s in cands if s.owner != me and s.height > last]
        return [s for s in cands if s.owner != me]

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


class OptTiming(Strategy):
    """Pool timing with the release rule of `policy.timing_policy` for the window in force.

    q: assumed probability that a released share misses the block being mined.
    alpha: the miner's own hashrate share (its held shares are missing from the
    public count, which changes how fast a round fills up).
    omit: what its own blocks do with other miners' shares ("none", "last", "all").
    """

    watch = True

    def __init__(self, q: float = 0.12, alpha: float = 0.0, omit: str = "none"):
        self.q = q
        self.alpha = alpha
        self.omit = omit
        self.name = f"opt_timing_q{q:g}" + (f"_omit_{omit}" if omit != "none" else "")

    def bind(self, sim, me):
        super().bind(sim, me)
        beta = round(1.0 / (31.0 * (1.0 - self.alpha) + 1.0), 6)
        self.cstar, self.own = timing_policy(sim.W, self.q, beta)
        self.groups: dict = {}      # height -> held shares of that height
        self.thr: dict = {}         # height -> public count at which they are released this round
        self.thr_min = 1 << 30
        self.c = 0                  # shares waiting for the next block, as far as this miner sees
        self.ip = self._pidx()

    def _pidx(self) -> int:
        sim = self.sim
        unit = sim.reference_pool() / POOL_SPREAD            # one block inflow
        i = int(sim.pool_before_next() / unit / P_STEP + 0.5)
        return i if i < NP else NP - 1

    def on_tip(self, now):
        sim = self.sim
        h = sim.tip_height + 1
        w = sim.W
        self.ip = ip = self._pidx()
        self.c = c = sum(1 for s in sim.pending if s.release != INF)
        cstar = self.cstar
        groups = self.groups
        thr = {}
        tmin = 1 << 30
        for sh in list(groups):
            k = sh + w - h
            held = [s for s in groups[sh] if not s.done]
            if k <= 0 or not held:
                del groups[sh]
                continue
            t_ = int(cstar[k][ip])
            if c >= t_:
                for s in held:
                    s.release = now
                del groups[sh]
            else:
                groups[sh] = held
                thr[sh] = t_
                if t_ < tmin:
                    tmin = t_
        self.thr = thr
        self.thr_min = tmin

    def on_public(self, t, s):
        if s.release == INF:
            return                                   # somebody's held share: not waiting for the next block
        self.c += 1
        if self.c >= self.thr_min:
            c = self.c
            now = t + self.sim.share_delay           # when this miner sees the share
            tmin = 1 << 30
            thr = self.thr
            for sh in list(thr):
                t_ = thr[sh]
                if c >= t_:
                    for x in self.groups.pop(sh, ()):
                        if not x.done:
                            x.release = now
                    del thr[sh]
                elif t_ < tmin:
                    tmin = t_
            self.thr_min = tmin

    def on_share(self, s):
        k = s.height + self.sim.W - (self.sim.tip_height + 1)
        if k <= 0:
            return
        t_ = int(self.cstar[k][self.ip])
        if self.c >= t_:
            return                                   # broadcast at once
        s.release = INF
        self.groups.setdefault(s.height, []).append(s)
        self.thr[s.height] = t_
        if t_ < self.thr_min:
            self.thr_min = t_

    def select(self, cands, h, d):
        me = self.me
        w = self.sim.W
        mine = [s for s in cands if s.owner == me and s.release != INF]
        others = self._others(cands, h, self.omit)
        c = len(mine) + len(others)
        if c > 256:
            c = 256
        own, ip = self.own, self.ip
        held = [s for s in cands if s.owner == me and s.release == INF and own[s.height + w - h][ip][c]]
        out = mine + held + others
        if len(out) > MAX_SHARES_PER_BLOCK:
            first = sorted(mine + held, key=_oldest)
            out = (first + sorted(others, key=_oldest))[:MAX_SHARES_PER_BLOCK]
        return out


class OmitLast(Strategy):
    """Broadcast honestly; own blocks leave out those shares of other miners that
    have at most `slack` further blocks to be credited in (0: this block is their
    last chance, so leaving them out makes them expire)."""

    def __init__(self, slack: int = 0):
        self.slack = slack
        self.name = "omit_last" + (f"_slack{slack}" if slack else "")

    def select(self, cands, h, d):
        me = self.me
        last = h - self.sim.W + 1 + self.slack
        return honest_pick([s for s in cands if s.owner == me or s.height > last])


class Withhold(Strategy):
    """Block withholding. A block this miner finds is kept private while it mines on
    top of it. If it finds the next block too, both are published: the shares the
    others found meanwhile belong to the height of the first block and can only be
    credited by later blocks. If another miner finds a block first:
    gamma = 0: nobody adopts the withheld block; it counts as a share and the
               shares mined on top of it are lost (the withholder never wins a tie);
    gamma = 1: everybody adopts it (the withholder always wins a tie: an upper bound).
    omit: what its blocks do with other miners' shares ("none", "last", "all").
    Its own shares are broadcast at once."""

    withhold = True

    def __init__(self, gamma: int = 0, omit: str = "all"):
        self.gamma = gamma
        self.omit = omit
        self.name = f"withhold_gamma{gamma}" + (f"_omit_{omit}" if omit != "none" else "")

    def select(self, cands, h, d):
        me = self.me
        mine = [s for s in cands if s.owner == me]
        out = mine + self._others(cands, h, self.omit)
        if len(out) > MAX_SHARES_PER_BLOCK:
            out = honest_pick(out)
        return out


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
    "omit_last": OmitLast,
    "opt_timing": OptTiming,
    "withhold": Withhold,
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
