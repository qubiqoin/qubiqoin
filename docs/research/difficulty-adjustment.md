# Difficulty adjustment: measuring QBQ-C-2 and choosing a rule

Status: research note for the project owner, written before the genesis block
is frozen. It measures and proposes; it changes no rule. Section 9 is a
PROPOSAL for the text of specification sections 8.2 and 8.4 and needs the
owner's decision.

Date: 2026-12-04. Simulator: `tools/sim/difficulty` (its README gives the
commands that regenerate every table). Raw results:
`docs/research/difficulty-adjustment/*.json`; every table, including the
long ones this note only summarises:
`docs/research/difficulty-adjustment/tables.md`. Test vectors of the
proposed rules: `docs/research/difficulty-adjustment-vectors.json`.

This file is generated (`python -m diffsim report`) from
`tools/sim/difficulty/report_template.md` and the JSON files. Every number in
a table and every number in the text that carries an interval was filled in
from those files. Numbers in the text without an interval were copied by
hand from the tables of the same section (or of the section named) and
must be re-checked if results change. Where the text says "expectation model" the number is a
calculation with expected block times, as in the audit; where it says
"Poisson" it is a mean over simulated random runs with its 95 % confidence
interval in brackets. Nothing here is a measurement of a live network.

## Summary in one minute

The audit (finding QBQ-C-2) showed with expected block times that a large
miner can push the difficulty far above what the hashrate justifies by
stamping its blocks with the lowest timestamp the rules allow, and that the
360-second clamp then keeps the chain slow for days. We rebuilt this with
random block times, the real rule (the reference implementation's own
function) and 34 candidate replacement rules, 78 combinations with 4
timestamp rules in all.

1. **The finding is confirmed and is worse with random block times.** A
   miner with ten times everybody else's hashrate that backdates for six
   hours leaves the difficulty at
   135 [115, 155]
   times the honest level (the audit's expectation: 66.1), where true
   timestamps give
   13.5 [13.3, 13.7];
   the next 90 blocks then take
   25.2 [23.1, 27.4]
   hours. With a hundred times the hashrate for two hours it is
   144 [135, 154]
   hours, and with true timestamps, nobody lying,
   35.3 [34.2, 36.3]
   hours. At launch, from the first block, the same hundredfold miner
   leaves a chain that needs
   366 [321, 411]
   hours for 90 blocks.
2. **Raising or removing the clamp, as the audit suggests, is not enough and
   by itself opens a worse hole.** Under the present timestamp rule (above
   the median of eleven) a miner with all of the hashrate can then pull the
   difficulty down with timestamps: 25 % more blocks per hour with the clamp
   at 600 seconds, several times more with it at an hour, more than twenty
   times with none (section 5.3). The clamp is what prevents this today.
   The hole closes with one added timestamp rule, "not below the parent's
   timestamp", which costs honest miners nothing we could measure
   (section 6.8). LWMA without the clamp and with that rule recovers faster
   from a hashrate drop but still lets backdating raise the difficulty: a
   hundredfold miner for two hours leaves 90 blocks taking
   35 [31, 40]
   hours.
3. **Two rules fix both halves; we recommend the simpler one.**
   Proposal A, a relative exponential moving average over about an hour
   (`next = ceil(D * 3600 / (3540 + s))`, `s` the parent's solve time, with
   the added timestamp rule), brings the three cases of point 1 to
   3.9 [3.9, 3.9],
   8.2 [7.8, 8.6]
   and
   8.2 [7.7, 8.6]
   hours for the 90 blocks, against
   3.8 [3.8, 3.9],
   7.3 [7.1, 7.5]
   and
   7.1 [6.9, 7.3]
   hours when the same miner stamps the true time. It reads two block
   headers, needs no window, and its arithmetic fits 128 bits.
   Proposal B, absolute ASERT anchored at block 1 with a one-hour half-life
   (the rule Bitcoin Cash adopted), resists backdating a little better and
   keeps the average block time at exactly 60 seconds, but after a very long
   stall it lets the difficulty collapse: with an initial difficulty a
   thousand times too high it reached the minimum of 1 in at least one of
   100 runs, and after a miner with a thousand times the rest left, the
   fastest 20 blocks came at
   0.00
   seconds each in the worst twentieth of runs (proposal A:
   24.3).
   That is why A is the recommendation and B the alternative.
4. **What is left under proposal A.** A miner with a large majority can
   still raise the difficulty above the hashrate by backdating, but boundedly:
   with 90 % of the hashrate for 24 hours the peak is
   2.49 [2.38, 2.60]
   times what the hashrate justifies (today:
   33.6 [29.6, 37.6]);
   a hundred times the rest for twelve hours leaves a first block of
   12.9 [11.6, 14.2]
   hours (today
   123 [116, 129]).
   In the other direction the best strategy found makes blocks come
   0.78 [0.74, 0.82]
   percent faster than honest timestamps do, by removing the rule's own
   slow bias: the chain then runs at
   60.03
   seconds per block, never under 60.
5. **The property the audit reports as holding is weaker than reported.**
   Under the present rule a saw-tooth of timestamps, not among the audit's
   53 strategies, makes blocks come at 57.77 seconds instead of 60.00 in
   the audit's own expectation model (as ported here; section 5.3), more
   than the two percent its test allows. With random block times the best
   strategy found gains
   0.87 [0.71, 1.02]
   percent. Both proposals remove it.
6. **A private chain from genesis.** Under the present rule the steep rise
   while the window is short lets a private chain put most of its work into
   a few last blocks. With half of the honest network's work it out-works
   1,000 honest blocks from genesis with a probability of about 16 %, with
   30 % of the work about 4 % (section 5.4). Under either proposal the
   probability is below one in a billion. This matters for fork choice and
   for sync by header proof during the first day.
7. **No emergency rule is proposed.** Under proposal A a chain that lost
   99.9 % of its hashrate needs
   18 [16, 20]
   hours for the next 90 blocks (today
   273 [261, 284]),
   most of it the first block, which no rule that looks backwards can
   shorten.
8. **Initial difficulty.** Set it to 60 times the hashrate the project
   itself will mine with in the first hour; without a better figure keep
   the placeholder 6,000,000,000 (three RTX 4090 at the measured rate; its
   launch was simulated, section 10). Under proposal A an initial
   difficulty wrong by a factor of ten costs about 130 blocks issued early
   or 170 late and is over in less than five hours; wrong by a thousand
   costs about 400 blocks early, or about two days until the chain is on
   target (section 10).

## 1. What was asked

Finding QBQ-C-2 of `docs/audit/2026-12-04-core-and-crypto.md`, in short:

1. A block may carry any timestamp above the median of the last eleven
   (specification 8.2 rule 2). LWMA (8.4) makes timestamps strictly
   increasing, so a backdated block counts as solved in one second, and the
   floor `n*n*T/20` lets the next difficulty be about ten times the window
   average, far more while the window is short.
2. An honest solve time is clamped at 360 seconds, so the time a backdating
   miner hides is never given back once honest blocks are far apart, and the
   difficulty falls by at most a sixth of the window average per window.

The audit measured this with expected block times and one fixed share of
blocks. Asked for here: random block times, hashrate shares between 50 and
84 percent, the launch, lowering attacks, hopping, splits, cumulative work,
a comparison of replacement rules, one recommendation as exact
specification text with test vectors, and what the initial difficulty
should be derived from.

## 2. Method

**The rules.** The present rule is not re-implemented. The simulator calls
`qbqref.difficulty.next_difficulty` and `qbqref.header.median_time_past`
from the Python reference implementation (`tools/refimpl`). Candidate rules
are integer functions behind the same interface (`diffsim/rules.py`);
section 4 defines them. A candidate is a pair `difficulty rule|timestamp
rule`, for example `wtema-60|nondec`.

**Mining.** Block discovery is a Poisson process: with total hashrate `R`
and difficulty `d` the time to the next block is exponential with mean
`d / R`; the finder is drawn in proportion to hashrate. Timestamps are
whole seconds. Every block satisfies the candidate's timestamp rule and is
at most 300 seconds ahead of the true time (8.2 rule 3); whatever a strategy
asks for is limited to that range. A block whose lowest valid timestamp is
more than 300 seconds ahead is held until it is valid. Nodes' clocks are the
true time; miners' own clocks may be offset (section 6.8).

**Miners and timestamps.** Honest miners stamp their clock, raised to the
lowest valid value when the clock is behind it. Strategies: lowest valid
("median plus one" under the present rule), parent plus one, as far ahead as
allowed, alternating, random, the audit's 53, and for the lowering search
parametric families (hold back `k` blocks and release, blocks of each kind,
a saw-tooth of offsets, a constant reported spacing, one- and two-step
look-ahead on the next difficulty); section 5.3.

**Units.** The steady miners have 1 MH/s; the difficulty that justifies is
60,000,000. Difficulties are given as multiples of the level the steady
miners justify ("x"). "Settled" means the first of 20 consecutive blocks
whose difficulty is within 20 % of the level the hashrate then mining
justifies. A value is "never" when it did not happen within the run (60
further days at most); such runs are counted and named in the cell.

**Runs and intervals.** Every cell is run with seeds that depend only on
the experiment, the setting and the run number, so all candidates see the
same random draws and a rerun gives the same numbers whatever the number of
processes. Intervals are 95 % Student-t intervals of the mean over the runs
of a cell. Runs per cell and running times:

| experiment | cells | runs per cell | seconds on this machine (6 processes) | command |
|---|---:|---:|---:|---|
| `repro` | 1 | expectation | 24 | `python -m diffsim run repro` |
| `screen` | 78 | expectation | 2 | `python -m diffsim run screen` |
| `steady` | 78 | 40 | 106 | `python -m diffsim run steady` |
| `lower` | 78 | expectation | 1327 | `python -m diffsim run lower` |
| `work` | 78 | expectation | 166 | `python -m diffsim run work` |
| `launch` | 132 | 100 | 160 | `python -m diffsim run launch` |
| `joinleave` | 400 | 100 | 223 | `python -m diffsim run joinleave` |
| `launchattack` | 480 | 100 | 177 | `python -m diffsim run launchattack` |
| `shares` | 270 | 100 | 174 | `python -m diffsim run shares` |
| `extreme` | 40 | 100 | 15 | `python -m diffsim run extreme` |
| `hop` | 180 | 24 | 162 | `python -m diffsim run hop` |
| `split` | 90 | 100 | 70 | `python -m diffsim run split` |
| `clocks` | 36 | 16 | 11 | `python -m diffsim run clocks` |
| `workhash` | 60 | 30 | 6 | `python -m diffsim run workhash` |
| `d0` | 16 | 100 | 26 | `python -m diffsim run d0` |
| `tau` | 80 | 100 | 14 | `python -m diffsim run tau` |

**Expectation model.** `diffsim/auditmodel.py` is a line-by-line port of the
audit's two models (`join_and_leave`, `mean_interval` in
`crates/qubiqoin-core/tests/audit_structures.rs`) that accepts any rule.
It is used for the screening of section 5.1 and for the check below.

## 3. Checks of the instrument

64 unit tests (`python -m unittest discover -s tests -t .`); the README
lists what they cover. The ones that tie the simulator to the audit:

### 3.1 The audit's numbers are reproduced

For the present rule the port gives the audit's table to the printed digit,
and the Poisson runs are next to it. With random block times the backdated
rows with moderate `m` are about twice as bad as the expectation model
says, because the attacker's real share of blocks varies and the clamp
loses time whenever honest blocks happen to be far apart.

| m | hours | timestamps | audit: peak | audit: first block | audit: next 90 | expectation model here: peak | first block | next 90 | Poisson: peak | Poisson: first block (h) | Poisson: next 90 (h) |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 5 | 6 | true | 6.0 x | 0.10 h | 3.4 h | 6.0 x | 0.10 h | 3.4 h | 7.4 [7.3, 7.5] | 0.10 [0.10, 0.10] | 3.8 [3.7, 3.8] |
| 5 | 6 | backdated | 6.4 x | 0.10 h | 3.4 h | 6.4 x | 0.10 h | 3.4 h | 30.0 [26.2, 33.8] | 0.43 [0.37, 0.48] | 8.8 [8.3, 9.3] |
| 10 | 2 | true | 10.7 x | 0.18 h | 4.6 h | 10.7 x | 0.18 h | 4.6 h | 11.7 [11.5, 12.0] | 0.18 [0.17, 0.18] | 5.4 [5.3, 5.5] |
| 10 | 2 | backdated | 25.7 x | 0.38 h | 7.0 h | 25.7 x | 0.38 h | 7.0 h | 53.3 [47.1, 59.4] | 0.80 [0.70, 0.91] | 11.3 [10.7, 12.0] |
| 10 | 6 | true | 11.0 x | 0.18 h | 4.8 h | 11.0 x | 0.18 h | 4.8 h | 13.5 [13.3, 13.7] | 0.19 [0.18, 0.19] | 5.6 [5.5, 5.8] |
| 10 | 6 | backdated | 66.1 x | 0.97 h | 15.9 h | 66.1 x | 0.97 h | 15.9 h | 135.0 [114.6, 155.5] | 2.06 [1.72, 2.41] | 25.2 [23.1, 27.4] |
| 10 | 12 | true | not printed |  |  | 11.0 x | 0.18 h | 4.8 h | 14.2 [14.0, 14.4] | 0.19 [0.18, 0.19] | 5.7 [5.6, 5.8] |
| 10 | 12 | backdated | 124.3 x | 1.94 h | 30.9 h | 124.3 x | 1.94 h | 30.9 h | 267.3 [232.3, 302.2] | 4.01 [3.45, 4.57] | 46.5 [43.2, 49.9] |
| 20 | 2 | true | not printed |  |  | 20.4 x | 0.34 h | 7.4 h | 22.7 [22.2, 23.1] | 0.34 [0.34, 0.35] | 8.7 [8.4, 8.9] |
| 20 | 2 | backdated | 104.4 x | 1.58 h | 18.4 h | 104.4 x | 1.58 h | 18.4 h | 168.6 [153.6, 183.7] | 2.63 [2.36, 2.90] | 24.1 [22.5, 25.8] |
| 20 | 6 | true | not printed |  |  | 21.0 x | 0.35 h | 7.7 h | 26.2 [25.7, 26.6] | 0.35 [0.35, 0.36] | 9.1 [8.9, 9.3] |
| 20 | 6 | backdated | 313.7 x | 5.23 h | 56.1 h | 313.7 x | 5.23 h | 56.1 h | 538.9 [482.3, 595.5] | 8.54 [7.56, 9.53] | 70.6 [64.7, 76.4] |
| 100 | 2 | true | 98.5 x | 1.64 h | 32.1 h | 98.5 x | 1.64 h | 32.1 h | 110.0 [107.7, 112.2] | 1.68 [1.65, 1.72] | 35.3 [34.2, 36.3] |
| 100 | 2 | backdated | 1398.6 x | 23.31 h | 155.1 h | 1398.6 x | 23.31 h | 155.1 h | 1283.2 [1212.8, 1353.6] | 21.32 [20.14, 22.50] | 144.2 [134.5, 153.9] |

| quantity | audit report | this simulator |
|---|---|---|
| difficulties of blocks 1 to 14 stamped "median plus one" from the devnet genesis | 200, 200, 200, 200, 200, 200, 2,333, 5,768, 13,079, 27,629, 55,009, 104,150, 188,832, 329,704 | 200, 200, 200, 200, 200, 200, 2,333, 5,768, 13,079, 27,629, 55,009, 104,150, 188,832, 329,704 |
| blocks 16 and 20 as multiples of the initial difficulty | 4,567 and 26,086 | 4,567 and 26,086 |
| 53 timestamp strategies: honest, fastest | 60.00 s, 59.97 s | 60.00 s, 59.97 s (honest, the latest every 3 blocks) |

The ignored Rust test `qbq_c_2_...` states the property a fix must
satisfy: under "ten times the hashrate for six hours" the difficulty with
the lowest valid timestamps stays within twice what true timestamps give.
Section 5.1 evaluates exactly that calculation for every candidate.

## 4. Candidates: exact definitions

Notation: `T = 60`. `history` is the list of (timestamp, difficulty) of the
chain ending with the parent; the genesis block is entry 0. `initial` is the
network's initial difficulty. All arithmetic is on unsigned integers unless
a value is called signed; "limited to [1, 2^128 - 1]" means saturating.

### 4.1 Timestamp rules (8.2 rule 2)

| timestamp rule | a block's timestamp must satisfy |
|---|---|
| `mtp` | timestamp > median of last 11 (current) |
| `nondec` | current, and timestamp >= parent's |
| `strict` | timestamp > parent's (replaces the median) |
| `back300` | current, and timestamp >= parent's - 300 |

The upper bound (rule 3: at most 300 seconds ahead of the node's clock) is
the same in all four. `nondec` and `back300` keep the median rule and add a
second condition; `strict` replaces it (a timestamp above the parent's is
above the median).

### 4.2 Difficulty rules

| difficulty rule | definition in short (exact text in section 4) |
|---|---|
| `current` | current rule (LWMA-1, clamp 360 s, floor n*n*T/20) |
| `lwma-c600` | LWMA, clamp 600 s |
| `lwma-c1800` | LWMA, clamp 1800 s |
| `lwma-c3600` | LWMA, clamp 3600 s |
| `lwma-cnone` | LWMA, no upper clamp |
| `lwma-cnone-ms15` | LWMA, no clamp, solve time at least 15 s |
| `lwma-cnone-ms30` | LWMA, no clamp, solve time at least 30 s |
| `lwma-c3600-ms30` | LWMA, clamp 3600 s, solve time at least 30 s |
| `lwma-cnone-f8` | LWMA, no clamp, floor n*n*T/8 |
| `lwma-cnone-f4` | LWMA, no clamp, floor n*n*T/4 |
| `lwma-cnone-s1.5` | LWMA, no clamp, at most 1.5 times the parent |
| `lwma-cnone-s2` | LWMA, no clamp, at most 2 times the parent |
| `lwma-cnone-s3` | LWMA, no clamp, at most 3 times the parent |
| `lwma-c360-pad` | LWMA, clamp 360 s, padded window |
| `lwma-c3600-pad` | LWMA, clamp 3600 s, padded window |
| `lwma-cnone-pad` | LWMA, no clamp, padded window |
| `lwma-cnone-f4-pad` | LWMA, no clamp, floor n*n*T/4, padded window |
| `lwma1-guess90` | LWMA-1 as published: initial difficulty for the first 90 blocks |
| `lwma-signed-pm6T` | LWMA, signed solve times clamped to +-360 s |
| `lwma-signed` | LWMA, signed solve times, no clamp |
| `asert-g-900` | ASERT, anchored at genesis, half-life 900 s |
| `asert-g-1800` | ASERT, anchored at genesis, half-life 1800 s |
| `asert-g-3600` | ASERT, anchored at genesis, half-life 3600 s |
| `asert-g-7200` | ASERT, anchored at genesis, half-life 7200 s |
| `asert-b1-900` | ASERT, anchored at block 1, half-life 900 s |
| `asert-b1-1800` | ASERT, anchored at block 1, half-life 1800 s |
| `asert-b1-2700` | ASERT, anchored at block 1, half-life 2700 s |
| `asert-b1-3600` | ASERT, anchored at block 1, half-life 3600 s |
| `asert-b1-7200` | ASERT, anchored at block 1, half-life 7200 s |
| `wtema-30` | WTEMA, N = 30 |
| `wtema-45` | WTEMA, N = 45 |
| `wtema-60` | WTEMA, N = 60 |
| `wtema-90` | WTEMA, N = 90 |
| `wtema-120` | WTEMA, N = 120 |
| `wtema-60-cap3600` | WTEMA, N = 60, solve time at most 3600 s |

**The LWMA family** (`current`, `lwma-*`). With `len` history entries: if
`len < 7` the result is `initial`. Otherwise `n = min(len - 1, 90)`, the
last `n + 1` entries are numbered `0..n`, and

    t_i     = max(t_i, t_{i-1} + m)            for i = 1..n     (m = 1; "ms15", "ms30": m = 15, 30)
    solve_i = min(t_i - t_{i-1}, C)                               (C = 360; "c600" .. "c3600"; "cnone": no bound)
    weighted = max( sum of solve_i * i, n*n*T*a/b, 1 )            (a/b = 1/20; "f8": 1/8; "f4": 1/4)
    sum_d    = sum of difficulty_i, i = 1..n, saturating
    next     = max(1, sat(sat(sum_d * T) * (n + 1)) / (2 * weighted))
    "s1.5", "s2", "s3": next = min(next, parent.difficulty * 3/2, * 2, * 3)

- `pad`: the window always has 90 solve times; entries before block 1, the
  genesis block included, are replaced by virtual blocks exactly `T` apart
  ending `T` before block 1, with difficulty `initial`; block 1 has
  `initial`. The short window disappears.
- `lwma1-guess90`: LWMA-1 as Zawy published it handles the start by
  returning the initial difficulty until a full window exists (`len < 91`).
- `lwma-signed-pm6T`, `lwma-signed`: the timestamp handling of the older
  published LWMA versions: solve times are the raw signed differences,
  clamped to `[-360, 360]` or not at all, and timestamps are not made
  increasing. (Zawy's later LWMA-1 is the present rule's handling.)

**ASERT** (`asert-g-TAU`, `asert-b1-TAU`), the absolute exponential rule
(aserti3-2d, Bitcoin Cash November 2020), half-life `TAU` seconds:

    next = initial * 2^( x / TAU )
    x    = h*T - (t_h - t_0)                  anchored at genesis: h, t_h parent height and timestamp
    x    = (h - 1)*T - (t_h - t_1)            anchored at block 1 (blocks 1 and 2 have `initial`)

    exponent = floor( x * 65536 / TAU )                         (signed; floor also when negative)
    shifts   = floor( exponent / 65536 );  frac = exponent - shifts * 65536
    factor   = 65536 + ( (195766423245049*frac + 971821376*frac^2 + 5127*frac^3 + 2^47) >> 48 )
    next     = floor( initial * factor * 2^shifts / 65536 ), limited to [1, 2^128 - 1]

**WTEMA** (`wtema-N`), the relative exponential moving average in rational
form. Blocks 1 and 2 have `initial`. For a parent at height 2 or more with
difficulty `D` and `s = parent.timestamp - grandparent.timestamp`:

    den  = max( (N - 1)*T + s, T )            (s is signed under the median rule; s >= 0 under nondec)
    next = ceil( D * N * T / den ), limited to [1, 2^128 - 1]

`wtema-60-cap3600` limits `s` to 3,600 from above.

### 4.3 Arithmetic, history, start

| Family | Widest intermediate value | Saturates | Heights 0, 1, 2 and short history | History a validator needs | Headers alone |
|---|---|---|---|---|---|
| LWMA with clamp (present rule) | `weighted <= 360 * 4095`; `sum_d * 60 * 91` | from a window sum of about `2^115` (the three saturating operations of specification section 1) | blocks 1 to 6: `initial`; block 7 uses a window of 6, growing to 90 at block 91; this short window is where one step can be 11.66 times | 91 (timestamp, difficulty); the store hands the core exactly these | yes |
| LWMA without clamp | `weighted < 2^64 * 4095 < 2^76` | as above | as above; `pad`: block 1 `initial`, every later block a full virtual window | 91; `pad` also the constant `initial`, already a parameter | yes |
| ASERT at genesis | `x` signed, below `2^71` in size; `x * 65536` below `2^87`; `initial * factor < 2^145` | result limited; the product needs 256-bit arithmetic or a split multiplication | block 1 already depends on the genesis timestamp: a chain started `g` seconds after it starts `2^(g/TAU)` times too easy | parent height and timestamp, and the genesis timestamp (a constant) | yes |
| ASERT at block 1 | as above | as above | blocks 1 and 2: `initial`; the genesis timestamp is not used | parent height and timestamp, and the timestamp of block 1, which is NOT among the 91 entries the store hands over: it must be kept or looked up | yes, given the header of block 1 of the same branch |
| WTEMA | `den < 2^65`; `D * N * T` up to `2^140` | result limited; the division can be done in 128 bits (section 9.2) | blocks 1 and 2: `initial`; from block 3 the rule is complete: there is no short window | parent (timestamp, difficulty) and the grandparent's timestamp; the median rule still needs 11 timestamps | yes, from the two preceding headers |

No candidate uses floating point. Every candidate keeps the difficulty of a
perfectly regular chain unchanged and stays within `[1, 2^128 - 1]` on
extreme inputs (`tests/test_rules.py`).

## 5. Screening: all candidates

### 5.1 The audit's calculation for every candidate (expectation model)

Honest hashrate 1; a miner with `m` times that joins for some hours and
leaves; it finds exactly `m` of every `m + 1` blocks and stamps them with
the true time or with the lowest valid timestamp. "QBQ-C-2 test passes"
is the assertion of the ignored Rust test (ratio at most 2). The last three
columns are a chain from genesis in which every block carries the lowest
valid timestamp: how far the difficulty is above the initial one at blocks
14 and 20, and the largest step from one block to the next.

| candidate | m=10, 6 h: peak, true | peak, lowest stamps | ratio | QBQ-C-2 test passes | next 90 after (h) | m=100, 2 h, true: first block (h) | next 90 (h) | m=100, 2 h, lowest: peak | first block (h) | next 90 (h) | from genesis, lowest stamps: block 14 / initial | block 20 / initial | largest step |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 11.0 | 66.1 | 6.01 | **no** | 15.9 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1,649 | 26,086 | 11.66 |
| `current|nondec` | 11.0 | 67.1 | 6.09 | **no** | 16.1 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1,649 | 26,086 | 11.66 |
| `lwma-c600|mtp` | 11.0 | 18.0 | 1.64 | yes | 5.4 | 1.64 | 22.4 | 1399 | 23.31 | 96.2 | 1,649 | 26,086 | 11.66 |
| `lwma-c600|nondec` | 11.0 | 18.1 | 1.65 | yes | 5.4 | 1.64 | 22.4 | 1399 | 23.31 | 96.2 | 1,649 | 26,086 | 11.66 |
| `lwma-c1800|mtp` | 11.0 | 12.2 | 1.11 | yes | 4.4 | 1.64 | 14.5 | 1399 | 23.31 | 51.7 | 1,649 | 26,086 | 11.66 |
| `lwma-c1800|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 14.5 | 1399 | 23.31 | 51.7 | 1,649 | 26,086 | 11.66 |
| `lwma-c3600|mtp` | 11.0 | 12.0 | 1.09 | yes | 4.3 | 1.64 | 13.4 | 1399 | 23.31 | 45.7 | 1,649 | 26,086 | 11.66 |
| `lwma-c3600|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 13.4 | 1399 | 23.31 | 45.7 | 1,649 | 26,086 | 11.66 |
| `lwma-cnone|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1,649 | 26,086 | 11.66 |
| `lwma-cnone|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1,649 | 26,086 | 11.66 |
| `lwma-cnone-ms15|mtp` | 11.0 | 11.9 | 1.08 | yes | 3.6 | 1.63 | 12.9 | 471 | 7.85 | 20.4 | 26.65 | 73.29 | 4.00 |
| `lwma-cnone-ms15|nondec` | 11.0 | 12.1 | 1.10 | yes | 4.5 | 1.63 | 12.9 | 528 | 8.79 | 21.2 | 26.65 | 73.29 | 4.00 |
| `lwma-cnone-ms30|mtp` | 11.1 | 11.8 | 1.06 | yes | 3.6 | 1.66 | 12.8 | 160 | 1.16 | 10.7 | 4.00 | 5.71 | 2.00 |
| `lwma-cnone-ms30|nondec` | 11.1 | 12.0 | 1.08 | yes | 4.5 | 1.66 | 12.8 | 167 | 1.36 | 12.2 | 4.00 | 5.71 | 2.00 |
| `lwma-c3600-ms30|mtp` | 11.1 | 11.8 | 1.06 | yes | 4.3 | 1.66 | 13.4 | 160 | 1.30 | 11.6 | 4.00 | 5.71 | 2.00 |
| `lwma-c3600-ms30|nondec` | 11.1 | 12.0 | 1.08 | yes | 4.5 | 1.66 | 13.4 | 167 | 1.36 | 12.7 | 4.00 | 5.71 | 2.00 |
| `lwma-cnone-f8|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 542 | 9.03 | 21.2 | 37.35 | 109 | 4.67 |
| `lwma-cnone-f8|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 560 | 9.34 | 21.8 | 37.35 | 109 | 4.67 |
| `lwma-cnone-f4|mtp` | 11.0 | 11.9 | 1.08 | yes | 3.6 | 1.64 | 12.7 | 221 | 3.68 | 15.1 | 5.04 | 7.37 | 2.33 |
| `lwma-cnone-f4|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.7 | 225 | 3.75 | 15.5 | 5.04 | 7.37 | 2.33 |
| `lwma-cnone-s1.5|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 25.61 | 292 | 1.50 |
| `lwma-cnone-s1.5|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 25.61 | 292 | 1.50 |
| `lwma-cnone-s2|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 208 | 3,292 | 2.00 |
| `lwma-cnone-s2|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 208 | 3,292 | 2.00 |
| `lwma-cnone-s3|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 638 | 10,096 | 3.00 |
| `lwma-cnone-s3|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 638 | 10,096 | 3.00 |
| `lwma-c360-pad|mtp` | 11.0 | 66.1 | 6.01 | **no** | 15.9 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1.34 | 1.61 | 1.17 |
| `lwma-c360-pad|nondec` | 11.0 | 67.1 | 6.09 | **no** | 16.1 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1.34 | 1.61 | 1.17 |
| `lwma-c3600-pad|mtp` | 11.0 | 12.0 | 1.09 | yes | 4.3 | 1.64 | 13.4 | 1399 | 23.31 | 45.7 | 1.34 | 1.61 | 1.17 |
| `lwma-c3600-pad|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 13.4 | 1399 | 23.31 | 45.7 | 1.34 | 1.61 | 1.17 |
| `lwma-cnone-pad|mtp` | 11.0 | 12.0 | 1.09 | yes | 3.6 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1.34 | 1.61 | 1.17 |
| `lwma-cnone-pad|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1.34 | 1.61 | 1.17 |
| `lwma-cnone-f4-pad|mtp` | 11.0 | 11.9 | 1.08 | yes | 3.6 | 1.64 | 12.7 | 221 | 3.68 | 15.1 | 1.34 | 1.61 | 1.04 |
| `lwma-cnone-f4-pad|nondec` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.7 | 225 | 3.75 | 15.5 | 1.34 | 1.61 | 1.04 |
| `lwma1-guess90|mtp` | 11.0 | 66.1 | 6.01 | **no** | 15.9 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1.00 | 1.00 | 10.11 |
| `lwma1-guess90|nondec` | 11.0 | 67.1 | 6.09 | **no** | 16.1 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1.00 | 1.00 | 10.11 |
| `lwma-signed-pm6T|mtp` | 11.0 | 496.3 | 45.07 | **no** | 58.0 | 1.64 | 32.1 | 1450 | 24.16 | 165.6 | 1,649 | 26,086 | 11.66 |
| `lwma-signed-pm6T|nondec` | 11.0 | 69.1 | 6.28 | **no** | 17.3 | 1.64 | 32.1 | 1417 | 23.62 | 161.6 | 1,649 | 26,086 | 11.66 |
| `lwma-signed|mtp` | 11.0 | 467.0 | 42.42 | **no** | 14.1 | 1.64 | 12.8 | 1450 | 24.16 | 34.8 | 1,649 | 26,086 | 11.66 |
| `lwma-signed|nondec` | 11.0 | 12.5 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1417 | 23.62 | 34.3 | 1,649 | 26,086 | 11.66 |
| `asert-g-900|mtp` | 11.0 | 218.5 | 19.85 | **no** | 3.7 | 1.68 | 3.2 | 603 | 10.05 | 10.1 | 1.81 | 2.40 | 1.05 |
| `asert-g-900|nondec` | 11.0 | 13.8 | 1.26 | yes | 2.3 | 1.68 | 3.2 | 529 | 8.82 | 8.8 | 1.81 | 2.40 | 1.05 |
| `asert-g-1800|mtp` | 11.0 | 102.3 | 9.30 | **no** | 1.7 | 1.60 | 4.7 | 296 | 4.93 | 5.0 | 1.34 | 1.54 | 1.03 |
| `asert-g-1800|nondec` | 11.0 | 12.4 | 1.13 | yes | 3.1 | 1.60 | 4.7 | 232 | 3.87 | 4.4 | 1.34 | 1.54 | 1.03 |
| `asert-g-3600|mtp` | 10.9 | 51.3 | 4.69 | **no** | 1.6 | 1.30 | 7.2 | 147 | 2.44 | 6.1 | 1.16 | 1.24 | 1.01 |
| `asert-g-3600|nondec` | 10.9 | 11.6 | 1.06 | yes | 4.3 | 1.30 | 7.2 | 107 | 1.78 | 6.8 | 1.16 | 1.24 | 1.01 |
| `asert-g-7200|mtp` | 9.9 | 25.6 | 2.59 | **no** | 3.4 | 0.89 | 10.5 | 74 | 1.24 | 9.4 | 1.07 | 1.11 | 1.01 |
| `asert-g-7200|nondec` | 9.9 | 10.1 | 1.03 | yes | 5.9 | 0.89 | 10.5 | 61 | 1.02 | 10.2 | 1.07 | 1.11 | 1.01 |
| `asert-b1-900|mtp` | 11.0 | 218.5 | 19.85 | **no** | 3.7 | 1.68 | 3.2 | 603 | 10.05 | 10.1 | 1.74 | 2.29 | 1.05 |
| `asert-b1-900|nondec` | 11.0 | 13.8 | 1.26 | yes | 2.3 | 1.68 | 3.2 | 529 | 8.82 | 8.8 | 1.74 | 2.29 | 1.05 |
| `asert-b1-1800|mtp` | 11.0 | 102.3 | 9.30 | **no** | 1.7 | 1.60 | 4.7 | 296 | 4.93 | 5.0 | 1.31 | 1.51 | 1.03 |
| `asert-b1-1800|nondec` | 11.0 | 12.4 | 1.13 | yes | 3.1 | 1.60 | 4.7 | 232 | 3.87 | 4.4 | 1.31 | 1.51 | 1.03 |
| `asert-b1-2700|mtp` | 11.0 | 68.2 | 6.20 | **no** | 1.4 | 1.45 | 6.0 | 194 | 3.23 | 5.0 | 1.20 | 1.31 | 1.02 |
| `asert-b1-2700|nondec` | 11.0 | 11.9 | 1.08 | yes | 3.7 | 1.45 | 6.0 | 148 | 2.46 | 5.6 | 1.20 | 1.31 | 1.02 |
| `asert-b1-3600|mtp` | 10.9 | 51.3 | 4.69 | **no** | 1.6 | 1.30 | 7.2 | 147 | 2.44 | 6.1 | 1.15 | 1.23 | 1.01 |
| `asert-b1-3600|nondec` | 10.9 | 11.6 | 1.06 | yes | 4.3 | 1.30 | 7.2 | 107 | 1.78 | 6.8 | 1.15 | 1.23 | 1.01 |
| `asert-b1-7200|mtp` | 9.9 | 25.6 | 2.59 | **no** | 3.4 | 0.89 | 10.5 | 74 | 1.24 | 9.4 | 1.07 | 1.10 | 1.01 |
| `asert-b1-7200|nondec` | 9.9 | 10.1 | 1.03 | yes | 5.9 | 0.89 | 10.5 | 61 | 1.02 | 10.2 | 1.07 | 1.10 | 1.01 |
| `wtema-30|mtp` | 11.0 | 961.7 | 87.42 | **no** | 19.2 | 1.67 | 4.9 | 448 | 7.47 | 10.6 | 1.53 | 1.90 | 1.04 |
| `wtema-30|nondec` | 11.0 | 15.5 | 1.41 | yes | 2.8 | 1.67 | 4.9 | 426 | 7.11 | 10.3 | 1.53 | 1.90 | 1.04 |
| `wtema-45|mtp` | 11.0 | 684.9 | 62.25 | **no** | 15.5 | 1.59 | 5.8 | 2504 | 41.74 | 46.3 | 1.33 | 1.54 | 1.03 |
| `wtema-45|nondec` | 11.0 | 13.8 | 1.26 | yes | 3.3 | 1.59 | 5.8 | 244 | 4.06 | 8.2 | 1.33 | 1.54 | 1.03 |
| `wtema-60|mtp` | 11.0 | 1965.3 | 178.63 | **no** | 38.2 | 1.49 | 6.6 | 4161 | 69.35 | 75.1 | 1.25 | 1.40 | 1.02 |
| `wtema-60|nondec` | 11.0 | 13.0 | 1.19 | yes | 3.8 | 1.49 | 6.6 | 142 | 2.37 | 7.4 | 1.25 | 1.40 | 1.02 |
| `wtema-90|mtp` | 10.9 | 493.6 | 45.25 | **no** | 15.1 | 1.28 | 8.0 | 4859 | 80.98 | 89.2 | 1.18 | 1.27 | 1.01 |
| `wtema-90|nondec` | 10.9 | 12.1 | 1.11 | yes | 4.6 | 1.28 | 8.0 | 113 | 1.89 | 8.5 | 1.18 | 1.27 | 1.01 |
| `wtema-120|mtp` | 10.6 | 3518.2 | 331.17 | **no** | 69.0 | 1.11 | 9.2 | 215 | 3.59 | 12.3 | 1.12 | 1.18 | 1.01 |
| `wtema-120|nondec` | 10.6 | 11.4 | 1.08 | yes | 5.2 | 1.11 | 9.2 | 90 | 1.50 | 9.5 | 1.12 | 1.18 | 1.01 |
| `wtema-60-cap3600|mtp` | 11.0 | 3283.0 | 298.38 | **no** | 114.1 | 1.49 | 6.9 | 6193 | 103.22 | 211.9 | 1.25 | 1.40 | 1.02 |
| `wtema-60-cap3600|nondec` | 11.0 | 13.0 | 1.19 | yes | 3.8 | 1.49 | 6.9 | 142 | 2.37 | 8.7 | 1.25 | 1.40 | 1.02 |
| `current|strict` | 11.0 | 67.1 | 6.09 | **no** | 16.1 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1,649 | 26,086 | 11.66 |
| `current|back300` | 11.0 | 66.1 | 6.01 | **no** | 15.9 | 1.64 | 32.1 | 1399 | 23.31 | 155.1 | 1,649 | 26,086 | 11.66 |
| `lwma-cnone|strict` | 11.0 | 12.4 | 1.13 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1,649 | 26,086 | 11.66 |
| `lwma-cnone|back300` | 11.0 | 12.2 | 1.11 | yes | 4.4 | 1.64 | 12.8 | 1399 | 23.31 | 33.9 | 1,649 | 26,086 | 11.66 |
| `asert-b1-3600|strict` | 10.9 | 11.6 | 1.06 | yes | 4.3 | 1.30 | 7.2 | 106 | 1.77 | 6.8 | 1.15 | 1.23 | 1.01 |
| `asert-b1-3600|back300` | 10.9 | 12.4 | 1.14 | yes | 4.0 | 1.30 | 7.2 | 103 | 1.55 | 6.5 | 1.15 | 1.23 | 1.01 |
| `wtema-60|strict` | 11.0 | 13.0 | 1.18 | yes | 3.8 | 1.49 | 6.6 | 142 | 2.37 | 7.4 | 1.25 | 1.40 | 1.02 |
| `wtema-60|back300` | 11.0 | 31.0 | 2.81 | **no** | 4.5 | 1.49 | 6.6 | 186 | 2.16 | 7.2 | 1.25 | 1.40 | 1.02 |

What this shows:

- Raising the clamp fixes the ratio at `m = 10` (1.6 at 600 seconds, 1.1
  from 1,800 seconds) but not at `m = 100`, where the peak is unchanged
  (1,399 x): there the backdating miner finds a hundred blocks between two
  honest ones and the window floor, not the clamp, is what lets the
  difficulty climb.
- A lower bound on solve times, a higher floor or a step limit reduce the
  climb at launch, and the padded window removes the short window. With a
  full window only the lower bound and the floor change the `m = 100`
  peak (160 to 540 x instead of 1,399 x). Section 5.3 disqualifies the
  lower bound of 30 seconds. The floor `n*n*T/4` survives; with the padded
  window and the rule `nondec` it is the best LWMA variant and was
  shortlisted (`lwma-cnone-f4-pad|nondec`).
- `timestamp > parent's` instead of the median changes nothing for the
  present rule, as the audit says.
- ASERT and WTEMA fail the test under the median rule (a backdated block
  followed by an honest one is counted as a very long solve time and a
  short one, which these rules do not treat symmetrically) and pass it
  under `nondec`. With `back300` they pass only partly.

### 5.2 Steady state (Poisson, constant hashrate)

6,000 blocks per run, the first 1,000 left out. The timestamp rule makes no
difference with true timestamps; the rows are for the median rule.

| difficulty rule | mean block time (s) | bias against 60 s (%) | sd of block time (s) | sd of log difficulty (%) | blocks with difficulty off by more than 20 % (%) | 99th percentile of block time (s) |
|---|---:|---:|---:|---:|---:|---:|
| `current` | 60.58 [60.54, 60.62] | 0.96 [0.90, 1.03] | 61.4 [61.1, 61.7] | 10.4 [10.2, 10.6] | 6.1 [5.5, 6.6] | 284 [281, 286] |
| `lwma-c600` | 60.39 [60.37, 60.41] | 0.65 [0.61, 0.69] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-c1800` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-c3600` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-ms15` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-ms30` | 60.37 [60.35, 60.39] | 0.62 [0.58, 0.66] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.0 [5.4, 6.6] | 283 [281, 285] |
| `lwma-c3600-ms30` | 60.37 [60.35, 60.39] | 0.62 [0.58, 0.66] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.0 [5.4, 6.6] | 283 [281, 285] |
| `lwma-cnone-f8` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-f4` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-s1.5` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-s2` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-s3` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-c360-pad` | 60.58 [60.54, 60.62] | 0.96 [0.90, 1.03] | 61.4 [61.1, 61.7] | 10.4 [10.2, 10.6] | 6.1 [5.5, 6.6] | 284 [281, 286] |
| `lwma-c3600-pad` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-pad` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma-cnone-f4-pad` | 60.38 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `lwma1-guess90` | 60.58 [60.54, 60.62] | 0.96 [0.90, 1.03] | 61.4 [61.1, 61.7] | 10.4 [10.2, 10.6] | 6.1 [5.5, 6.6] | 284 [281, 286] |
| `lwma-signed-pm6T` | 60.58 [60.54, 60.62] | 0.96 [0.90, 1.03] | 61.4 [61.1, 61.7] | 10.4 [10.2, 10.6] | 6.1 [5.5, 6.6] | 284 [281, 286] |
| `lwma-signed` | 60.39 [60.36, 60.41] | 0.64 [0.60, 0.68] | 61.2 [60.9, 61.5] | 10.5 [10.3, 10.7] | 6.1 [5.5, 6.6] | 283 [281, 285] |
| `asert-g-900` | 60.00 [59.98, 60.01] | -0.01 [-0.03, 0.02] | 61.6 [61.3, 61.9] | 15.5 [15.3, 15.7] | 19.5 [18.9, 20.1] | 286 [284, 289] |
| `asert-g-1800` | 60.00 [59.97, 60.02] | -0.01 [-0.04, 0.03] | 60.8 [60.6, 61.1] | 10.8 [10.6, 11.0] | 6.4 [5.9, 7.0] | 281 [279, 284] |
| `asert-g-3600` | 59.99 [59.96, 60.03] | -0.01 [-0.06, 0.04] | 60.5 [60.2, 60.7] | 7.5 [7.3, 7.7] | 0.9 [0.6, 1.2] | 279 [277, 281] |
| `asert-g-7200` | 60.00 [59.95, 60.04] | -0.01 [-0.09, 0.07] | 60.3 [60.1, 60.5] | 5.2 [5.0, 5.4] | 0.0 [-0.0, 0.1] | 277 [275, 279] |
| `asert-b1-900` | 60.00 [59.98, 60.01] | -0.01 [-0.03, 0.02] | 61.6 [61.3, 61.9] | 15.5 [15.3, 15.7] | 19.5 [18.9, 20.1] | 286 [284, 289] |
| `asert-b1-1800` | 60.00 [59.97, 60.02] | -0.01 [-0.04, 0.03] | 60.8 [60.6, 61.1] | 10.8 [10.6, 11.0] | 6.4 [5.9, 7.0] | 281 [279, 284] |
| `asert-b1-2700` | 59.99 [59.97, 60.02] | -0.01 [-0.06, 0.04] | 60.6 [60.3, 60.8] | 8.7 [8.5, 9.0] | 2.3 [1.9, 2.7] | 280 [278, 282] |
| `asert-b1-3600` | 59.99 [59.96, 60.03] | -0.01 [-0.06, 0.04] | 60.5 [60.2, 60.7] | 7.5 [7.3, 7.7] | 0.9 [0.6, 1.2] | 279 [277, 281] |
| `asert-b1-7200` | 60.00 [59.95, 60.04] | -0.01 [-0.09, 0.07] | 60.3 [60.1, 60.5] | 5.2 [5.0, 5.4] | 0.0 [-0.0, 0.1] | 277 [275, 279] |
| `wtema-30` | 61.02 [61.00, 61.05] | 1.70 [1.67, 1.74] | 62.2 [61.9, 62.5] | 13.0 [12.7, 13.2] | 12.9 [12.2, 13.6] | 289 [286, 291] |
| `wtema-45` | 60.67 [60.65, 60.70] | 1.12 [1.08, 1.16] | 61.5 [61.2, 61.8] | 10.5 [10.3, 10.7] | 6.3 [5.7, 6.9] | 284 [282, 286] |
| `wtema-60` | 60.50 [60.47, 60.53] | 0.84 [0.79, 0.88] | 61.1 [60.9, 61.4] | 9.1 [8.9, 9.3] | 3.2 [2.7, 3.7] | 283 [280, 285] |
| `wtema-90` | 60.33 [60.30, 60.36] | 0.55 [0.49, 0.61] | 60.8 [60.6, 61.0] | 7.3 [7.1, 7.6] | 0.9 [0.6, 1.2] | 280 [278, 283] |
| `wtema-120` | 60.25 [60.21, 60.29] | 0.41 [0.34, 0.48] | 60.6 [60.4, 60.9] | 6.3 [6.1, 6.5] | 0.3 [0.1, 0.5] | 279 [277, 281] |
| `wtema-60-cap3600` | 60.50 [60.47, 60.53] | 0.84 [0.79, 0.88] | 61.1 [60.9, 61.4] | 9.1 [8.9, 9.3] | 3.2 [2.7, 3.7] | 283 [280, 285] |

The present rule runs about 1 % slow. The exponential rules have a
bias of roughly `1/N` (WTEMA) or none (ASERT, which is anchored to the
schedule). The spread of the difficulty depends only on the averaging
length: `wtema-45`, `asert-*-1800` and the present rule are equally
nervous; `wtema-60` is a little calmer, `wtema-90` and `asert-*-3600`
calmer still.

### 5.3 Can timestamps make blocks come faster? (scenario f)

One miner has all of the hashrate and chooses every timestamp. After 300
honest blocks the strategy starts and blocks per true time are counted from
its first block on, so a strategy that stalls the chain and then collects a
burst is charged for the stall. Step 1, expectation model: about 400
strategies per candidate (the audit's 53, the parametric families, random
variations of the best three). Step 2, Poisson: the best five and seven
fixed strategies on 4 seeds, variations of the best. Step 3: the best two
again on 12 fresh seeds that were used for no choice; the table gives that
result. Last column of numbers: the same strategy when the strategist has
half of the hashrate and the other half stamps the true time.

A gain is against honest timestamps under the same rule. The verdict
applies the limit of the task, about one percent, to the Poisson result.

| candidate | best strategy, expectation model | gain (% more blocks per hour) | best strategy, Poisson | gain on fresh seeds (%) | the same with half of the hashrate (%) | verdict |
|---|---|---:|---|---:|---:|---|
| `current|mtp` | `saw:60:-17179:285` | +5.99 | `saw:63:-14215:294` | +0.87 [+0.71, +1.02] | -6.17 [-6.63, -5.71] | above 1 % in the expectation model only |
| `lwma-c600|mtp` | `saw:67:-34251:263` | +31.09 | `saw:67:-34251:263` | +25.20 [+24.99, +25.41] | -0.91 [-1.01, -0.82] | **disqualified** |
| `lwma-cnone|nondec` | `smooth:61` | +0.06 | `smooth:62` | +0.30 [+0.17, +0.42] | -0.02 [-0.02, -0.01] | holds |
| `lwma-cnone-pad|nondec` | `smooth:61` | +0.06 | `smooth:63` | +0.30 [+0.24, +0.37] | -0.02 [-0.02, -0.01] | holds |
| `lwma-cnone-f4-pad|nondec` | `smooth:61` | +0.06 | `smooth:63` | +0.30 [+0.24, +0.37] | -0.02 [-0.02, -0.01] | holds |
| `asert-b1-1800|nondec` | `smooth:65` | +0.06 | `look2` | +0.11 [+0.11, +0.11] | +0.05 [+0.05, +0.05] | holds |
| `asert-b1-3600|nondec` | `smooth:86` | +0.06 | `look2` | +0.11 [+0.11, +0.11] | +0.05 [+0.05, +0.05] | holds |
| `wtema-45|nondec` | `smooth:66` | +0.06 | `smooth:67` | +1.03 [+0.98, +1.08] | +0.27 [+0.25, +0.28] | at the limit |
| `wtema-60|nondec` | `smooth:61` | +0.06 | `smooth:67` | +0.78 [+0.74, +0.82] | +0.20 [+0.19, +0.21] | holds (below 1 %) |
| `wtema-90|nondec` | `smooth:68` | +0.06 | `smooth:68` | +0.53 [+0.51, +0.55] | +0.14 [+0.14, +0.15] | holds (below 1 %) |
| `lwma-c1800|mtp` | `saw:72:-223215:232` | +241.60 | `saw:79:-193648:204` | +242.17 [+235.65, +248.69] | +0.13 [+0.12, +0.14] | **disqualified** |
| `lwma-c3600|mtp` | `saw:92:-340122:279` | +737.12 | `saw:85:-370797:300` | +747.49 [+723.51, +771.47] | +0.14 [+0.13, +0.15] | **disqualified** |
| `lwma-cnone|mtp` | `hold:54:0:hi` | +2178.86 | `hold:63:0:hi` | +2279.84 [+2133.37, +2426.31] | +0.13 [+0.12, +0.15] | **disqualified** |
| `lwma-cnone-ms30|nondec` | `hold:82:1:hi` | +11.10 | `hold:84:0:hi` | +8.88 [+8.43, +9.34] | -0.04 [-0.05, -0.04] | **disqualified** |
| `wtema-60|mtp` | `hold:3:1:true` | +10.66 | `hold:6:3:true` | +4.58 [-3.71, +12.86] | -87.39 [-99.67, -75.12] | **disqualified** |
| `wtema-30|nondec` | `smooth:66` | +0.06 | `smooth:66` | +1.56 [+1.50, +1.63] | +0.38 [+0.36, +0.40] | **disqualified** |
| `asert-b1-3600|mtp` | `smooth:76` | +0.06 | `greedy` | +0.11 [+0.11, +0.11] | +0.03 [+0.03, +0.03] | holds |

All 78 candidates are in `tables.md` (table `lower`). The findings:

- **The clamp is what stops a time warp under the median rule.** With all
  of the hashrate a miner holds timestamps back for most of a window and
  then releases the true time. Without a clamp the released time counts in
  full, at the highest weight; with the clamp at 360 seconds it does not
  pay. `lwma-c600|mtp`, `lwma-c1800|mtp`, `lwma-c3600|mtp` and
  `lwma-cnone|mtp` are disqualified, and so is every other variant without
  the clamp under the median rule.
- **"Not below the parent's timestamp" closes it.** Under `nondec` no
  LWMA variant without clamp gains more than 0.4 %, except the ones with a
  lower bound on solve times of 30 seconds, which are disqualified under
  either timestamp rule (a reported solve time of 0 is then counted as 30).
- **WTEMA needs `nondec`.** Under the median rule a timestamp below the
  parent's makes the next solve time negative and the one after it large,
  which the rule does not treat symmetrically.
- **Under `nondec` the best strategy against WTEMA is to report a constant
  spacing a little above 60 seconds.** It removes the variance of the solve
  times and with it the rule's slow bias: the chain then runs at 60.0
  seconds instead of 60.5 (`wtema-60`). It does not get under 60 seconds.
  The gain is about `0.47 / N` in relative terms: `wtema-30` and `wtema-45`
  are over or at the limit, `wtema-60` and longer are under it.
- **ASERT gains nothing** beyond the five blocks that stamping 300 seconds
  ahead is worth once (300 seconds over a run: 0.06 % of 9,000 blocks,
  0.11 % of the 4,500 blocks of the look-ahead strategies).
- **The present rule.** In the expectation model the saw-tooth
  `saw:60:-17179:285` (each block's timestamp runs from 17,179 seconds
  behind the clock to 285 ahead over 60 blocks, then jumps back) gains
  6.0 %. With random block times the best of the confirmed strategies
  gains about 0.9 %. The audit's own measure (`mean_interval`, integer block
  times, second half of 6,000 blocks) gives 57.77 seconds for
  `saw:27:-7420:285` against 60.00 honest; this is asserted in
  `tests/test_scenarios.py`
  (`test_a_54th_strategy_speeds_the_current_rule_up`). It was not run in
  Rust; adding the strategy to `timestamps_cannot_talk_the_difficulty_down`
  would settle it.

These are lower bounds on what an adversary can gain: the search is
heuristic.

### 5.4 Cumulative work of a private chain (scenario i)

Work per hash is 1 under every rule and every strategy, because a block of
difficulty `d` takes `d` hashes on average and adds `d` (measured over 24
hours of private mining after 300 honest blocks, 30 runs):

| candidate \ timestamps of the private miner | `true` | `lowest` | `latest` | `alt` | `hold:89:0:hi` | `smooth:60` |
|---|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 0.998 [0.989, 1.007] | 1.022 [0.915, 1.129] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.006] | 1.009 [0.930, 1.087] | 0.998 [0.987, 1.008] |
| `lwma-c600|mtp` | 0.997 [0.988, 1.006] | 1.030 [0.920, 1.140] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.014 [0.944, 1.083] | 0.998 [0.987, 1.008] |
| `lwma-cnone|nondec` | 0.997 [0.988, 1.006] | 1.030 [0.920, 1.140] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.017 [0.991, 1.044] | 0.998 [0.987, 1.008] |
| `lwma-cnone-pad|nondec` | 0.997 [0.988, 1.006] | 1.030 [0.920, 1.140] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.017 [0.991, 1.044] | 0.998 [0.987, 1.008] |
| `lwma-cnone-f4-pad|nondec` | 0.997 [0.988, 1.006] | 0.985 [0.944, 1.027] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.007 [0.994, 1.019] | 0.998 [0.987, 1.008] |
| `asert-b1-1800|nondec` | 0.998 [0.989, 1.007] | 1.008 [0.966, 1.051] | 0.998 [0.989, 1.006] | 0.998 [0.989, 1.006] | 1.002 [0.992, 1.012] | 0.997 [0.987, 1.008] |
| `asert-b1-3600|nondec` | 0.998 [0.989, 1.007] | 0.999 [0.977, 1.022] | 0.998 [0.989, 1.006] | 0.998 [0.989, 1.007] | 1.000 [0.991, 1.009] | 0.998 [0.988, 1.008] |
| `wtema-45|nondec` | 0.998 [0.989, 1.007] | 1.005 [0.959, 1.051] | 0.997 [0.988, 1.006] | 0.998 [0.989, 1.007] | 1.014 [0.997, 1.030] | 0.997 [0.987, 1.008] |
| `wtema-60|nondec` | 0.998 [0.988, 1.007] | 0.988 [0.953, 1.022] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.007 [0.992, 1.022] | 0.997 [0.987, 1.008] |
| `wtema-90|nondec` | 0.998 [0.989, 1.007] | 0.998 [0.975, 1.020] | 0.998 [0.989, 1.007] | 0.998 [0.989, 1.007] | 1.007 [0.995, 1.018] | 0.998 [0.988, 1.007] |

What a rule can change is the variance. If timestamps let a private chain
raise its own difficulty steeply, most of its work sits in its last blocks,
and a miner with less work than the honest chain has a real chance of
finding them early. No strategy can exceed a probability equal to its
fraction of the honest work (Markov). The private miner stamps `j` blocks
with the lowest valid timestamp and all later ones 60 seconds apart; `j` is
searched. Shown: the probability that such a chain passes the work of the
honest blocks within the given fraction of their work; a value with "±" is
a Monte Carlo estimate (20,000 samples, largest term integrated exactly), a
value with "<" a Chernoff upper bound, which is rigorous for the chain
considered.

| candidate | fork at genesis, 100 honest blocks, 30 % of their work | 1,000 blocks, 10 % | 1,000 blocks, 30 % | 1,000 blocks, 50 % | fork at the tip, 10 blocks, 50 % | 100 blocks, 50 % | 1,000 blocks, 50 % |
|---|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 4.97 % (±0.11) | 4.4e-04 | 3.76 % (±0.11) | 16.08 % (±0.25) | 1.87 % (±0.14) | < 2e-04 | 6.9e-04 |
| `lwma-c600|mtp` | 4.97 % (±0.11) | 4.4e-04 | 3.76 % (±0.11) | 16.08 % (±0.25) | 1.87 % (±0.14) | < 2e-04 | 6.9e-04 |
| `lwma-cnone|nondec` | 4.97 % (±0.11) | 4.4e-04 | 3.76 % (±0.11) | 16.08 % (±0.25) | 2.81 % (±0.18) | < 3e-04 | 6.9e-04 |
| `lwma-cnone-pad|nondec` | < 1e-8 | < 1e-23 | < 1e-6 | 6.7e-04 | 2.81 % (±0.18) | < 3e-04 | 6.9e-04 |
| `lwma-cnone-f4-pad|nondec` | < 1e-10 | < 1e-78 | < 1e-25 | < 1e-9 | 2.81 % (±0.18) | < 1e-04 | < 1e-9 |
| `asert-b1-1800|nondec` | < 1e-10 | < 1e-68 | < 1e-21 | < 1e-7 | 2.88 % (±0.18) | < 4e-05 | < 1e-7 |
| `asert-b1-3600|nondec` | < 1e-14 | < 1e-116 | < 1e-38 | < 1e-13 | 3.06 % (±0.19) | < 1e-5 | < 1e-13 |
| `wtema-45|nondec` | < 1e-11 | < 1e-70 | < 1e-22 | < 1e-8 | 2.89 % (±0.18) | < 6e-05 | < 1e-8 |
| `wtema-60|nondec` | < 1e-12 | < 1e-88 | < 1e-28 | < 1e-10 | 2.98 % (±0.18) | < 1e-05 | < 1e-10 |
| `wtema-90|nondec` | < 1e-14 | < 1e-119 | < 1e-39 | < 1e-14 | 3.06 % (±0.19) | < 1e-5 | < 1e-14 |

Under the present rule a chain from genesis is a real concern for as long
as the honest chain is short: with a tenth of the honest work the chance is
about 4 in 10,000, with half of it about 16 %. The padded window, ASERT and
WTEMA make it negligible. For a fork at the tip of an established chain all
rules are alike; the percent-level figures for 10 blocks are what ten
exponential block times allow under any rule.

Not covered: strategies whose timestamps depend on the miner's luck so far
(the ladders are fixed in advance), and combinations with block
withholding.

## 6. The shortlist

Ten candidates went through the full battery (`python -m diffsim list`):
the present rule; the clamp at 600 seconds under the present timestamp
rule, the mildest change (5.3 disqualifies it; it is kept for
comparison); LWMA without the clamp under `nondec`, plain, with
the padded window, and with the padded window and the floor `n*n*T/4`;
ASERT at block 1 with half-lives of 1,800 and 3,600 seconds; WTEMA with
45, 60 and 90. All but the first two use `nondec`. All rows of all tables
are in `tables.md`; the tables below show every shortlisted candidate.

### 6.1 Launch with a wrong initial difficulty (scenario b)

One miner with constant hashrate from the genesis timestamp on; the initial
difficulty is the given multiple of what that hashrate justifies. 100 runs
of at least three days.

Hours until settled:

| candidate \ initial difficulty as a multiple of the right one | 1/1000 | 1/100 | 1/10 | 1 | 10 | 100 | 1000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 0.8 [0.7, 0.9] | 0.7 [0.6, 0.8] | 0.6 [0.5, 0.6] | 0.6 [0.5, 0.7] | 3.9 [3.8, 4.0] | 20.6 [19.8, 21.5] | 172.4 [164.4, 180.4] |
| `lwma-c600|mtp` | 0.8 [0.7, 0.9] | 0.7 [0.6, 0.8] | 0.6 [0.5, 0.6] | 0.6 [0.5, 0.7] | 3.6 [3.5, 3.7] | 17.8 [17.0, 18.7] | 143.4 [135.5, 151.3] |
| `lwma-cnone|nondec` | 0.8 [0.7, 0.9] | 0.7 [0.6, 0.8] | 0.6 [0.5, 0.6] | 0.6 [0.5, 0.7] | 3.4 [3.3, 3.5] | 14.5 [13.7, 15.2] | 111.1 [103.6, 118.5] |
| `lwma-cnone-pad|nondec` | 0.9 [0.8, 1.0] | 0.9 [0.8, 1.0] | 1.0 [0.9, 1.0] | 0.0 [0.0, 0.0] | 5.3 [5.2, 5.5] | 16.9 [16.4, 17.3] | 66.2 [62.6, 69.9] |
| `lwma-cnone-f4-pad|nondec` | 1.1 [1.0, 1.2] | 1.1 [1.0, 1.2] | 1.0 [0.9, 1.1] | 0.0 [0.0, 0.0] | 5.3 [5.2, 5.5] | 16.9 [16.4, 17.3] | 66.2 [62.6, 69.9] |
| `asert-b1-1800|nondec` | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.3] | 0.0 [0.0, 0.0] | 3.0 [2.9, 3.2] | 6.2 [5.8, 6.7] | 36.3 [31.9, 40.7] |
| `asert-b1-3600|nondec` | 2.5 [2.4, 2.6] | 2.3 [2.2, 2.4] | 2.3 [2.2, 2.4] | 0.0 [0.0, 0.0] | 5.9 [5.7, 6.0] | 10.7 [10.2, 11.2] | 39.0 [34.8, 43.3] |
| `wtema-45|nondec` | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.3] | 0.0 [0.0, 0.0] | 3.5 [3.3, 3.6] | 8.2 [7.7, 8.7] | 40.7 [36.4, 45.0] |
| `wtema-60|nondec` | 1.7 [1.6, 1.8] | 1.7 [1.7, 1.8] | 1.6 [1.5, 1.7] | 0.0 [0.0, 0.0] | 4.4 [4.3, 4.6] | 9.7 [9.2, 10.2] | 42.9 [38.6, 47.1] |
| `wtema-90|nondec` | 2.5 [2.4, 2.6] | 2.4 [2.3, 2.5] | 2.4 [2.3, 2.4] | 0.0 [0.0, 0.0] | 6.4 [6.2, 6.5] | 12.8 [12.3, 13.3] | 47.0 [42.8, 51.2] |
| `asert-g-1800|nondec` | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.4] | 1.3 [1.2, 1.3] | 0.0 [0.0, 0.0] | 2.9 [2.8, 3.0] | 4.8 [4.5, 5.2] | 18.9 [15.8, 22.1] |

Blocks ahead of (+) or behind (-) the schedule after 24 hours; one block is
5 QBQ:

| candidate \ initial difficulty as a multiple of the right one | 1/1000 | 1/100 | 1/10 | 1 | 10 | 100 | 1000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 16 [15, 18] | 12 [10, 14] | 2 [0, 4] | -17 [-18, -15] | -140 [-145, -135] | -1034 [-1073, -995] | -1438 [-1439, -1438] |
| `lwma-c600|mtp` | 21 [19, 22] | 15 [13, 17] | 6 [4, 8] | -13 [-14, -11] | -124 [-129, -120] | -900 [-943, -857] | -1438 [-1439, -1438] |
| `lwma-cnone|nondec` | 21 [19, 22] | 15 [14, 17] | 6 [4, 8] | -13 [-14, -11] | -114 [-117, -111] | -748 [-790, -706] | -1438 [-1439, -1438] |
| `lwma-cnone-pad|nondec` | 101 [99, 102] | 86 [85, 87] | 60 [58, 61] | -10 [-12, -9] | -201 [-204, -199] | -846 [-871, -820] | -1436 [-1437, -1434] |
| `lwma-cnone-f4-pad|nondec` | 322 [321, 323] | 193 [192, 194] | 74 [73, 75] | -10 [-12, -9] | -201 [-204, -199] | -846 [-871, -820] | -1436 [-1437, -1434] |
| `asert-b1-1800|nondec` | 300 [299, 301] | 199 [198, 200] | 101 [100, 101] | -1 [-2, -0] | -108 [-110, -106] | -298 [-325, -271] | -1135 [-1214, -1056] |
| `asert-b1-3600|nondec` | 599 [598, 600] | 400 [399, 401] | 199 [198, 200] | -1 [-2, 0] | -208 [-210, -206] | -497 [-524, -470] | -1260 [-1312, -1208] |
| `wtema-45|nondec` | 294 [293, 295] | 190 [189, 191] | 89 [88, 90] | -17 [-18, -16] | -136 [-138, -134] | -409 [-438, -380] | -1339 [-1378, -1301] |
| `wtema-60|nondec` | 401 [400, 402] | 263 [262, 264] | 128 [127, 129] | -13 [-14, -12] | -167 [-169, -165] | -474 [-503, -446] | -1368 [-1398, -1339] |
| `wtema-90|nondec` | 613 [612, 614] | 407 [406, 408] | 199 [198, 200] | -9 [-10, -8] | -231 [-233, -229] | -608 [-636, -580] | -1409 [-1424, -1394] |
| `asert-g-1800|nondec` | 299 [298, 300] | 198 [197, 199] | 100 [99, 101] | -1 [-2, -0] | -100 [-101, -99] | -199 [-200, -198] | -541 [-633, -448] |

The slowest block of the run, in hours (with a too high initial difficulty
this is one of the first blocks):

| candidate \ initial difficulty as a multiple of the right one | 1 | 10 | 100 | 1000 |
|---|---:|---:|---:|---:|
| `current|mtp` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.47] | 3.74 [3.34, 4.15] | 43.08 [38.80, 47.36] |
| `lwma-c600|mtp` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.47] | 3.74 [3.34, 4.15] | 43.08 [38.80, 47.36] |
| `lwma-cnone|nondec` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.47] | 3.74 [3.34, 4.15] | 43.08 [38.80, 47.36] |
| `lwma-cnone-pad|nondec` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.46] | 2.78 [2.37, 3.18] | 25.20 [21.71, 28.68] |
| `lwma-cnone-f4-pad|nondec` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.46] | 2.78 [2.37, 3.18] | 25.20 [21.71, 28.68] |
| `asert-b1-1800|nondec` | 0.15 [0.15, 0.16] | 0.39 [0.35, 0.43] | 2.69 [2.27, 3.11] | 24.87 [21.35, 28.39] |
| `asert-b1-3600|nondec` | 0.15 [0.15, 0.15] | 0.45 [0.41, 0.48] | 2.81 [2.40, 3.21] | 25.19 [21.69, 28.70] |
| `wtema-45|nondec` | 0.15 [0.15, 0.16] | 0.40 [0.36, 0.44] | 2.74 [2.32, 3.15] | 25.12 [21.62, 28.62] |
| `wtema-60|nondec` | 0.15 [0.15, 0.16] | 0.42 [0.38, 0.46] | 2.78 [2.37, 3.19] | 25.29 [21.80, 28.78] |
| `wtema-90|nondec` | 0.15 [0.15, 0.15] | 0.45 [0.42, 0.49] | 2.86 [2.45, 3.26] | 25.55 [22.07, 29.03] |
| `asert-g-1800|nondec` | 0.15 [0.15, 0.16] | 0.36 [0.32, 0.39] | 2.15 [1.73, 2.57] | 17.35 [14.15, 20.55] |

The fastest 20 consecutive blocks of the run, seconds per block, median of
the runs:

| candidate \ initial difficulty as a multiple of the right one | 1/1000 | 1/100 | 1/10 | 1 | 10 | 100 | 1000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 22.09 | 25.75 | 26.18 | 26.32 | 27.26 | 27.42 | 32.33 |
| `lwma-c600|mtp` | 22.09 | 25.69 | 26.14 | 26.23 | 27.09 | 27.19 | 31.89 |
| `lwma-cnone|nondec` | 22.09 | 25.69 | 25.99 | 26.23 | 27.09 | 27.13 | 32.20 |
| `lwma-cnone-pad|nondec` | 0.08 | 0.75 | 6.92 | 26.23 | 27.24 | 27.21 | 31.67 |
| `lwma-cnone-f4-pad|nondec` | 0.08 | 0.74 | 6.84 | 26.23 | 27.24 | 27.21 | 31.67 |
| `asert-b1-1800|nondec` | 0.07 | 0.70 | 6.47 | 26.12 | 26.79 | 26.29 | 0.00 |
| `asert-b1-3600|nondec` | 0.06 | 0.56 | 5.40 | 25.59 | 26.37 | 25.88 | 1.61 |
| `wtema-45|nondec` | 0.07 | 0.69 | 6.41 | 26.43 | 27.17 | 26.99 | 28.99 |
| `wtema-60|nondec` | 0.06 | 0.63 | 5.81 | 26.15 | 26.87 | 26.45 | 28.57 |
| `wtema-90|nondec` | 0.06 | 0.55 | 5.37 | 25.73 | 26.55 | 26.05 | 28.79 |
| `asert-g-1800|nondec` | 0.07 | 0.72 | 6.61 | 26.12 | 26.79 | 26.18 | 0.00 |

The lowest difficulty reached after block 2, as a multiple of the right
one, the lowest of the 100 runs:

| candidate \ initial difficulty as a multiple of the right one | 1 | 10 | 100 | 1000 |
|---|---:|---:|---:|---:|
| `current|mtp` | 0.4675 | 0.6158 | 0.6601 | 0.6994 |
| `lwma-c600|mtp` | 0.4675 | 0.6132 | 0.6576 | 0.6965 |
| `lwma-cnone|nondec` | 0.4675 | 0.4339 | 0.4501 | 0.3321 |
| `lwma-cnone-pad|nondec` | 0.6357 | 0.6133 | 0.6561 | 0.6944 |
| `lwma-cnone-f4-pad|nondec` | 0.6357 | 0.6133 | 0.6561 | 0.6944 |
| `asert-b1-1800|nondec` | 0.6158 | 0.5763 | 0.0178 | 0.0000 |
| `asert-b1-3600|nondec` | 0.6964 | 0.6890 | 0.7197 | 0.0000 |
| `wtema-45|nondec` | 0.6294 | 0.5926 | 0.6436 | 0.6640 |
| `wtema-60|nondec` | 0.6617 | 0.6377 | 0.6793 | 0.7038 |
| `wtema-90|nondec` | 0.7056 | 0.7003 | 0.7292 | 0.7415 |
| `asert-g-1800|nondec` | 0.6158 | 0.5763 | 0.0000 | 0.0000 |

Reading:

- The present rule copes well with a too low initial difficulty (it can
  rise 11.66 times in one step) and badly with a too high one: a factor of
  100 costs most of a day, a factor of 1,000 about a week.
- The exponential rules are symmetric: about `N * ln(k)` blocks early or
  late for a factor `k`, and a settling time of at most 13 hours up to a
  factor of 100. A too low initial difficulty means a burst of fast blocks at
  the start (a factor of 10: around 6 seconds per block for the fastest
  20).
- With the initial difficulty 1,000 times too high the first two blocks
  alone take about 33 hours in expectation under every rule that starts at
  `initial` (two blocks at 1,000 minutes each).
- **Absolute ASERT after such a stall.** The rule gives back all of the lost
  time at once. After a stall many half-lives long the difficulty falls
  far below the right level and the chain runs through the blocks it is
  behind at a few seconds or less each; at a factor of 1,000 the minimum
  difficulty of 1 was reached. Anchored at genesis the same happens when
  mining simply starts late:

| candidate | growing hashrate, initial 1/10: blocks ahead of schedule after 24 h | initial right | initial 10 times | hours to settle after the last increase (initial right) | fastest 20 blocks (s per block, median) | first block 6 h after the genesis timestamp: blocks ahead after 24 h | fastest 20 blocks (s) | first block 3 days after: blocks ahead after 24 h | fastest 20 blocks (s) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 112 [110, 114] | 92 [91, 94] | -10 [-13, -7] | 0.9 [0.8, 0.9] | 15.6 | -12 [-14, -11] | 26.44 | -13 [-15, -12] | 26.24 |
| `lwma-c600|mtp` | 116 [114, 118] | 96 [95, 98] | 0 [-3, 3] | 0.8 [0.8, 0.9] | 15.1 | -6 [-8, -5] | 26.22 | -7 [-8, -5] | 26.10 |
| `lwma-cnone|nondec` | 116 [114, 118] | 96 [95, 98] | 6 [4, 9] | 0.8 [0.8, 0.9] | 15.1 | 43 [42, 44] | 8.92 | 98 [97, 99] | 0.68 |
| `lwma-cnone-pad|nondec` | 164 [163, 166] | 99 [97, 100] | -39 [-41, -37] | 0.8 [0.7, 0.9] | 15.1 | -9 [-10, -8] | 26.22 | -9 [-11, -8] | 26.10 |
| `lwma-cnone-f4-pad|nondec` | 178 [177, 179] | 99 [98, 100] | -39 [-40, -37] | 0.8 [0.7, 0.9] | 15.1 | -9 [-10, -8] | 26.22 | -9 [-11, -8] | 26.10 |
| `asert-b1-1800|nondec` | 230 [229, 231] | 129 [128, 130] | 20 [18, 22] | 1.1 [1.0, 1.2] | 15.1 | 0 [-1, 1] | 26.03 | -1 [-2, 0] | 25.89 |
| `asert-b1-3600|nondec` | 459 [458, 460] | 257 [256, 259] | 50 [48, 52] | 2.1 [2.0, 2.2] | 13.0 | 0 [-1, 1] | 25.59 | -1 [-2, 1] | 25.11 |
| `wtema-45|nondec` | 223 [222, 224] | 118 [118, 119] | 0 [-2, 3] | 1.1 [1.0, 1.2] | 15.0 | -15 [-16, -14] | 26.41 | -16 [-17, -15] | 26.23 |
| `wtema-60|nondec` | 306 [305, 308] | 167 [166, 169] | 15 [13, 17] | 1.5 [1.4, 1.6] | 13.5 | -12 [-13, -10] | 25.74 | -12 [-13, -11] | 25.66 |
| `wtema-90|nondec` | 469 [468, 471] | 260 [259, 262] | 41 [39, 43] | 2.1 [2.0, 2.2] | 12.7 | -7 [-8, -6] | 25.70 | -8 [-10, -7] | 25.25 |
| `asert-g-1800|nondec` | 229 [228, 230] | 129 [128, 129] | 30 [29, 31] | 1.1 [1.0, 1.2] | 15.2 | 360 [359, 361] | 0.02 | 4319 [4318, 4320] | 0.00 |

  The first five columns of this table are a launch whose hashrate doubles
  after one hour and is 5 and 20 times after 3 and 8 hours; the last four
  are a launch at the right difficulty whose first block is found 6 hours
  or 3 days after the genesis timestamp. `asert-g` issues every block the
  schedule "missed" within minutes. This is why only the block-1 anchor was
  shortlisted. `lwma-cnone|nondec` has a small version of the same effect
  (the genesis timestamp is in its first windows); the padded window and
  WTEMA do not read the genesis timestamp.

### 6.2 A large miner joins and leaves (scenario c)

300 honest blocks, then a miner with `m` times the honest hashrate for the
given hours, with true timestamps or with the lowest valid ones, then it
leaves. 100 runs per cell; 400 cells are in `tables.md` (`join_all`), four
are shown. "First block" is the expected time of the first block after it
left (difficulty then, divided by the honest hashrate).

Ten times the hashrate for six hours (the case of the ignored test):

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 13.5 [13.3, 13.7] | 135.0 [114.6, 155.5] | 0.19 [0.18, 0.19] | 2.06 [1.72, 2.41] | 5.6 [5.5, 5.8] | 25.2 [23.1, 27.4] | 7.0 [6.8, 7.1] | 28.9 [26.6, 31.2] |
| `lwma-c600|mtp` | 13.5 [13.2, 13.7] | 96.0 [77.4, 114.7] | 0.19 [0.18, 0.19] | 1.31 [1.00, 1.62] | 5.0 [4.9, 5.1] | 13.3 [12.1, 14.4] | 5.9 [5.8, 6.1] | 15.4 [14.1, 16.6] |
| `lwma-cnone|nondec` | 13.5 [13.2, 13.7] | 70.7 [52.5, 88.9] | 0.19 [0.18, 0.19] | 0.68 [0.37, 1.00] | 4.5 [4.5, 4.6] | 5.1 [4.8, 5.5] | 5.4 [5.2, 5.5] | 5.9 [5.6, 6.3] |
| `lwma-cnone-pad|nondec` | 13.5 [13.2, 13.7] | 70.7 [52.5, 88.8] | 0.19 [0.18, 0.19] | 0.68 [0.37, 1.00] | 4.5 [4.5, 4.6] | 5.1 [4.8, 5.5] | 5.4 [5.2, 5.5] | 5.9 [5.6, 6.3] |
| `lwma-cnone-f4-pad|nondec` | 13.5 [13.3, 13.7] | 26.3 [25.1, 27.5] | 0.19 [0.18, 0.19] | 0.23 [0.21, 0.25] | 4.6 [4.5, 4.6] | 4.5 [4.4, 4.6] | 5.3 [5.2, 5.4] | 5.3 [5.2, 5.5] |
| `asert-b1-1800|nondec` | 13.3 [13.1, 13.5] | 24.0 [22.5, 25.5] | 0.19 [0.18, 0.19] | 0.23 [0.20, 0.25] | 3.2 [3.1, 3.2] | 2.9 [2.9, 3.0] | 2.9 [2.8, 3.0] | 2.6 [2.5, 2.8] |
| `asert-b1-3600|nondec` | 11.8 [11.6, 11.9] | 15.0 [14.6, 15.5] | 0.18 [0.18, 0.19] | 0.19 [0.18, 0.19] | 4.4 [4.4, 4.5] | 4.3 [4.2, 4.3] | 5.6 [5.5, 5.8] | 5.4 [5.3, 5.6] |
| `wtema-45|nondec` | 13.3 [13.1, 13.5] | 26.2 [24.7, 27.7] | 0.19 [0.19, 0.19] | 0.26 [0.24, 0.28] | 3.4 [3.4, 3.4] | 3.4 [3.4, 3.4] | 3.3 [3.2, 3.4] | 3.4 [3.3, 3.5] |
| `wtema-60|nondec` | 12.6 [12.5, 12.8] | 20.4 [19.5, 21.3] | 0.19 [0.18, 0.19] | 0.24 [0.22, 0.25] | 3.8 [3.8, 3.9] | 3.9 [3.9, 3.9] | 4.3 [4.2, 4.4] | 4.3 [4.2, 4.4] |
| `wtema-90|nondec` | 11.8 [11.6, 11.9] | 15.7 [15.3, 16.2] | 0.18 [0.18, 0.19] | 0.21 [0.20, 0.21] | 4.6 [4.6, 4.7] | 4.7 [4.6, 4.7] | 6.1 [6.0, 6.3] | 6.2 [6.0, 6.3] |

Twenty times for six hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 26.2 [25.7, 26.6] | 538.9 [482.3, 595.5] | 0.35 [0.35, 0.36] | 8.54 [7.56, 9.53] | 9.1 [8.9, 9.3] | 70.6 [64.7, 76.4] | 11.1 [10.8, 11.3] | 77.3 [71.2, 83.4] |
| `lwma-c600|mtp` | 26.1 [25.7, 26.6] | 471.5 [412.4, 530.6] | 0.35 [0.35, 0.36] | 7.10 [6.06, 8.15] | 7.5 [7.3, 7.7] | 43.2 [38.9, 47.4] | 8.9 [8.7, 9.1] | 46.6 [42.2, 50.9] |
| `lwma-cnone|nondec` | 26.1 [25.7, 26.6] | 421.6 [355.1, 488.1] | 0.35 [0.35, 0.36] | 5.21 [3.96, 6.46] | 6.2 [6.1, 6.3] | 12.8 [10.7, 15.0] | 7.3 [7.2, 7.5] | 13.9 [11.8, 16.1] |
| `lwma-cnone-pad|nondec` | 26.1 [25.7, 26.6] | 420.6 [354.4, 486.8] | 0.35 [0.35, 0.36] | 5.20 [3.95, 6.44] | 6.2 [6.1, 6.3] | 12.7 [10.6, 14.9] | 7.3 [7.2, 7.5] | 13.8 [11.7, 16.0] |
| `lwma-cnone-f4-pad|nondec` | 25.9 [25.5, 26.4] | 66.0 [62.2, 69.8] | 0.35 [0.35, 0.36] | 0.64 [0.55, 0.73] | 6.2 [6.1, 6.3] | 6.7 [6.5, 6.9] | 7.3 [7.1, 7.4] | 7.9 [7.7, 8.1] |
| `asert-b1-1800|nondec` | 25.3 [24.9, 25.8] | 69.5 [63.5, 75.5] | 0.35 [0.34, 0.36] | 0.59 [0.48, 0.71] | 3.6 [3.6, 3.6] | 3.1 [3.0, 3.2] | 3.4 [3.3, 3.5] | 2.8 [2.7, 3.0] |
| `asert-b1-3600|nondec` | 22.1 [21.8, 22.3] | 33.4 [32.1, 34.8] | 0.34 [0.34, 0.35] | 0.37 [0.35, 0.38] | 5.3 [5.2, 5.3] | 5.0 [5.0, 5.0] | 6.6 [6.5, 6.8] | 6.4 [6.2, 6.5] |
| `wtema-45|nondec` | 25.3 [24.9, 25.7] | 74.2 [68.4, 80.0] | 0.35 [0.34, 0.36] | 0.86 [0.75, 0.97] | 4.0 [4.0, 4.1] | 4.5 [4.3, 4.7] | 4.0 [3.8, 4.1] | 4.5 [4.3, 4.7] |
| `wtema-60|nondec` | 23.8 [23.4, 24.1] | 54.1 [50.6, 57.5] | 0.35 [0.34, 0.35] | 0.62 [0.55, 0.69] | 4.6 [4.6, 4.7] | 4.9 [4.8, 5.0] | 5.2 [5.1, 5.3] | 5.4 [5.2, 5.5] |
| `wtema-90|nondec` | 22.0 [21.7, 22.3] | 35.2 [33.9, 36.5] | 0.34 [0.34, 0.35] | 0.42 [0.41, 0.44] | 5.7 [5.6, 5.7] | 5.7 [5.7, 5.8] | 7.3 [7.2, 7.5] | 7.4 [7.3, 7.6] |

A hundred times for two hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 110.0 [107.7, 112.2] | 1283.2 [1212.8, 1353.6] | 1.68 [1.65, 1.72] | 21.32 [20.14, 22.50] | 35.3 [34.2, 36.3] | 144.2 [134.5, 153.9] | 39.7 [38.7, 40.8] | 154.8 [144.8, 164.8] |
| `lwma-c600|mtp` | 110.0 [107.7, 112.2] | 1251.3 [1175.7, 1326.9] | 1.68 [1.64, 1.72] | 20.50 [19.16, 21.85] | 25.7 [25.0, 26.5] | 93.5 [86.5, 100.6] | 28.5 [27.8, 29.3] | 98.8 [91.6, 105.9] |
| `lwma-cnone|nondec` | 110.0 [107.7, 112.2] | 1241.6 [1161.4, 1321.8] | 1.68 [1.64, 1.72] | 19.77 [18.15, 21.40] | 13.3 [13.1, 13.5] | 35.2 [30.9, 39.6] | 15.2 [15.0, 15.4] | 36.4 [32.1, 40.7] |
| `lwma-cnone-pad|nondec` | 110.0 [107.7, 112.2] | 1244.7 [1163.9, 1325.4] | 1.68 [1.65, 1.72] | 19.82 [18.19, 21.46] | 13.3 [13.1, 13.5] | 34.7 [30.4, 39.0] | 15.2 [15.0, 15.4] | 35.9 [31.7, 40.1] |
| `lwma-cnone-f4-pad|nondec` | 106.0 [103.9, 108.2] | 199.2 [193.2, 205.3] | 1.64 [1.60, 1.67] | 2.97 [2.78, 3.16] | 12.9 [12.7, 13.1] | 14.8 [14.2, 15.3] | 14.7 [14.5, 14.9] | 16.6 [16.1, 17.1] |
| `asert-b1-1800|nondec` | 100.9 [99.0, 102.9] | 237.7 [227.3, 248.1] | 1.59 [1.56, 1.63] | 3.65 [3.39, 3.90] | 4.8 [4.7, 4.9] | 5.2 [4.6, 5.8] | 4.8 [4.6, 5.0] | 5.4 [4.7, 6.1] |
| `asert-b1-3600|nondec` | 76.6 [75.3, 77.8] | 115.6 [111.7, 119.4] | 1.27 [1.24, 1.29] | 1.80 [1.71, 1.89] | 7.2 [7.1, 7.2] | 6.9 [6.7, 7.0] | 8.6 [8.4, 8.7] | 8.1 [7.9, 8.3] |
| `wtema-45|nondec` | 100.6 [98.7, 102.5] | 236.7 [227.3, 246.0] | 1.60 [1.57, 1.63] | 3.73 [3.52, 3.93] | 6.4 [6.2, 6.6] | 8.4 [7.8, 9.0] | 6.4 [6.2, 6.7] | 8.5 [7.9, 9.1] |
| `wtema-60|nondec` | 90.3 [88.7, 91.9] | 175.0 [168.8, 181.2] | 1.47 [1.45, 1.50] | 2.80 [2.66, 2.94] | 7.3 [7.1, 7.5] | 8.2 [7.8, 8.6] | 7.9 [7.6, 8.2] | 8.8 [8.4, 9.2] |
| `wtema-90|nondec` | 75.7 [74.5, 76.8] | 114.3 [111.1, 117.6] | 1.25 [1.23, 1.27] | 1.83 [1.77, 1.90] | 8.4 [8.3, 8.5] | 9.2 [8.9, 9.5] | 10.2 [10.1, 10.4] | 10.8 [10.5, 11.2] |

A hundred times for twelve hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 131.5 [129.6, 133.5] | 7494.4 [7130.4, 7858.4] | 1.73 [1.70, 1.76] | 122.61 [116.48, 128.73] (1 of 100 never) | 36.5 [35.4, 37.5] | 789.6 [743.3, 835.8] (2 of 100 never) | 41.1 [40.1, 42.2] | 833.3 [785.9, 880.8] (2 of 100 never) |
| `lwma-c600|mtp` | 131.4 [129.4, 133.3] | 7195.5 [6759.8, 7631.1] | 1.72 [1.69, 1.76] | 116.42 [108.62, 124.22] | 26.4 [25.6, 27.2] | 489.0 [457.0, 521.1] | 29.3 [28.5, 30.1] | 505.2 [472.8, 537.6] |
| `lwma-cnone|nondec` | 131.4 [129.4, 133.3] | 7566.5 [7205.0, 7928.1] | 1.72 [1.69, 1.75] | 119.00 [110.61, 127.39] | 13.5 [13.3, 13.7] | 135.8 [112.9, 158.6] | 15.4 [15.2, 15.6] | 136.7 [114.0, 159.5] |
| `lwma-cnone-pad|nondec` | 131.4 [129.4, 133.4] | 7567.5 [7205.9, 7929.1] | 1.72 [1.69, 1.75] | 119.01 [110.62, 127.41] | 13.5 [13.4, 13.7] | 135.8 [112.9, 158.7] | 15.4 [15.2, 15.6] | 136.7 [114.0, 159.5] |
| `lwma-cnone-f4-pad|nondec` | 131.4 [129.5, 133.3] | 989.4 [927.9, 1050.9] | 1.75 [1.71, 1.79] | 14.76 [13.38, 16.14] | 13.5 [13.3, 13.7] | 32.0 [29.0, 35.1] | 15.4 [15.2, 15.6] | 34.1 [31.1, 37.0] |
| `asert-b1-1800|nondec` | 129.1 [127.5, 130.8] | 1337.1 [1262.1, 1412.1] | 1.74 [1.69, 1.78] | 19.17 [17.25, 21.09] | 4.9 [4.8, 4.9] | 19.4 [15.4, 23.5] | 4.9 [4.7, 5.1] | 20.6 [16.5, 24.6] |
| `asert-b1-3600|nondec` | 115.3 [114.1, 116.5] | 510.8 [477.6, 544.1] | 1.69 [1.67, 1.72] | 6.08 [5.23, 6.93] | 7.6 [7.6, 7.7] | 8.0 [6.9, 9.2] | 9.0 [8.8, 9.2] | 9.5 [8.2, 10.7] |
| `wtema-45|nondec` | 129.3 [127.7, 130.9] | 1319.3 [1249.5, 1389.1] | 1.75 [1.71, 1.79] | 19.07 [17.31, 20.84] | 6.4 [6.2, 6.6] | 20.5 [16.8, 24.3] | 6.7 [6.5, 7.0] | 20.6 [16.9, 24.3] |
| `wtema-60|nondec` | 122.4 [121.1, 123.8] | 911.3 [858.4, 964.2] | 1.74 [1.71, 1.77] | 12.88 [11.61, 14.15] | 7.6 [7.4, 7.8] | 19.5 [16.5, 22.5] | 8.2 [7.9, 8.4] | 20.1 [17.1, 23.2] |
| `wtema-90|nondec` | 115.2 [114.0, 116.4] | 544.8 [515.3, 574.3] | 1.71 [1.68, 1.74] | 7.16 [6.39, 7.92] | 9.4 [9.1, 9.6] | 14.5 [13.2, 15.9] | 11.2 [10.9, 11.5] | 16.2 [14.9, 17.6] |

How much backdating adds: difficulty at the moment the miner leaves with
the lowest stamps, divided by the same with true stamps (ratio of the two
means):

| candidate \ (m, hours) | m=2, 2 h | m=5, 2 h | m=10, 2 h | m=20, 2 h | m=100, 2 h | m=2, 12 h | m=5, 12 h | m=10, 12 h | m=20, 12 h | m=100, 12 h |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 1.16 | 1.88 | 4.55 | 7.66 | 12.67 | 1.36 | 5.57 | 21.33 | 43.50 | 70.90 |
| `lwma-c600|mtp` | 1.05 | 1.38 | 3.32 | 6.44 | 12.19 | 1.07 | 2.26 | 14.04 | 33.38 | 67.63 |
| `lwma-cnone|nondec` | 1.02 | 1.08 | 2.10 | 5.39 | 11.76 | 1.03 | 1.03 | 4.21 | 26.24 | 69.14 |
| `lwma-cnone-pad|nondec` | 1.02 | 1.08 | 2.10 | 5.39 | 11.78 | 1.03 | 1.03 | 4.22 | 26.25 | 69.16 |
| `lwma-cnone-f4-pad|nondec` | 1.02 | 1.07 | 1.27 | 1.28 | 1.81 | 1.03 | 1.02 | 1.26 | 2.07 | 8.44 |
| `asert-b1-1800|nondec` | 1.01 | 1.03 | 1.14 | 1.29 | 2.29 | 0.99 | 1.01 | 1.24 | 1.82 | 11.05 |
| `asert-b1-3600|nondec` | 1.01 | 1.01 | 1.04 | 1.08 | 1.42 | 1.00 | 1.01 | 1.04 | 1.12 | 3.59 |
| `wtema-45|nondec` | 1.04 | 1.10 | 1.28 | 1.47 | 2.33 | 1.06 | 1.13 | 1.61 | 3.14 | 10.89 |
| `wtema-60|nondec` | 1.04 | 1.07 | 1.16 | 1.25 | 1.90 | 1.02 | 1.11 | 1.26 | 1.96 | 7.41 |
| `wtema-90|nondec` | 1.02 | 1.03 | 1.07 | 1.14 | 1.47 | 1.02 | 1.07 | 1.16 | 1.38 | 4.19 |

Reading:

- With true timestamps the recovery is a property of the averaging alone:
  about 35 hours for 90 blocks after a hundredfold miner under the present
  rule, 13 without the clamp, 5 to 9 under the exponential rules.
- Removing the clamp does not stop backdating from raising the difficulty
  (`lwma-cnone|nondec`, `lwma-cnone-pad|nondec`): the peak at `m = 100` is
  as today. The floor `n*n*T/4` stops most of it
  (`lwma-cnone-f4-pad|nondec`), but that rule keeps LWMA's slower recovery
  from an honest drop.
- The two proposals (`wtema-60`, `asert-b1-3600`) keep the effect of
  backdating below a factor of 2 up to `m = 20` and at `m = 100` for two
  hours. At `m = 100` for twelve hours
  the difficulty when the miner leaves is 3.6 times (ASERT, 3,600 s),
  4.2 times (`wtema-90`) and 7.4 times (`wtema-60`) what true timestamps
  give; under the present rule 71 times. Why WTEMA is not immune: `k`
  blocks stamped with the same second each raise the difficulty by
  `3600/3540`, and the one honest block that follows gives the time back
  as a single long solve time, which lowers it by `3600/(3540 + s)`, less
  than `k` separate blocks would. ASERT is exact here: only the last
  timestamp counts.

### 6.3 The same at launch (scenario d)

The large miner joins at the first block or at block 13, where the present
rule's window is 12 blocks long.

A miner with 10 times the first miner's hashrate, from the first block, for 2 hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 21.9 [19.5, 24.3] | 820.1 [659.3, 981.0] | 0.18 [0.18, 0.19] | 12.57 [9.80, 15.34] | 5.6 [5.5, 5.7] | 39.3 [32.4, 46.1] | 7.0 [6.8, 7.1] | 43.1 [36.0, 50.3] |
| `lwma-c600|mtp` | 21.9 [19.5, 24.3] | 812.3 [650.2, 974.3] | 0.18 [0.18, 0.19] | 12.23 [9.41, 15.05] | 5.0 [4.9, 5.0] | 28.7 [23.3, 34.1] | 5.9 [5.7, 6.0] | 31.1 [25.5, 36.6] |
| `lwma-cnone|nondec` | 21.9 [19.5, 24.3] | 809.2 [646.6, 971.7] | 0.18 [0.18, 0.19] | 11.92 [9.06, 14.79] | 4.5 [4.5, 4.6] | 17.2 [13.5, 20.9] | 5.2 [5.1, 5.3] | 18.1 [14.5, 21.8] |
| `lwma-cnone-pad|nondec` | 11.6 [11.4, 11.8] | 43.0 [35.5, 50.5] | 0.17 [0.17, 0.18] | 0.52 [0.39, 0.66] | 4.4 [4.3, 4.4] | 4.9 [4.7, 5.2] | 5.1 [5.0, 5.2] | 5.7 [5.5, 5.9] |
| `lwma-cnone-f4-pad|nondec` | 11.4 [11.2, 11.7] | 17.0 [16.2, 17.7] | 0.18 [0.17, 0.18] | 0.21 [0.20, 0.23] | 4.3 [4.3, 4.4] | 4.3 [4.2, 4.4] | 5.2 [5.1, 5.3] | 5.1 [5.0, 5.2] |
| `asert-b1-1800|nondec` | 10.9 [10.7, 11.1] | 15.6 [14.7, 16.4] | 0.17 [0.17, 0.18] | 0.20 [0.19, 0.22] | 3.1 [3.1, 3.1] | 2.9 [2.9, 3.0] | 3.0 [2.8, 3.1] | 2.7 [2.6, 2.9] |
| `asert-b1-3600|nondec` | 8.7 [8.5, 8.8] | 9.5 [9.3, 9.7] | 0.14 [0.14, 0.14] | 0.15 [0.15, 0.15] | 4.1 [4.0, 4.1] | 4.0 [3.9, 4.0] | 5.4 [5.2, 5.5] | 5.3 [5.1, 5.4] |
| `wtema-45|nondec` | 10.9 [10.7, 11.1] | 16.0 [15.2, 16.7] | 0.17 [0.17, 0.18] | 0.22 [0.21, 0.24] | 3.3 [3.3, 3.3] | 3.3 [3.3, 3.3] | 3.4 [3.2, 3.5] | 3.3 [3.2, 3.5] |
| `wtema-60|nondec` | 10.0 [9.8, 10.1] | 12.7 [12.3, 13.0] | 0.16 [0.16, 0.17] | 0.19 [0.18, 0.19] | 3.7 [3.6, 3.7] | 3.7 [3.6, 3.7] | 4.2 [4.1, 4.4] | 4.2 [4.1, 4.3] |
| `wtema-90|nondec` | 8.5 [8.4, 8.7] | 9.5 [9.3, 9.7] | 0.14 [0.14, 0.14] | 0.15 [0.15, 0.15] | 4.2 [4.2, 4.3] | 4.2 [4.2, 4.2] | 5.8 [5.6, 5.9] | 5.8 [5.6, 5.9] |

A miner with 100 times the first miner's hashrate, from the first block, for 2 hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 145.6 [134.6, 156.6] | 8152.9 [7330.9, 8974.8] | 1.67 [1.63, 1.70] | 134.71 [120.78, 148.64] | 34.8 [33.9, 35.8] | 365.9 [320.8, 411.1] | 39.3 [38.3, 40.3] | 384.8 [338.4, 431.1] |
| `lwma-c600|mtp` | 145.6 [134.6, 156.6] | 8146.8 [7323.0, 8970.6] | 1.67 [1.63, 1.70] | 134.20 [120.12, 148.28] | 25.5 [24.7, 26.3] | 250.7 [215.3, 286.0] | 28.3 [27.5, 29.1] | 258.8 [223.1, 294.5] |
| `lwma-cnone|nondec` | 145.6 [134.6, 156.6] | 8141.4 [7315.9, 8967.0] | 1.67 [1.63, 1.70] | 133.79 [119.57, 148.01] | 13.2 [13.0, 13.5] | 126.0 [99.5, 152.6] | 15.1 [14.9, 15.4] | 127.0 [100.5, 153.5] |
| `lwma-cnone-pad|nondec` | 109.8 [107.4, 112.3] | 1226.8 [1151.5, 1302.0] | 1.66 [1.62, 1.70] | 19.47 [17.92, 21.02] | 13.0 [12.8, 13.1] | 32.0 [27.9, 36.1] | 14.7 [14.5, 14.8] | 33.2 [29.2, 37.3] |
| `lwma-cnone-f4-pad|nondec` | 106.1 [103.8, 108.4] | 201.9 [196.2, 207.5] | 1.64 [1.61, 1.68] | 3.06 [2.88, 3.25] | 12.8 [12.6, 13.1] | 14.8 [14.3, 15.2] | 14.7 [14.5, 14.9] | 16.6 [16.1, 17.0] |
| `asert-b1-1800|nondec` | 100.7 [98.6, 102.9] | 239.5 [228.5, 250.4] | 1.60 [1.57, 1.64] | 3.69 [3.43, 3.95] | 4.8 [4.7, 4.8] | 6.1 [5.2, 7.1] | 4.6 [4.4, 4.7] | 6.4 [5.4, 7.4] |
| `asert-b1-3600|nondec` | 77.1 [76.0, 78.2] | 115.4 [111.3, 119.5] | 1.27 [1.25, 1.29] | 1.82 [1.73, 1.91] | 7.2 [7.1, 7.2] | 6.9 [6.7, 7.0] | 8.7 [8.5, 8.8] | 8.0 [7.8, 8.3] |
| `wtema-45|nondec` | 100.3 [98.4, 102.3] | 238.0 [228.2, 247.8] | 1.60 [1.56, 1.63] | 3.80 [3.60, 4.00] | 6.4 [6.2, 6.6] | 8.5 [7.7, 9.4] | 6.4 [6.2, 6.6] | 8.6 [7.8, 9.4] |
| `wtema-60|nondec` | 91.2 [89.4, 93.0] | 176.4 [170.2, 182.6] | 1.48 [1.45, 1.52] | 2.69 [2.54, 2.84] | 7.1 [6.9, 7.3] | 8.2 [7.7, 8.6] | 7.7 [7.5, 7.9] | 8.8 [8.4, 9.2] |
| `wtema-90|nondec` | 76.4 [75.2, 77.5] | 115.0 [111.6, 118.5] | 1.27 [1.25, 1.29] | 1.85 [1.78, 1.92] | 8.6 [8.4, 8.7] | 9.1 [8.8, 9.5] | 10.4 [10.2, 10.6] | 10.9 [10.5, 11.4] |

A miner with 100 times the first miner's hashrate, from block 13, for 2 hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 109.4 [107.0, 111.8] | 2006.6 [1859.1, 2154.0] | 1.68 [1.65, 1.72] | 33.13 [30.59, 35.68] | 34.1 [33.1, 35.2] | 160.9 [148.0, 173.7] | 38.7 [37.6, 39.8] | 172.2 [159.0, 185.4] |
| `lwma-c600|mtp` | 109.4 [106.9, 111.8] | 1967.7 [1812.5, 2122.8] | 1.68 [1.64, 1.72] | 32.30 [29.57, 35.03] | 24.8 [24.0, 25.6] | 105.7 [95.2, 116.2] | 27.6 [26.8, 28.4] | 111.1 [100.5, 121.7] |
| `lwma-cnone|nondec` | 109.4 [106.9, 111.8] | 1975.2 [1821.3, 2129.0] | 1.68 [1.64, 1.72] | 31.94 [29.05, 34.82] | 13.0 [12.8, 13.2] | 44.0 [36.4, 51.6] | 14.9 [14.7, 15.1] | 44.9 [37.4, 52.3] |
| `lwma-cnone-pad|nondec` | 111.0 [108.6, 113.5] | 1197.9 [1116.4, 1279.4] | 1.67 [1.63, 1.72] | 18.85 [17.15, 20.56] | 13.1 [12.9, 13.3] | 31.3 [27.8, 34.8] | 14.9 [14.8, 15.1] | 32.4 [29.0, 35.8] |
| `lwma-cnone-f4-pad|nondec` | 107.1 [105.3, 109.0] | 200.6 [195.1, 206.1] | 1.66 [1.63, 1.69] | 3.19 [3.04, 3.34] | 13.2 [13.0, 13.4] | 14.6 [14.3, 15.0] | 14.9 [14.7, 15.1] | 16.4 [16.1, 16.8] |
| `asert-b1-1800|nondec` | 102.1 [100.4, 103.9] | 231.4 [219.8, 243.0] | 1.61 [1.58, 1.65] | 3.46 [3.19, 3.73] | 4.9 [4.7, 5.1] | 4.7 [4.3, 5.1] | 4.7 [4.5, 5.0] | 4.9 [4.4, 5.4] |
| `asert-b1-3600|nondec` | 76.4 [75.2, 77.5] | 114.4 [110.5, 118.3] | 1.26 [1.24, 1.28] | 1.74 [1.64, 1.83] | 7.2 [7.1, 7.2] | 6.7 [6.6, 6.7] | 8.6 [8.5, 8.7] | 8.0 [7.9, 8.2] |
| `wtema-45|nondec` | 101.4 [99.7, 103.1] | 230.8 [220.9, 240.7] | 1.61 [1.58, 1.64] | 3.61 [3.41, 3.82] | 6.6 [6.4, 6.8] | 8.2 [7.5, 8.9] | 6.5 [6.3, 6.7] | 8.3 [7.6, 9.0] |
| `wtema-60|nondec` | 90.7 [89.3, 92.1] | 175.0 [169.0, 180.9] | 1.47 [1.45, 1.50] | 2.78 [2.66, 2.91] | 7.2 [7.0, 7.5] | 8.5 [8.1, 8.9] | 7.7 [7.4, 7.9] | 9.0 [8.6, 9.4] |
| `wtema-90|nondec` | 75.2 [74.0, 76.4] | 112.3 [108.9, 115.8] | 1.24 [1.23, 1.26] | 1.78 [1.71, 1.86] | 8.5 [8.4, 8.7] | 9.0 [8.6, 9.4] | 10.3 [10.1, 10.4] | 10.9 [10.6, 11.3] |

A miner with 20 times the first miner's hashrate, from block 13, for 6 hours:

| candidate | peak difficulty (x honest level), true stamps | lowest stamps | first block after it left (h, expected), true | lowest | next 90 blocks (h), true | lowest | hours until settled within 20 %, true | lowest |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 25.7 [25.3, 26.0] | 756.3 [634.8, 877.8] | 0.36 [0.35, 0.37] | 11.75 [9.72, 13.79] | 9.2 [9.0, 9.4] | 79.9 [69.5, 90.2] | 11.2 [10.9, 11.4] | 87.0 [76.3, 97.8] |
| `lwma-c600|mtp` | 25.6 [25.2, 26.0] | 694.7 [568.8, 820.7] | 0.36 [0.35, 0.37] | 10.35 [8.22, 12.48] | 7.6 [7.4, 7.8] | 48.9 [40.8, 57.1] | 9.0 [8.8, 9.2] | 52.5 [44.2, 60.8] |
| `lwma-cnone|nondec` | 25.6 [25.2, 26.0] | 644.4 [512.1, 776.6] | 0.36 [0.35, 0.37] | 8.37 [6.03, 10.71] | 6.2 [6.1, 6.3] | 17.0 [11.8, 22.3] | 7.4 [7.3, 7.5] | 18.1 [12.9, 23.2] |
| `lwma-cnone-pad|nondec` | 25.5 [25.1, 25.9] | 397.2 [335.2, 459.3] | 0.36 [0.35, 0.37] | 4.44 [3.33, 5.54] | 6.2 [6.1, 6.3] | 12.1 [10.1, 14.0] | 7.4 [7.3, 7.5] | 13.3 [11.4, 15.3] |
| `lwma-cnone-f4-pad|nondec` | 25.5 [25.2, 25.9] | 62.6 [59.4, 65.8] | 0.36 [0.35, 0.37] | 0.60 [0.52, 0.68] | 6.2 [6.1, 6.3] | 6.6 [6.4, 6.8] | 7.3 [7.2, 7.4] | 7.8 [7.5, 8.0] |
| `asert-b1-1800|nondec` | 25.2 [24.8, 25.5] | 63.0 [57.7, 68.2] | 0.36 [0.35, 0.36] | 0.56 [0.47, 0.64] | 3.6 [3.6, 3.6] | 3.2 [3.1, 3.3] | 3.4 [3.3, 3.5] | 3.0 [2.9, 3.2] |
| `asert-b1-3600|nondec` | 22.4 [22.1, 22.7] | 35.6 [34.1, 37.2] | 0.35 [0.34, 0.35] | 0.40 [0.37, 0.43] | 5.3 [5.3, 5.4] | 4.9 [4.9, 5.0] | 6.7 [6.5, 6.8] | 6.2 [6.1, 6.4] |
| `wtema-45|nondec` | 25.3 [24.9, 25.6] | 69.7 [64.9, 74.6] | 0.36 [0.35, 0.37] | 0.70 [0.61, 0.80] | 4.1 [4.0, 4.1] | 4.3 [4.2, 4.4] | 4.1 [4.0, 4.2] | 4.3 [4.2, 4.4] |
| `wtema-60|nondec` | 24.0 [23.7, 24.4] | 51.3 [48.0, 54.6] | 0.35 [0.35, 0.36] | 0.61 [0.55, 0.67] | 4.6 [4.6, 4.7] | 4.9 [4.8, 5.0] | 5.2 [5.1, 5.3] | 5.4 [5.2, 5.6] |
| `wtema-90|nondec` | 22.3 [22.0, 22.6] | 37.5 [36.0, 39.0] | 0.35 [0.34, 0.35] | 0.46 [0.43, 0.49] | 5.7 [5.7, 5.8] | 5.8 [5.7, 5.9] | 7.4 [7.3, 7.5] | 7.5 [7.4, 7.7] |

The present rule at launch is the worst case of the whole study: a
hundredfold miner backdating from the first block leaves a difficulty in
the thousands and a chain that needs two weeks for 90 blocks. Under ASERT
and WTEMA the launch is no different from any other time, because there is
no short window.

### 6.4 Hashrate shares from 50 to 90 percent (scenario e)

The backdating miner has the given share of the total hashrate (the audit
modelled 84 % and above).

Peak difficulty divided by what the total hashrate justifies; lowest stamps for 24 hours:

| candidate \ share of the hashrate | 50 % | 55 % | 60 % | 66.7 % | 70 % | 75 % | 80 % | 84 % | 90 % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 1.51 [1.49, 1.53] | 1.59 [1.57, 1.62] | 1.71 [1.68, 1.75] | 2.10 [2.02, 2.19] | 2.44 [2.34, 2.53] | 3.68 [3.39, 3.96] | 6.85 [6.07, 7.64] | 12.53 [10.03, 15.03] | 33.58 [29.55, 37.60] |
| `lwma-c600|mtp` | 1.45 [1.43, 1.46] | 1.50 [1.48, 1.53] | 1.55 [1.52, 1.58] | 1.69 [1.64, 1.73] | 1.79 [1.74, 1.83] | 2.16 [2.06, 2.27] | 3.16 [2.80, 3.52] | 6.03 [4.90, 7.15] | 21.86 [18.07, 25.66] |
| `lwma-cnone|nondec` | 1.44 [1.42, 1.46] | 1.50 [1.48, 1.53] | 1.53 [1.50, 1.56] | 1.62 [1.58, 1.66] | 1.69 [1.64, 1.73] | 1.89 [1.81, 1.96] | 2.37 [2.16, 2.58] | 3.58 [2.30, 4.86] | 14.82 [10.43, 19.21] |
| `lwma-cnone-pad|nondec` | 1.44 [1.42, 1.46] | 1.50 [1.48, 1.53] | 1.53 [1.50, 1.56] | 1.62 [1.58, 1.66] | 1.69 [1.64, 1.73] | 1.89 [1.81, 1.96] | 2.37 [2.16, 2.58] | 3.58 [2.30, 4.86] | 14.82 [10.43, 19.21] |
| `lwma-cnone-f4-pad|nondec` | 1.44 [1.42, 1.46] | 1.50 [1.48, 1.52] | 1.53 [1.50, 1.56] | 1.61 [1.58, 1.65] | 1.68 [1.64, 1.72] | 1.84 [1.79, 1.89] | 2.11 [2.05, 2.18] | 2.37 [2.28, 2.45] | 3.13 [3.01, 3.25] |
| `asert-b1-1800|nondec` | 1.40 [1.38, 1.42] | 1.44 [1.42, 1.45] | 1.47 [1.44, 1.49] | 1.52 [1.49, 1.54] | 1.56 [1.53, 1.58] | 1.66 [1.63, 1.70] | 1.83 [1.77, 1.88] | 2.05 [1.96, 2.14] | 3.02 [2.82, 3.22] |
| `asert-b1-3600|nondec` | 1.22 [1.21, 1.23] | 1.23 [1.22, 1.24] | 1.25 [1.23, 1.26] | 1.26 [1.25, 1.27] | 1.28 [1.26, 1.29] | 1.31 [1.30, 1.33] | 1.37 [1.35, 1.39] | 1.43 [1.41, 1.46] | 1.72 [1.67, 1.78] |
| `wtema-45|nondec` | 1.43 [1.41, 1.44] | 1.47 [1.45, 1.49] | 1.51 [1.48, 1.53] | 1.57 [1.55, 1.60] | 1.62 [1.59, 1.65] | 1.74 [1.70, 1.77] | 1.95 [1.88, 2.01] | 2.23 [2.13, 2.32] | 3.35 [3.16, 3.54] |
| `wtema-60|nondec` | 1.33 [1.32, 1.35] | 1.36 [1.34, 1.37] | 1.39 [1.37, 1.40] | 1.42 [1.40, 1.44] | 1.46 [1.44, 1.48] | 1.53 [1.50, 1.55] | 1.66 [1.62, 1.69] | 1.83 [1.77, 1.89] | 2.49 [2.38, 2.60] |
| `wtema-90|nondec` | 1.23 [1.22, 1.24] | 1.24 [1.23, 1.26] | 1.26 [1.25, 1.28] | 1.28 [1.27, 1.29] | 1.30 [1.29, 1.32] | 1.34 [1.33, 1.36] | 1.41 [1.38, 1.43] | 1.50 [1.47, 1.52] | 1.83 [1.77, 1.90] |

Hours for the first 90 blocks after the miner leaves; lowest stamps for 24 hours:

| candidate \ share of the hashrate | 50 % | 55 % | 60 % | 66.7 % | 70 % | 75 % | 80 % | 84 % | 90 % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 2.1 [2.1, 2.2] | 2.3 [2.3, 2.3] | 2.5 [2.5, 2.6] | 3.0 [2.9, 3.0] | 3.3 [3.2, 3.4] | 4.8 [4.5, 5.1] | 9.2 [8.4, 10.0] | 19.3 [17.2, 21.4] | 69.6 [63.1, 76.1] |
| `lwma-c600|mtp` | 2.0 [2.0, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.3, 2.3] | 2.5 [2.5, 2.6] | 2.7 [2.6, 2.7] | 3.1 [3.0, 3.1] | 4.0 [3.7, 4.2] | 6.5 [5.8, 7.1] | 27.3 [24.4, 30.3] |
| `lwma-cnone|nondec` | 2.0 [2.0, 2.1] | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.4 [3.4, 3.4] | 4.8 [4.4, 5.2] |
| `lwma-cnone-pad|nondec` | 2.0 [2.0, 2.1] | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.4 [3.4, 3.4] | 4.8 [4.4, 5.2] |
| `lwma-cnone-f4-pad|nondec` | 2.0 [2.0, 2.1] | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.1, 3.2] | 3.4 [3.4, 3.5] | 4.3 [4.2, 4.4] |
| `asert-b1-1800|nondec` | 1.9 [1.9, 1.9] | 2.0 [2.0, 2.0] | 2.1 [2.0, 2.1] | 2.2 [2.2, 2.2] | 2.3 [2.2, 2.3] | 2.4 [2.3, 2.4] | 2.5 [2.5, 2.5] | 2.6 [2.6, 2.7] | 2.9 [2.8, 2.9] |
| `asert-b1-3600|nondec` | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.3] | 2.5 [2.4, 2.5] | 2.7 [2.6, 2.7] | 2.8 [2.7, 2.8] | 3.0 [3.0, 3.0] | 3.3 [3.2, 3.3] | 3.6 [3.5, 3.6] | 4.1 [4.1, 4.2] |
| `wtema-45|nondec` | 2.0 [2.0, 2.0] | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.3] | 2.4 [2.4, 2.4] | 2.5 [2.5, 2.5] | 2.7 [2.7, 2.7] | 2.9 [2.9, 2.9] | 3.4 [3.3, 3.4] |
| `wtema-60|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.3, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.8 [2.7, 2.8] | 3.0 [2.9, 3.0] | 3.2 [3.2, 3.3] | 3.8 [3.8, 3.8] |
| `wtema-90|nondec` | 2.3 [2.2, 2.3] | 2.4 [2.3, 2.4] | 2.5 [2.5, 2.5] | 2.8 [2.7, 2.8] | 2.9 [2.8, 2.9] | 3.1 [3.1, 3.2] | 3.5 [3.4, 3.5] | 3.8 [3.7, 3.8] | 4.5 [4.5, 4.5] |

The same with true timestamps for 6 hours (what the hashrate change alone costs):

| candidate \ share of the hashrate | 50 % | 55 % | 60 % | 66.7 % | 70 % | 75 % | 80 % | 84 % | 90 % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 2.1 [2.1, 2.2] | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.4] | 2.6 [2.5, 2.6] | 2.7 [2.6, 2.7] | 3.0 [2.9, 3.0] | 3.4 [3.3, 3.5] | 3.9 [3.8, 3.9] | 5.3 [5.1, 5.4] |
| `lwma-c600|mtp` | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.9 [2.8, 2.9] | 3.2 [3.2, 3.3] | 3.6 [3.5, 3.6] | 4.7 [4.6, 4.8] |
| `lwma-cnone|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.8 [2.8, 2.9] | 3.1 [3.1, 3.2] | 3.5 [3.4, 3.5] | 4.3 [4.3, 4.4] |
| `lwma-cnone-pad|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.8 [2.8, 2.9] | 3.1 [3.1, 3.2] | 3.5 [3.4, 3.5] | 4.3 [4.3, 4.4] |
| `lwma-cnone-f4-pad|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.8 [2.8, 2.9] | 3.1 [3.1, 3.2] | 3.5 [3.4, 3.5] | 4.3 [4.3, 4.4] |
| `asert-b1-1800|nondec` | 2.0 [1.9, 2.0] | 2.0 [2.0, 2.0] | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.3] | 2.4 [2.4, 2.4] | 2.6 [2.6, 2.6] | 2.7 [2.7, 2.7] | 3.1 [3.1, 3.1] |
| `asert-b1-3600|nondec` | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.4] | 2.5 [2.4, 2.5] | 2.7 [2.7, 2.7] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.3 [3.3, 3.4] | 3.6 [3.6, 3.7] | 4.3 [4.2, 4.3] |
| `wtema-45|nondec` | 2.0 [2.0, 2.0] | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.4 [2.3, 2.4] | 2.5 [2.5, 2.5] | 2.7 [2.7, 2.7] | 2.9 [2.8, 2.9] | 3.3 [3.3, 3.4] |
| `wtema-60|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.5, 2.5] | 2.6 [2.6, 2.6] | 2.7 [2.7, 2.8] | 3.0 [3.0, 3.0] | 3.2 [3.2, 3.2] | 3.7 [3.7, 3.7] |
| `wtema-90|nondec` | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.4] | 2.5 [2.5, 2.6] | 2.8 [2.7, 2.8] | 2.9 [2.8, 2.9] | 3.2 [3.1, 3.2] | 3.4 [3.4, 3.5] | 3.8 [3.7, 3.8] | 4.5 [4.4, 4.5] |

Lowest stamps for 6 hours:

| candidate \ share of the hashrate | 50 % | 55 % | 60 % | 66.7 % | 70 % | 75 % | 80 % | 84 % | 90 % |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.4, 2.5] | 3.0 [2.9, 3.0] | 3.3 [3.2, 3.4] | 4.0 [3.9, 4.2] | 6.0 [5.7, 6.4] | 9.2 [8.7, 9.7] | 22.5 [20.9, 24.1] |
| `lwma-c600|mtp` | 2.1 [2.0, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.5 [2.5, 2.6] | 2.7 [2.6, 2.7] | 3.1 [3.0, 3.2] | 3.9 [3.7, 4.0] | 4.9 [4.7, 5.1] | 11.1 [10.3, 12.0] |
| `lwma-cnone|nondec` | 2.1 [2.0, 2.1] | 2.1 [2.1, 2.2] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.4 [3.4, 3.5] | 4.6 [4.4, 4.8] |
| `lwma-cnone-pad|nondec` | 2.1 [2.0, 2.1] | 2.1 [2.1, 2.2] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.4 [3.4, 3.5] | 4.6 [4.4, 4.8] |
| `lwma-cnone-f4-pad|nondec` | 2.1 [2.0, 2.1] | 2.1 [2.1, 2.2] | 2.2 [2.2, 2.3] | 2.4 [2.4, 2.5] | 2.5 [2.5, 2.6] | 2.8 [2.8, 2.8] | 3.1 [3.0, 3.1] | 3.4 [3.4, 3.5] | 4.3 [4.2, 4.3] |
| `asert-b1-1800|nondec` | 1.9 [1.9, 2.0] | 2.0 [2.0, 2.0] | 2.1 [2.1, 2.1] | 2.2 [2.1, 2.2] | 2.3 [2.2, 2.3] | 2.3 [2.3, 2.4] | 2.5 [2.5, 2.6] | 2.6 [2.6, 2.6] | 2.9 [2.9, 2.9] |
| `asert-b1-3600|nondec` | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.4] | 2.5 [2.4, 2.5] | 2.7 [2.7, 2.7] | 2.8 [2.7, 2.8] | 3.0 [3.0, 3.1] | 3.3 [3.3, 3.3] | 3.6 [3.5, 3.6] | 4.1 [4.1, 4.2] |
| `wtema-45|nondec` | 2.0 [2.0, 2.0] | 2.1 [2.0, 2.1] | 2.1 [2.1, 2.2] | 2.3 [2.3, 2.3] | 2.4 [2.3, 2.4] | 2.5 [2.5, 2.6] | 2.7 [2.7, 2.7] | 2.9 [2.9, 2.9] | 3.3 [3.3, 3.3] |
| `wtema-60|nondec` | 2.1 [2.1, 2.1] | 2.2 [2.2, 2.2] | 2.3 [2.3, 2.3] | 2.5 [2.4, 2.5] | 2.6 [2.5, 2.6] | 2.7 [2.7, 2.8] | 3.0 [3.0, 3.0] | 3.2 [3.2, 3.2] | 3.8 [3.7, 3.8] |
| `wtema-90|nondec` | 2.2 [2.2, 2.3] | 2.4 [2.3, 2.4] | 2.5 [2.5, 2.5] | 2.8 [2.7, 2.8] | 2.9 [2.8, 2.9] | 3.1 [3.1, 3.2] | 3.4 [3.4, 3.5] | 3.8 [3.7, 3.8] | 4.5 [4.5, 4.5] |

Under the present rule the effect starts well below the audit's threshold
of 84 %: at 75 % for 24 hours the peak is 3.7 times what the hashrate
justifies and the recovery is visibly slower; at 84 % it is 12.5 times.
Under the two proposals the peak stays below 2 up to 84 % and the recovery
is about what the hashrate change alone costs.

### 6.5 Extreme drops; is an emergency rule needed

A miner with 300 or 1,000 times the rest for one hour.

| candidate | m | stamps | difficulty when it leaves (x honest level) | first block, expected (h) | next 90 (h) | settled (h) | lowest difficulty afterwards (x, median) | 5th percentile | fastest 20 blocks afterwards (s per block, median) | 5th percentile | blocks against schedule in the 24 h after |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 300 | true | 275 [268, 282] | 4.6 [4.5, 4.7] | 85.3 [82.4, 88.2] | 93.1 [90.2, 96.1] | 0.811 | 0.72176 | 31.3 | 24.66 | -1432 [-1433, -1432] |
| `current|mtp` | 300 | lowest | 1974 [1873, 2076] | 32.9 [31.2, 34.6] | 224.1 [208.8, 239.3] | 238.5 [222.9, 254.2] | 0.809 | 0.73408 | 31.2 | 25.83 | -1439 [-1439, -1439] |
| `current|mtp` | 1000 | true | 905 [880, 930] | 15.1 [14.7, 15.5] | 272.8 [261.2, 284.4] | 292.6 [280.6, 304.6] | 0.809 | 0.73381 | 30.7 | 24.69 | -1438 [-1438, -1438] |
| `current|mtp` | 1000 | lowest | 6735 [6431, 7039] | 112.2 [107.2, 117.3] | 745.2 [700.6, 789.8] (2 of 100 never) | 785.1 [739.3, 830.9] (2 of 100 never) | 0.808 | 0.74543 | 31.6 | 24.88 | -1440 [-1440, -1440] |
| `lwma-c600|mtp` | 300 | true | 275 [268, 283] | 4.6 [4.5, 4.7] | 58.7 [56.5, 60.8] | 62.9 [60.8, 65.1] | 0.807 | 0.71715 | 31.2 | 24.66 | -1429 [-1430, -1428] |
| `lwma-c600|mtp` | 300 | lowest | 1913 [1805, 2021] | 31.9 [30.1, 33.7] | 139.5 [128.6, 150.5] | 146.1 [135.0, 157.1] | 0.807 | 0.71994 | 30.5 | 25.78 | -1438 [-1439, -1438] |
| `lwma-c600|mtp` | 1000 | true | 904 [878, 929] | 15.1 [14.6, 15.5] | 187.0 [178.1, 195.8] | 195.8 [186.8, 204.7] | 0.807 | 0.72829 | 30.6 | 23.91 | -1438 [-1438, -1437] |
| `lwma-c600|mtp` | 1000 | lowest | 6695 [6382, 7009] | 111.6 [106.4, 116.8] | 480.5 [443.0, 518.0] | 495.3 [457.5, 533.2] | 0.801 | 0.72751 | 31.3 | 23.33 | -1440 [-1440, -1440] |
| `lwma-cnone|nondec` | 300 | true | 275 [268, 283] | 4.6 [4.5, 4.7] | 21.1 [20.5, 21.7] | 23.1 [22.6, 23.7] | 0.885 | 0.73177 | 37.6 | 25.98 | -1198 [-1218, -1177] |
| `lwma-cnone|nondec` | 300 | lowest | 1913 [1797, 2029] | 31.9 [29.9, 33.8] | 50.6 [44.1, 57.0] | 51.6 [45.2, 58.0] | 0.790 | 0.69757 | 30.5 | 25.22 | -1404 [-1415, -1394] |
| `lwma-cnone|nondec` | 1000 | true | 904 [878, 929] | 15.1 [14.6, 15.5] | 41.4 [39.4, 43.3] | 43.7 [41.8, 45.6] | 0.810 | 0.72738 | 32.4 | 25.05 | -1419 [-1422, -1415] |
| `lwma-cnone|nondec` | 1000 | lowest | 6735 [6418, 7053] | 112.3 [107.0, 117.5] | 156.2 [131.8, 180.7] | 157.3 [132.9, 181.7] | 0.785 | 0.65059 | 32.5 | 24.17 | -1437 [-1439, -1435] |
| `lwma-cnone-pad|nondec` | 300 | true | 275 [268, 283] | 4.6 [4.5, 4.7] | 21.2 [20.6, 21.8] | 23.2 [22.6, 23.8] | 0.885 | 0.73188 | 37.6 | 25.98 | -1199 [-1219, -1178] |
| `lwma-cnone-pad|nondec` | 300 | lowest | 1914 [1799, 2030] | 31.9 [30.0, 33.8] | 50.5 [44.1, 57.0] | 51.6 [45.2, 58.0] | 0.790 | 0.69760 | 30.5 | 25.22 | -1404 [-1415, -1394] |
| `lwma-cnone-pad|nondec` | 1000 | true | 904 [878, 929] | 15.1 [14.6, 15.5] | 41.4 [39.4, 43.3] | 43.7 [41.8, 45.6] | 0.810 | 0.72746 | 32.4 | 25.05 | -1419 [-1422, -1415] |
| `lwma-cnone-pad|nondec` | 1000 | lowest | 6722 [6404, 7039] | 112.0 [106.7, 117.3] | 157.1 [132.6, 181.5] | 158.2 [133.8, 182.5] | 0.784 | 0.65055 | 32.5 | 24.17 | -1437 [-1439, -1436] |
| `lwma-cnone-f4-pad|nondec` | 300 | true | 249 [242, 256] | 4.2 [4.0, 4.3] | 19.4 [19.0, 19.8] | 21.4 [21.1, 21.8] | 0.897 | 0.77997 | 37.1 | 28.70 | -1116 [-1135, -1097] |
| `lwma-cnone-f4-pad|nondec` | 300 | lowest | 321 [314, 328] | 5.4 [5.2, 5.5] | 19.8 [19.3, 20.2] | 21.8 [21.4, 22.2] | 0.876 | 0.76536 | 35.1 | 27.54 | -1132 [-1153, -1111] |
| `lwma-cnone-f4-pad|nondec` | 1000 | true | 842 [819, 865] | 14.0 [13.6, 14.4] | 37.2 [36.0, 38.4] | 39.4 [38.3, 40.6] | 0.802 | 0.73351 | 31.9 | 24.57 | -1411 [-1414, -1408] |
| `lwma-cnone-f4-pad|nondec` | 1000 | lowest | 1066 [1040, 1092] | 17.8 [17.3, 18.2] | 41.5 [38.6, 44.5] | 43.7 [40.8, 46.6] | 0.807 | 0.74973 | 31.2 | 24.76 | -1415 [-1418, -1412] |
| `asert-b1-1800|nondec` | 300 | true | 230 [225, 235] | 3.8 [3.8, 3.9] | 6.0 [5.7, 6.4] | 6.0 [5.5, 6.4] | 0.713 | 0.00049 | 27.4 | 0.04 | -235 [-236, -233] |
| `asert-b1-1800|nondec` | 300 | lowest | 389 [372, 405] | 6.5 [6.2, 6.7] | 8.2 [6.9, 9.6] | 8.7 [7.3, 10.2] | 0.368 | 0.00000 | 20.4 | 0.00 | -222 [-246, -197] |
| `asert-b1-1800|nondec` | 1000 | true | 763 [745, 781] | 12.7 [12.4, 13.0] | 13.2 [10.8, 15.7] | 14.0 [11.5, 16.6] | 0.006 | 0.00000 | 0.5 | 0.00 | -390 [-456, -324] |
| `asert-b1-1800|nondec` | 1000 | lowest | 1385 [1346, 1423] | 23.1 [22.4, 23.7] | 24.1 [20.3, 27.9] | 25.1 [21.2, 28.9] | 0.000 | 0.00000 | 0.0 | 0.00 | -766 [-883, -649] |
| `asert-b1-3600|nondec` | 300 | true | 153 [151, 156] | 2.6 [2.5, 2.6] | 8.5 [8.2, 8.8] | 9.8 [9.5, 10.2] | 0.851 | 0.47361 | 29.4 | 20.51 | -436 [-438, -434] |
| `asert-b1-3600|nondec` | 300 | lowest | 198 [193, 203] | 3.3 [3.2, 3.4] | 8.3 [7.9, 8.7] | 9.6 [9.1, 10.0] | 0.848 | 0.09201 | 29.3 | 4.84 | -414 [-416, -412] |
| `asert-b1-3600|nondec` | 1000 | true | 503 [495, 511] | 8.4 [8.3, 8.5] | 13.9 [12.5, 15.3] | 15.3 [13.8, 16.8] | 0.797 | 0.00000 | 27.5 | 0.00 | -622 [-674, -571] |
| `asert-b1-3600|nondec` | 1000 | lowest | 690 [677, 704] | 11.5 [11.3, 11.7] | 15.8 [13.3, 18.3] | 17.2 [14.6, 19.8] | 0.458 | 0.00000 | 24.2 | 0.00 | -615 [-673, -558] |
| `wtema-45|nondec` | 300 | true | 227 [223, 232] | 3.8 [3.7, 3.9] | 9.8 [9.1, 10.4] | 9.7 [9.1, 10.3] | 0.783 | 0.70635 | 30.9 | 24.76 | -512 [-548, -475] |
| `wtema-45|nondec` | 300 | lowest | 383 [370, 397] | 6.4 [6.2, 6.6] | 11.1 [10.1, 12.1] | 11.1 [10.2, 12.1] | 0.790 | 0.70625 | 31.0 | 24.78 | -584 [-637, -531] |
| `wtema-45|nondec` | 1000 | true | 754 [737, 771] | 12.6 [12.3, 12.8] | 18.3 [16.3, 20.4] | 18.4 [16.4, 20.5] | 0.806 | 0.73151 | 31.6 | 24.74 | -899 [-965, -832] |
| `wtema-45|nondec` | 1000 | lowest | 1341 [1301, 1380] | 22.3 [21.7, 23.0] | 27.1 [23.5, 30.7] | 27.2 [23.6, 30.8] | 0.800 | 0.73111 | 31.2 | 24.04 | -1087 [-1155, -1020] |
| `wtema-60|nondec` | 300 | true | 192 [188, 196] | 3.2 [3.1, 3.3] | 9.5 [9.1, 9.9] | 10.3 [9.8, 10.7] | 0.818 | 0.75814 | 31.2 | 23.55 | -503 [-526, -480] |
| `wtema-60|nondec` | 300 | lowest | 294 [286, 301] | 4.9 [4.8, 5.0] | 11.8 [10.9, 12.6] | 12.4 [11.5, 13.3] | 0.835 | 0.75983 | 31.3 | 25.58 | -634 [-683, -586] |
| `wtema-60|nondec` | 1000 | true | 642 [630, 654] | 10.7 [10.5, 10.9] | 18.1 [16.0, 20.3] | 18.8 [16.7, 21.0] | 0.838 | 0.77339 | 32.6 | 24.28 | -906 [-964, -847] |
| `wtema-60|nondec` | 1000 | lowest | 1012 [987, 1037] | 16.9 [16.5, 17.3] | 24.1 [21.0, 27.2] | 24.7 [21.6, 27.7] | 0.842 | 0.76451 | 31.7 | 24.48 | -1071 [-1134, -1008] |
| `wtema-90|nondec` | 300 | true | 149 [147, 152] | 2.5 [2.5, 2.5] | 10.9 [10.5, 11.3] | 12.8 [12.3, 13.2] | 0.875 | 0.80343 | 31.1 | 24.31 | -611 [-634, -588] |
| `wtema-90|nondec` | 300 | lowest | 195 [190, 199] | 3.2 [3.2, 3.3] | 11.6 [11.0, 12.3] | 13.4 [12.8, 14.1] | 0.876 | 0.81531 | 31.1 | 24.21 | -647 [-677, -617] |
| `wtema-90|nondec` | 1000 | true | 490 [483, 497] | 8.2 [8.1, 8.3] | 17.8 [16.8, 18.9] | 19.6 [18.5, 20.6] | 0.910 | 0.81525 | 33.2 | 25.25 | -982 [-1025, -939] |
| `wtema-90|nondec` | 1000 | lowest | 667 [656, 678] | 11.1 [10.9, 11.3] | 21.4 [19.5, 23.3] | 23.1 [21.1, 25.0] | 0.899 | 0.80433 | 32.8 | 26.45 | -1083 [-1134, -1031] |

- Under the present rule a thousandfold miner that leaves, without any
  false timestamp, stalls the chain for 11 days; with backdating for about
  a month, and in 2 of 100 runs the chain had not produced 90 blocks after
  60 days.
- Under `wtema-60` the first block takes 11 to 17 hours in expectation and
  the next 90 blocks about a day. In 95 % of the runs the difficulty stayed
  above 0.76 times the right level afterwards.
- Under ASERT the recovery is faster on average, but in the worst
  twentieth of the runs the difficulty collapses to nearly nothing and
  thousands of blocks follow within seconds (5th percentile columns). A
  difficulty below 64 also makes shares free (finding QBQ-C-6).

An emergency rule (for example: the difficulty of a block falls with the
block's own timestamp) would shorten the one thing the proposals do not:
the first block after a drop. We did not measure one, because the
measurements do not show the need that would justify its risks. Such a
rule makes a block's difficulty depend on its own timestamp, which gives
every miner a reason to stamp late and makes absolute ASERT's collapse the
normal case. With proposal A the chain after a 99.9 % drop is slow for a
day, not for weeks, and a drop of 99 % costs
7.3 [7.1, 7.5]
hours for 90 blocks.

### 6.6 Hopping (scenario g)

Steady miners with hashrate 1 and a miner with 1, 3 or 10 times that which
mines a block only when its difficulty is at most a threshold (1.02 to 8
times the steady level). 24 runs of 10,000 blocks after a start-up of
2,000. Shown per size: the threshold that is best for the hopper, its
blocks per hash divided by the steady miners' (1.00 is fair), the 99th
percentile of block time and the number of blocks per scheduled block.

| candidate | hopper 1 x the steady miners: its best threshold | blocks per hash against the steady miners | 99th percentile of block time (s) | blocks per scheduled block | hopper 3 x the steady miners: its best threshold | blocks per hash against the steady miners | 99th percentile of block time (s) | blocks per scheduled block | hopper 10 x the steady miners: its best threshold | blocks per hash against the steady miners | 99th percentile of block time (s) | blocks per scheduled block |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 1.02 | 1.099 [1.085, 1.114] | 295 [293, 298] | 0.992 [0.991, 0.993] | 1.02 | 1.107 [1.092, 1.122] | 300 [297, 303] | 0.992 [0.991, 0.993] | 1.02 | 1.100 [1.081, 1.118] | 298 [296, 299] | 0.992 [0.992, 0.993] |
| `lwma-c600|mtp` | 1.02 | 1.101 [1.087, 1.116] | 295 [292, 297] | 0.996 [0.996, 0.996] | 1.02 | 1.103 [1.088, 1.119] | 299 [297, 302] | 0.996 [0.996, 0.997] | 1.02 | 1.103 [1.083, 1.124] | 297 [296, 299] | 0.997 [0.996, 0.997] |
| `lwma-cnone|nondec` | 1.02 | 1.102 [1.087, 1.117] | 294 [292, 297] | 0.996 [0.996, 0.997] | 1.02 | 1.104 [1.088, 1.121] | 300 [297, 302] | 0.997 [0.996, 0.997] | 1.02 | 1.105 [1.085, 1.125] | 297 [296, 299] | 0.997 [0.996, 0.997] |
| `lwma-cnone-pad|nondec` | 1.02 | 1.104 [1.091, 1.118] | 294 [292, 296] | 0.996 [0.996, 0.996] | 1.02 | 1.107 [1.091, 1.122] | 300 [297, 302] | 0.997 [0.996, 0.997] | 1.02 | 1.106 [1.086, 1.127] | 298 [296, 299] | 0.997 [0.996, 0.997] |
| `lwma-cnone-f4-pad|nondec` | 1.02 | 1.104 [1.091, 1.118] | 294 [292, 296] | 0.996 [0.996, 0.996] | 1.02 | 1.107 [1.091, 1.122] | 300 [297, 302] | 0.997 [0.996, 0.997] | 1.02 | 1.106 [1.086, 1.127] | 298 [296, 299] | 0.997 [0.996, 0.997] |
| `asert-b1-1800|nondec` | 1.02 | 1.113 [1.100, 1.126] | 294 [292, 296] | 1.000 [1.000, 1.000] | 1.02 | 1.107 [1.093, 1.121] | 299 [297, 302] | 1.000 [1.000, 1.000] | 1.02 | 1.111 [1.092, 1.130] | 297 [296, 299] | 1.000 [1.000, 1.000] |
| `asert-b1-3600|nondec` | 1.02 | 1.068 [1.051, 1.085] | 289 [287, 291] | 1.000 [1.000, 1.000] | 1.02 | 1.071 [1.058, 1.084] | 293 [290, 295] | 1.000 [1.000, 1.000] | 1.02 | 1.069 [1.051, 1.087] | 290 [289, 292] | 1.000 [1.000, 1.000] |
| `wtema-45|nondec` | 1.02 | 1.105 [1.088, 1.122] | 297 [294, 299] | 0.988 [0.988, 0.988] | 1.02 | 1.104 [1.089, 1.119] | 301 [299, 304] | 0.987 [0.987, 0.988] | 1.02 | 1.107 [1.087, 1.127] | 299 [297, 301] | 0.987 [0.987, 0.988] |
| `wtema-60|nondec` | 1.02 | 1.078 [1.057, 1.098] | 293 [291, 295] | 0.991 [0.991, 0.991] | 1.02 | 1.082 [1.066, 1.097] | 298 [295, 300] | 0.991 [0.991, 0.991] | 1.02 | 1.088 [1.067, 1.110] | 294 [293, 296] | 0.990 [0.990, 0.991] |
| `wtema-90|nondec` | 1.02 | 1.064 [1.051, 1.076] | 289 [287, 291] | 0.994 [0.994, 0.994] | 1.02 | 1.067 [1.052, 1.081] | 294 [291, 296] | 0.994 [0.993, 0.994] | 1.02 | 1.073 [1.050, 1.096] | 291 [289, 292] | 0.994 [0.993, 0.994] |

Hopping pays 6 to 11 % per hash under every rule, at the steady miners'
expense, with no rule clearly better; the calmer rules (`wtema-90`,
ASERT 3,600) give the hopper a little less. Delays grow with the threshold
and the hopper's size (table `hop_all` in `tables.md`). A tenfold hopper
with a threshold of 5 slows the chain to 0.78 blocks per scheduled block
under the present rule (the clamp), to 0.96 under `wtema-60` (its bias
grows when the hashrate swings) and to 0.99 under LWMA without the clamp;
ASERT stays on schedule.

### 6.7 Split and rejoin (scenario h)

A network splits into two parts for some hours and rejoins; the side with
more cumulative work wins and the other side's blocks are lost.

Smaller side 30 % of the hashrate, split for 6 hours:

| candidate | smaller side: blocks per hour during the split | larger side | smaller side settled after (h) | smaller side has more work at the end | blocks lost by the losing side | settled after rejoining (h) | blocks against schedule, split plus 24 h (winning chain) | fastest 20 blocks after rejoining (s per block, median) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 45.9 [45.5, 46.3] | 56.3 [56.1, 56.6] | 3.1 [3.0, 3.2] (1 of 100 never) | 0 % [0, 4] | 276 [273, 278] | 0.5 [0.4, 0.6] | -20 [-21, -18] | 27.7 |
| `lwma-c600|mtp` | 47.2 [46.9, 47.5] | 56.6 [56.3, 56.8] | 2.8 [2.7, 3.0] (1 of 100 never) | 0 % [0, 4] | 283 [281, 285] | 0.5 [0.4, 0.6] | -15 [-16, -13] | 27.7 |
| `lwma-cnone|nondec` | 47.4 [47.1, 47.7] | 56.6 [56.4, 56.8] | 2.8 [2.7, 2.9] (1 of 100 never) | 0 % [0, 4] | 284 [283, 286] | 0.5 [0.4, 0.6] | -15 [-16, -13] | 27.7 |
| `lwma-cnone-pad|nondec` | 47.4 [47.1, 47.7] | 56.6 [56.4, 56.8] | 2.8 [2.7, 2.9] (1 of 100 never) | 0 % [0, 4] | 284 [283, 286] | 0.5 [0.4, 0.6] | -15 [-16, -13] | 27.7 |
| `lwma-cnone-f4-pad|nondec` | 47.4 [47.1, 47.7] | 56.6 [56.4, 56.8] | 2.8 [2.7, 2.9] (1 of 100 never) | 0 % [0, 4] | 284 [283, 286] | 0.5 [0.4, 0.6] | -15 [-16, -13] | 27.7 |
| `asert-b1-1800|nondec` | 51.1 [50.9, 51.3] | 57.3 [57.0, 57.5] | 2.0 [1.9, 2.2] | 0 % [0, 4] | 306 [305, 308] | 0.5 [0.4, 0.6] | -1 [-2, 0] | 27.5 |
| `asert-b1-3600|nondec` | 43.0 [42.7, 43.3] | 54.9 [54.6, 55.2] | 3.7 [3.6, 3.9] (2 of 100 never) | 0 % [0, 4] | 258 [256, 260] | 0.7 [0.6, 0.8] | -1 [-2, 1] | 26.2 |
| `wtema-45|nondec` | 49.8 [49.6, 50.0] | 56.5 [56.3, 56.7] | 2.3 [2.2, 2.4] | 0 % [0, 4] | 299 [298, 300] | 0.4 [0.4, 0.5] | -20 [-21, -19] | 27.7 |
| `wtema-60|nondec` | 47.0 [46.7, 47.3] | 55.8 [55.6, 56.1] | 2.9 [2.8, 3.0] (1 of 100 never) | 0 % [0, 4] | 282 [280, 284] | 0.6 [0.5, 0.7] | -15 [-17, -14] | 27.1 |
| `wtema-90|nondec` | 41.8 [41.4, 42.1] | 54.4 [54.1, 54.7] | 4.0 [3.9, 4.1] (6 of 100 never) | 0 % [0, 4] | 251 [249, 252] | 0.7 [0.6, 0.8] | -10 [-12, -9] | 26.2 |

Smaller side 50 % of the hashrate, split for 6 hours:

| candidate | smaller side: blocks per hour during the split | larger side | smaller side settled after (h) | smaller side has more work at the end | blocks lost by the losing side | settled after rejoining (h) | blocks against schedule, split plus 24 h (winning chain) | fastest 20 blocks after rejoining (s per block, median) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 52.8 [52.5, 53.1] | 52.8 [52.5, 53.2] | 1.8 [1.7, 2.0] | 48 % [38, 58] | 314 [313, 316] | 0.7 [0.6, 0.8] | -28 [-30, -26] | 26.4 |
| `lwma-c600|mtp` | 53.3 [53.0, 53.6] | 53.3 [53.0, 53.6] | 1.7 [1.6, 1.9] | 48 % [38, 58] | 318 [316, 319] | 0.7 [0.6, 0.8] | -22 [-23, -20] | 26.1 |
| `lwma-cnone|nondec` | 53.3 [53.0, 53.6] | 53.3 [53.0, 53.7] | 1.7 [1.6, 1.8] | 48 % [38, 58] | 318 [316, 320] | 0.7 [0.6, 0.8] | -21 [-23, -20] | 26.1 |
| `lwma-cnone-pad|nondec` | 53.3 [53.0, 53.6] | 53.3 [53.0, 53.7] | 1.7 [1.6, 1.8] | 48 % [38, 58] | 318 [316, 320] | 0.7 [0.6, 0.8] | -21 [-23, -20] | 26.1 |
| `lwma-cnone-f4-pad|nondec` | 53.3 [53.0, 53.6] | 53.3 [53.0, 53.7] | 1.7 [1.6, 1.8] | 48 % [38, 58] | 318 [316, 320] | 0.7 [0.6, 0.8] | -21 [-23, -20] | 26.1 |
| `asert-b1-1800|nondec` | 54.9 [54.7, 55.2] | 54.9 [54.6, 55.1] | 1.4 [1.3, 1.5] | 46 % [37, 56] | 328 [327, 329] | 0.8 [0.7, 0.9] | -1 [-2, 0] | 26.1 |
| `asert-b1-3600|nondec` | 50.0 [49.7, 50.4] | 50.1 [49.8, 50.5] | 2.5 [2.4, 2.6] | 49 % [39, 59] | 298 [296, 300] | 1.4 [1.3, 1.4] | -1 [-3, 1] | 23.9 |
| `wtema-45|nondec` | 53.9 [53.7, 54.2] | 53.9 [53.7, 54.2] | 1.5 [1.4, 1.7] | 50 % [40, 60] | 322 [321, 324] | 0.8 [0.7, 0.9] | -22 [-23, -20] | 26.4 |
| `wtema-60|nondec` | 52.3 [52.0, 52.6] | 52.4 [52.1, 52.7] | 1.9 [1.8, 2.1] | 47 % [38, 57] | 312 [311, 314] | 1.0 [0.9, 1.1] | -17 [-19, -16] | 24.6 |
| `wtema-90|nondec` | 49.3 [49.0, 49.7] | 49.3 [48.9, 49.7] | 2.7 [2.6, 2.8] | 50 % [40, 60] | 293 [291, 295] | 1.4 [1.3, 1.5] | -12 [-14, -10] | 23.8 |

Smaller side 10 % of the hashrate, split for 24 hours:

| candidate | smaller side: blocks per hour during the split | larger side | smaller side settled after (h) | smaller side has more work at the end | blocks lost by the losing side | settled after rejoining (h) | blocks against schedule, split plus 24 h (winning chain) | fastest 20 blocks after rejoining (s per block, median) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 49.6 [49.3, 49.8] | 59.3 [59.2, 59.3] | 6.3 [6.2, 6.5] | 0 % [0, 4] | 1189 [1183, 1195] | 0.1 [0.0, 0.1] | -26 [-28, -24] | 29.6 |
| `lwma-c600|mtp` | 51.3 [51.1, 51.5] | 59.4 [59.4, 59.5] | 5.4 [5.3, 5.6] | 0 % [0, 4] | 1231 [1227, 1236] | 0.1 [0.0, 0.2] | -18 [-20, -16] | 29.5 |
| `lwma-cnone|nondec` | 52.2 [52.0, 52.3] | 59.5 [59.4, 59.5] | 5.0 [4.9, 5.1] | 0 % [0, 4] | 1252 [1249, 1255] | 0.1 [0.0, 0.2] | -18 [-19, -16] | 29.5 |
| `lwma-cnone-pad|nondec` | 52.2 [52.1, 52.3] | 59.5 [59.4, 59.5] | 5.0 [4.9, 5.1] | 0 % [0, 4] | 1252 [1249, 1255] | 0.1 [0.0, 0.2] | -18 [-19, -16] | 29.5 |
| `lwma-cnone-f4-pad|nondec` | 52.2 [52.1, 52.3] | 59.5 [59.4, 59.5] | 5.0 [4.9, 5.1] | 0 % [0, 4] | 1252 [1249, 1255] | 0.1 [0.0, 0.2] | -18 [-19, -16] | 29.5 |
| `asert-b1-1800|nondec` | 55.9 [55.8, 55.9] | 59.9 [59.8, 59.9] | 3.0 [2.9, 3.1] | 0 % [0, 4] | 1341 [1340, 1343] | 0.1 [0.1, 0.2] | 1 [-0, 2] | 29.3 |
| `asert-b1-3600|nondec` | 51.8 [51.7, 51.8] | 59.7 [59.6, 59.8] | 5.7 [5.5, 5.8] | 0 % [0, 4] | 1242 [1241, 1244] | 0.0 [0.0, 0.1] | 2 [0, 4] | 28.6 |
| `wtema-45|nondec` | 54.7 [54.7, 54.8] | 59.2 [59.1, 59.2] | 3.4 [3.3, 3.5] | 0 % [0, 4] | 1314 [1312, 1315] | 0.1 [0.0, 0.1] | -31 [-32, -30] | 29.6 |
| `wtema-60|nondec` | 53.5 [53.4, 53.6] | 59.3 [59.2, 59.4] | 4.2 [4.1, 4.3] | 0 % [0, 4] | 1284 [1282, 1286] | 0.0 [0.0, 0.1] | -22 [-24, -21] | 29.1 |
| `wtema-90|nondec` | 50.8 [50.7, 50.9] | 59.4 [59.3, 59.5] | 6.1 [6.0, 6.2] | 0 % [0, 4] | 1219 [1217, 1221] | 0.0 [0.0, 0.0] | -14 [-16, -12] | 28.6 |

Smaller side 50 % of the hashrate, split for 24 hours:

| candidate | smaller side: blocks per hour during the split | larger side | smaller side settled after (h) | smaller side has more work at the end | blocks lost by the losing side | settled after rejoining (h) | blocks against schedule, split plus 24 h (winning chain) | fastest 20 blocks after rejoining (s per block, median) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `current|mtp` | 57.8 [57.7, 57.8] | 57.8 [57.7, 57.9] | 1.8 [1.7, 1.9] | 43 % [34, 53] | 1386 [1384, 1388] | 0.7 [0.6, 0.7] | -40 [-42, -37] | 25.8 |
| `lwma-c600|mtp` | 58.0 [57.9, 58.1] | 58.0 [58.0, 58.1] | 1.7 [1.6, 1.8] | 43 % [34, 53] | 1392 [1390, 1393] | 0.7 [0.6, 0.8] | -29 [-31, -27] | 26.0 |
| `lwma-cnone|nondec` | 58.0 [58.0, 58.1] | 58.0 [58.0, 58.1] | 1.7 [1.6, 1.8] | 43 % [34, 53] | 1392 [1391, 1394] | 0.7 [0.6, 0.8] | -29 [-30, -27] | 26.0 |
| `lwma-cnone-pad|nondec` | 58.0 [58.0, 58.1] | 58.0 [58.0, 58.1] | 1.7 [1.6, 1.8] | 43 % [34, 53] | 1392 [1391, 1394] | 0.7 [0.6, 0.8] | -29 [-30, -27] | 26.0 |
| `lwma-cnone-f4-pad|nondec` | 58.0 [58.0, 58.1] | 58.0 [58.0, 58.1] | 1.7 [1.6, 1.8] | 43 % [34, 53] | 1392 [1391, 1394] | 0.7 [0.6, 0.8] | -29 [-30, -27] | 26.0 |
| `asert-b1-1800|nondec` | 58.7 [58.6, 58.7] | 58.7 [58.6, 58.7] | 1.3 [1.2, 1.5] | 43 % [34, 53] | 1408 [1407, 1409] | 0.8 [0.7, 0.9] | -1 [-2, 1] | 25.4 |
| `asert-b1-3600|nondec` | 57.4 [57.4, 57.5] | 57.5 [57.4, 57.5] | 2.5 [2.4, 2.7] | 43 % [34, 53] | 1378 [1376, 1379] | 1.5 [1.4, 1.6] | -0 [-2, 1] | 23.3 |
| `wtema-45|nondec` | 57.9 [57.9, 58.0] | 58.0 [57.9, 58.0] | 1.5 [1.4, 1.7] | 44 % [35, 54] | 1391 [1389, 1392] | 0.8 [0.7, 0.8] | -34 [-35, -33] | 25.9 |
| `wtema-60|nondec` | 57.7 [57.6, 57.7] | 57.7 [57.6, 57.8] | 1.9 [1.8, 2.0] | 44 % [35, 54] | 1384 [1382, 1385] | 1.0 [0.9, 1.1] | -26 [-28, -24] | 24.7 |
| `wtema-90|nondec` | 57.0 [56.9, 57.0] | 57.0 [56.9, 57.1] | 2.7 [2.6, 2.9] | 46 % [37, 56] | 1366 [1365, 1368] | 1.5 [1.4, 1.6] | -17 [-19, -15] | 22.4 |

No rule changes who wins: the smaller side had more work only in even
splits. The smaller side settles within 2 to 6 hours under every rule
("never" in a six-hour split means: not before the split ended). The
rules differ only in how far the winning chain is from the schedule
afterwards (ASERT returns to it by construction).

### 6.8 What the timestamp rules cost honest miners

Ten equal honest miners whose clocks are off by -200, -60, -20, -5, 0, 0,
5, 20, 60 and 200 seconds; alone, with a 30 % miner that always stamps 300
seconds ahead, and with a 30 % miner that always stamps the lowest valid
time. 16 runs of 5,000 blocks. An honest miner whose clock is below the
lowest valid timestamp uses that timestamp ("raised"); a block is "held"
when even the lowest valid timestamp is more than 300 seconds ahead of the
true time.

| candidate | scenario | mean block time (s) | honest blocks whose timestamp had to be raised (%) | honest timestamp against true time (s, mean absolute) | blocks held as too early (per 1,000) | mean hold (s) | sd of log difficulty (%) |
|---|---|---:|---:|---:|---:|---:|---:|
| `current|mtp` | skew | 61.08 [60.96, 61.19] | 1.2 [1.2, 1.3] | 56 [56, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.6 [10.3, 11.0] |
| `current|mtp` | skew+future30 | 62.20 [62.06, 62.33] | 4.3 [4.1, 4.5] | 55 [54, 55] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.7, 11.5] |
| `current|mtp` | skew+low30 | 62.77 [62.59, 62.96] | 0.3 [0.3, 0.3] | 57 [56, 58] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.6, 11.6] |
| `current|nondec` | skew | 61.09 [60.98, 61.21] | 42.1 [41.8, 42.5] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.6 [10.3, 11.0] |
| `current|nondec` | skew+future30 | 62.24 [62.11, 62.37] | 80.1 [79.7, 80.4] | 161 [160, 162] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.7, 11.5] |
| `current|nondec` | skew+low30 | 62.81 [62.62, 63.00] | 33.1 [32.7, 33.6] | 59 [58, 60] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.6, 11.6] |
| `current|strict` | skew | 61.10 [60.98, 61.21] | 42.7 [42.4, 43.1] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.6 [10.3, 11.0] |
| `current|strict` | skew+future30 | 62.24 [62.11, 62.37] | 80.5 [80.1, 80.8] | 163 [161, 164] | 2.50 [2.19, 2.81] | 0.32 [0.29, 0.34] | 11.1 [10.7, 11.5] |
| `current|strict` | skew+low30 | 62.81 [62.63, 63.00] | 33.7 [33.3, 34.2] | 59 [58, 61] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.6, 11.6] |
| `current|back300` | skew | 61.08 [60.96, 61.19] | 1.9 [1.8, 2.0] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.6 [10.3, 11.0] |
| `current|back300` | skew+future30 | 62.20 [62.06, 62.33] | 9.3 [9.0, 9.7] | 50 [50, 51] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.7, 11.5] |
| `current|back300` | skew+low30 | 62.77 [62.59, 62.96] | 0.9 [0.8, 0.9] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.1 [10.6, 11.6] |
| `asert-b1-3600|mtp` | skew | 60.02 [59.95, 60.08] | 1.3 [1.2, 1.4] | 56 [56, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.6 [7.3, 7.9] |
| `asert-b1-3600|mtp` | skew+future30 | 60.02 [59.93, 60.10] | 4.7 [4.5, 4.9] | 55 [54, 55] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 8.3 [7.9, 8.7] |
| `asert-b1-3600|mtp` | skew+low30 | 60.04 [59.95, 60.13] | 0.4 [0.3, 0.4] | 57 [56, 58] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.3 [9.0, 9.6] |
| `asert-b1-3600|nondec` | skew | 60.01 [59.95, 60.08] | 42.3 [42.0, 42.7] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.5 [7.2, 7.8] |
| `asert-b1-3600|nondec` | skew+future30 | 60.01 [59.93, 60.10] | 81.1 [80.7, 81.4] | 163 [162, 164] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 8.0 [7.6, 8.4] |
| `asert-b1-3600|nondec` | skew+low30 | 60.04 [59.95, 60.12] | 34.0 [33.5, 34.5] | 59 [58, 60] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.7 [7.4, 8.1] |
| `asert-b1-3600|strict` | skew | 60.01 [59.95, 60.08] | 43.0 [42.6, 43.3] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.5 [7.2, 7.8] |
| `asert-b1-3600|strict` | skew+future30 | 60.01 [59.93, 60.10] | 81.5 [81.1, 81.8] | 165 [163, 166] | 2.56 [2.19, 2.93] | 0.33 [0.29, 0.37] | 8.0 [7.6, 8.4] |
| `asert-b1-3600|strict` | skew+low30 | 60.04 [59.95, 60.12] | 34.6 [34.1, 35.1] | 59 [58, 61] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.7 [7.4, 8.1] |
| `asert-b1-3600|back300` | skew | 60.02 [59.95, 60.08] | 2.0 [1.9, 2.1] | 56 [55, 56] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 7.6 [7.3, 7.9] |
| `asert-b1-3600|back300` | skew+future30 | 60.02 [59.93, 60.10] | 9.7 [9.4, 10.1] | 50 [50, 51] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 8.3 [7.9, 8.7] |
| `asert-b1-3600|back300` | skew+low30 | 60.04 [59.95, 60.12] | 0.9 [0.9, 1.0] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 8.5 [8.2, 8.8] |
| `wtema-60|mtp` | skew | 62.97 [62.89, 63.05] | 1.1 [1.0, 1.2] | 56 [56, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.4 [9.1, 9.8] |
| `wtema-60|mtp` | skew+future30 | 67.49 [67.38, 67.61] | 3.4 [3.2, 3.5] | 55 [55, 56] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.8 [10.3, 11.2] |
| `wtema-60|mtp` | skew+low30 | 7557.85 [6793.50, 8322.21] | 1.7 [-0.3, 3.7] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 221.6 [187.8, 255.4] |
| `wtema-60|nondec` | skew | 61.04 [60.98, 61.10] | 42.0 [41.7, 42.4] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.2 [8.9, 9.5] |
| `wtema-60|nondec` | skew+future30 | 61.48 [61.39, 61.56] | 80.4 [80.0, 80.8] | 162 [160, 163] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.7 [9.3, 10.1] |
| `wtema-60|nondec` | skew+low30 | 61.44 [61.36, 61.52] | 33.6 [33.1, 34.1] | 59 [58, 60] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.5 [9.2, 9.9] |
| `wtema-60|strict` | skew | 61.03 [60.97, 61.09] | 42.7 [42.3, 43.0] | 64 [63, 65] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.2 [8.9, 9.5] |
| `wtema-60|strict` | skew+future30 | 61.45 [61.37, 61.53] | 80.9 [80.5, 81.2] | 163 [162, 164] | 2.77 [2.48, 3.07] | 0.32 [0.28, 0.35] | 9.7 [9.3, 10.1] |
| `wtema-60|strict` | skew+low30 | 61.41 [61.33, 61.49] | 34.2 [33.7, 34.7] | 59 [58, 61] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.5 [9.2, 9.9] |
| `wtema-60|back300` | skew | 62.90 [62.82, 62.97] | 1.8 [1.7, 1.9] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 9.4 [9.1, 9.7] |
| `wtema-60|back300` | skew+future30 | 66.90 [66.80, 66.99] | 8.6 [8.3, 8.9] | 51 [50, 51] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 10.6 [10.2, 11.1] |
| `wtema-60|back300` | skew+low30 | 71.65 [71.51, 71.79] | 0.7 [0.7, 0.8] | 56 [55, 57] | 0.00 [0.00, 0.00] | 0.00 [0.00, 0.00] | 11.3 [11.0, 11.7] |

- `nondec` ("not below the parent's") never made a block wait and never
  made a block invalid. Honest miners with slow clocks have to raise their
  timestamp to the parent's more often (42 % of blocks with these clocks,
  1 % under the median rule alone), which the template code must do; the
  median rule already requires the same in principle. Timestamps in the
  chain become non-decreasing.
- `strict` ("above the parent's") is the same plus one second, and with a
  miner stamping 300 seconds ahead about 3 blocks in 1,000 have to wait a
  fraction of a second. It buys nothing over `nondec`.
- `back300` (at most 300 seconds below the parent's) costs honest miners
  the least but is not enough for WTEMA (71.65 seconds per block against a
  backdating 30 % miner) and not for LWMA without the clamp (5.3).
- WTEMA under the median rule alone is unusable: a 30 % miner stamping the
  lowest valid time stalls the chain (mean block time over two hours).
- Skewed clocks by themselves slow every rule by about half a second per
  block except ASERT.

## 7. The constant

One hour is the natural scale: it is long against the 60-second target and
short against the stalls of section 6. The same experiments for other
constants, all under `nondec`:

| candidate | sd of log difficulty, steady (%) | bias (%) | m=10, 6 h: first block after, true stamps (h) | lowest stamps (h) | next 90, true (h) | m=100, 2 h: first block after, true stamps (h) | lowest stamps (h) | next 90, true (h) | m=100, 6 h: first block after, true stamps (h) | lowest stamps (h) | next 90, true (h) | m=1000, 1 h, true: next 90 (h) | lowest difficulty afterwards (x honest level, 5th percentile of runs) | fastest 20 blocks afterwards (s per block, 5th percentile) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `asert-b1-900|nondec` | 15.5 [15.3, 15.7] | -0.01 [-0.03, 0.02] | 0.19 [0.18, 0.19] | 0.41 [0.31, 0.50] | 2.4 [2.3, 2.4] | 1.76 [1.70, 1.81] | 8.10 [7.54, 8.65] | 3.4 [3.3, 3.5] | 1.72 [1.67, 1.77] | 22.67 [20.89, 24.46] | 3.6 [3.3, 3.8] | 16.5 [13.5, 19.5] | 0.0000 | 0.00 |
| `asert-b1-1800|nondec` | 10.8 [10.6, 11.0] | -0.01 [-0.04, 0.03] | 0.19 [0.18, 0.19] | 0.23 [0.20, 0.25] | 3.2 [3.1, 3.2] | 1.59 [1.56, 1.63] | 3.65 [3.39, 3.90] | 4.8 [4.7, 4.9] | 1.72 [1.68, 1.76] | 10.29 [9.41, 11.17] | 4.8 [4.8, 4.9] | 13.2 [10.8, 15.7] | 0.0000 | 0.00 |
| `asert-b1-2700|nondec` | 8.7 [8.5, 9.0] | -0.01 [-0.06, 0.04] | 0.19 [0.18, 0.19] | 0.19 [0.18, 0.20] | 3.8 [3.8, 3.9] | 1.44 [1.41, 1.47] | 2.30 [2.13, 2.47] | 6.1 [6.0, 6.1] | 1.70 [1.68, 1.73] | 6.17 [5.53, 6.81] | 6.3 [6.2, 6.4] | 12.6 [10.9, 14.2] | 0.0000 | 0.00 |
| `asert-b1-3600|nondec` | 7.5 [7.3, 7.7] | -0.01 [-0.06, 0.04] | 0.18 [0.18, 0.19] | 0.19 [0.18, 0.19] | 4.4 [4.4, 4.5] | 1.27 [1.24, 1.29] | 1.80 [1.71, 1.89] | 7.2 [7.1, 7.2] | 1.68 [1.65, 1.70] | 4.07 [3.60, 4.54] | 7.6 [7.6, 7.6] | 13.9 [12.5, 15.3] | 0.0000 | 0.00 |
| `asert-b1-7200|nondec` | 5.2 [5.0, 5.4] | -0.01 [-0.09, 0.07] | 0.16 [0.16, 0.17] | 0.17 [0.16, 0.17] | 5.9 [5.9, 6.0] | 0.85 [0.84, 0.86] | 0.96 [0.94, 0.99] | 10.4 [10.3, 10.5] | 1.48 [1.46, 1.49] | 2.16 [2.00, 2.32] | 12.0 [11.9, 12.1] | 16.2 [15.6, 16.7] | 0.8713 | 25.14 |
| `wtema-30|nondec` | 13.0 [12.7, 13.2] | 1.70 [1.67, 1.74] | 0.19 [0.19, 0.20] | 0.40 [0.33, 0.47] | 2.9 [2.8, 2.9] | 1.68 [1.64, 1.72] | 6.00 [5.66, 6.33] | 5.5 [5.2, 5.7] | 1.75 [1.71, 1.79] | 16.45 [15.18, 17.71] | 5.6 [5.3, 5.9] | 18.6 [16.3, 20.9] | 0.6598 | 23.91 |
| `wtema-45|nondec` | 10.5 [10.3, 10.7] | 1.12 [1.08, 1.16] | 0.19 [0.19, 0.19] | 0.26 [0.24, 0.28] | 3.4 [3.4, 3.4] | 1.60 [1.57, 1.63] | 3.73 [3.52, 3.93] | 6.4 [6.2, 6.6] | 1.73 [1.70, 1.77] | 10.62 [9.81, 11.43] | 6.5 [6.3, 6.7] | 18.3 [16.3, 20.4] | 0.7315 | 24.74 |
| `wtema-60|nondec` | 9.1 [8.9, 9.3] | 0.84 [0.79, 0.88] | 0.19 [0.18, 0.19] | 0.24 [0.22, 0.25] | 3.8 [3.8, 3.9] | 1.47 [1.45, 1.50] | 2.80 [2.66, 2.94] | 7.3 [7.1, 7.5] | 1.70 [1.67, 1.73] | 7.67 [7.04, 8.29] | 7.5 [7.3, 7.7] | 18.1 [16.0, 20.3] | 0.7734 | 24.28 |
| `wtema-90|nondec` | 7.3 [7.1, 7.6] | 0.55 [0.49, 0.61] | 0.18 [0.18, 0.19] | 0.21 [0.20, 0.21] | 4.6 [4.6, 4.7] | 1.25 [1.23, 1.27] | 1.83 [1.77, 1.90] | 8.4 [8.3, 8.5] | 1.67 [1.64, 1.69] | 4.50 [4.14, 4.87] | 9.3 [9.1, 9.4] | 17.8 [16.8, 18.9] | 0.8153 | 25.25 |
| `wtema-120|nondec` | 6.3 [6.1, 6.5] | 0.41 [0.34, 0.48] | 0.18 [0.17, 0.18] | 0.19 [0.19, 0.20] | 5.3 [5.2, 5.3] | 1.07 [1.06, 1.09] | 1.39 [1.34, 1.44] | 9.5 [9.4, 9.7] | 1.60 [1.58, 1.62] | 3.20 [2.96, 3.45] | 10.9 [10.7, 11.0] | 18.4 [17.4, 19.5] | 0.8442 | 27.04 |

A shorter constant recovers faster and is more nervous, biased (WTEMA) and
easier to push with timestamps; a longer one the opposite. For ASERT the
half-life of 3,600 seconds is the shortest that keeps backdating by a
hundredfold miner for six hours within about 2.4 times the honest stall;
its collapse after a thousandfold miner's single hour appears at every
half-life up to 3,600 and not at 7,200 (where the difficulty does not get
as high in one hour). For WTEMA, `N = 60` is the shortest with a
timestamp gain clearly under one percent (5.3); `N = 90` behaves like ASERT
with a half-life of an hour in everything but the collapse.

## 8. Recommendation

**Proposal A (recommended): `wtema-60|nondec`.**

    8.2 rule 2a (new):  timestamp >= parent.timestamp
    8.4:                blocks 1 and 2: initial
                        else next = ceil( D * 3600 / (3540 + s) ), limited to [1, 2^128 - 1]
                        D = parent.difficulty, s = parent.timestamp - grandparent.timestamp

Against the present rule (Poisson, 100 runs per cell):

| Case | Present rule | Proposal A |
|---|---:|---:|
| Ten times the hashrate for 6 h, lowest timestamps: peak difficulty (x honest level) | 135.0 [114.6, 155.5] | 20.4 [19.5, 21.3] |
| the same with true timestamps | 13.5 [13.3, 13.7] | 12.6 [12.5, 12.8] |
| next 90 blocks after it leaves, lowest timestamps (h) | 25.2 [23.1, 27.4] | 3.9 [3.9, 3.9] |
| A hundred times for 2 h, true timestamps: next 90 blocks (h) | 35.3 [34.2, 36.3] | 7.3 [7.1, 7.5] |
| the same, lowest timestamps (h) | 144.2 [134.5, 153.9] | 8.2 [7.8, 8.6] |
| the same from the first block of the chain (h) | 365.9 [320.8, 411.1] | 8.2 [7.7, 8.6] |
| 90 % of the hashrate backdating for 24 h: peak over justified | 33.58 [29.55, 37.60] | 2.49 [2.38, 2.60] |
| Initial difficulty 100 times too high: hours until settled | 20.6 [19.8, 21.5] | 9.7 [9.2, 10.2] |
| Initial difficulty 100 times too low: blocks ahead after 24 h | 12 [10, 14] | 263 [262, 264] |
| Steady state: mean block time (s) | 60.58 [60.54, 60.62] | 60.50 [60.47, 60.53] |
| Best timestamp strategy found: more blocks per hour (%) | 0.87 [0.71, 1.02] | 0.78 [0.74, 0.82] |

Why A:

- It satisfies the property of the ignored test (ratio 1.19 in the audit's
  calculation, section 5.1) and keeps "timestamps cannot speed up issuance"
  within one percent.
- It has no window, so nothing is special about the first hours, and no
  clamp, so lost time is given back.
- It cannot collapse: one block lowers the difficulty in proportion to its
  own solve time and no further. After any stall the next difficulty is
  about 60 times the right level divided by the luck of that one block.
- It is the simplest rule of the study: one multiplication and one
  division on two headers. It needs less history than the store provides.

What A costs:

- A new timestamp rule (2a). Without it A is unusable (6.8).
- The chain runs 0.8 % slow in steady state, as the present rule does
  (1.0 %).
- With a too low initial difficulty more blocks are issued early than under
  the present rule (about 130 instead of 2 for a factor of ten, 400 instead
  of 16 for a factor of a thousand; 5 QBQ each).
- Backdating by a miner with far more than 90 % of the hashrate over many
  hours still raises the difficulty several times beyond the hashrate
  (6.2). It is bounded and the chain recovers in hours.

**Proposal B (alternative): `asert-b1-3600|nondec`.** The trade-off against
A: B holds backdating to about half of A's effect in the extreme cases
(6.2), has no bias and returns to the schedule after every disturbance; in
exchange a stall of many hours (in our runs: an initial difficulty a
thousand times too high, or the loss of 99.9 % of the hashrate; at 99.7 %
the difficulty dipped to
0.47
times the right level in the worst twentieth of runs, and to
0.09
times when the departing miner had backdated) can end in a collapse of the difficulty and a burst of thousands of
blocks (6.1, 6.5), and a validator needs the timestamp of block 1. Which
failure is worse is a judgment: we rate an unbounded fall of the
difficulty in the chain's first days above a bounded slowdown, because a
rented farm arriving and leaving and a wrong initial difficulty are the
events to expect then. An owner who rates backdating by a near-total
majority higher should take B.

**A variant of A.** `N = 90` (constants 5400 and 5340) roughly halves the
remaining effect of extreme backdating, lowers the bias to 0.55 %, and
takes about half as long again to settle after a launch or a drop
(section 7). The vectors would have to be regenerated (one constant in
`diffsim/recommended.py`).

**A third possibility, not recommended:** the best LWMA variant, no clamp,
floor `n*n*T/4`, padded window, with rule 2a (`lwma-cnone-f4-pad|nondec`).
It passes 5.3 and 5.4 and resists backdating about as well as A (a
hundredfold miner for two hours with the lowest stamps: next 90 blocks in
14.8 [14.2, 15.3]
hours), but it recovers from an honest drop about half as fast as A
(12.9 [12.7, 13.1]
hours with true stamps), keeps the 91-block window and is the most
complicated text of the three.

**Not sufficient:** any change limited to the clamp, the floor or a step
limit of LWMA under the present timestamp rule. Raising the clamp alone is
disqualified by 5.3; the present timestamp rule with the clamp at 360
keeps the finding.

## 9. Proposed specification text

### 9.1 Section 8.2, rule 2 (replacement)

> 2. `timestamp > mtp`, where `mtp` is the median of the last
>    `min(11, len(history))` timestamps (the upper median: sort ascending,
>    take index `len / 2`); and
>
>    2a. `timestamp >= parent.timestamp`.

Rules 1 and 3 to 6 are unchanged. A miner whose clock is below
`max(mtp + 1, parent.timestamp)` uses that value. (Rule 2a does not make
rule 2 redundant: equal timestamps are allowed by 2a, and rule 2 forces the
timestamp forward by a second after at most six blocks.)

### 9.2 Section 8.4 (replacement), proposal A

> ### 8.4 Difficulty
>
> A relative exponential moving average with target spacing `T = 60` and
> averaging constant `N = 60`. Minimum difficulty 1.
>
> `history` holds (timestamp, difficulty) of the blocks before the one
> being validated, oldest first, ending with the parent; the genesis block
> is an entry like any other. Only its last two entries are used.
>
> - If `history` has fewer than 3 entries (blocks 1 and 2), the difficulty
>   is the network's initial difficulty.
> - Otherwise let `D` be the parent's difficulty and
>   `s = parent.timestamp - grandparent.timestamp`, where the grandparent is
>   the entry before the parent. By rule 2a of 8.2, `s >= 0` on a valid
>   chain; a history with `s < 0` is invalid and an implementation must
>   reject it rather than wrap. Then
>
>       next = ceil( D * 3600 / (3540 + s) )
>
>   limited to the range `[1, 2^128 - 1]`.
>
> `ceil` is the exact quotient rounded up. `D * 3600` can need 140 bits and
> `3540 + s` 65 bits. In 128-bit arithmetic: let `den = 3540 + s` (computed
> in at least 65 bits), `q = D / den` and `r = D mod den` (integer
> division); `tail = ceil(r * 3600 / den)`, where `r * 3600 < 2^77` and
> `tail <= 3600`; if `q > (2^128 - 1 - tail) / 3600` (integer division) the
> result is `2^128 - 1`; otherwise it is `max(1, q * 3600 + tail)`.
>
> Neither the initial difficulty nor the genesis timestamp is used after
> block 2. There is no other case: no window, no clamp, no saturating sum.

Properties worth stating next to the text (not normative): a solve time of
60 leaves the difficulty unchanged; 0 raises it by 1/59; 3,660 halves it;
the largest rise per block is the factor 3600/3540; there is no largest
fall. Rounding up means no difficulty is a trap: 1 rises to 2 after a
solve time under 60.

### 9.3 Section 8.4 (replacement), proposal B

> ### 8.4 Difficulty
>
> Absolute ASERT (aserti3-2d) with target spacing `T = 60` and half-life
> 3,600 seconds, anchored at the block of height 1. Minimum difficulty 1.
>
> - Blocks 1 and 2 have the network's initial difficulty.
> - For a block whose parent has height `h >= 2` and timestamp `t_h`, with
>   `t_1` the timestamp of the block at height 1 on the same chain and
>   `initial` the network's initial difficulty:
>
>       x        = (h - 1) * 60 - (t_h - t_1)                signed, at least 72 bits
>       exponent = floor( x * 65536 / 3600 )                 floor also for negative x
>       shifts   = floor( exponent / 65536 )
>       frac     = exponent - shifts * 65536                 0 <= frac <= 65535
>       factor   = 65536 + ( ( 195766423245049 * frac
>                            + 971821376 * frac^2
>                            + 5127 * frac^3 + 2^47 ) >> 48 )
>       next     = floor( initial * factor * 2^shifts / 65536 )
>
>   limited to `[1, 2^128 - 1]`. `initial * factor` can need 145 bits; the
>   sum inside `factor` is below `2^64`. `t_h >= t_1` on a valid chain by
>   rule 2a of 8.2; a history that violates it is invalid.

### 9.4 Other places that change with either proposal

Not written out here, because they follow mechanically and were outside
this task; listed so that none is forgotten:

- Section 1: the sentence on saturating LWMA sums no longer applies (A has
  one saturation, of the result).
- Section 13 (genesis commitment): the field "LWMA window" `u64(90)` and
  the string `...|LWMA-90|...` describe the old rule. Under A they would
  be the constant 60 and a new name; this changes the genesis hash, which
  is the point of deciding before the freeze.
- `docs/spec/light-client.md` describes the difficulty check from "up to 91
  preceding verified headers" and reasons about LWMA where it discusses
  sampled headers; under A a header's difficulty follows from the two
  headers before it. That document was not analysed here.
- `crates/qubiqoin-core/src/difficulty.rs`, `consensus.rs` (rule 2a),
  `tools/refimpl/qbqref/difficulty.py` and `header.py`, the vectors in
  `docs/spec/vectors`, and the template code of the node (stamp
  `max(clock, mtp + 1, parent.timestamp)`).
- The audit's tests: `join_and_leave` and the from-genesis test stamp
  blocks with `median + 1`, which rule 2a makes invalid when the parent's
  timestamp is higher; the lowest valid timestamp is
  `max(median + 1, parent.timestamp)`. The assertion of the ignored test
  stays as it is. The 14 difficulties of
  `backdated_blocks_from_genesis_...` change (under A: 200, 200, 204, 208,
  ...; the first chain in the vectors file).
- The store may go on handing 91 entries; A reads the last two for the
  difficulty and the last eleven timestamps for rule 2.
- **The floor of 8.4 (left open by specification section 2, QBQ-C-6).**
  The text above keeps the floor at 1, as measured and as in the vectors.
  Under A the floor can only matter when the whole network's hashrate is
  below about 16,700 hashes per second (1,000,000 / 60): one block lowers
  the difficulty in proportion to its own solve time. Over every
  experiment that records the lowest difficulty (launch, d0, joinleave,
  shares, extreme, tau), leaving out launches that start below the right
  level, the lowest value under A in any run was
  0.63
  times what the hashrate justified (a 75 % miner leaving after 24 hours
  of backdating); with an initial difficulty ten times too high it was
  0.64,
  after a thousandfold miner left
  0.74.
  Raising the floor to `MIN_INITIAL_DIFFICULTY` on every network except
  devnet is therefore compatible with A and would change no measured cell
  except launches that start below 1,000,000 (initial difficulty 1/100 and
  1/1000 of 60,000,000), which section 2 already forbids. It was not
  simulated. In the text it is the replacement of "limited to
  `[1, 2^128 - 1]`" by "limited to `[F, 2^128 - 1]`, `F` = 1 on devnet and
  1,000,000 on every other network". The vectors are computed with `F = 1`
  and stay valid as devnet vectors: 27 of the 89 cases of
  `proposal_a_ema` (the rounding cases, several random ones) and the chain
  with initial difficulty 200 have results below 1,000,000, so vectors for
  the other networks would need a network field and regeneration. Under B
  a floor would stop the collapse at 1,000,000 but not the burst of blocks
  that precedes it.

### 9.5 Test vectors

`docs/research/difficulty-adjustment-vectors.json`, generated by
`python -m diffsim vectors` from `diffsim/recommended.py`, which was
written from the text above and is compared with the simulator's own rule
classes on random inputs (`tests/test_vectors.py`), including the 128-bit
procedure of 9.2 against unbounded integers.

- `timestamp_rule.cases`: histories with the lowest valid next timestamp
  and accept/reject probes (a single entry, short histories, equal
  timestamps, a parent stamped 300 seconds ahead, the largest value).
- `proposal_a_ema.cases`: (history, initial) with the expected next
  difficulty, or `"invalid"`: histories of 1, 2 and 3 entries, the solve
  times 0 to 116 days, rounding at small difficulties, difficulty 1,
  `2^128 - 1`, the largest difficulty that does not saturate and the one
  above, the largest timestamps, a 65-bit denominator, a history of 91
  entries of which only two are read, a negative solve time, 40 random
  cases.
- `proposal_a_ema.chains`: four whole chains replayed block by block (every
  block at the lowest valid timestamp from genesis; exact spacing; an
  initial difficulty 1,000 times too high; irregular spacing).
- `proposal_b_asert.cases`: heights 0, 1, 2, negative and positive
  exponents, the floor of a negative exponent, both saturations, a 145-bit
  product, the largest height, an invalid history, 30 random cases.

Integers are decimal strings.

## 10. The initial difficulty of mainnet

**Derive it from the hashrate that will certainly be mining at the genesis
hour, measured with the release miner on the machines that will mine:**

    initial difficulty = 60 * (that hashrate in hashes per second)

With the project's own measurements (`docs/mining/README.md`, STANDARD
parameters, one run each): one RTX 4090 at 33.762 MH/s gives
2,025,720,000; one 32-thread CPU at 1.739 MH/s gives 104,340,000. The
placeholder of 6,000,000,000 is the right value for 100 MH/s, about three
such cards. (These three numbers are arithmetic on the README's figures,
not results of the simulator.) Any value of this size is far above 64, the
boundary of finding QBQ-C-6.

How sensitive the launch is, with the placeholder and the measured
hashrates (100 runs; one miner with constant hashrate):

| launch hashrate | 6,000,000,000 is this multiple of the right value | candidate | first block after (h) | settled within 20 % after (h) | blocks against schedule after 24 h | the same in QBQ | fastest 20 blocks (s per block, median) | slowest block (h) |
|---|---:|---|---:|---:|---:|---:|---:|---:|
| one 32-thread CPU | 57.50 | `current|mtp` | 0.97 [0.78, 1.16] | 13.5 [13.0, 14.0] | -651 [-678, -625] | -3,255 | 27.3 | 2.40 [2.14, 2.66] |
| one 32-thread CPU | 57.50 | `asert-b1-3600|nondec` | 0.97 [0.78, 1.16] | 9.3 [9.0, 9.5] | -410 [-421, -398] | -2,048 | 25.8 | 1.87 [1.65, 2.10] |
| one 32-thread CPU | 57.50 | `wtema-60|nondec` | 0.97 [0.78, 1.16] | 7.9 [7.7, 8.2] | -370 [-383, -356] | -1,848 | 26.4 | 1.84 [1.62, 2.07] |
| one 32-thread CPU | 57.50 | `wtema-90|nondec` | 0.97 [0.78, 1.16] | 10.8 [10.5, 11.0] | -486 [-499, -473] | -2,430 | 26.0 | 1.93 [1.70, 2.15] |
| one RTX 4090 | 2.96 | `current|mtp` | 0.05 [0.04, 0.06] | 1.5 [1.3, 1.6] | -47 [-49, -46] | -237 | 26.7 | 0.17 [0.16, 0.18] |
| one RTX 4090 | 2.96 | `asert-b1-3600|nondec` | 0.05 [0.04, 0.06] | 3.5 [3.4, 3.6] | -96 [-98, -95] | -482 | 25.8 | 0.19 [0.18, 0.20] |
| one RTX 4090 | 2.96 | `wtema-60|nondec` | 0.05 [0.04, 0.06] | 2.7 [2.6, 2.8] | -81 [-82, -80] | -405 | 26.3 | 0.18 [0.17, 0.19] |
| one RTX 4090 | 2.96 | `wtema-90|nondec` | 0.05 [0.04, 0.06] | 3.7 [3.6, 3.9] | -109 [-111, -108] | -546 | 25.9 | 0.19 [0.18, 0.20] |
| three RTX 4090 | 0.99 | `current|mtp` | 0.01 [0.01, 0.02] | 0.6 [0.5, 0.7] | -16 [-17, -14] | -78 | 26.7 | 0.15 [0.15, 0.16] |
| three RTX 4090 | 0.99 | `asert-b1-3600|nondec` | 0.01 [0.01, 0.02] | 0.0 [0.0, 0.0] | 2 [1, 3] | +9 | 25.7 | 0.15 [0.15, 0.15] |
| three RTX 4090 | 0.99 | `wtema-60|nondec` | 0.01 [0.01, 0.02] | 0.0 [0.0, 0.0] | -10 [-11, -9] | -52 | 26.3 | 0.15 [0.15, 0.16] |
| three RTX 4090 | 0.99 | `wtema-90|nondec` | 0.01 [0.01, 0.02] | 0.0 [0.0, 0.0] | -6 [-7, -5] | -30 | 25.9 | 0.15 [0.15, 0.16] |
| ten RTX 4090 | 0.30 | `current|mtp` | 0.00 [0.00, 0.01] | 0.6 [0.5, 0.7] | -3 [-5, -1] | -14 | 26.5 | 0.16 [0.15, 0.16] |
| ten RTX 4090 | 0.30 | `asert-b1-3600|nondec` | 0.00 [0.00, 0.01] | 2.0 [1.9, 2.1] | 107 [105, 108] | +533 | 14.8 | 0.15 [0.15, 0.16] |
| ten RTX 4090 | 0.30 | `wtema-60|nondec` | 0.00 [0.00, 0.01] | 1.3 [1.2, 1.4] | 63 [62, 64] | +314 | 16.2 | 0.16 [0.15, 0.16] |
| ten RTX 4090 | 0.30 | `wtema-90|nondec` | 0.00 [0.00, 0.01] | 2.0 [1.9, 2.1] | 104 [102, 105] | +518 | 14.6 | 0.15 [0.15, 0.16] |

In general, under proposal A an initial difficulty wrong by a factor `k`
costs about `60 * ln(k)` blocks, early if too low, late if too high. Too
low, the chain settles in under two hours; too high, in about four and a
half hours for `k = 10` and ten for `k = 100` (6.1). Too high by `k` also
means the first two blocks take `k`
minutes each in expectation, so a factor of 1,000 is a day and a half
before block 2. Too low by `k` means a burst of fast blocks in the first
hour or two (around 6 seconds per block for `k = 10`, under a second for
`k = 100`), whose effect on propagation and on the share window was not
modelled. Neither direction endangers the supply: 400 blocks are 2,000 QBQ.

So: measure, do not guess; do not pad the value for miners who might join,
because joining miners are handled by the rule within hours while a padded
value delays the first blocks for everyone; and if two values are in
question, prefer the one that matches the hashrate under the project's own
control.

**Recommended value, if nothing better is known at the freeze:
6,000,000,000**, the present placeholder. It is `60 * 100 MH/s`, which is
three RTX 4090 at the measured 33.762 MH/s (`60 * 3 * 33,762,000 =
6,077,160,000`, rounded down to two significant digits), 6,000 times
`MIN_INITIAL_DIFFICULTY`, and it is the one value whose launch was
simulated against the measured hardware (table above). Under proposal A:
if only one 32-thread CPU mines, the first block takes
0.97 [0.78, 1.16]
hours and the chain settles after
7.9 [7.7, 8.2];
with one RTX 4090 it settles after
2.7 [2.6, 2.8]
hours,
-81 [-82, -80]
blocks against the schedule after a day; with ten RTX 4090 it is
63 [62, 64]
blocks ahead after a day and settled after
1.3 [1.2, 1.4]
hours. If the owner knows the hashrate `H` that the project itself will
mine with in the first hour, `60 * H` (one RTX 4090: 2,025,720,000) is the
better value by the rule above; the table shows what each direction of
error costs.

## 11. Limits

What was not modelled or not done:

- **The network.** One chain, no propagation delay, no stale blocks, no
  selfish mining, no eclipse. Bursts of blocks a few seconds apart (a too
  low initial difficulty, the end of a split, ASERT after a stall) would
  produce stale blocks and interact with the 4-block share window, the
  payout interval and the proof-of-work epoch; none of that is in the
  model. Section 6.7 is two independent chains and a comparison of work.
- **Economics.** Miners do not react to profitability except the one
  hopper of 6.6 with a fixed threshold. No fee market, no rewards, no
  shares.
- **Adversaries.** Every attack figure is the best of a heuristic search
  and therefore a lower bound on what is possible. In particular: the
  lowering search covers about 400 strategies per candidate with one miner
  holding all or half of the hashrate; the cumulative-work ladders are
  fixed in advance; combinations of timestamp strategies with withholding
  were not tried; a hopper that also backdates was not run.
- **Clocks.** Nodes' clocks are exact. A node whose clock is wrong by more
  than the 300-second limit, and time-source attacks, were not modelled.
- **Candidates not measured.** ASERT with a bound on the fall per block
  (which might remove its collapse), an emergency rule of any kind, rules
  that use the block's own timestamp, constants other than those of
  section 7.
- **Proposal A at the far ends.** No analysis was made of how one block
  that lowers the difficulty by more than a factor of 16 (a stall of more
  than about 15 hours) interacts with the rule of `docs/spec/sync.md` that
  stores a side-branch block only if its difficulty is at least 1/16 of
  the tip's.
- **Implementation.** No Rust was written. The proposed text was
  implemented twice in Python (the simulator's rule and
  `diffsim/recommended.py`), not independently by another person. The
  saw-tooth of 5.3 was run in the port of the audit's model, not in the
  Rust test.
- **Hashrates.** The figures of `docs/mining/README.md` are single runs on
  one machine.
- **Statistics.** Intervals are for the mean over 100 (or fewer, see
  section 2) runs of a model. They say how well the model's mean is known,
  not how a real network would behave.

## 12. Reproducing

From `tools\sim\difficulty` (Python 3.13, standard library only, at most 6
worker processes):

    python -m unittest discover -s tests -t .
    python -m diffsim run all
    python -m diffsim report
    python -m diffsim vectors

`run all` took about 45 minutes on the machine of this report (section 2
has the time of each experiment). A rerun reproduces every number;
`python -m diffsim compare DIR_A DIR_B` checks that.
