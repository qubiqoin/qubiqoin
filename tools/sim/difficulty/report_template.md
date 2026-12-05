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
   {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=lowest; peak; ci; .0f}}
   times the honest level (the audit's expectation: 66.1), where true
   timestamps give
   {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=true; peak; ci; .1f}};
   the next 90 blocks then take
   {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=lowest; next90_h; ci; .1f}}
   hours. With a hundred times the hashrate for two hours it is
   {{num joinleave; cand=current|mtp; m=100; hours=2; stamps=lowest; next90_h; ci; .0f}}
   hours, and with true timestamps, nobody lying,
   {{num joinleave; cand=current|mtp; m=100; hours=2; stamps=true; next90_h; ci; .1f}}
   hours. At launch, from the first block, the same hundredfold miner
   leaves a chain that needs
   {{num launchattack; cand=current|mtp; warm=0; m=100; hours=2; stamps=lowest; next90_h; ci; .0f}}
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
   {{num joinleave; cand=lwma-cnone|nondec; m=100; hours=2; stamps=lowest; next90_h; ci; .0f}}
   hours.
3. **Two rules fix both halves; we recommend the simpler one.**
   Proposal A, a relative exponential moving average over about an hour
   (`next = ceil(D * 3600 / (3540 + s))`, `s` the parent's solve time, with
   the added timestamp rule), brings the three cases of point 1 to
   {{num joinleave; cand=wtema-60|nondec; m=10; hours=6; stamps=lowest; next90_h; ci; .1f}},
   {{num joinleave; cand=wtema-60|nondec; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}}
   and
   {{num launchattack; cand=wtema-60|nondec; warm=0; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}}
   hours for the 90 blocks, against
   {{num joinleave; cand=wtema-60|nondec; m=10; hours=6; stamps=true; next90_h; ci; .1f}},
   {{num joinleave; cand=wtema-60|nondec; m=100; hours=2; stamps=true; next90_h; ci; .1f}}
   and
   {{num launchattack; cand=wtema-60|nondec; warm=0; m=100; hours=2; stamps=true; next90_h; ci; .1f}}
   hours when the same miner stamps the true time. It reads two block
   headers, needs no window, and its arithmetic fits 128 bits.
   Proposal B, absolute ASERT anchored at block 1 with a one-hour half-life
   (the rule Bitcoin Cash adopted), resists backdating a little better and
   keeps the average block time at exactly 60 seconds, but after a very long
   stall it lets the difficulty collapse: with an initial difficulty a
   thousand times too high it reached the minimum of 1 in at least one of
   100 runs, and after a miner with a thousand times the rest left, the
   fastest 20 blocks came at
   {{num extreme; cand=asert-b1-3600|nondec; m=1000; stamps=true; fastest20_after_s.p05; raw; .2f}}
   seconds each in the worst twentieth of runs (proposal A:
   {{num extreme; cand=wtema-60|nondec; m=1000; stamps=true; fastest20_after_s.p05; raw; .1f}}).
   That is why A is the recommendation and B the alternative.
4. **What is left under proposal A.** A miner with a large majority can
   still raise the difficulty above the hashrate by backdating, but boundedly:
   with 90 % of the hashrate for 24 hours the peak is
   {{num shares; cand=wtema-60|nondec; share=0.9; hours=24; stamps=lowest; peak_over_justified; ci; .2f}}
   times what the hashrate justifies (today:
   {{num shares; cand=current|mtp; share=0.9; hours=24; stamps=lowest; peak_over_justified; ci; .1f}});
   a hundred times the rest for twelve hours leaves a first block of
   {{num joinleave; cand=wtema-60|nondec; m=100; hours=12; stamps=lowest; first_expected_h; ci; .1f}}
   hours (today
   {{num joinleave; cand=current|mtp; m=100; hours=12; stamps=lowest; first_expected_h; ci; .0f}}).
   In the other direction the best strategy found makes blocks come
   {{num lower; cand=wtema-60|nondec; best_poisson.gain_pct; ci; .2f}}
   percent faster than honest timestamps do, by removing the rule's own
   slow bias: the chain then runs at
   {{num lower; cand=wtema-60|nondec; best_poisson.interval; mean; .2f}}
   seconds per block, never under 60.
5. **The property the audit reports as holding is weaker than reported.**
   Under the present rule a saw-tooth of timestamps, not among the audit's
   53 strategies, makes blocks come at 57.77 seconds instead of 60.00 in
   the audit's own expectation model (as ported here; section 5.3), more
   than the two percent its test allows. With random block times the best
   strategy found gains
   {{num lower; cand=current|mtp; best_poisson.gain_pct; ci; .2f}}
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
   {{num extreme; cand=wtema-60|nondec; m=1000; stamps=true; next90_h; ci; .0f}}
   hours for the next 90 blocks (today
   {{num extreme; cand=current|mtp; m=1000; stamps=true; next90_h; ci; .0f}}),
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

{{table:runs}}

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

{{table:repro}}

{{table:repro_misc}}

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

{{table:tsrules}}

The upper bound (rule 3: at most 300 seconds ahead of the node's clock) is
the same in all four. `nondec` and `back300` keep the median rule and add a
second condition; `strict` replaces it (a timestamp above the parent's is
above the median).

### 4.2 Difficulty rules

{{table:candidates}}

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

{{table:screen}}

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

{{table:steady}}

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

{{table:lower_short}}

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

{{table:workhash}}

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

{{table:work_short}}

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

{{table:launch_settle}}

Blocks ahead of (+) or behind (-) the schedule after 24 hours; one block is
5 QBQ:

{{table:launch_surplus}}

The slowest block of the run, in hours (with a too high initial difficulty
this is one of the first blocks):

{{table:launch_first}}

The fastest 20 consecutive blocks of the run, seconds per block, median of
the runs:

{{table:launch_fastest}}

The lowest difficulty reached after block 2, as a multiple of the right
one, the lowest of the 100 runs:

{{table:launch_mind}}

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

{{table:launch_grow}}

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

{{table:join_m10_h6}}

Twenty times for six hours:

{{table:join_m20_h6}}

A hundred times for two hours:

{{table:join_m100_h2}}

A hundred times for twelve hours:

{{table:join_m100_h12}}

How much backdating adds: difficulty at the moment the miner leaves with
the lowest stamps, divided by the same with true stamps (ratio of the two
means):

{{table:join_ratio}}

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

{{table:launchattack}}

The present rule at launch is the worst case of the whole study: a
hundredfold miner backdating from the first block leaves a difficulty in
the thousands and a chain that needs two weeks for 90 blocks. Under ASERT
and WTEMA the launch is no different from any other time, because there is
no short window.

### 6.4 Hashrate shares from 50 to 90 percent (scenario e)

The backdating miner has the given share of the total hashrate (the audit
modelled 84 % and above).

{{table:shares}}

Under the present rule the effect starts well below the audit's threshold
of 84 %: at 75 % for 24 hours the peak is 3.7 times what the hashrate
justifies and the recovery is visibly slower; at 84 % it is 12.5 times.
Under the two proposals the peak stays below 2 up to 84 % and the recovery
is about what the hashrate change alone costs.

### 6.5 Extreme drops; is an emergency rule needed

A miner with 300 or 1,000 times the rest for one hour.

{{table:extreme}}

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
{{num joinleave; cand=wtema-60|nondec; m=100; hours=2; stamps=true; next90_h; ci; .1f}}
hours for 90 blocks.

### 6.6 Hopping (scenario g)

Steady miners with hashrate 1 and a miner with 1, 3 or 10 times that which
mines a block only when its difficulty is at most a threshold (1.02 to 8
times the steady level). 24 runs of 10,000 blocks after a start-up of
2,000. Shown per size: the threshold that is best for the hopper, its
blocks per hash divided by the steady miners' (1.00 is fair), the 99th
percentile of block time and the number of blocks per scheduled block.

{{table:hop}}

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

{{table:split}}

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

{{table:clocks}}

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

{{table:tau}}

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
| Ten times the hashrate for 6 h, lowest timestamps: peak difficulty (x honest level) | {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=lowest; peak; ci; .1f}} | {{num joinleave; cand=wtema-60|nondec; m=10; hours=6; stamps=lowest; peak; ci; .1f}} |
| the same with true timestamps | {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=true; peak; ci; .1f}} | {{num joinleave; cand=wtema-60|nondec; m=10; hours=6; stamps=true; peak; ci; .1f}} |
| next 90 blocks after it leaves, lowest timestamps (h) | {{num joinleave; cand=current|mtp; m=10; hours=6; stamps=lowest; next90_h; ci; .1f}} | {{num joinleave; cand=wtema-60|nondec; m=10; hours=6; stamps=lowest; next90_h; ci; .1f}} |
| A hundred times for 2 h, true timestamps: next 90 blocks (h) | {{num joinleave; cand=current|mtp; m=100; hours=2; stamps=true; next90_h; ci; .1f}} | {{num joinleave; cand=wtema-60|nondec; m=100; hours=2; stamps=true; next90_h; ci; .1f}} |
| the same, lowest timestamps (h) | {{num joinleave; cand=current|mtp; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}} | {{num joinleave; cand=wtema-60|nondec; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}} |
| the same from the first block of the chain (h) | {{num launchattack; cand=current|mtp; warm=0; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}} | {{num launchattack; cand=wtema-60|nondec; warm=0; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}} |
| 90 % of the hashrate backdating for 24 h: peak over justified | {{num shares; cand=current|mtp; share=0.9; hours=24; stamps=lowest; peak_over_justified; ci; .2f}} | {{num shares; cand=wtema-60|nondec; share=0.9; hours=24; stamps=lowest; peak_over_justified; ci; .2f}} |
| Initial difficulty 100 times too high: hours until settled | {{num launch; cand=current|mtp; k_num=100; k_den=1; variant=one; settle_h; ci; .1f}} | {{num launch; cand=wtema-60|nondec; k_num=100; k_den=1; variant=one; settle_h; ci; .1f}} |
| Initial difficulty 100 times too low: blocks ahead after 24 h | {{num launch; cand=current|mtp; k_num=1; k_den=100; variant=one; surplus_24h; ci; .0f}} | {{num launch; cand=wtema-60|nondec; k_num=1; k_den=100; variant=one; surplus_24h; ci; .0f}} |
| Steady state: mean block time (s) | {{num steady; cand=current|mtp; mean_interval; ci; .2f}} | {{num steady; cand=wtema-60|nondec; mean_interval; ci; .2f}} |
| Best timestamp strategy found: more blocks per hour (%) | {{num lower; cand=current|mtp; best_poisson.gain_pct; ci; .2f}} | {{num lower; cand=wtema-60|nondec; best_poisson.gain_pct; ci; .2f}} |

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
{{num extreme; cand=asert-b1-3600|nondec; m=300; stamps=true; min_d_after.p05; raw; .2f}}
times the right level in the worst twentieth of runs, and to
{{num extreme; cand=asert-b1-3600|nondec; m=300; stamps=lowest; min_d_after.p05; raw; .2f}}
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
{{num joinleave; cand=lwma-cnone-f4-pad|nondec; m=100; hours=2; stamps=lowest; next90_h; ci; .1f}}
hours), but it recovers from an honest drop about half as fast as A
({{num joinleave; cand=lwma-cnone-f4-pad|nondec; m=100; hours=2; stamps=true; next90_h; ci; .1f}}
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
  {{num shares; cand=wtema-60|nondec; share=0.75; hours=24; stamps=lowest; min_d_after; min; .2f}}
  times what the hashrate justified (a 75 % miner leaving after 24 hours
  of backdating); with an initial difficulty ten times too high it was
  {{num launch; cand=wtema-60|nondec; k_num=10; k_den=1; variant=one; min_d; min; .2f}},
  after a thousandfold miner left
  {{num extreme; cand=wtema-60|nondec; m=1000; stamps=true; min_d_after; min; .2f}}.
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

{{table:d0}}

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
{{num d0; cand=wtema-60|nondec; who=one 32-thread CPU; first_block_h; ci; .2f}}
hours and the chain settles after
{{num d0; cand=wtema-60|nondec; who=one 32-thread CPU; settle_h; ci; .1f}};
with one RTX 4090 it settles after
{{num d0; cand=wtema-60|nondec; who=one RTX 4090; settle_h; ci; .1f}}
hours,
{{num d0; cand=wtema-60|nondec; who=one RTX 4090; surplus_24h; ci; .0f}}
blocks against the schedule after a day; with ten RTX 4090 it is
{{num d0; cand=wtema-60|nondec; who=ten RTX 4090; surplus_24h; ci; .0f}}
blocks ahead after a day and settled after
{{num d0; cand=wtema-60|nondec; who=ten RTX 4090; settle_h; ci; .1f}}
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
