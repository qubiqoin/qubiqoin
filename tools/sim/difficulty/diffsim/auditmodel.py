"""Exact ports of the auditor's two models, for any rule.

`crates/qubiqoin-core/tests/audit_structures.rs` measures finding QBQ-C-2
with expectations, not samples: a block takes `difficulty / hashrate` seconds
in integer arithmetic, and the joining miner finds exactly `m` of every
`m + 1` blocks. The functions here repeat that arithmetic line by line, so
that with the current rule they give the numbers of the audit report to the
last printed digit (tests/test_auditmodel.py), and with a candidate rule
they give the value the auditor's ignored test would see.

These are expectations. The Poisson experiments are in `experiments.py`.
"""

from __future__ import annotations

from typing import Callable, List, Tuple

from .consts import FTL, T
from .rules import Rule, TsRule

MASK64 = (1 << 64) - 1


class TestRng:
    """`qubiqoin_core::testutil::TestRng` (SplitMix64)."""

    __test__ = False  # not a test case

    def __init__(self, seed: int):
        self.s = seed & MASK64

    def next_u64(self) -> int:
        self.s = (self.s + 0x9E3779B97F4A7C15) & MASK64
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
        return z ^ (z >> 31)

    def below(self, n: int) -> int:
        return self.next_u64() % n

    # the name the strategies of strategies.py use
    randrange = below


def join_and_leave(rule: Rule, tsrule: TsRule, m: int, hours: int, backdate: bool) -> Tuple[float, float, float]:
    """Port of `join_and_leave`. Honest hashrate 1,000; for `hours` of true
    time a miner with `m` times that joins; honest miners find every
    `(m + 1)`-th block with the true time; the joining miner stamps the true
    time or, with `backdate`, the lowest valid timestamp. Then it leaves.

    Returns (peak difficulty / honest difficulty, hours to the first block
    after it left, hours for the next 90 blocks)."""
    honest = 1_000
    initial = honest * T
    now = 1_000_000_000
    ts: List[int] = [now]
    d: List[int] = [initial]
    for _ in range(300):
        dn = rule.next(ts, d, initial)
        now += max(dn // honest, 1)
        ts.append(now)
        d.append(dn)
    start = now
    peak = 0
    k = 0
    while now - start < hours * 3600:
        dn = rule.next(ts, d, initial)
        lo = tsrule.lo(ts)
        peak = max(peak, dn)
        now += max(dn // (honest * (m + 1)), 1)
        k += 1
        stamp = lo if (backdate and k % (m + 1) != 0) else max(now, lo)
        ts.append(stamp)
        d.append(dn)
    left = now
    first = 0
    for i in range(90):
        dn = rule.next(ts, d, initial)
        lo = tsrule.lo(ts)
        peak = max(peak, dn)
        now += max(dn // honest, 1)
        ts.append(max(now, lo))
        d.append(dn)
        if i == 0:
            first = now - left
    return peak / initial, first / 3600.0, (now - left) / 3600.0


AUDIT_ROWS = [(5, 6), (10, 2), (10, 6), (10, 12), (20, 2), (20, 6), (100, 2)]

# The table of finding QBQ-C-2 as printed in the audit report: (m, hours,
# backdated) -> (peak, first block in hours, next 90 blocks in hours). The
# report prints 11 of the 14 rows the test prints.
AUDIT_TABLE = {
    (5, 6, False): (6.0, 0.10, 3.4),
    (5, 6, True): (6.4, 0.10, 3.4),
    (10, 2, False): (10.7, 0.18, 4.6),
    (10, 2, True): (25.7, 0.38, 7.0),
    (10, 6, False): (11.0, 0.18, 4.8),
    (10, 6, True): (66.1, 0.97, 15.9),
    (10, 12, True): (124.3, 1.94, 30.9),
    (20, 2, True): (104.4, 1.58, 18.4),
    (20, 6, True): (313.7, 5.23, 56.1),
    (100, 2, False): (98.5, 1.64, 32.1),
    (100, 2, True): (1398.6, 23.31, 155.1),
}

# Difficulties of the 14 blocks stamped "median plus one" from the devnet
# genesis block (initial difficulty 200), as listed in the finding.
BACKDATED_FROM_GENESIS = [200, 200, 200, 200, 200, 200, 2_333, 5_768, 13_079, 27_629, 55_009, 104_150, 188_832, 329_704]


def backdated_from_genesis(rule: Rule, tsrule: TsRule, blocks: int, initial: int = 200, genesis_ts: int = 1_796_342_400) -> List[int]:
    """Difficulties of `blocks` blocks from genesis, each stamped with the
    lowest valid timestamp. They do not depend on when the blocks are found."""
    ts, d = [genesis_ts], [initial]
    for _ in range(blocks):
        dn = rule.next(ts, d, initial)
        ts.append(tsrule.lo(ts))
        d.append(dn)
    return d[1:]


class _View:
    """What a strategy of strategies.py sees inside `mean_interval`."""

    def __init__(self, ts, d, rule, tsrule, initial, rng):
        self.ts, self.d, self.rule, self.tsrule, self.initial, self.rng = ts, d, rule, tsrule, initial, rng
        self.i = 0
        self.dn = initial
        self.now = 0.0
        self.rate = 1_000.0


def mean_interval(rule: Rule, tsrule: TsRule, strategy: Callable, blocks: int = 6_000, seed: int = 7) -> float:
    """Port of `mean_interval`: one miner with all of the hashrate (1,000)
    chooses every timestamp within the two rules. Mean true seconds per block
    over the second half of the run; infinity when the difficulty passes a
    million times the honest level."""
    hashrate = 1_000
    initial = hashrate * T
    rng = TestRng(seed)
    now = 1_000_000
    ts: List[int] = [now]
    d: List[int] = [initial]
    view = _View(ts, d, rule, tsrule, initial, rng)
    half = now
    for i in range(blocks):
        dn = rule.next(ts, d, initial)
        if dn > initial * 1_000_000:
            return float("inf")
        now += max(dn // hashrate, 1)
        lo = tsrule.lo(ts)
        hi = now + FTL
        view.i, view.dn, view.now = i, dn, float(now)
        stamp = strategy(lo, hi, now, view)
        if stamp < lo:
            stamp = lo
        if stamp > hi and hi >= lo:
            stamp = hi
        ts.append(stamp)
        d.append(dn)
        if i == blocks // 2:
            half = now
    return (now - half) / (blocks - blocks // 2 - 1)


__all__ = [
    "TestRng",
    "join_and_leave",
    "mean_interval",
    "backdated_from_genesis",
    "AUDIT_ROWS",
    "AUDIT_TABLE",
    "BACKDATED_FROM_GENESIS",
]
