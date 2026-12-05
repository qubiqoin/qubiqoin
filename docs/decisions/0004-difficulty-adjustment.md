# 0004: The difficulty is a relative exponential moving average, and a timestamp may not go below its parent's

Status: **Accepted**, 2026-12-04. Takes effect at genesis. It resolves
finding QBQ-C-2 of the security audit of that date (`docs/audit/2026-12-04-core-and-crypto.md`). It has been
implemented: the specification (section 8.2 rule 2a, section 8.4), the
Rust code (`crates/qubiqoin-core`, the block template) and the reference
implementation (`tools/refimpl`) were changed for it, with the vectors in
`docs/spec/vectors` and the devnet genesis (now
`3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d`).

## Context

Specification section 8.4 uses LWMA-1 from upstream: a window of up to 90
solve times, timestamps made strictly increasing, each solve time clamped at
360 seconds, and a floor `n*n*T/20` on the weighted sum. Section 8.2 rule 2
only requires a timestamp above the median of the last eleven.

The audit showed, with expected block times, that a miner with several times
everybody else's hashrate can stamp its blocks "median plus one", make each
count as solved in one second, and raise the difficulty far beyond the
hashrate; the clamp then throws away the time honest blocks report, so the
chain stays slow for many hours or days after the miner leaves. It is worst
at launch, when the window is short. The same clamp makes an ordinary large
drop of hashrate, or an initial difficulty set too high, last far longer than
necessary.

## Measurements

From `docs/research/difficulty-adjustment.md` (seeded Poisson simulator
`tools/sim/difficulty`; the present rule is the reference implementation's
own function; 100 runs per cell unless stated; 95 % intervals of the mean in
brackets; "x" is a multiple of the difficulty the honest miners' hashrate
justifies). A is the proposal, B the alternative.

| Case | Present rule | A: EMA, N = 60 | B: ASERT, 3,600 s |
|---|---:|---:|---:|
| Ten times the hashrate for 6 h, lowest timestamps: peak (x) | 135.0 [114.6, 155.5] | 20.4 [19.5, 21.3] | 15.0 [14.6, 15.5] |
| the same with true timestamps: peak (x) | 13.5 [13.3, 13.7] | 12.6 [12.5, 12.8] | 11.8 [11.6, 11.9] |
| next 90 blocks after it leaves, lowest timestamps (h) | 25.2 [23.1, 27.4] | 3.9 [3.9, 3.9] | 4.3 [4.2, 4.3] |
| A hundred times for 2 h, true timestamps: next 90 blocks (h) | 35.3 [34.2, 36.3] | 7.3 [7.1, 7.5] | 7.2 [7.1, 7.2] |
| the same, lowest timestamps (h) | 144.2 [134.5, 153.9] | 8.2 [7.8, 8.6] | 6.9 [6.7, 7.0] |
| the same from the first block of the chain (h) | 365.9 [320.8, 411.1] | 8.2 [7.7, 8.6] | 6.9 [6.7, 7.0] |
| 90 % of the hashrate backdating for 24 h: peak over what the hashrate justifies | 33.58 [29.55, 37.60] | 2.49 [2.38, 2.60] | 1.72 [1.67, 1.78] |
| Initial difficulty 1,000 times too high: hours until settled | 172.4 [164.4, 180.4] | 42.9 [38.6, 47.1] | 39.0 [34.8, 43.3] |
| Initial difficulty 10 times too low: blocks ahead after 24 h (5 QBQ each) | 2 [0, 4] | 128 [127, 129] | 199 [198, 200] |
| Best timestamp strategy found: more blocks per hour than honest (%) | +0.87 [+0.71, +1.02] | +0.78 [+0.74, +0.82] | +0.11 [+0.11, +0.11] |
| Steady state: mean block time (s) | 60.58 [60.54, 60.62] | 60.50 [60.47, 60.53] | 59.99 [59.96, 60.03] |
| Work per hash of a private miner, lowest timestamps, 24 h (30 runs) | 1.022 [0.915, 1.129] | 0.988 [0.953, 1.022] | 0.999 [0.977, 1.022] |
| Private chain from genesis with half the work out-works 1,000 honest blocks | 16.08 % | below 1e-10 | below 1e-13 |
| A thousandfold miner leaves after 1 h, true timestamps: lowest difficulty afterwards, worst twentieth of runs (x) | 0.72 | 0.77 | 0.00000 |

Under B the difficulty reached the floor of 1 in at least one run after a
thousandfold miner left and in at least one launch with an initial difficulty
1,000 times too high, followed by thousands of blocks seconds or less apart.
Under A the lowest difficulty in any run, launches that start too low left
out, was 0.63 times what the hashrate justified.

## Decision (proposed)

Specification section 8.2, rule 2 gains a second condition:

    2.  timestamp > mtp   (unchanged), and
    2a. timestamp >= parent.timestamp.

Specification section 8.4 is replaced by:

    blocks 1 and 2 (history of fewer than 3 entries):  initial difficulty
    otherwise:  next = ceil( D * 3600 / (3540 + s) ), limited to [1, 2^128 - 1]
                D = parent.difficulty
                s = parent.timestamp - grandparent.timestamp   (s >= 0 by rule 2a; s < 0 is an invalid history)

That is a relative exponential moving average with `T = 60` and `N = 60`
(`3600 = N*T`, `3540 = (N - 1)*T`). The exact text, including the procedure
in 128-bit arithmetic, is section 9.2 of the research report; the timestamp
rule is its section 9.1. Test vectors:
`docs/research/difficulty-adjustment-vectors.json` (`timestamp_rule`,
`proposal_a_ema`), generated from `tools/sim/difficulty/diffsim/recommended.py`.

Mainnet initial difficulty: 6,000,000,000 unless the owner knows the
hashrate `H` the project itself will mine with in the first hour, in which
case `60 * H` (research report section 10).

## Why this rule

1. **It closes QBQ-C-2.** In the audit's own expectation model the ratio the
   ignored Rust test asserts is 1.19 (limit 2; present rule 6.01). With
   random block times the difficulty a backdating tenfold miner leaves
   behind is 20.4 x instead of 135.0 x, and the chain is back to normal in
   about the time true timestamps would take.
2. **Timestamps cannot speed up issuance.** For a given reported total time
   the difficulty is lowest when the reported solve times are equal (the
   product of the per-block factors), so the best a miner can do is report
   an even spacing. That removes the rule's own slow bias and nothing more:
   the measured best gain, +0.78 %, brings the chain to about 60.0 seconds
   per block, never below. The rule needs 2a for this; without it a 30 %
   miner stamping low stalls the chain (research report section 6.8).
3. **It cannot collapse.** One block lowers the difficulty in proportion to
   its own solve time (a factor `3600 / (3540 + s)`) and no further. This is
   the deciding difference from B, whose fall after one long block is
   exponential in its length. A stall followed by a burst of near-free
   blocks would also make shares free below a difficulty of 64 (finding
   QBQ-C-6) and produce stale blocks, which the simulator does not model.
4. **It is the smallest rule.** Two headers, one multiplication, one
   division, no window, no clamp, no anchor, no saturating sums. A validator
   needs the parent's difficulty and the timestamps of parent and
   grandparent, plus the eleven timestamps rule 2 already needs; the store's
   91 entries are more than enough. Headers can be verified from headers
   alone, from the two before each. Neither the genesis timestamp nor the
   initial difficulty is read after block 2, so a late first block changes
   nothing. B would need the timestamp of block 1, which is not among the 91
   entries, and an intermediate product of up to 145 bits.
5. **Rule 2a costs honest miners nothing measured.** No block was held or
   made invalid; miners whose clocks are behind raise their timestamp to the
   parent's (42 % of blocks with clocks off by up to 200 seconds), which the
   block template must do.

## Consequences

- The genesis commitment (specification section 13) names the old rule
  (`LWMA-90`, the window `u64(90)`); it changes, and with it the genesis
  hash. That is why this must be decided before the freeze.
- To change: `crates/qubiqoin-core/src/difficulty.rs` and `consensus.rs`
  (rule 2a), `tools/refimpl/qbqref/difficulty.py` and `header.py`, the
  vectors in `docs/spec/vectors`, the node's block template (stamp
  `max(clock, mtp + 1, parent.timestamp)`), `docs/spec/light-client.md`
  (it describes the check from up to 91 headers), and section 1 of the
  specification (the LWMA saturations go). The audit's models stamp
  "median plus one", which rule 2a makes invalid when the parent's timestamp
  is higher; they must use `max(median + 1, parent.timestamp)`. The
  assertion of the ignored test `qbq_c_2_...` stays.
- With an initial difficulty too low by a factor `k`, about `60 * ln(k)`
  blocks are issued early (128 for `k = 10`); with one too high the chain
  settles in hours (4.4 for `k = 10`, 9.7 for `k = 100`).
- The chain runs 0.84 % slow in steady state (present rule: 0.96 %).
- Still open for the owner: whether the floor of 8.4 rises from 1 to
  `MIN_INITIAL_DIFFICULTY` on networks other than devnet (left to this
  revision by specification section 2). Under A it can only matter when the
  whole network hashrate is below about 16,700 hashes per second. It was not
  simulated, and the vectors are computed with the floor 1 (27 of the 89
  cases of `proposal_a_ema` have results below 1,000,000).

## Alternatives

- **B, absolute ASERT anchored at block 1, half-life 3,600 s.** Holds
  backdating by a near-total majority to about half of A's effect, has no
  bias, returns to the schedule after every disturbance. Rejected for the
  collapse after a long stall and the extra history. An owner who rates
  backdating by more than 90 % of the hashrate over many hours higher than
  a collapse in the first days should take B (research report section 9.3).
- **A with `N = 90`.** Lowers the bias to 0.55 %, the best lowering gain to
  +0.53 %, the 90 %/24 h peak to 1.83; settles more slowly and issues more
  early at a wrong start (199 blocks for `k = 10`). The vectors would have
  to be regenerated.
- **LWMA without the clamp, with 2a, floor `n*n*T/4` and a padded window.**
  Resists backdating about as well as A, recovers from an honest drop about
  half as fast, keeps the 91-block window.
- **Only raising or removing the clamp.** Under the present timestamp rule
  it opens a time warp: 25 % more blocks per hour with the clamp at 600
  seconds, more than twenty times with none.

## What this does not claim

The figures come from a model: Poisson mining, one chain, no propagation
delay, no stale blocks, exact node clocks, no shares and no rewards in the
simulation. Attack figures are the best of a heuristic search and are lower
bounds. The proposed text was implemented twice, both times in Python by
the same researcher; no Rust has been written. A miner with far more than
90 % of the hashrate for many hours still raises the difficulty several
times beyond the hashrate under A (7.4 times what true timestamps give at
99 % for 12 hours), boundedly, and the chain recovers in hours. No
emergency rule for the first block after a drop is proposed; none was
measured. Nothing here is a measurement of a live network.
