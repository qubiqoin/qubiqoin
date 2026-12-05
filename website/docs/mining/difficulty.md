# Difficulty and block times

Blocks are meant to come once every {{spec:difficulty_t}} seconds on average, whatever hashrate the network has. The difficulty is what makes that so: every block's difficulty is computed from its parent, and every DNA checks it. DNA is what QUBIQOIN Network calls a node.

## Status

{{spec:difficulty_status}} It resolves finding QBQ-C-2 of the security audit of 2026-12-04. No network runs it yet: mainnet has not launched.

## The rule

For blocks 1 and 2 the difficulty is the network's initial difficulty. From block 3 on:

```
next = ceil( D * 3600 / (3540 + s) )
```

- `D` is the parent's difficulty.
- `s` is the parent's solve time: the parent's timestamp minus the grandparent's, in seconds.
- `ceil` rounds the exact quotient up. The result is at least 1 and at most 2^128 - 1.

That is a relative exponential moving average with target spacing `T = {{spec:difficulty_t}}` and averaging constant `N = {{spec:difficulty_n}}`: 3600 is `N * T` and 3540 is `(N - 1) * T`, so the difficulty follows the solve times of roughly the last hour. There is no window and no clamp, and nothing else is read: neither the genesis timestamp nor the initial difficulty after block 2.

What one block does:

| The parent's solve time | The next difficulty |
|---|---|
| {{spec:difficulty_t}} seconds | unchanged |
| 0 seconds | about 1.7 percent higher, the most one block can raise it |
| 3,660 seconds | half |

One block lowers the difficulty in proportion to its own solve time and no further, so a long stall cannot make the difficulty collapse.

## The timestamp rule that comes with it

A block's timestamp must be above the median of the last eleven blocks' timestamps, as before, and **may not be below its parent's timestamp**. So `s` is never negative. A miner whose clock is behind uses the parent's timestamp; a block template must be stamped no lower than that. In the simulations this rule held back no honest block.

## Why the old rule was replaced

The earlier draft used the upstream project's LWMA-1: an average over up to 90 solve times, each cut at 360 seconds. The audit showed that a miner with several times everybody else's hashrate could stamp its blocks with the lowest timestamp the rules allowed, make each block count as solved in a second, and push the difficulty far above what the hashrate justified. The 360-second cut then threw away the time that honest blocks reported, so the chain stayed slow for many hours after that miner left. It was worst at launch.

## What the simulations show

These figures come from a simulator with random block times (`tools/sim/difficulty`, reported in `docs/research/difficulty-adjustment.md`), not from a live network. The model has one chain, no propagation delay, no stale blocks, exact clocks and no shares. Attack figures are the best a heuristic search found, so a cleverer attack may do more. Each figure is a mean over simulated runs.

- **Backdating by a large miner.** Under the old rule, a miner with ten times everybody else's hashrate that stamps the lowest timestamps for six hours leaves the difficulty at about 135 times the honest level, and the next 90 blocks then take about 25.2 hours. With the same miner the next 90 blocks take about 3.9 hours under the moving average.
- **A large majority for a whole day.** With 90 percent of the hashrate backdating for 24 hours, the difficulty peaks at 2.49 times what the hashrate justifies under the moving average; under the old rule, 33.6 times.
- **Timestamps cannot speed issuance up.** The best timestamp strategy found makes blocks come 0.78 percent faster than honest timestamps do, which only removes the rule's own slight slowness: the chain then runs at about 60 seconds per block, not below.
- **A sudden loss of hashrate.** A chain that lost 99.9 percent of its hashrate needs about 18 hours for the next 90 blocks under the moving average, most of it the first block; under the old rule, 273 hours. No rule that looks backwards can shorten that first block.

What it does not claim: a miner with far more than 90 percent of the hashrate for many hours can still raise the difficulty several times beyond the hashrate, boundedly, and the chain then recovers in hours. When the measurements were made, the rule had been implemented twice, both times in Python by the same researcher, and not yet in the DNA software.

## What this means for a miner

- Block times vary a lot from block to block: a single block can take seconds or many minutes. The rule steers the average, not each block.
- The difficulty you mine at changes with every block. The [calculator]({{doc:mining-calculator}}) assumes one block every {{spec:difficulty_t}} seconds and ignores these changes.
- Shares use the same test with a difficulty {{spec:share_ratio}} times lower. See [shares and the reward pool]({{doc:mining-shares}}).

## Related

- [KryptoHash and its memory requirements]({{doc:mining-kryptohash}})
- [Specification: difficulty]({{doc:spec-difficulty}})
- [The calculator's model and its limits]({{doc:mining-calculator}})
