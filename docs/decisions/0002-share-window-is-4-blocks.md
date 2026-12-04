# 0002: The share inclusion window is 4 blocks

Status: accepted by the owner, 2026-12-04. Takes effect at genesis. This is
the one deliberate change to the mining reward rules inherited from Genoryn
Krypton.

## Context

A share is credited a slice of the reward pool as it stands in the block that
includes it. Upstream lets a share be included up to 32 blocks after it was
mined. The pool balance is public and fluctuates, so a miner can hold shares
back and publish them when the pool is full. Upstream's own audit lists this
(R-1) and a related finding (R-2) as scheduled consensus changes that were
not applied.

## Measurements

From `docs/research/reward-economics.md` (seeded simulator with the exact
integer rules; 20 runs of 20,000 blocks per case; attacker income divided by
its income when honest; 1.00 is fair; best strategy found per cell):

| Window | Attacker at 10% | Attacker at 33% | Honest shares expiring at 15 s delay |
|---:|---:|---:|---:|
| 32 (upstream) | 1.257 | 1.284 | 0 |
| 16 | 1.162 | 1.169 | 0 |
| 8 | 1.087 | 1.080 | 0 |
| 6 | 1.061 | 1.055 | 0 |
| 4 | 1.031 | 1.028 | 0 |
| 3 | 1.014 | 1.035 | 0.04% |
| 2 | 1.011 | 1.093 | 4.0% |

At 32, a miner with about a quarter of the hashrate can also fill one block
with 256 hoarded shares and take the whole pool (1.207 at 33%). At 4 that is
out of reach: the whole network finds about 128 shares in 4 blocks.

Below 4 a different attack appears: a large miner leaves other miners' shares
out of its blocks until they expire. At 2 this is worse than the problem
being fixed.

## Decision

`SHARE_WINDOW = 4`. A share at height `s` may be credited by a block at
height `h` only if `s + 4 > h`.

Nothing else in the reward rules changes: share difficulty, the pool, the
credit formula and `mul_div`, scaling, accounts, the payout queue and
maturity are as upstream.

## Consequences

- The measured timing advantage falls from 26-28% to about 3%.
- Block stuffing no longer pays.
- A miner whose connection is 30 seconds behind loses about 3% of income; at
  120 seconds behind, 59%. With a 60-second block target such a connection
  is already unsuitable for mining.
- A miner with 45% of the hashrate can still expire about 5% of other miners'
  shares by omission, for a gain of under 2%.
- The genesis commitment includes the window, so QUBIQOIN's genesis differs
  from what it would have been with 32.

## What this does not claim

The figures are lower bounds from heuristic strategies. Not measured: full
selfish mining combined with timing, network-level attacks, behaviour of real
nodes under real latency, windows of 5 and 7. The scheme is "proportional
when miners follow the reference software, with a small measured advantage
for one known deviation", not "strategy-proof".
