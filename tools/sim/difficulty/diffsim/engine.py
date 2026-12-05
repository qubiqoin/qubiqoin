"""The mining model.

What is exact: the difficulty rule (the reference implementation's function
for the current rule, the integer candidates of `rules.py` otherwise), the
timestamp validity rules of specification section 8.2 (rule 2 as the
candidate defines it; rule 3, "at most 300 seconds ahead of the clock"), and
integer timestamps in seconds.

What is modelled:

- Block discovery is a Poisson process. With total hashrate `R` hashes per
  second and difficulty `d`, the time to the next block is exponential with
  mean `d / R` seconds; the finder is drawn in proportion to hashrate. A
  hashrate change in the middle of a block is handled by the memoryless
  property (move to the change, draw again).
- One chain, no propagation delay and no stale blocks. Every node's clock is
  the true time; a miner's own clock may be offset (`Miner.offset`).
- A block whose smallest valid timestamp is more than 300 seconds ahead of
  the true time cannot be accepted yet ("too early", rule 3). The model
  holds the chain until it can: the true time jumps to `timestamp - 300`
  and the hold is counted in `Sim.held_seconds`.
- With `luck=False` a block takes exactly `d / R` seconds and the finder
  follows `pattern`; this is the auditor's expectation model inside the same
  engine (see also `auditmodel.py` for the exact integer port).
"""

from __future__ import annotations

import random
from typing import Callable, List, Optional, Sequence

from .consts import FTL, GENESIS_TS
from .rules import Rule, TsRule
from .strategies import true_time


class Miner:
    """A miner or a group of miners with one behaviour.

    `gate(dn, sim) -> bool`, when given, is asked whenever a new block has
    arrived whether this miner mines the next one (a hopping miner).
    """

    __slots__ = ("ident", "hashrate", "strategy", "offset", "gate")

    def __init__(self, ident: int, hashrate: float, strategy, offset: float = 0.0, gate=None):
        self.ident = ident
        self.hashrate = float(hashrate)
        self.strategy = strategy
        self.offset = offset
        self.gate = gate


class Sim:
    """One chain and one true clock. `run` appends blocks; several calls in a
    row are the phases of a scenario (a miner joins, leaves, ...)."""

    def __init__(
        self,
        rule: Rule,
        tsrule: TsRule,
        initial: int,
        seed: int,
        *,
        genesis_ts: int = GENESIS_TS,
        start: Optional[float] = None,
        luck: bool = True,
    ):
        self.rule = rule
        self.tsrule = tsrule
        self.initial = int(initial)
        self.ts: List[int] = [genesis_ts]
        self.d: List[int] = [int(initial)]
        self.now: float = float(genesis_ts if start is None else start)
        self.found: List[float] = [self.now]  # true time at which each block was found
        self.who: List[int] = [-1]  # Miner.ident of the finder
        self.rng = random.Random(seed)
        self.luck = luck
        self.i = 0  # blocks appended by this Sim
        self.dn = int(initial)  # difficulty of the block being mined
        self.rate = 0.0  # total hashrate mining the current block
        self.held_seconds = 0.0
        self.held_blocks = 0
        self.adjusted_stamps = 0  # blocks whose honest clock value had to be raised to `lo`
        self.work = 0  # sum of the difficulties of the appended blocks

    def copy_chain_from(self, other: "Sim") -> None:
        self.ts = list(other.ts)
        self.d = list(other.d)
        self.found = list(other.found)
        self.who = list(other.who)
        self.now = other.now
        self.i = other.i
        self.work = other.work

    @property
    def height(self) -> int:
        return len(self.ts) - 1

    def run(
        self,
        miners: Sequence[Miner],
        *,
        seconds: Optional[float] = None,
        blocks: Optional[int] = None,
        soft: bool = False,
        pattern: Optional[Callable[[int], int]] = None,
        until: Optional[Callable[["Sim"], bool]] = None,
    ) -> int:
        """Mine with `miners` until `seconds` of true time have passed, or
        `blocks` blocks were found, or `until(sim)` is true after a block.
        Returns the number of blocks found.

        `soft=True` checks the time limit only between blocks (the block
        under way is finished), as the auditor's model does. `pattern(k)`
        gives the index into `miners` of the finder of the k-th block of this
        call (k from 1) instead of a random draw.
        """
        ts, d, found, who = self.ts, self.d, self.found, self.who
        rule, tsrule, initial, rng = self.rule, self.tsrule, self.initial, self.rng
        luck = self.luck
        expo = rng.expovariate
        uni = rng.random
        end_t = self.now + seconds if seconds is not None else float("inf")
        left = blocks if blocks is not None else -1
        count = 0
        gated = any(m.gate is not None for m in miners)
        active = list(miners)
        rate = sum(m.hashrate for m in active)
        while left != 0:
            if soft and self.now >= end_t:
                break
            dn = rule.next(ts, d, initial)
            self.dn = dn
            lo = tsrule.lo(ts)
            if gated:
                active = [m for m in miners if m.gate is None or m.gate(dn, self)]
                rate = sum(m.hashrate for m in active)
            self.rate = rate
            if rate <= 0.0:
                self.now = end_t
                break
            dt = (expo(1.0) if luck else 1.0) * dn / rate
            if not soft and self.now + dt >= end_t:
                self.now = end_t
                break
            now = self.now + dt
            if pattern is not None:
                w = miners[pattern(count + 1)]
            elif len(active) == 1:
                w = active[0]
            else:
                u = uni() * rate
                w = active[-1]
                for m in active:
                    u -= m.hashrate
                    if u < 0.0:
                        w = m
                        break
            inow = int(now)
            hi = inow + FTL
            self.now = now
            t = w.strategy(lo, hi, int(now + w.offset), self)
            if t < lo:
                t = lo
                if w.strategy is true_time:
                    self.adjusted_stamps += 1
            if t > hi:
                if lo > hi:
                    t = lo
                    self.held_seconds += (lo - FTL) - now
                    self.held_blocks += 1
                    now = float(lo - FTL)
                    self.now = now
                else:
                    t = hi
            ts.append(t)
            d.append(dn)
            found.append(now)
            who.append(w.ident)
            self.work += dn
            self.i += 1
            count += 1
            if left > 0:
                left -= 1
            if until is not None and until(self):
                break
        return count


def honest_miners(hashrate: float, strategy, offsets: Sequence[float] = (0.0,), first_id: int = 0) -> List[Miner]:
    """`len(offsets)` equal honest miners sharing `hashrate`."""
    each = hashrate / len(offsets)
    return [Miner(first_id + j, each, strategy, off) for j, off in enumerate(offsets)]


__all__ = ["Miner", "Sim", "honest_miners"]
