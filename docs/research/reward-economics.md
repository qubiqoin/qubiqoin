# Reward economics: measuring R-1 and R-2 by simulation

Status: research note for the project owner, written before the reward rules
are frozen. It measures; it does not change any rule. Every option in section 8
is a PROPOSAL that would need the owner's decision. Section 9 measures one of
them, option B (a shorter share inclusion window), as an actual rule.

Date: 2026-12-04; section 9 added later the same day. Simulator:
`tools/sim/rewardsim` (see `tools/sim/README.md` for how to reproduce every
table). Raw results: `docs/research/reward-economics/*.json`.

Every run of this note used upstream's LWMA-1 difficulty rule, which
decision 0004 has since replaced (the simulator keeps LWMA-1 so that these
results stay reproducible): the share-window findings measured at constant
difficulty (sections 9.1 to 9.3.7 and 9.4) do not depend on the difficulty
rule, but the results labelled LWMA or "real difficulty rule" (among them
sections 5.7, 5.8, 7.3, 7.4 and 9.3.8) might differ under the new rule and
have not been repeated with it.

## Summary in one minute

QUBIQOIN pays miners out of a shared reward pool. Every small proof of work (a
"share") earns 1/256 of whatever is in the pool at the moment a block records
it. The upstream project disclosed two weaknesses of this rule (R-1, R-2) and
left them unfixed. We rebuilt the reward rules exactly, in integer arithmetic,
inside a simulator and measured both.

1. **Honest mining is fair.** When everybody runs the standard software, miners
   with 0.1 %, 1 %, 10 % and 50 % of the hashrate each receive their hashrate
   share (within a measurement noise of under 1 %), and a small miner's daily
   income varies about five times less than with classic winner-takes-block
   mining. No coin was created or lost in any run.
2. **R-1 is real, and larger than upstream reported.** A share is worth more
   when the pool is fuller. The pool balance is public and swings by about a
   quarter around its average, and a miner may hold a share back for up to 31
   blocks. A miner that simply waits for a full pool before publishing its
   shares earns **15 % to 20 % more** than its fair share (18 % for a miner
   with 10 % of the hashrate), at every size tested from 1 % to 45 %, and the
   honest miners pay for it. The particular behaviour upstream describes (hide
   shares, use them only in one's own blocks) earns under 2 %, and only for
   miners with a fifth of the hashrate or more; upstream's "4 to 6 %" appears
   only in a simplified model.
3. **R-2 as upstream words it does not occur in normal operation**: it gained
   nothing in any scenario, including a 90 % fall of the hashrate. But the same
   rule has a sharper form: a miner with a quarter of the hashrate or more can
   save up 256 shares and place them in a single block, which takes the entire
   pool. Measured: **21 % to 26 % more** revenue for a miner with 33 % to 45 %,
   while honest miners lose 10 % to 21 %.
4. **Leaving other miners' shares out of a block does not pay.** It costs the
   miner that does it up to 2 %. The upstream claim holds.
5. **If many miners play the timing game**, each gains less, but those who keep
   running the standard software lose a lot: 15 % when half of the hashrate
   does it, 30 % when nine tenths do.

What this means: launching unchanged does not endanger the coin supply, but the
standard mining software would be at a disadvantage of roughly 15 % to 20 %
against anyone who changes only *when* shares are published. That change is a
few lines of code and uses public information, so it should be expected to be
found. Removing it needs a consensus change, which is cheapest before genesis.
The options, with their side effects, are in section 8.

**Update: option B, a shorter inclusion window, has since been measured as a
rule in its own right (section 9).**

6. **R-1 is larger than point 2 says.** A better release rule, found while
   testing shorter windows, earns a miner with 10 % of the hashrate 26 % more
   than its fair share under the present rule, and one with 33 % earns 28 %.
7. **A window of 4 blocks instead of 32 cuts the best attack found to 3 %** for
   miners with 10 % to 33 % of the hashrate and to 5 % for one with 45 %, and
   makes the stuffing of point 3 impossible. With nobody attacking it costs
   honest miners nothing measurable at network delays up to 15 seconds.
8. **A short window has a price.** A share must then be recorded within 4
   blocks or it is lost. A miner whose connection is 30 seconds slow loses
   3 % (59 % at two minutes). A miner with 45 % of the hashrate can make 5 % of
   the others' shares expire by leaving them out of its blocks. After a
   network split the losing side loses slightly more than today.
9. **A window of 2 or 3 is too short.** At 2, large miners profit simply by
   leaving shares out (9 % with a third of the hashrate, 14 % with 45 %), and
   honest shares are lost even when nobody attacks. At 3 the same effect is
   smaller (3.5 % and 7 %) but still exceeds what a window of 4 leaves.

Recommendation, if the window is to be shortened: 4 blocks. It does not
remove R-1; it reduces it from about 26 % to about 3 %. Section 9.1 gives the
numbers for every window from 2 to 32 and section 9.7 what is still
unmeasured.

## 1. Verdicts

| Finding | Upstream claim | Verdict | Measured |
|---|---|---|---|
| R-1 share withholding | A miner that withholds its shares and includes them only in its own blocks earns about 4 to 6 % more. Cause: credits are taken from the pool at inclusion time. | **REPRODUCED.** The cause is confirmed. The behaviour as worded is smaller than claimed; the same cause allows much more. | As worded: 0.974 at 10 % (a loss), 1.018 at 33 %. Upstream's 4 to 6 % is reproduced only when shares are drawn in exact proportion, as the upstream test harness does (1.047 at 33 %, 1.056 at 20 %). Timing the release on the pool balance: 1.181 at 10 %, 1.174 at 33 %. |
| R-2 excess weight | When summed share weights exceed the pool budget (after a large difficulty drop), credits are scaled together and leaving others' shares out raises the finder's own credit. | **PARTIALLY REPRODUCED.** The arithmetic is as described, but with honest broadcasting the condition arises in 0.3 blocks per 1000, in all scenarios, and the behaviour as worded gains nothing. A miner can create the condition itself by hoarding; that needs about 25 % of the hashrate at steady difficulty. | As worded: 1.0000 at 10 % and at 33 %, also after hashrate falls by half or by 90 % (never above 1.0001 in any setting). Constructed (fill an own block with 256 hoarded shares): impossible at 10 %, 1.207 at 33 %, 1.258 at 45 %. The 4x weight cap was never reached. Separately, share weight makes waiting profitable while difficulty falls: 1.05 at constant hashrate, 1.08 after a halving, 1.20 after a 90 % fall (10 % miner). |

All numbers are the strategic miner's revenue share divided by its revenue
share in an all-honest run with the same random seed (1.00 = fair). Confidence
intervals for the same rows:

| behaviour of the strategic miner | strategy | 10 % of hashrate | 33 % of hashrate |
|---|---:|---:|---:|
| R-1 as the audit words it: own blocks only, never broadcast | `private` | 0.974 [0.970, 0.978] | 1.018 [1.017, 1.018] |
| R-1 as worded, but broadcast before the share expires | `private_release30` | 1.002 [0.999, 1.005] | 1.018 [1.017, 1.018] |
| R-1, same cause: broadcast when the pool is high | `pool_timing_1.2` | 1.181 [1.178, 1.183] | 1.174 [1.171, 1.177] |
| R-1, same cause, real difficulty rule | `pool_timing_1.2` | 1.164 [1.161, 1.166] | 1.168 [1.166, 1.170] |
| Omission: leave out others' shares always | `omit` | 0.989 [0.989, 0.989] | 0.980 [0.980, 0.980] |
| R-2 as the audit words it: leave out others' shares when credits are scaled | `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| R-2 constructed, finder only: fill own block with hoarded shares | `stuff_own_block` | 1.010 [1.008, 1.011] | 1.207 [1.204, 1.211] |
| R-2 constructed, with broadcast dumps as well | `dump256_age30_own` | 1.074 [1.070, 1.077] | 1.232 [1.230, 1.235] |
| Weight: hold shares while difficulty falls, constant hashrate | `hoard_falling_lb8` | 1.049 [1.048, 1.050] | 1.049 [1.048, 1.050] |
| Weight: the same, headers mined after hashrate halves | `hoard_falling_lb8` | 1.081 [1.080, 1.083] | 1.066 [1.064, 1.067] |
| Weight: the same, headers mined after hashrate falls by 90 % | `hoard_falling_lb8` | 1.199 [1.196, 1.202] | 1.099 [1.096, 1.102] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval. Rows on the real difficulty rule: 16 runs of 20,000 or 24,000 blocks.

## 2. The rules as understood

Sources: QUBIQOIN `docs/spec/consensus-v1.md` sections 8.4, 8.6 and 10; upstream
`crates/krypton-core/src/` `reward.rs`, `consensus.rs`, `params.rs`,
`difficulty.rs`, `emission.rs`; upstream `docs/spec/rewards.md` and
`docs/audit/2026-11-05-security-audit.md`. File and line references below are
to the upstream tree under `.local/reference/genoryn/`. QUBIQOIN states that it
keeps these rules unchanged; the two texts agree on every point below.

### 2.1 Shares

* A share is a block header whose proof of work meets
  `share_difficulty = max(1, difficulty / 32)` (`reward.rs:100-102`,
  `params.rs:257`). The miner's payout owner is inside the hashed header, so a
  share cannot be re-pointed (`rewards.md:25-26`).
* A share `s` may be credited by a block at height `h` with parent `p` and
  difficulty `d` (`consensus.rs:150-194`, spec 8.6) when
  * `1 <= s.height <= h` and `s.height + 32 > h` (`consensus.rs:159-161`,
    `params.rs:259`): 32 candidate blocks, heights `s.height` to `s.height + 31`;
  * it was not credited before on this chain and is not the block's own header
    (`consensus.rs:165-168`);
  * if `s.height == h`: `s.prev == p` and `s.difficulty == d`
    (`consensus.rs:169-172`); otherwise `s.prev` is the main-chain block at
    `s.height - 1`, `s` is not itself the main-chain block at `s.height`, and
    `s.difficulty` equals the main chain's difficulty at `s.height`
    (`consensus.rs:173-191`);
  * its proof of work meets `share_difficulty(s.difficulty)`
    (`consensus.rs:196-207`).
* The weight of a share is `s.difficulty`, the block difficulty of the height
  it was mined for (`consensus.rs:193`). A late share therefore carries the
  difficulty of its own height, not that of the block that credits it.
* A block carries at most 256 shares (`params.rs:260`, `consensus.rs:343`),
  strictly ordered by hash (`consensus.rs:372-375`). The block's own header is
  one more share, of weight `d`, credited to the block's miner and listed first
  (`consensus.rs:315-324`).

### 2.2 Pool and credits

For a block at height `h` with difficulty `d` (`reward.rs:141-207`, spec 10):

    pool += subsidy(h) + fees                                  reward.rs:149-152
    d = max(d, 1)                                              reward.rs:153
    for each share (own header first), weight w:
        c = mul_div(pool, min(w, 4*d), 8*32*d)                 reward.rs:154-159
    if sum(c) > pool: every c = mul_div(pool, c, sum(c))       reward.rs:160-165
    credits are booked in order, each at most what is left     reward.rs:166-175
    pool -= sum of the credits booked

`mul_div(a, b, c)` shifts `b` and `c` right together until both are below 2^63
and returns `a * b / c` rounded down (`reward.rs:106-118`). Constants:
`POOL_SPREAD = 8`, `SHARE_RATIO = 32`, `MAX_SHARE_WEIGHT = 4`
(`params.rs:257-265`).

Consequences that matter below:

* A share of weight `d` receives `pool / 256`. With about 32 shares per block
  the pool loses one eighth per block and settles near 8 block inflows.
* All shares of one block are credited against the same pool, not one after
  the other. Up to 256 weight units there is no dilution inside a block.
* 257 weight units (256 shares plus the block's own header at equal difficulty)
  exceed the budget: credits are scaled and the block takes the whole pool.
* The block header earns exactly as much as one share. There is no finder's
  premium; a finder's only privilege is choosing the share set.
* Fees go to the pool, not to the finder (audit I-2).

### 2.3 Accounts and payouts

Credits accumulate per owner in an account `(amount, since)`; `since` is the
height of the first credit after the last payout (`reward.rs:176-187`). A block
at height `h >= payout_interval` pays, in full, the accounts with
`since <= h - payout_interval`, ordered by `(since, owner)`, at most 64 per
block, and removes them (`reward.rs:188-200`, `params.rs:266`). The interval is
360 blocks on mainnet and testnet (`params.rs:131`); the reward output is
spendable 100 blocks later (`params.rs:130`).

### 2.4 Difficulty

LWMA-1 over the last 90 blocks, target spacing 60 s, solve times made strictly
increasing and clamped to 360 s, lower bound `n*n*T/20` on the weighted sum,
`initial` while fewer than 7 history entries exist (`difficulty.rs:10-33`). A
block's timestamp must exceed the median of the last 11 and may be at most
300 s ahead (`consensus.rs:117-122`, `params.rs:241-243`).

### 2.5 What the standard software does

* The miner searches against the share target and submits every hit to its
  node (`apps/krypton-miner/src/main.rs:4`); it asks the node for a new
  template every 2 s (`main.rs:796`, `833-838`).
* The node relays every accepted share to its peers at once
  (`apps/kryptond/src/node.rs:1165-1235`, broadcast at `1223-1224`).
* A template takes the pending shares the node knows, oldest first (height,
  then hash), at most 256 (`node.rs:183-187`, `consensus.rs:477-489`, audit
  P-1), and is rebuilt for new shares only when it is 10 s old
  (`apps/kryptond/src/rpc.rs:923-930`).
* A block that loses a race is submitted as a share (`rpc.rs:1112-1113`).

### 2.6 What a strategic miner can and cannot do

It CAN, without breaking any rule:

1. Decide when to broadcast each share it finds, or never to. No rule requires
   relay, and nobody can tell a share held back from a share found late.
2. Read the pool balance, the difficulty of the next block and all broadcast
   shares before deciding. All three are public as soon as the tip is known.
3. Have a share credited by any of 32 consecutive blocks: the one being mined
   when it was found and the 31 after it. After that it is worthless.
4. As block finder, include any subset of the valid shares it knows, up to 256,
   including none of the others' and including its own unbroadcast shares.
5. Place many shares in one block. They are all credited against the same
   pool; beyond 256 weight units the block takes the whole pool.
6. Keep mining on an old tip: such headers remain valid shares of the old
   height. A lost-race block counts as a share.
7. Choose the payout owner of every header before mining it (any number of
   accounts), the timestamp of its own blocks within the limits of 2.4, and
   the transactions of its own blocks.

It CANNOT:

1. Change a share's owner, height, parent or difficulty after mining it, or
   choose its difficulty: a share must carry the main chain's difficulty at its
   height and meet 1/32 of it. A share included late keeps the weight of the
   height it was mined for; the weight counts for at most 4 times the
   difficulty of the block that credits it.
2. Have a share credited twice, after the 32-block window, from another
   branch, or have a main-chain block credited again as a share.
3. Put more than 256 shares in a block, or order them (the body is sorted by
   hash).
4. Take more than the pool holds: when credits exceed it they are scaled.
5. Earn a premium for finding a block, or keep the fees of its block.
6. Mine a share for a future height (the parent hash is needed), or alter the
   payout schedule.
7. Prevent other finders from recording a valid share that has been broadcast.
   (Conversely, honest templates take the oldest shares first, so a burst of
   old shares is recorded ahead of fresh ones.)

## 3. How the pool behaves when everybody is honest

The whole of R-1 follows from two facts in this table: the pool that prices a
share moves a lot, and it moves slowly enough to be predictable over the 32
blocks a share stays valid.

| quantity | constant difficulty | LWMA |
|---|---:|---:|
| pool before credits: mean (subsidies) | 7.773 [7.757, 7.788] | 7.770 [7.754, 7.786] |
| pool before credits: standard deviation | 2.008 [1.998, 2.017] | 2.015 [2.005, 2.024] |
| pool quantile 1 % | 3.34 [3.31, 3.37] | 3.33 [3.30, 3.36] |
| pool quantile 5 % | 4.59 [4.56, 4.62] | 4.58 [4.56, 4.61] |
| pool quantile 25 % | 6.40 [6.38, 6.41] | 6.39 [6.37, 6.41] |
| pool quantile 50 % | 7.71 [7.70, 7.73] | 7.71 [7.69, 7.72] |
| pool quantile 75 % | 9.08 [9.06, 9.10] | 9.08 [9.06, 9.10] |
| pool quantile 95 % | 11.18 [11.15, 11.20] | 11.19 [11.17, 11.22] |
| pool quantile 99 % | 12.73 [12.69, 12.77] | 12.76 [12.72, 12.80] |
| pool autocorrelation at lag 1 blocks | 0.871 [0.870, 0.871] | 0.872 [0.871, 0.872] |
| pool autocorrelation at lag 2 blocks | 0.758 [0.756, 0.759] | 0.760 [0.758, 0.761] |
| pool autocorrelation at lag 4 blocks | 0.574 [0.572, 0.577] | 0.577 [0.574, 0.580] |
| pool autocorrelation at lag 8 blocks | 0.331 [0.328, 0.335] | 0.336 [0.332, 0.339] |
| pool autocorrelation at lag 16 blocks | 0.107 [0.102, 0.112] | 0.112 [0.108, 0.117] |
| pool autocorrelation at lag 32 blocks | 0.010 [0.004, 0.017] | 0.015 [0.009, 0.021] |
| shares per block (own header included): mean | 32.93 [32.86, 32.99] | 32.96 [32.89, 33.02] |
| shares per block: standard deviation | 31.50 [31.37, 31.63] | 31.50 [31.37, 31.62] |
| blocks with more than 64 shares | 0.1356 [0.1349, 0.1364] | 0.1356 [0.1349, 0.1363] |
| blocks with more than 128 shares | 0.0179 [0.0176, 0.0182] | 0.0178 [0.0175, 0.0181] |
| blocks at the 256-share limit | 0.00030 [0.00026, 0.00034] | 0.00030 [0.00026, 0.00034] |
| pool seen by a share credited one block late / mean pool | 0.883 [0.882, 0.884] | 0.882 [0.881, 0.883] |
| share of blocks with pool >= 1.0 x mean | 0.488 [0.486, 0.489] | 0.487 [0.486, 0.489] |
| mean pool in those blocks / overall mean | 1.211 [1.209, 1.212] | 1.212 [1.210, 1.213] |
| share of blocks with pool >= 1.1 x mean | 0.339 [0.337, 0.341] | 0.339 [0.337, 0.341] |
| mean pool in those blocks / overall mean | 1.281 [1.280, 1.283] | 1.283 [1.282, 1.284] |
| share of blocks with pool >= 1.2 x mean | 0.214 [0.212, 0.215] | 0.214 [0.213, 0.216] |
| mean pool in those blocks / overall mean | 1.360 [1.358, 1.361] | 1.361 [1.360, 1.362] |

16 independent all-honest runs of 50,000 blocks; mean and 95 % confidence interval across runs.

* The number of shares in a block is the number of share-target headers found
  until one of them is a block. It is geometric: its standard deviation is as
  large as its mean. A long round drains the pool heavily, a short round hardly
  at all, so the pool has a standard deviation of 26 % of its mean.
* The pool forgets slowly (correlation 0.87 from one block to the next, 0.33
  over 8 blocks) and has forgotten after about 32 blocks, which is also the
  length of the inclusion window: a share can wait out a whole swing.
* The measured mean is 7.77 subsidies rather than 8 because a few headers found
  during the 2 s it takes a block to propagate become shares instead of blocks
  (32.9 shares per block instead of 32).
* A share credited one block late meets, on average, a pool 12 % below the
  mean: most shares are found in long rounds, and a long round is precisely
  what has just drained the pool.

## 4. Method

### 4.1 Simulator

`rewardsim` is a seeded discrete-event simulator in Python.

Exact, in integer arithmetic and tested against upstream fixtures: `mul_div`,
the credits, the 4x cap, the proportional scaling, the clamp to the remaining
pool, accounts and payouts, the share window, the 256-share limit, the order of
shares, the LWMA rule and the timestamp rule. The unit tests port the four
tests of upstream `reward.rs` and the three of `difficulty.rs`, add hand-
computed cases, and check on every block of every strategy that the template
would pass `check_share_context`.

Modelled:

* Mining is a Poisson process of headers meeting the share target; each is a
  block with probability `share_difficulty / difficulty`. Miners are drawn in
  proportion to hashrate.
* A block is known to its finder at once and to everybody else after
  `block_delay` (2 s by default: network plus the miner's 2 s poll). A header
  found by a miner that has not yet heard of the new block is a share of the
  old height. The earliest block always wins a race.
* A broadcast share reaches the other miners after `share_delay` (1 s).
* An honest miner's template is rebuilt when it learns of a new tip and every
  10 s after that; its block carries the template current when the nonce was
  found. A strategic miner uses an up-to-date template.
* Difficulty is either constant (3,200,000; hashrate set for 60 s blocks) or
  the real LWMA rule with integer timestamps.
* Fees are an optional extra inflow per block, constant or exponentially
  distributed. Subsidy is 500,000,000 qubit throughout; payout interval 360.

The stream of events (times, miner, block or share, hash order, fees) depends
only on the seed and the hashrates, never on the strategies. A strategy run and
its honest baseline therefore contain the same headers and the same blocks and
differ only in who publishes and includes what, and when.

### 4.2 Strategies

Miner 0 is the strategic miner; the remaining hashrate is split equally among
2, 5 or 20 honest miners. Each strategy uses public information only.

| Name | Behaviour |
|---|---|
| `honest` | Broadcast every share at once; include all known valid shares, oldest first, at most 256. |
| `private` | R-1 as worded: never broadcast; include own shares in own blocks (others' shares are included as usual). |
| `private_release30` | As `private`, but broadcast a share when it is 30 blocks old instead of letting it expire. This is "release only near the end of the window". |
| `private_release30_omit` | As above and leave others' shares out of own blocks. |
| `delayN` | Broadcast every share N blocks late (a share of height s is released when block s+N is being mined); own blocks follow the same rule. |
| `batchK` | Hold everything; broadcast all of it at once every K blocks. |
| `pool_timing_T` | Hold shares; broadcast all held shares when the pool the next block will credit against is at least T times its long-run mean (8 inflows); broadcast any share that is 30 blocks old. `_waitK`: at most K blocks instead of 30. |
| `omit` | Broadcast honestly; own blocks contain only own shares. |
| `omit_when_scaled` | R-2 as worded: honest, except that when the summed weights of a template exceed the budget, others' shares are dropped until they do not. |
| `dump256_age30` | Hold everything; broadcast all of it when it amounts to 256 weight units, or when the oldest held share is 30 blocks old. Uses other miners' blocks. |
| `dump256_age30_own` | The same, and own blocks are filled under the same condition, leaving others out whenever credits would be scaled. |
| `stuff_own_block` | Finder-side only: keep shares private; when an own block can carry more than 256 units of own weight, fill it with own shares and nothing else; broadcast shares at age 30 otherwise. |
| `hoard_falling`, `hoard_falling_lb8` | Hold shares while the next difficulty is below the tip's (or 2 % below that of 8 blocks earlier); broadcast when it stops falling or at age 30. |
| `value_timing_T` | Release a share when `pool * weight / difficulty` is at least T times its mean. |
| `combo_T` | Hold everything; broadcast all when held weight reaches 256 units, or the oldest share is 30 blocks old, or the pool is at least T times its mean while difficulty is not falling; own blocks as in `dump256_age30_own`. |

These are plausible policies, not optimal ones. Each measured advantage is a
lower bound on what a determined miner could obtain.

### 4.3 Measurement and statistics

* Revenue of a miner: the credits eventually received by the headers it mined
  at heights inside the measurement window (the first 300 and the last 33
  blocks of a run are outside it). A share that expires earns nothing.
* Revenue share: that revenue divided by the revenue of all miners.
* **Advantage** (the number in most tables): revenue share under the strategy
  divided by the revenue share of the same miner in the all-honest run with the
  same seed. 1.00 is fair; 1.18 means 18 % more than honest behaviour would
  have earned from the same headers. The luck of how many shares the miner
  found cancels out of this ratio. The unpaired figure, revenue share divided
  by hashrate share, is in the appendix and tells the same story with wider
  intervals.
* Every cell is the mean over independent runs with a 95 % Student-t
  confidence interval over runs, shown as `mean [low, high]`. The number of
  runs and blocks is stated under each table. Intervals cover simulation noise
  only, not the modelling assumptions of section 10.

## 5. Results

### 5.1 Baseline: all honest

Revenue share divided by hashrate share of miner 0 when it is honest too (not
paired; this is the fairness of the scheme itself and the noise floor).

| honest miners | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| 2 | 1.002 [0.994, 1.010] | 1.000 [0.997, 1.002] | 1.000 [0.998, 1.001] | 1.000 [0.998, 1.001] | 1.000 [1.000, 1.001] | 1.000 [1.000, 1.001] |
| 5 | 1.002 [0.994, 1.010] | 1.000 [0.997, 1.002] | 0.999 [0.998, 1.001] | 1.000 [0.998, 1.001] | 1.000 [1.000, 1.001] | 1.000 [1.000, 1.001] |
| 20 | 1.002 [0.994, 1.010] | 1.000 [0.997, 1.002] | 1.000 [0.998, 1.001] | 1.000 [0.998, 1.001] | 1.000 [1.000, 1.001] | 1.000 [1.000, 1.001] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

### 5.2 R-1: withholding and delay

Constant difficulty, 5 honest miners. Columns: hashrate share of the strategic
miner.

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `private` | 0.296 [0.289, 0.304] | 0.807 [0.800, 0.814] | 0.974 [0.970, 0.978] | 1.015 [1.013, 1.016] | 1.018 [1.017, 1.018] | 1.017 [1.016, 1.017] |
| `private_release30` | 1.003 [1.000, 1.006] | 0.993 [0.990, 0.996] | 1.002 [0.999, 1.005] | 1.015 [1.013, 1.016] | 1.018 [1.017, 1.018] | 1.017 [1.016, 1.017] |
| `delay1` | 0.905 [0.903, 0.906] | 0.910 [0.910, 0.911] | 0.918 [0.917, 0.919] | 0.933 [0.932, 0.934] | 0.951 [0.951, 0.952] | 0.966 [0.966, 0.966] |
| `delay2` | 0.919 [0.918, 0.920] | 0.924 [0.924, 0.925] | 0.931 [0.930, 0.932] | 0.944 [0.943, 0.945] | 0.959 [0.959, 0.960] | 0.972 [0.971, 0.972] |
| `delay4` | 0.943 [0.942, 0.944] | 0.946 [0.945, 0.946] | 0.951 [0.950, 0.951] | 0.959 [0.959, 0.960] | 0.970 [0.970, 0.971] | 0.979 [0.979, 0.980] |
| `delay8` | 0.973 [0.972, 0.975] | 0.974 [0.974, 0.975] | 0.976 [0.976, 0.977] | 0.980 [0.980, 0.981] | 0.985 [0.984, 0.985] | 0.989 [0.989, 0.989] |
| `delay16` | 1.001 [1.000, 1.003] | 1.001 [1.000, 1.001] | 1.000 [0.999, 1.001] | 0.999 [0.998, 0.999] | 0.998 [0.997, 0.999] | 0.998 [0.997, 0.998] |
| `delay24` | 1.012 [1.010, 1.015] | 1.010 [1.009, 1.011] | 1.009 [1.008, 1.010] | 1.005 [1.005, 1.006] | 1.003 [1.002, 1.003] | 1.001 [1.001, 1.002] |
| `delay30` | 1.013 [1.011, 1.016] | 1.011 [1.010, 1.012] | 1.010 [1.008, 1.011] | 1.006 [1.005, 1.007] | 1.004 [1.003, 1.004] | 1.002 [1.001, 1.002] |
| `delay31` | 0.855 [0.850, 0.860] | 0.871 [0.868, 0.873] | 0.889 [0.886, 0.891] | 0.921 [0.919, 0.923] | 0.953 [0.952, 0.955] | 0.974 [0.973, 0.975] |
| `batch16` | 0.974 [0.972, 0.976] | 1.000 [0.998, 1.003] | 1.032 [1.029, 1.035] | 1.096 [1.095, 1.097] | 1.170 [1.169, 1.172] | 1.192 [1.190, 1.193] |
| `batch31` | 0.990 [0.987, 0.994] | 1.026 [1.023, 1.029] | 1.072 [1.069, 1.075] | 1.167 [1.164, 1.171] | 1.096 [1.093, 1.099] | 0.971 [0.969, 0.974] |
| `pool_timing_1.1` | 1.173 [1.171, 1.176] | 1.171 [1.168, 1.173] | 1.171 [1.169, 1.174] | 1.173 [1.172, 1.175] | 1.148 [1.145, 1.150] | 1.128 [1.126, 1.130] |
| `pool_timing_1.2` | 1.182 [1.179, 1.184] | 1.178 [1.176, 1.181] | 1.181 [1.178, 1.183] | 1.195 [1.191, 1.198] | 1.174 [1.171, 1.177] | 1.154 [1.152, 1.156] |
| `pool_timing_1.35` | 1.136 [1.132, 1.140] | 1.124 [1.121, 1.127] | 1.115 [1.112, 1.118] | 1.112 [1.109, 1.115] | 1.106 [1.101, 1.112] | 1.117 [1.112, 1.123] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

Reading the table:

* **Own blocks only (`private`).** A 1 % miner finds a block about every 100
  blocks, so most of its shares expire: it keeps 30 % of its income. From 20 %
  upward almost nothing expires and the miner gains 1.5 % to 1.8 %. With the
  safety valve of broadcasting at age 30 nothing is lost at small sizes, and
  nothing is gained below 20 %.
* **Where upstream's 4 to 6 % comes from.** An independent model that shares
  no code with the simulator gives the same 1.0 % to 1.5 % when the number of
  shares per block is random, and 4.7 % at 33 %, 5.6 % at 20 %, 3.4 % at 45 %
  when every block carries exactly 32 shares split in exact proportion. The
  second variant is how the upstream test harness draws shares
  (`reward.rs:251-252`). The upstream figure is therefore reproduced, as a
  property of that simplification.

| hashrate share | shares in exact proportion (upstream test harness) | random share counts |
|---|---:|---:|
| 5 % | 0.840 [0.837, 0.843] | 0.810 [0.807, 0.813] |
| 10 % | 1.015 [1.014, 1.016] | 0.970 [0.968, 0.971] |
| 20 % | 1.056 [1.056, 1.056] | 1.010 [1.010, 1.011] |
| 33 % | 1.047 [1.047, 1.047] | 1.015 [1.015, 1.016] |
| 45 % | 1.034 [1.034, 1.034] | 1.015 [1.015, 1.015] |

16 independent runs of 200,000 blocks; mean and 95 % confidence interval.

* **A fixed delay loses, unless it is long.** Broadcasting one block late
  costs 3 % to 10 %, for the reason given in section 3. The loss fades as the
  delay grows and turns into a small gain (at most 1 %) beyond 17 to 19
  blocks, when the pool has forgotten the round the share came from. A delay
  of 31 blocks leaves a single block to be included in, and 12 % of the shares
  of a 10 % miner miss it. Full sweep:

| delay d (blocks) | 10 %: advantage | 10 %: expired | 33 %: advantage | 33 %: expired |
|---|---:|---:|---:|---:|
| 1 | 0.918 [0.917, 0.919] | 0.0 % | 0.951 [0.950, 0.952] | 0.0 % |
| 2 | 0.931 [0.930, 0.932] | 0.0 % | 0.959 [0.959, 0.960] | 0.0 % |
| 3 | 0.941 [0.940, 0.942] | 0.0 % | 0.965 [0.965, 0.966] | 0.0 % |
| 4 | 0.950 [0.950, 0.951] | 0.0 % | 0.970 [0.970, 0.971] | 0.0 % |
| 5 | 0.959 [0.958, 0.960] | 0.0 % | 0.975 [0.974, 0.976] | 0.0 % |
| 6 | 0.965 [0.965, 0.966] | 0.0 % | 0.979 [0.978, 0.979] | 0.0 % |
| 7 | 0.971 [0.970, 0.972] | 0.0 % | 0.982 [0.981, 0.982] | 0.0 % |
| 8 | 0.976 [0.976, 0.977] | 0.0 % | 0.985 [0.984, 0.985] | 0.0 % |
| 9 | 0.981 [0.980, 0.982] | 0.0 % | 0.987 [0.987, 0.988] | 0.0 % |
| 10 | 0.985 [0.984, 0.986] | 0.0 % | 0.989 [0.989, 0.990] | 0.0 % |
| 11 | 0.988 [0.988, 0.989] | 0.0 % | 0.991 [0.991, 0.992] | 0.0 % |
| 12 | 0.991 [0.991, 0.992] | 0.0 % | 0.993 [0.993, 0.993] | 0.0 % |
| 13 | 0.994 [0.993, 0.995] | 0.0 % | 0.994 [0.994, 0.995] | 0.0 % |
| 14 | 0.996 [0.996, 0.997] | 0.0 % | 0.996 [0.995, 0.996] | 0.0 % |
| 15 | 0.998 [0.997, 0.999] | 0.0 % | 0.997 [0.996, 0.997] | 0.0 % |
| 16 | 1.000 [0.999, 1.001] | 0.0 % | 0.998 [0.997, 0.999] | 0.0 % |
| 17 | 1.001 [1.000, 1.003] | 0.0 % | 0.999 [0.998, 0.999] | 0.0 % |
| 18 | 1.003 [1.002, 1.004] | 0.0 % | 0.999 [0.999, 1.000] | 0.0 % |
| 19 | 1.004 [1.003, 1.006] | 0.0 % | 1.000 [1.000, 1.001] | 0.0 % |
| 20 | 1.006 [1.005, 1.007] | 0.0 % | 1.001 [1.000, 1.002] | 0.0 % |
| 21 | 1.007 [1.006, 1.008] | 0.0 % | 1.002 [1.001, 1.002] | 0.0 % |
| 22 | 1.007 [1.006, 1.008] | 0.0 % | 1.002 [1.002, 1.002] | 0.0 % |
| 23 | 1.008 [1.007, 1.009] | 0.0 % | 1.002 [1.002, 1.003] | 0.0 % |
| 24 | 1.009 [1.008, 1.010] | 0.0 % | 1.003 [1.002, 1.003] | 0.0 % |
| 25 | 1.009 [1.008, 1.010] | 0.0 % | 1.003 [1.002, 1.004] | 0.0 % |
| 26 | 1.009 [1.008, 1.011] | 0.0 % | 1.003 [1.003, 1.004] | 0.0 % |
| 27 | 1.010 [1.008, 1.011] | 0.0 % | 1.004 [1.003, 1.004] | 0.0 % |
| 28 | 1.010 [1.009, 1.011] | 0.0 % | 1.004 [1.003, 1.004] | 0.0 % |
| 29 | 1.010 [1.009, 1.012] | 0.0 % | 1.004 [1.003, 1.004] | 0.0 % |
| 30 | 1.010 [1.009, 1.011] | 0.1 % | 1.004 [1.003, 1.004] | 0.0 % |
| 31 | 0.890 [0.887, 0.893] | 12.0 % | 0.953 [0.951, 0.955] | 6.7 % |

16 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval. Figure: `reward-economics/delay_sweep.png`.

* **Timing on the pool balance is the real exposure.** Holding shares until
  the pool is at least 1.2 times its mean yields 15 % to 20 % at every size
  tested. The strategy needs no hashrate, no block of its own and no private
  information. The independent model gives the same number:

| threshold (x mean pool) | credit per share against an honest share |
|---|---:|
| 1 | 1.119 [1.119, 1.120] |
| 1.1 | 1.161 [1.160, 1.161] |
| 1.2 | 1.179 [1.178, 1.180] |
| 1.35 | 1.147 [1.146, 1.148] |
| 1.5 | 1.083 [1.082, 1.084] |

* **Batching.** Releasing everything at once makes the miner's own shares
  drain a pool that its own absence has let fill up. The effect grows with
  size: `batch31` gives 7 % at 10 % and 17 % at 20 %. Beyond that a batch
  exceeds 256 shares and part of it lands in an emptied pool.
* **How much of the timing gain needs the long window?** The same strategy,
  with the wait limited to K blocks:

| longest wait (blocks) | threshold 1.0 x mean | 1.1 x mean | 1.2 x mean |
|---|---:|---:|---:|
| 1 | 0.975 [0.974, 0.976] | 0.961 [0.960, 0.962] | 0.947 [0.946, 0.948] |
| 2 | 0.991 [0.990, 0.991] | 0.977 [0.976, 0.978] | 0.963 [0.962, 0.964] |
| 3 | 1.005 [1.004, 1.005] | 0.991 [0.991, 0.992] | 0.977 [0.976, 0.978] |
| 4 | 1.017 [1.017, 1.018] | 1.005 [1.004, 1.006] | 0.990 [0.989, 0.991] |
| 6 | 1.038 [1.037, 1.039] | 1.028 [1.027, 1.029] | 1.012 [1.011, 1.012] |
| 8 | 1.055 [1.054, 1.056] | 1.048 [1.047, 1.049] | 1.031 [1.030, 1.032] |
| 12 | 1.082 [1.081, 1.084] | 1.082 [1.081, 1.084] | 1.064 [1.063, 1.065] |
| 16 | 1.100 [1.099, 1.102] | 1.111 [1.110, 1.113] | 1.094 [1.092, 1.096] |
| 24 | 1.120 [1.118, 1.122] | 1.153 [1.150, 1.156] | 1.147 [1.145, 1.150] |
| 30 | 1.125 [1.123, 1.128] | 1.172 [1.169, 1.175] | 1.180 [1.177, 1.183] |

16 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval. 10 % strategic miner. With a wait of at most 3
blocks almost nothing is gained (0.5 %); more than half of the gain needs a
wait longer than 12 blocks.

The number of honest miners does not matter (2, 5 or 20):

| strategy | 10 %, 2 honest | 10 %, 5 honest | 10 %, 20 honest | 33 %, 2 honest | 33 %, 5 honest | 33 %, 20 honest |
|---|---:|---:|---:|---:|---:|---:|
| `private` | 0.974 [0.970, 0.978] | 0.974 [0.970, 0.978] | 0.974 [0.971, 0.978] | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.018] | 1.017 [1.017, 1.018] |
| `delay1` | 0.918 [0.917, 0.919] | 0.918 [0.917, 0.919] | 0.918 [0.918, 0.919] | 0.951 [0.950, 0.951] | 0.951 [0.951, 0.952] | 0.951 [0.951, 0.952] |
| `pool_timing_1.2` | 1.182 [1.179, 1.185] | 1.181 [1.178, 1.183] | 1.179 [1.177, 1.182] | 1.174 [1.172, 1.177] | 1.174 [1.171, 1.177] | 1.175 [1.172, 1.177] |
| `omit` | 0.989 [0.989, 0.990] | 0.989 [0.989, 0.989] | 0.989 [0.989, 0.989] | 0.980 [0.980, 0.981] | 0.980 [0.980, 0.980] | 0.980 [0.980, 0.980] |
| `dump256_age30_own` | 1.075 [1.071, 1.079] | 1.074 [1.070, 1.077] | 1.076 [1.073, 1.080] | 1.231 [1.229, 1.233] | 1.232 [1.230, 1.235] | 1.232 [1.230, 1.235] |
| `stuff_own_block` | 1.008 [1.007, 1.009] | 1.010 [1.008, 1.011] | 1.010 [1.009, 1.011] | 1.206 [1.202, 1.209] | 1.207 [1.204, 1.211] | 1.208 [1.205, 1.211] |
| `combo_1.25` | 1.151 [1.149, 1.154] | 1.150 [1.147, 1.152] | 1.149 [1.147, 1.152] | 1.210 [1.208, 1.212] | 1.211 [1.208, 1.213] | 1.211 [1.209, 1.213] |

### 5.3 Omission

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `omit` | 0.999 [0.999, 0.999] | 0.994 [0.994, 0.994] | 0.989 [0.989, 0.989] | 0.983 [0.983, 0.983] | 0.980 [0.980, 0.980] | 0.982 [0.981, 0.982] |
| `private_release30_omit` | 1.003 [0.999, 1.006] | 0.991 [0.988, 0.994] | 0.997 [0.994, 1.000] | 1.003 [1.001, 1.005] | 1.001 [1.000, 1.002] | 0.999 [0.999, 1.000] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

Leaving out other miners' shares never raised the omitting miner's revenue. It
lowered it by 0.1 % to 2 %, more for larger miners, because the omitted shares
are credited by the next honest block against a pool the omitter's block has
left fuller. Omitted shares did not expire in any run (a 45 % miner would need
32 blocks in a row). Combined with private mining, omission removes the small
gain of `private`. The upstream statement that omission gains nothing holds,
including at 45 %.

### 5.4 R-2: excess weight and stuffing

**As worded.** `omit_when_scaled` behaves honestly except when the summed
weights of its own template exceed the pool budget. Under honest broadcasting
that happens in one block in 3000, when a round produces more than 255
shares, and in that case the 256-share limit already forces a choice. The
frequency did not rise after a difficulty drop, because honest shares are
credited within a block or two and their weight never drifts far from 1.

| setting | blocks with scaled credits per 1000 when all are honest | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|---:|
| constant difficulty | 0.33 | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] |
| LWMA, constant hashrate | 0.33 | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0001] |
| LWMA, headers mined after hashrate halves | 0.32 | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0001] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0001] | 1.0000 [1.0000, 1.0001] | 1.0001 [1.0000, 1.0001] |
| LWMA, headers mined after hashrate falls by 90 % | 0.33 | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0000] | 1.0000 [1.0000, 1.0001] | 1.0000 [1.0000, 1.0001] | 1.0001 [1.0000, 1.0001] |

**Constructed from the rules.** What the rules do permit is to create the
excess. 256 hoarded shares plus the block header are 257 units against a
budget of 256: the block takes the whole pool. A miner needs `256 / (32 * 32)`
= 25 % of the hashrate to collect 256 shares inside the window at steady
difficulty.

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `dump256_age30` | 0.995 [0.989, 1.000] | 1.030 [1.027, 1.034] | 1.074 [1.070, 1.077] | 1.169 [1.165, 1.173] | 1.193 [1.190, 1.196] | 1.200 [1.198, 1.201] |
| `dump256_age30_own` | 0.995 [0.989, 1.000] | 1.030 [1.027, 1.034] | 1.074 [1.070, 1.077] | 1.169 [1.165, 1.174] | 1.232 [1.230, 1.235] | 1.248 [1.246, 1.250] |
| `stuff_own_block` | 1.013 [1.011, 1.016] | 1.011 [1.010, 1.012] | 1.010 [1.008, 1.011] | 0.994 [0.992, 0.996] | 1.207 [1.204, 1.211] | 1.258 [1.256, 1.260] |

Blocks with scaled credits per 1000 blocks:

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `honest` | 0.33 | 0.33 | 0.33 | 0.33 | 0.33 | 0.32 |
| `omit_when_scaled` | 0.32 | 0.31 | 0.29 | 0.26 | 0.21 | 0.15 |
| `dump256_age30` | 0.32 | 0.25 | 0.32 | 6.41 | 36.95 | 52.89 |
| `dump256_age30_own` | 0.32 | 0.24 | 0.30 | 5.40 | 36.34 | 54.06 |
| `stuff_own_block` | 0.32 | 0.24 | 0.17 | 4.47 | 39.08 | 55.82 |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

* Below 25 % the excess cannot be produced reliably; what `dump256_age30`
  earns there (3 % at 5 %, 7 % at 10 %, 17 % at 20 %) is the batching effect
  of 5.2, with no scaling at 10 % and below and scaling in 6 blocks per 1000
  at 20 %.
* At 33 % and 45 % the miner empties the pool about every 27 and every 19
  blocks. Doing it only in its own blocks (`stuff_own_block`) yields 21 % and
  26 %. Honest finders cooperate unknowingly when the hoard is broadcast: the
  oldest-first template rule puts the old shares ahead of fresh ones.
* The part that is R-2 in the narrow sense (leaving others out once credits
  are scaled) is the difference between `dump256_age30_own` and
  `dump256_age30`: 4 points at 33 %, 5 points at 45 %.
* After a dump the pool restarts from one subsidy and honest shares in the
  next blocks earn a fraction of the usual credit (figure
  `reward-economics/pool_trajectory.png`, middle panel).

**Weight after a difficulty change** is covered in 5.8. The 4x cap was never
reached in any run.

### 5.5 Combination

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `combo_1.25` | 1.094 [1.090, 1.098] | 1.117 [1.115, 1.119] | 1.150 [1.147, 1.152] | 1.211 [1.209, 1.213] | 1.211 [1.208, 1.213] | 1.200 [1.199, 1.202] |
| `combo_1.4` | 1.050 [1.046, 1.054] | 1.075 [1.071, 1.079] | 1.118 [1.116, 1.121] | 1.203 [1.200, 1.207] | 1.236 [1.234, 1.238] | 1.231 [1.230, 1.232] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

Combining pool timing, dumps, stuffing and omission-when-scaled gives 9 % to
21 % depending on size. For small miners plain pool timing is better (18 %);
for large miners the combination with a higher pool threshold reaches 23 % to
24 %. The best result found for each size, constant difficulty: 1.18 at 1 %,
5 % and 10 % (`pool_timing_1.2`), 1.21 at 20 % (`combo_1.25`), 1.24 at 33 %
(`combo_1.4`), 1.26 at 45 % (`stuff_own_block`). Figure:
`reward-economics/advantage_by_hashrate.png`.

### 5.6 Effect on honest miners, the pool and payouts

Honest miners' combined revenue share against their share in the all-honest
run (1.00 = unaffected):

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `private` | 1.007 [1.007, 1.007] | 1.010 [1.010, 1.011] | 1.003 [1.002, 1.003] | 0.996 [0.996, 0.997] | 0.991 [0.991, 0.992] | 0.986 [0.986, 0.987] |
| `pool_timing_1.2` | 0.998 [0.998, 0.998] | 0.991 [0.990, 0.991] | 0.980 [0.980, 0.980] | 0.951 [0.950, 0.952] | 0.914 [0.913, 0.916] | 0.874 [0.873, 0.875] |
| `omit` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.001 [1.001, 1.001] | 1.004 [1.004, 1.004] | 1.010 [1.010, 1.010] | 1.015 [1.015, 1.015] |
| `dump256_age30_own` | 1.000 [1.000, 1.000] | 0.998 [0.998, 0.999] | 0.992 [0.991, 0.992] | 0.958 [0.957, 0.959] | 0.885 [0.884, 0.887] | 0.797 [0.795, 0.799] |
| `combo_1.25` | 0.999 [0.999, 0.999] | 0.994 [0.994, 0.994] | 0.983 [0.983, 0.984] | 0.947 [0.947, 0.948] | 0.896 [0.895, 0.897] | 0.836 [0.835, 0.837] |

Every gain is paid by the honest miners in proportion to their hashrate: a
strategic miner with fraction a and advantage A leaves them
`(1 - a*A) / (1 - a)`.

Pool, inclusion lag and payouts, 10 % strategic miner:

| strategy | pool before credits, mean (subsidies) | sd | blocks with scaled credits per 1000 | attacker shares expired | attacker lag (blocks) | honest lag (blocks) | honest payouts per miner per 1000 blocks | honest payout size, cv | honest unpaid balance (subsidies) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `honest` | 7.78 | 2.01 | 0.3 | 0.0 % | 0.12 | 0.12 | 2.75 | 0.021 | 161.8 |
| `private` | 7.79 | 2.02 | 0.3 | 3.4 % | 7.95 | 0.11 | 2.75 | 0.022 | 162.2 |
| `private_release30` | 7.77 | 2.01 | 0.3 | 0.0 % | 8.72 | 0.11 | 2.75 | 0.022 | 161.7 |
| `delay1` | 7.85 | 1.98 | 0.2 | 0.0 % | 1.12 | 0.11 | 2.75 | 0.021 | 163.2 |
| `delay30` | 7.77 | 1.83 | 0.2 | 0.1 % | 30.12 | 0.11 | 2.75 | 0.021 | 161.6 |
| `pool_timing_1.2` | 7.62 | 1.73 | 0.3 | 0.0 % | 16.70 | 0.11 | 2.75 | 0.023 | 158.5 |
| `omit` | 7.71 | 2.05 | 0.5 | 0.0 % | 0.12 | 0.23 | 2.75 | 0.021 | 162.1 |
| `dump256_age30_own` | 7.71 | 2.05 | 0.3 | 0.0 % | 15.73 | 0.11 | 2.75 | 0.022 | 160.4 |
| `stuff_own_block` | 7.77 | 1.83 | 0.2 | 0.1 % | 30.12 | 0.11 | 2.75 | 0.021 | 161.6 |
| `combo_1.25` | 7.65 | 1.85 | 0.3 | 0.0 % | 13.52 | 0.11 | 2.75 | 0.022 | 159.1 |

33 % strategic miner:

| strategy | pool before credits, mean (subsidies) | sd | blocks with scaled credits per 1000 | attacker shares expired | attacker lag (blocks) | honest lag (blocks) | honest payouts per miner per 1000 blocks | honest payout size, cv | honest unpaid balance (subsidies) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `honest` | 7.79 | 2.02 | 0.3 | 0.0 % | 0.11 | 0.12 | 2.75 | 0.025 | 120.4 |
| `private` | 7.70 | 2.09 | 0.7 | 0.0 % | 2.07 | 0.10 | 2.75 | 0.026 | 119.4 |
| `private_release30` | 7.70 | 2.09 | 0.7 | 0.0 % | 2.07 | 0.10 | 2.75 | 0.026 | 119.4 |
| `delay1` | 7.97 | 1.92 | 0.0 | 0.0 % | 1.07 | 0.10 | 2.75 | 0.025 | 123.3 |
| `delay30` | 7.77 | 1.52 | 0.0 | 0.0 % | 30.07 | 0.10 | 2.75 | 0.026 | 120.2 |
| `pool_timing_1.2` | 7.22 | 2.15 | 12.2 | 0.0 % | 10.86 | 0.11 | 2.75 | 0.037 | 110.1 |
| `omit` | 7.66 | 2.10 | 0.7 | 0.0 % | 0.09 | 0.62 | 2.75 | 0.026 | 121.8 |
| `dump256_age30_own` | 7.33 | 3.22 | 36.3 | 0.0 % | 12.40 | 0.15 | 2.75 | 0.037 | 106.7 |
| `stuff_own_block` | 7.43 | 3.26 | 39.1 | 0.0 % | 14.21 | 0.15 | 2.75 | 0.040 | 108.1 |
| `combo_1.25` | 7.15 | 2.33 | 15.7 | 0.0 % | 8.99 | 0.12 | 2.75 | 0.034 | 107.9 |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

* **Pool balance.** Over all strategies and sizes of this experiment the mean
  of the pool before credits stays between 6.8 and 8.4 subsidies. Dumps raise
  its standard deviation from 2.0 to 3.2 subsidies and bring it to zero dozens
  of times per 1000 blocks. The pool after a block never exceeded 20.4
  subsidies. Supply was conserved in every run: minted = pool + unpaid credits
  + paid out (the runner stops otherwise; a separate check of 336 runs and
  3.36 million blocks, `invariants.json`, also verified every block template
  of every strategy against the consensus share rules).
* **Payout timing.** Honest miners are still paid every 363 blocks on average
  (2.75 payouts per miner per 1000 blocks) under every strategy; the schedule
  depends only on the first credit. What changes is the size of a payout: its
  coefficient of variation rises from 2.5 % to 4 % with a 33 % dumper. The
  strategic miner's own shares wait 2 to 30 blocks for their credit instead of
  0.1.
* **Payout queue.** At most 64 accounts are paid per block. With at most 21
  accounts, as here, the limit never binds. Arithmetic, not simulated: about
  64 x 360 = 23,000 accounts can be served per interval, and since a block
  credits 33 shares on average, new accounts cannot be opened faster than they
  are paid.

### 5.7 The real difficulty rule, constant hashrate

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `private` | 0.298 [0.288, 0.307] | 0.811 [0.803, 0.820] | 0.981 [0.976, 0.985] | 1.022 [1.021, 1.024] | 1.025 [1.024, 1.026] | 1.022 [1.022, 1.022] |
| `private_release30` | 1.001 [0.998, 1.004] | 0.996 [0.993, 0.999] | 1.009 [1.006, 1.012] | 1.023 [1.021, 1.024] | 1.025 [1.024, 1.026] | 1.022 [1.022, 1.022] |
| `delay1` | 0.916 [0.915, 0.918] | 0.922 [0.922, 0.923] | 0.930 [0.929, 0.931] | 0.944 [0.944, 0.945] | 0.962 [0.961, 0.962] | 0.976 [0.975, 0.976] |
| `delay30` | 1.010 [1.007, 1.013] | 1.008 [1.007, 1.010] | 1.008 [1.006, 1.009] | 1.005 [1.004, 1.006] | 1.003 [1.003, 1.004] | 1.002 [1.002, 1.003] |
| `pool_timing_1.2` | 1.166 [1.163, 1.169] | 1.162 [1.160, 1.165] | 1.164 [1.161, 1.166] | 1.181 [1.178, 1.185] | 1.168 [1.166, 1.170] | 1.149 [1.148, 1.151] |
| `omit` | 0.998 [0.998, 0.999] | 0.993 [0.993, 0.993] | 0.987 [0.987, 0.988] | 0.979 [0.979, 0.980] | 0.976 [0.975, 0.976] | 0.977 [0.976, 0.977] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| `dump256_age30` | 1.000 [0.995, 1.005] | 1.032 [1.029, 1.036] | 1.075 [1.070, 1.079] | 1.152 [1.148, 1.156] | 1.163 [1.161, 1.165] | 1.170 [1.168, 1.171] |
| `dump256_age30_own` | 1.000 [0.995, 1.005] | 1.032 [1.029, 1.036] | 1.075 [1.070, 1.079] | 1.156 [1.152, 1.161] | 1.191 [1.187, 1.194] | 1.208 [1.207, 1.209] |
| `stuff_own_block` | 1.010 [1.007, 1.013] | 1.008 [1.007, 1.010] | 1.008 [1.006, 1.009] | 0.967 [0.965, 0.968] | 1.064 [1.061, 1.066] | 1.108 [1.106, 1.110] |
| `hoard_falling` | 0.991 [0.990, 0.992] | 0.995 [0.994, 0.995] | 0.999 [0.998, 0.999] | 1.006 [1.006, 1.007] | 1.014 [1.013, 1.014] | 1.018 [1.018, 1.018] |
| `hoard_falling_lb8` | 1.046 [1.045, 1.047] | 1.047 [1.046, 1.048] | 1.049 [1.048, 1.050] | 1.051 [1.050, 1.052] | 1.049 [1.048, 1.050] | 1.041 [1.040, 1.042] |
| `value_timing_1.2` | 1.145 [1.143, 1.148] | 1.122 [1.120, 1.124] | 1.104 [1.102, 1.106] | 1.089 [1.087, 1.090] | 1.086 [1.084, 1.088] | 1.084 [1.082, 1.086] |
| `value_timing_1.3` | 1.097 [1.093, 1.100] | 1.075 [1.073, 1.077] | 1.060 [1.058, 1.061] | 1.043 [1.042, 1.045] | 1.040 [1.038, 1.041] | 1.040 [1.038, 1.041] |
| `combo_1.25` | 1.093 [1.090, 1.095] | 1.112 [1.109, 1.114] | 1.148 [1.145, 1.150] | 1.195 [1.192, 1.198] | 1.197 [1.194, 1.200] | 1.190 [1.188, 1.192] |

16 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

With LWMA the picture is the same: `private` 1.02 for large miners,
`pool_timing_1.2` 1.15 to 1.18, omission a loss. Two differences:

* The finder-only stuffing strategy is weaker (1.06 at 33 %, 1.11 at 45 %)
  because difficulty wanders by a few percent and 256 old shares do not always
  exceed 256 units of the current difficulty. Broadcast dumps are less
  affected (1.19 and 1.21 with own blocks).
* Difficulty itself becomes something to time. LWMA difficulty drifts even at
  constant hashrate, a share keeps the difficulty of its height, and its credit
  is proportional to that difficulty divided by the crediting block's. Holding
  shares while difficulty falls earns 4 % to 5 % at every size
  (`hoard_falling_lb8`). A naive product of the two signals (`value_timing`)
  did worse than pool timing alone.

### 5.8 Difficulty drop and rise

Every miner's hashrate alternates between 100 % for 300 blocks and a lower
level for 300 blocks, 40 times per run, under LWMA. "After the drop" counts
headers mined during the low phase (difficulty falling toward the new level),
"after the rise" those mined during the high phase.

Hashrate halves. After the drop:

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `delay1` | 0.918 [0.916, 0.919] | 0.924 [0.923, 0.925] | 0.931 [0.930, 0.932] | 0.946 [0.945, 0.947] | 0.963 [0.962, 0.963] | 0.976 [0.976, 0.977] |
| `delay30` | 1.047 [1.044, 1.051] | 1.044 [1.042, 1.047] | 1.043 [1.040, 1.045] | 1.037 [1.036, 1.039] | 1.032 [1.031, 1.033] | 1.026 [1.026, 1.027] |
| `hoard_falling` | 0.993 [0.992, 0.994] | 0.997 [0.996, 0.998] | 1.002 [1.001, 1.002] | 1.010 [1.009, 1.011] | 1.019 [1.018, 1.019] | 1.023 [1.023, 1.024] |
| `hoard_falling_lb8` | 1.077 [1.075, 1.078] | 1.079 [1.078, 1.080] | 1.081 [1.080, 1.083] | 1.081 [1.080, 1.083] | 1.066 [1.064, 1.067] | 1.045 [1.043, 1.048] |
| `pool_timing_1.2` | 1.191 [1.187, 1.194] | 1.186 [1.183, 1.190] | 1.186 [1.183, 1.190] | 1.198 [1.193, 1.203] | 1.178 [1.174, 1.181] | 1.156 [1.154, 1.158] |
| `value_timing_1.2` | 1.170 [1.167, 1.173] | 1.150 [1.148, 1.153] | 1.136 [1.134, 1.138] | 1.122 [1.119, 1.125] | 1.117 [1.114, 1.119] | 1.111 [1.108, 1.113] |
| `value_timing_1.3` | 1.139 [1.137, 1.142] | 1.117 [1.115, 1.120] | 1.102 [1.099, 1.104] | 1.084 [1.082, 1.086] | 1.077 [1.075, 1.079] | 1.072 [1.070, 1.074] |
| `omit` | 0.998 [0.998, 0.999] | 0.993 [0.993, 0.993] | 0.987 [0.987, 0.988] | 0.979 [0.979, 0.980] | 0.975 [0.975, 0.975] | 0.976 [0.975, 0.976] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| `dump256_age30_own` | 1.024 [1.019, 1.029] | 1.054 [1.049, 1.059] | 1.103 [1.098, 1.109] | 1.179 [1.174, 1.183] | 1.205 [1.201, 1.209] | 1.222 [1.219, 1.225] |
| `stuff_own_block` | 1.047 [1.044, 1.051] | 1.044 [1.042, 1.047] | 1.043 [1.040, 1.045] | 0.991 [0.988, 0.994] | 1.116 [1.113, 1.120] | 1.154 [1.151, 1.157] |
| `combo_1.25` | 1.116 [1.114, 1.119] | 1.135 [1.131, 1.138] | 1.170 [1.166, 1.174] | 1.213 [1.210, 1.216] | 1.212 [1.208, 1.215] | 1.199 [1.196, 1.202] |

After the rise:

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `delay1` | 0.916 [0.914, 0.917] | 0.921 [0.920, 0.923] | 0.929 [0.927, 0.930] | 0.943 [0.942, 0.944] | 0.961 [0.960, 0.961] | 0.975 [0.974, 0.975] |
| `delay30` | 0.984 [0.980, 0.988] | 0.983 [0.981, 0.985] | 0.982 [0.981, 0.984] | 0.980 [0.979, 0.981] | 0.980 [0.979, 0.980] | 0.980 [0.980, 0.981] |
| `hoard_falling` | 0.992 [0.991, 0.993] | 0.995 [0.994, 0.996] | 0.999 [0.998, 0.999] | 1.005 [1.004, 1.005] | 1.011 [1.011, 1.012] | 1.015 [1.015, 1.016] |
| `hoard_falling_lb8` | 1.035 [1.034, 1.037] | 1.037 [1.036, 1.038] | 1.038 [1.037, 1.039] | 1.039 [1.038, 1.040] | 1.038 [1.037, 1.039] | 1.032 [1.031, 1.033] |
| `pool_timing_1.2` | 1.144 [1.141, 1.147] | 1.141 [1.139, 1.142] | 1.144 [1.142, 1.147] | 1.163 [1.159, 1.166] | 1.157 [1.154, 1.161] | 1.141 [1.138, 1.144] |
| `value_timing_1.2` | 1.099 [1.095, 1.103] | 1.079 [1.076, 1.082] | 1.064 [1.060, 1.068] | 1.050 [1.046, 1.053] | 1.049 [1.046, 1.052] | 1.054 [1.051, 1.057] |
| `value_timing_1.3` | 1.054 [1.050, 1.058] | 1.037 [1.034, 1.041] | 1.024 [1.022, 1.027] | 1.012 [1.009, 1.014] | 1.009 [1.007, 1.012] | 1.013 [1.011, 1.016] |
| `omit` | 0.998 [0.998, 0.999] | 0.993 [0.993, 0.993] | 0.987 [0.987, 0.988] | 0.980 [0.979, 0.980] | 0.976 [0.976, 0.977] | 0.978 [0.977, 0.978] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| `dump256_age30_own` | 0.980 [0.974, 0.985] | 1.013 [1.009, 1.016] | 1.059 [1.055, 1.064] | 1.137 [1.132, 1.142] | 1.165 [1.161, 1.169] | 1.193 [1.189, 1.196] |
| `stuff_own_block` | 0.984 [0.980, 0.988] | 0.983 [0.981, 0.985] | 0.982 [0.981, 0.984] | 0.940 [0.938, 0.943] | 0.999 [0.997, 1.002] | 1.042 [1.039, 1.046] |
| `combo_1.25` | 1.068 [1.065, 1.072] | 1.092 [1.088, 1.096] | 1.127 [1.122, 1.131] | 1.177 [1.171, 1.182] | 1.183 [1.180, 1.186] | 1.181 [1.178, 1.184] |

Hashrate falls by 90 %. After the drop:

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `delay1` | 0.917 [0.915, 0.919] | 0.924 [0.922, 0.925] | 0.932 [0.930, 0.933] | 0.947 [0.946, 0.948] | 0.964 [0.963, 0.965] | 0.978 [0.977, 0.978] |
| `delay30` | 1.178 [1.173, 1.183] | 1.167 [1.164, 1.170] | 1.156 [1.153, 1.159] | 1.135 [1.133, 1.137] | 1.110 [1.109, 1.112] | 1.089 [1.089, 1.090] |
| `hoard_falling` | 1.027 [1.025, 1.029] | 1.033 [1.032, 1.035] | 1.042 [1.040, 1.044] | 1.053 [1.051, 1.054] | 1.055 [1.053, 1.057] | 1.049 [1.047, 1.050] |
| `hoard_falling_lb8` | 1.230 [1.225, 1.234] | 1.216 [1.213, 1.219] | 1.199 [1.196, 1.202] | 1.163 [1.161, 1.164] | 1.099 [1.096, 1.102] | 1.053 [1.050, 1.055] |
| `pool_timing_1.2` | 1.265 [1.259, 1.271] | 1.261 [1.256, 1.266] | 1.256 [1.251, 1.260] | 1.249 [1.244, 1.253] | 1.202 [1.199, 1.206] | 1.168 [1.165, 1.172] |
| `value_timing_1.2` | 1.188 [1.184, 1.192] | 1.175 [1.172, 1.178] | 1.165 [1.161, 1.168] | 1.156 [1.153, 1.159] | 1.153 [1.150, 1.155] | 1.142 [1.140, 1.144] |
| `value_timing_1.3` | 1.187 [1.182, 1.191] | 1.171 [1.168, 1.174] | 1.161 [1.158, 1.165] | 1.151 [1.148, 1.154] | 1.141 [1.139, 1.144] | 1.128 [1.126, 1.130] |
| `omit` | 0.998 [0.998, 0.999] | 0.993 [0.993, 0.993] | 0.987 [0.987, 0.987] | 0.979 [0.978, 0.979] | 0.974 [0.973, 0.974] | 0.974 [0.974, 0.975] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| `dump256_age30_own` | 1.101 [1.094, 1.108] | 1.134 [1.129, 1.139] | 1.188 [1.183, 1.193] | 1.233 [1.228, 1.238] | 1.242 [1.238, 1.247] | 1.247 [1.244, 1.249] |
| `stuff_own_block` | 1.178 [1.173, 1.183] | 1.167 [1.164, 1.170] | 1.154 [1.151, 1.157] | 1.055 [1.051, 1.059] | 1.169 [1.165, 1.173] | 1.197 [1.193, 1.201] |
| `combo_1.25` | 1.181 [1.176, 1.185] | 1.201 [1.197, 1.205] | 1.238 [1.233, 1.243] | 1.263 [1.258, 1.268] | 1.244 [1.241, 1.248] | 1.224 [1.221, 1.226] |

After the rise:

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `delay1` | 0.919 [0.918, 0.921] | 0.924 [0.923, 0.925] | 0.930 [0.929, 0.931] | 0.944 [0.943, 0.944] | 0.960 [0.959, 0.961] | 0.973 [0.973, 0.974] |
| `delay30` | 0.963 [0.957, 0.968] | 0.956 [0.953, 0.958] | 0.950 [0.948, 0.952] | 0.940 [0.939, 0.941] | 0.932 [0.931, 0.934] | 0.933 [0.932, 0.934] |
| `hoard_falling` | 0.993 [0.992, 0.995] | 0.996 [0.996, 0.997] | 0.999 [0.999, 1.000] | 1.004 [1.004, 1.005] | 1.010 [1.009, 1.010] | 1.013 [1.013, 1.013] |
| `hoard_falling_lb8` | 1.033 [1.030, 1.036] | 1.033 [1.031, 1.035] | 1.035 [1.033, 1.036] | 1.036 [1.035, 1.037] | 1.034 [1.033, 1.035] | 1.030 [1.029, 1.031] |
| `pool_timing_1.2` | 1.093 [1.088, 1.097] | 1.091 [1.086, 1.096] | 1.097 [1.093, 1.101] | 1.118 [1.114, 1.122] | 1.119 [1.116, 1.122] | 1.119 [1.116, 1.122] |
| `value_timing_1.2` | 0.999 [0.996, 1.002] | 0.986 [0.983, 0.989] | 0.978 [0.975, 0.980] | 0.972 [0.969, 0.975] | 0.980 [0.977, 0.983] | 0.992 [0.989, 0.996] |
| `value_timing_1.3` | 0.963 [0.959, 0.966] | 0.953 [0.950, 0.956] | 0.946 [0.943, 0.949] | 0.941 [0.939, 0.943] | 0.944 [0.941, 0.946] | 0.955 [0.952, 0.958] |
| `omit` | 0.998 [0.998, 0.999] | 0.993 [0.992, 0.993] | 0.987 [0.987, 0.988] | 0.980 [0.979, 0.980] | 0.977 [0.977, 0.978] | 0.979 [0.979, 0.979] |
| `omit_when_scaled` | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| `dump256_age30_own` | 0.954 [0.948, 0.959] | 0.983 [0.979, 0.987] | 1.026 [1.021, 1.031] | 1.087 [1.083, 1.092] | 1.106 [1.103, 1.109] | 1.148 [1.145, 1.151] |
| `stuff_own_block` | 0.963 [0.957, 0.968] | 0.956 [0.953, 0.958] | 0.950 [0.948, 0.952] | 0.883 [0.881, 0.886] | 0.922 [0.919, 0.925] | 0.962 [0.959, 0.964] |
| `combo_1.25` | 1.033 [1.028, 1.037] | 1.053 [1.049, 1.057] | 1.088 [1.083, 1.092] | 1.131 [1.127, 1.135] | 1.146 [1.143, 1.149] | 1.159 [1.156, 1.161] |

Scaled blocks, shares above the 4x cap and the largest weight ratio seen
(weight divided by the difficulty of the crediting block). Hashrate halves:

| strategy | 10 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio | 33 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio | 45 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio |
|---|---:|---:|---:|
| `honest` | 0.3 / 0.0 / 1.19 | 0.3 / 0.0 / 1.20 | 0.3 / 0.0 / 1.19 |
| `delay30` | 0.2 / 0.0 / 2.05 | 0.0 / 0.0 / 2.14 | 0.0 / 0.0 / 1.90 |
| `omit_when_scaled` | 0.3 / 0.0 / 1.19 | 0.2 / 0.0 / 1.24 | 0.1 / 0.0 / 1.19 |
| `dump256_age30_own` | 0.3 / 0.0 / 1.92 | 25.2 / 0.0 / 1.68 | 33.6 / 0.0 / 1.55 |
| `stuff_own_block` | 0.2 / 0.0 / 2.05 | 31.6 / 0.0 / 1.68 | 45.5 / 0.0 / 1.63 |

Hashrate falls by 90 %:

| strategy | 10 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio | 33 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio | 45 %: scaled blocks per 1000 / shares over the 4x cap per 1000 blocks / largest weight ratio |
|---|---:|---:|---:|
| `honest` | 0.3 / 0.0 / 1.30 | 0.3 / 0.0 / 1.28 | 0.3 / 0.0 / 1.31 |
| `delay30` | 0.1 / 0.0 / 3.71 | 0.0 / 0.0 / 3.86 | 0.1 / 0.0 / 3.85 |
| `omit_when_scaled` | 0.3 / 0.0 / 1.30 | 0.2 / 0.0 / 1.28 | 0.1 / 0.0 / 1.31 |
| `dump256_age30_own` | 0.5 / 0.0 / 3.32 | 25.9 / 0.0 / 2.65 | 34.5 / 0.0 / 2.38 |
| `stuff_own_block` | 0.2 / 0.0 / 3.66 | 30.6 / 0.0 / 2.82 | 43.6 / 0.0 / 2.37 |

16 independent runs of 24,000 blocks per cell (headers mined at heights 301 to 23,967 are counted); mean and 95 % confidence interval.

* **Falling difficulty rewards waiting.** A plain 30-block delay earns 3 % to
  5 % after a halving and 9 % to 18 % after a 90 % fall. With pool timing on
  top a small miner reaches 19 % and 26 %.
* **Rising difficulty punishes waiting.** The same delay loses 2 % after a
  doubling and 4 % to 7 % after a tenfold rise. Honest shares that are credited
  one block late lose a little weight too; the effect is inside the `delay1`
  row.
* **The 4x cap never bound.** The largest weight ratio was 3.86, for a share
  held 30 blocks through a 90 % collapse. No share exceeded the cap in any
  run, so lowering it to 3 or 2 would only bite in a collapse; lowering it to 1
  would remove the gain from waiting through a fall.
* **R-2 as worded stays at zero** (table in 5.4): scaled blocks remain at 0.3
  per 1000 with honest broadcasting.
* **Stuffing gets easier in a fall**: the heavier old shares reach 256 units
  sooner. `stuff_own_block` at 33 % rises from 1.06 to 1.12 after a halving and
  1.17 after a 90 % fall.

### 5.9 Sensitivity

Constant difficulty, 5 honest miners. 10 % strategic miner:

| variant | `private` | `private_release30` | `delay1` | `pool_timing_1.2` | `omit` | `dump256_age30_own` |
|---|---:|---:|---:|---:|---:|---:|
| default (refresh 10 s, delays 2 s / 1 s, no fees) | 0.975 [0.970, 0.980] | 1.003 [0.999, 1.007] | 0.918 [0.917, 0.919] | 1.181 [1.177, 1.184] | 0.989 [0.989, 0.990] | 1.074 [1.070, 1.079] |
| instant templates (refresh 0) | 0.975 [0.970, 0.980] | 1.003 [0.999, 1.007] | 0.909 [0.908, 0.909] | 1.171 [1.168, 1.174] | 0.990 [0.990, 0.990] | 1.063 [1.058, 1.068] |
| slow templates (refresh 30 s) | 0.975 [0.969, 0.980] | 1.003 [0.999, 1.007] | 0.933 [0.932, 0.934] | 1.192 [1.189, 1.195] | 0.988 [0.988, 0.988] | 1.089 [1.084, 1.094] |
| no network delay | 0.972 [0.967, 0.977] | 0.999 [0.995, 1.003] | 0.904 [0.903, 0.905] | 1.170 [1.166, 1.174] | 0.990 [0.990, 0.990] | 1.056 [1.050, 1.062] |
| slow network (5 s / 5 s) | 0.979 [0.973, 0.984] | 1.008 [1.003, 1.012] | 0.922 [0.921, 0.923] | 1.172 [1.168, 1.177] | 0.988 [0.988, 0.989] | 1.081 [1.075, 1.086] |
| ideal (no delay, instant templates) | 0.972 [0.967, 0.977] | 0.999 [0.995, 1.003] | 0.904 [0.903, 0.905] | 1.171 [1.167, 1.175] | 0.991 [0.990, 0.991] | 1.056 [1.050, 1.062] |
| fees: constant, 50 % of subsidy | 0.975 [0.970, 0.980] | 1.003 [0.999, 1.007] | 0.918 [0.917, 0.919] | 1.171 [1.168, 1.174] | 0.989 [0.989, 0.990] | 1.074 [1.070, 1.079] |
| fees: exponential, mean 50 % of subsidy | 0.975 [0.969, 0.981] | 1.003 [0.999, 1.008] | 0.918 [0.917, 0.919] | 1.191 [1.187, 1.195] | 0.989 [0.989, 0.990] | 1.075 [1.071, 1.079] |
| fees: exponential, mean 200 % of subsidy | 0.975 [0.968, 0.981] | 1.003 [0.998, 1.009] | 0.918 [0.917, 0.919] | 1.227 [1.222, 1.233] | 0.990 [0.989, 0.990] | 1.075 [1.071, 1.080] |

33 % strategic miner:

| variant | `private` | `private_release30` | `delay1` | `pool_timing_1.2` | `omit` | `dump256_age30_own` |
|---|---:|---:|---:|---:|---:|---:|
| default (refresh 10 s, delays 2 s / 1 s, no fees) | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.019] | 0.951 [0.951, 0.952] | 1.176 [1.173, 1.179] | 0.980 [0.980, 0.981] | 1.234 [1.230, 1.237] |
| instant templates (refresh 0) | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.019] | 0.948 [0.947, 0.948] | 1.173 [1.171, 1.175] | 0.981 [0.981, 0.981] | 1.228 [1.224, 1.231] |
| slow templates (refresh 30 s) | 1.017 [1.016, 1.018] | 1.017 [1.016, 1.018] | 0.956 [0.955, 0.956] | 1.183 [1.180, 1.185] | 0.979 [0.978, 0.979] | 1.243 [1.239, 1.247] |
| no network delay | 1.015 [1.014, 1.016] | 1.015 [1.014, 1.016] | 0.946 [0.945, 0.946] | 1.165 [1.162, 1.168] | 0.982 [0.981, 0.982] | 1.221 [1.217, 1.225] |
| slow network (5 s / 5 s) | 1.021 [1.020, 1.022] | 1.021 [1.020, 1.022] | 0.953 [0.953, 0.954] | 1.171 [1.166, 1.177] | 0.977 [0.977, 0.978] | 1.235 [1.232, 1.237] |
| ideal (no delay, instant templates) | 1.016 [1.015, 1.017] | 1.016 [1.015, 1.017] | 0.946 [0.945, 0.946] | 1.167 [1.164, 1.169] | 0.983 [0.982, 0.983] | 1.221 [1.217, 1.225] |
| fees: constant, 50 % of subsidy | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.019] | 0.951 [0.951, 0.952] | 1.173 [1.168, 1.177] | 0.980 [0.980, 0.981] | 1.234 [1.230, 1.237] |
| fees: exponential, mean 50 % of subsidy | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.019] | 0.951 [0.951, 0.952] | 1.181 [1.179, 1.184] | 0.980 [0.980, 0.981] | 1.233 [1.229, 1.237] |
| fees: exponential, mean 200 % of subsidy | 1.018 [1.017, 1.019] | 1.018 [1.017, 1.019] | 0.951 [0.950, 0.952] | 1.198 [1.194, 1.202] | 0.980 [0.980, 0.981] | 1.233 [1.228, 1.238] |

12 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

Template refresh interval, network delay and fees move the results by one to
three points. Volatile fees add to the pool's swings and therefore to the
timing gain: 1.19 with exponential fees averaging half the subsidy, 1.23 with
fees averaging twice the subsidy (10 % miner).

### 5.10 Several strategic miners at once

Five miners of equal size use the same strategy; five honest miners share the
rest.

| setting | strategy | strategic miners: revenue / honest-run revenue | remaining honest miners: revenue / honest-run revenue | pool mean (subsidies) | pool sd | scaled blocks per 1000 |
|---|---:|---:|---:|---:|---:|---:|
| 5 strategic miners with 50% in total, 5 honest | `pool_timing_1.2` | 1.145 [1.143, 1.148] | 0.855 [0.852, 0.857] | 6.85 | 2.47 | 25.3 |
| 5 strategic miners with 50% in total, 5 honest | `dump256_age30` | 1.030 [1.022, 1.038] | 0.970 [0.962, 0.978] | 7.54 | 2.53 | 3.3 |
| 5 strategic miners with 50% in total, 5 honest | `combo_1.25` | 1.147 [1.145, 1.149] | 0.853 [0.851, 0.855] | 6.91 | 2.56 | 21.5 |
| 5 strategic miners with 90% in total, 5 honest | `pool_timing_1.2` | 1.034 [1.034, 1.034] | 0.695 [0.692, 0.697] | 5.92 | 2.85 | 62.0 |
| 5 strategic miners with 90% in total, 5 honest | `dump256_age30` | 1.008 [1.005, 1.010] | 0.930 [0.907, 0.953] | 7.35 | 3.97 | 17.0 |
| 5 strategic miners with 90% in total, 5 honest | `combo_1.25` | 1.027 [1.027, 1.027] | 0.759 [0.756, 0.761] | 6.40 | 2.68 | 13.6 |

12 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.

The gain is competed away among those who play: 14 % each when they hold half
of the hashrate, 3 % when they hold nine tenths. The cost to those who do not
play grows instead: 15 % and 30 %. Timing is thus not a stable advantage for
anyone, but honest software becomes steadily less competitive as others adopt
it, which is an incentive for every miner to switch.

### 5.11 Cross-checks

* The two independent floating-point models of `rewardsim/crosscheck.py` agree
  with the simulator: own-blocks-only at 33 % gives 1.015 there and 1.018 here;
  pool timing at 1.2 times the mean gives 1.179 there (a miner of negligible
  size) and 1.182 here at 1 %, 1.181 at 10 %.
* The simulator reproduces the theoretical pool mean (256 divided by the
  shares per block) at every difficulty tested (7.3).
* Re-running three experiments after an unrelated code change reproduced every
  unchanged cell to the last digit (determinism).

## 6. Mechanism in plain words

**R-1.** The scheme prices a share when it is *recorded*, not when it is
*mined*: each recorded share takes 1/256 of the pool as it stands. The pool
stands high after a few short rounds and low after a long one, everybody can
see it, and a miner has 32 blocks to choose from. So a share is a coupon whose
value floats and whose owner picks the redemption date. Waiting for a high
pool is free, needs no hashrate and no luck. The honest miners redeem at once,
at whatever the pool happens to be, and since the pool pays out one subsidy per
block on average no matter what, every extra coin the patient miner collects is
one the others do not get.

Withholding shares for one's own blocks is a weak special case: the longer the
miner has gone without a block, the more shares it has hoarded and the fuller
the pool has become in its absence, so its shares are credited at
above-average moments. With realistic share counts that correlation is worth
under 2 %.

**R-2.** A block may credit shares worth up to the whole pool. With honest
broadcasting a block carries about 33 units against a budget of 256, so the
limit is far away, and the rule "scale everything down together" is almost
never used. A large miner can bring the limit within reach by collecting 256
shares and presenting them together. The block that carries them takes the
entire pool, and because credits are then shared out proportionally, every
other miner's share in that block reduces the hoarder's take, which is the
effect the audit describes. The damage to others is larger than the number
suggests, because the blocks that follow start from an empty pool.

Share weight adds a second, smaller timing game: a share keeps the difficulty
it was mined at, so it counts for more once difficulty has fallen. Honest
shares never benefit, because they are recorded at once.

## 7. Other measurements

### 7.1 Is reward proportional to hashrate for honest miners?

Five honest miners with 0.1 %, 1 %, 10 %, 50 % and 38.9 % of the hashrate.
Constant difficulty:

| hashrate share | revenue share / hashrate share | shares found / expected | credit per share against the 50 % miner |
|---|---:|---:|---:|
| 0.1 % | 1.0036 [0.9996, 1.0075] | 1.0035 [0.9998, 1.0072] | 1.0001 [0.9992, 1.0009] |
| 1 % | 1.0002 [0.9992, 1.0011] | 0.9999 [0.9988, 1.0009] | 1.0003 [1.0000, 1.0006] |
| 10 % | 0.9999 [0.9995, 1.0003] | 1.0000 [0.9996, 1.0003] | 0.9999 [0.9998, 1.0000] |
| 50 % | 1.0001 [1.0000, 1.0002] | 1.0001 [1.0000, 1.0001] | 1.0000 [1.0000, 1.0000] |
| 38.9 % | 0.9999 [0.9998, 1.0001] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] |

Real difficulty rule:

| hashrate share | revenue share / hashrate share | shares found / expected | credit per share against the 50 % miner |
|---|---:|---:|---:|
| 0.1 % | 1.0035 [0.9996, 1.0075] | 1.0035 [0.9998, 1.0072] | 1.0000 [0.9992, 1.0009] |
| 1 % | 1.0001 [0.9992, 1.0011] | 0.9999 [0.9988, 1.0009] | 1.0002 [0.9999, 1.0005] |
| 10 % | 0.9999 [0.9995, 1.0003] | 1.0000 [0.9996, 1.0003] | 0.9999 [0.9998, 1.0000] |
| 50 % | 1.0001 [1.0000, 1.0002] | 1.0001 [1.0000, 1.0001] | 1.0000 [1.0000, 1.0000] |
| 38.9 % | 0.9999 [0.9998, 1.0001] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] |

32 independent runs of 288,000 blocks (200 days) each; mean and 95 % confidence interval.

Yes. Revenue share over hashrate share is 1.000 within the intervals for every
size; the interval is widest for the 0.1 % miner (about 0.4 %) only because it
finds few shares. The third column removes that luck: per share found, the
0.1 % miner is credited 1.0001 [0.9992, 1.0009] times what the 50 % miner is.
There is no measurable size advantage under honest behaviour.

One caveat follows from 5.2: a share that misses the block of its own round
is worth 8 % to 12 % less. In these runs every honest miner has the same
delays, and 11 % to 12 % of all shares are recorded one block late. A miner
whose shares reach the others more slowly than average would earn less than
its hashrate share. This was not measured separately.

### 7.2 Variance of daily income against winner-takes-block mining

Same runs. A day is 1440 blocks. "Share scheme" is the miner's credits booked
during the day (and, separately, the coins actually paid out to it that day);
"winner-takes-block" is 5 QBQ for every block the same miner found that day.
cv is the standard deviation divided by the mean.

| hashrate share | days | mean per day (QBQ) | share scheme: cv of credits per day | 5 % / median / 95 % day (QBQ) | share scheme: cv of coins paid out per day | payout notes per day | winner-takes-block: cv | 5 % / median / 95 % day (QBQ) | days with nothing |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 0.1 % | 6368 | 7.23 | 0.150 | 5.51 / 7.18 / 9.05 | 0.193 | 3.68 | 0.832 | 0.00 / 5.00 / 20.00 | 23.8 % |
| 1 % | 6368 | 72.01 | 0.048 | 66.43 / 71.96 / 77.84 | 0.069 | 3.95 | 0.262 | 40.00 / 70.00 / 105.00 | 0.0 % |
| 10 % | 6368 | 719.93 | 0.015 | 702.51 / 719.82 / 737.16 | 0.029 | 3.98 | 0.080 | 620.00 / 715.00 / 810.00 | 0.0 % |
| 50 % | 6368 | 3600.24 | 0.005 | 3569.68 / 3600.51 / 3630.26 | 0.025 | 3.98 | 0.026 | 3450.00 / 3610.00 / 3765.00 | 0.0 % |
| 38.9 % | 6368 | 2800.61 | 0.006 | 2771.60 / 2800.66 / 2830.46 | 0.026 | 3.98 | 0.033 | 2645.00 / 2800.00 / 2945.00 | 0.0 % |

32 independent runs of 288,000 blocks (200 days) each; mean and 95 % confidence interval. The LWMA figures are the same to two digits (appendix
file `tables.md`).

A 0.1 % miner's daily credits vary by 15 % around their mean, against 83 %
with winner-takes-block, where it would also earn nothing on 24 % of days. For
a 1 % miner the figures are 5 % against 26 %. Coins actually paid out arrive
in about four notes per day and vary slightly more than credits because a day
may contain three or four payouts.

### 7.3 Very low difficulty

Share difficulty is `max(1, difficulty / 32)`, in integers. Below a difficulty
of 32 every hash that is tried is a share; at difficulty 1 every hash is a
block and there are no shares at all. Constant difficulty, two honest miners
with 90 % and 10 %:

| difficulty | share difficulty | shares per block (rule) | shares per block (measured) | pool after a block, subsidies (rule) | pool (measured) | credited in the first 100 blocks | credited after 3,000 blocks | 10 % miner: revenue / hashrate |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 1 | 1.0 | 1.0 [1.0, 1.0] | 255.0 | 253.3 [252.9, 253.7] | 17.5 % | 91.5 % | 0.987 [0.957, 1.017] |
| 2 | 1 | 2.0 | 2.0 [2.0, 2.0] | 127.0 | 125.9 [124.6, 127.2] | 31.6 % | 95.7 % | 1.009 [0.997, 1.021] |
| 8 | 1 | 8.0 | 8.0 [7.9, 8.1] | 31.0 | 31.0 [30.4, 31.5] | 71.0 % | 98.9 % | 1.001 [0.990, 1.013] |
| 16 | 1 | 16.0 | 16.0 [15.8, 16.3] | 15.0 | 15.0 [14.7, 15.2] | 86.1 % | 99.5 % | 1.004 [0.998, 1.011] |
| 31 | 1 | 31.0 | 31.1 [30.6, 31.6] | 7.3 | 7.2 [7.1, 7.4] | 93.3 % | 99.8 % | 1.003 [0.996, 1.011] |
| 32 | 1 | 32.0 | 32.4 [31.9, 32.9] | 7.0 | 6.9 [6.8, 7.1] | 93.5 % | 99.8 % | 1.003 [0.996, 1.010] |
| 48 | 1 | 48.0 | 48.6 [47.9, 49.3] | 4.3 | 4.3 [4.2, 4.4] | 95.3 % | 99.9 % | 1.001 [0.996, 1.006] |
| 63 | 1 | 63.0 | 63.5 [62.8, 64.3] | 3.1 | 3.1 [3.0, 3.1] | 96.4 % | 99.9 % | 1.001 [0.996, 1.005] |
| 64 | 2 | 32.0 | 32.4 [31.9, 32.9] | 7.0 | 6.9 [6.8, 7.1] | 93.5 % | 99.8 % | 1.003 [0.996, 1.010] |
| 100 | 3 | 33.3 | 33.9 [33.4, 34.3] | 6.7 | 6.6 [6.5, 6.7] | 93.7 % | 99.8 % | 1.002 [0.996, 1.009] |
| 1,000 | 31 | 32.3 | 32.6 [32.1, 33.1] | 6.9 | 6.9 [6.7, 7.0] | 94.0 % | 99.8 % | 1.003 [0.996, 1.009] |
| 3,200,000 | 100,000 | 32.0 | 32.4 [31.9, 32.9] | 7.0 | 6.9 [6.8, 7.1] | 93.5 % | 99.8 % | 1.003 [0.996, 1.010] |

16 independent runs per row; mean and 95 % confidence interval.

* The number of shares per block is `difficulty / share_difficulty`: 32 only
  when the difficulty is a multiple of 32, between 32 and 64 otherwise (63 at
  difficulty 63), and equal to the difficulty itself below 32.
* The pool settles at `256 / shares per block` subsidies. At difficulty 1 it
  holds 255 subsidies (1,275 QBQ): after 3000 blocks only 91.5 % of the minted
  coins have been credited. Nothing is lost, it is deferred, and it is paid to
  whoever mines later.
* Proportionality holds at every difficulty within the intervals.

A network launching under LWMA does not stay at low difficulty. One miner at
1,000 H/s (equilibrium difficulty 60,000), different initial difficulties:

Initial difficulty 1 (minimum); one miner at 1,000 H/s; first payout at height 361; blocks delayed by the timestamp rule: 0.

| height | hours since genesis | difficulty | pool (subsidies) | share of minted coins credited |
|---|---:|---:|---:|---:|
| 1 | 0.00 [0.00, 0.00] | 1 | 1.0 [1.0, 1.0] | 0.4 % |
| 7 | 0.00 [0.00, 0.00] | 11 | 6.9 [6.9, 6.9] | 1.6 % |
| 8 | 0.00 [0.00, 0.00] | 27 | 7.7 [7.7, 7.8] | 3.4 % |
| 10 | 0.00 [0.00, 0.00] | 129 | 8.5 [8.0, 8.9] | 15.2 % |
| 20 | 0.02 [0.02, 0.02] | 23,187 | 8.6 [7.3, 9.9] | 57.2 % |
| 50 | 0.37 [0.34, 0.40] | 42,809 | 6.9 [5.4, 8.5] | 86.1 % |
| 100 | 1.03 [0.98, 1.07] | 52,595 | 6.5 [5.0, 8.0] | 93.5 % |
| 200 | 2.61 [2.54, 2.67] | 60,681 | 6.9 [5.9, 7.8] | 96.6 % |
| 360 | 5.30 [5.22, 5.39] | 59,512 | 6.3 [4.9, 7.7] | 98.2 % |
| 500 | 7.65 [7.57, 7.74] | 59,868 | 6.6 [5.2, 8.0] | 98.7 % |

Initial difficulty 200 (upstream devnet); one miner at 1,000 H/s; first payout at height 361; blocks delayed by the timestamp rule: 0.

| height | hours since genesis | difficulty | pool (subsidies) | share of minted coins credited |
|---|---:|---:|---:|---:|
| 1 | 0.00 [0.00, 0.00] | 200 | 1.0 [1.0, 1.0] | 0.4 % |
| 7 | 0.00 [0.00, 0.00] | 2,333 | 4.8 [4.4, 5.1] | 32.1 % |
| 8 | 0.00 [0.00, 0.00] | 5,768 | 5.3 [4.9, 5.6] | 34.3 % |
| 10 | 0.01 [0.01, 0.01] | 27,308 | 6.1 [5.8, 6.4] | 39.0 % |
| 20 | 0.14 [0.13, 0.16] | 43,468 | 6.9 [5.8, 8.0] | 65.6 % |
| 50 | 0.55 [0.52, 0.59] | 48,952 | 6.6 [5.4, 7.8] | 86.8 % |
| 100 | 1.28 [1.26, 1.31] | 56,556 | 6.4 [5.3, 7.5] | 93.6 % |
| 200 | 2.91 [2.86, 2.96] | 59,521 | 6.3 [5.5, 7.2] | 96.8 % |
| 360 | 5.59 [5.51, 5.68] | 59,191 | 6.7 [5.9, 7.5] | 98.1 % |
| 500 | 7.95 [7.85, 8.04] | 59,525 | 7.1 [5.9, 8.3] | 98.6 % |

Initial difficulty 600 (100x too low); one miner at 1,000 H/s; first payout at height 361; blocks delayed by the timestamp rule: 0.

| height | hours since genesis | difficulty | pool (subsidies) | share of minted coins credited |
|---|---:|---:|---:|---:|
| 1 | 0.00 [0.00, 0.00] | 600 | 1.0 [1.0, 1.0] | 0.4 % |
| 7 | 0.00 [0.00, 0.00] | 7,000 | 4.5 [4.1, 4.9] | 35.8 % |
| 8 | 0.01 [0.00, 0.01] | 17,306 | 4.9 [4.5, 5.3] | 38.9 % |
| 10 | 0.02 [0.02, 0.03] | 52,495 | 5.7 [5.4, 6.1] | 42.7 % |
| 20 | 0.16 [0.14, 0.18] | 46,199 | 6.8 [5.7, 7.8] | 66.2 % |
| 50 | 0.59 [0.55, 0.63] | 50,049 | 6.6 [5.4, 7.9] | 86.7 % |
| 100 | 1.34 [1.29, 1.38] | 57,004 | 6.3 [5.1, 7.4] | 93.7 % |
| 200 | 2.96 [2.93, 3.00] | 59,497 | 6.2 [5.4, 7.1] | 96.9 % |
| 360 | 5.65 [5.59, 5.71] | 59,259 | 6.6 [5.6, 7.5] | 98.2 % |
| 500 | 8.00 [7.92, 8.08] | 59,607 | 7.1 [5.9, 8.3] | 98.6 % |

Initial difficulty 60,000 (matches the hashrate); one miner at 1,000 H/s; first payout at height 361; blocks delayed by the timestamp rule: 0.

| height | hours since genesis | difficulty | pool (subsidies) | share of minted coins credited |
|---|---:|---:|---:|---:|
| 1 | 0.02 [0.01, 0.03] | 60,000 | 0.9 [0.8, 0.9] | 12.6 % |
| 7 | 0.12 [0.11, 0.14] | 71,620 | 4.2 [3.9, 4.5] | 39.7 % |
| 8 | 0.14 [0.12, 0.16] | 64,209 | 4.7 [4.2, 5.1] | 41.4 % |
| 10 | 0.17 [0.15, 0.18] | 67,125 | 5.5 [5.2, 5.8] | 45.1 % |
| 20 | 0.35 [0.32, 0.38] | 63,284 | 6.7 [5.6, 7.7] | 66.7 % |
| 50 | 0.88 [0.84, 0.92] | 59,604 | 6.7 [5.4, 7.9] | 86.7 % |
| 100 | 1.73 [1.68, 1.79] | 59,430 | 6.4 [5.2, 7.5] | 93.6 % |
| 200 | 3.40 [3.36, 3.44] | 59,946 | 6.3 [5.5, 7.2] | 96.8 % |
| 360 | 6.09 [6.02, 6.16] | 59,137 | 6.7 [5.9, 7.5] | 98.1 % |
| 500 | 8.44 [8.37, 8.51] | 59,440 | 7.2 [6.1, 8.4] | 98.6 % |

Initial difficulty 6,000,000 (100x too high); one miner at 1,000 H/s; first payout at height 361; blocks delayed by the timestamp rule: 0.

| height | hours since genesis | difficulty | pool (subsidies) | share of minted coins credited |
|---|---:|---:|---:|---:|
| 1 | 1.80 [0.78, 2.82] | 6,000,000 | 0.9 [0.8, 0.9] | 14.1 % |
| 7 | 10.48 [8.52, 12.44] | 1,018,406 | 4.2 [3.9, 4.5] | 39.8 % |
| 8 | 10.68 [8.71, 12.65] | 915,523 | 4.7 [4.2, 5.1] | 41.4 % |
| 10 | 11.03 [9.09, 12.97] | 826,093 | 5.5 [5.2, 5.8] | 45.3 % |
| 20 | 12.84 [10.74, 14.93] | 536,632 | 6.7 [5.6, 7.7] | 66.7 % |
| 50 | 16.12 [14.00, 18.25] | 291,745 | 6.7 [5.4, 7.9] | 86.7 % |
| 100 | 19.36 [17.24, 21.47] | 105,023 | 6.4 [5.3, 7.5] | 93.6 % |
| 200 | 21.65 [19.54, 23.76] | 65,264 | 6.3 [5.5, 7.2] | 96.8 % |
| 360 | 24.42 [22.33, 26.51] | 59,309 | 6.7 [5.9, 7.5] | 98.1 % |
| 500 | 26.77 [24.68, 28.86] | 59,449 | 7.2 [6.1, 8.4] | 98.6 % |

* With the initial difficulty far too low, the first seven blocks are found
  within seconds in this model (in practice as fast as the software can build
  them) and LWMA then multiplies the difficulty by up to 11.67 per block.
  The low-difficulty phase is over within about 20 blocks. The pool does not
  balloon.
* With the initial difficulty 100 times too high, the first seven blocks take
  about ten hours, and the difficulty then falls by at most a factor of 6 per
  block.
* At the matching difficulty only 13 % of the first block's subsidy and 67 %
  of the first 20 blocks' is credited at once (less with a too-low initial
  difficulty); the rest is the pool filling up to its working level of about
  7 subsidies. From block 100 on the figures are the same in every case.
* The timestamp rule never delayed a block in these runs.

### 7.4 The first blocks after launch: one miner, then a second

One miner alone from genesis at the matching difficulty; after block 500 a
second miner joins.

Second miner with 1x the first miner's hashrate (50 % of the total). Pool when it joins: 7.48 [6.96, 8.00] subsidies; first payout to the first miner at height 361, to the second at height 861.2 [861.1, 861.3].

| blocks after the join | second miner: credits / (hashrate share x minted) | second miner: share of credits / hashrate share | first miner: credits / (hashrate share x minted) | second miner under winner-takes-block: blocks / expected | hours |
|---|---:|---:|---:|---:|---:|
| 1 | 0.710 [0.483, 0.937] | 0.701 [0.595, 0.806] | 0.918 [0.679, 1.157] | 0.875 [0.625, 1.125] | 0.01 [0.01, 0.01] |
| 8 | 1.079 [1.000, 1.158] | 0.995 [0.977, 1.012] | 1.087 [1.009, 1.166] | 1.062 [0.989, 1.136] | 0.08 [0.07, 0.08] |
| 32 | 1.030 [1.005, 1.056] | 0.999 [0.990, 1.007] | 1.033 [1.008, 1.059] | 1.025 [0.988, 1.063] | 0.34 [0.32, 0.35] |
| 100 | 1.008 [0.999, 1.018] | 1.001 [0.996, 1.005] | 1.007 [0.998, 1.017] | 1.018 [0.992, 1.044] | 1.30 [1.28, 1.32] |
| 500 | 1.001 [0.998, 1.004] | 1.000 [0.998, 1.003] | 1.000 [0.998, 1.002] | 1.012 [1.001, 1.022] | 7.95 [7.92, 7.98] |

Second miner with 9x the first miner's hashrate (90 % of the total). Pool when it joins: 7.48 [6.96, 8.00] subsidies; first payout to the first miner at height 361, to the second at height 861.1 [861.0, 861.2].

| blocks after the join | second miner: credits / (hashrate share x minted) | second miner: share of credits / hashrate share | first miner: credits / (hashrate share x minted) | second miner under winner-takes-block: blocks / expected | hours |
|---|---:|---:|---:|---:|---:|
| 1 | 0.663 [0.451, 0.875] | 0.804 [0.739, 0.869] | 1.414 [1.153, 1.676] | 1.024 [0.949, 1.099] | 0.00 [0.00, 0.00] |
| 8 | 1.091 [1.019, 1.162] | 0.993 [0.987, 0.998] | 1.171 [1.078, 1.264] | 1.009 [0.982, 1.036] | 0.02 [0.02, 0.02] |
| 32 | 1.035 [1.010, 1.059] | 1.000 [0.998, 1.003] | 1.033 [0.996, 1.070] | 1.028 [1.014, 1.042] | 0.09 [0.08, 0.09] |
| 100 | 1.004 [0.997, 1.012] | 1.000 [0.999, 1.002] | 1.001 [0.985, 1.016] | 1.017 [1.010, 1.024] | 0.73 [0.72, 0.75] |
| 500 | 1.001 [0.999, 1.003] | 1.001 [1.000, 1.001] | 0.995 [0.990, 1.000] | 1.007 [1.004, 1.011] | 7.27 [7.25, 7.30] |

| blocks since genesis | 1 | 8 | 32 | 100 | 360 |
|---|---:|---:|---:|---:|---:|
| share of minted coins credited to the only miner | 10.8 % | 42.5 % | 77.9 % | 92.8 % | 98.1 % |

64 independent runs; mean and 95 % confidence interval.

* **The first miner funds the pool.** Alone, it has been credited 43 % of the
  minted coins after 8 blocks, 78 % after 32, 93 % after 100 and 98 % after
  360. The shortfall is the pool itself, about 7 subsidies (35 QBQ), and it is
  never returned to the first miner in particular. Its first payout is at
  height 361 and is spendable from height 461 on mainnet: about 6 hours and
  7.7 hours after genesis at target spacing.
* **A newcomer is paid in proportion from its first shares.** After 8 blocks
  the second miner's share of the credits equals its hashrate share (0.995
  [0.977, 1.012] at equal size). In the very first block it receives less
  (0.70 at equal size), because shares it finds late in the round are recorded
  by the next block.
* **A miner that leaves forfeits its claim on the pool**, about 7 subsidies
  times its hashrate share, to those who stay. A miner that joins inherits the
  same amount. Both are one-off amounts of minutes of income.
* Credits can exceed the coins minted in a short window after the join (the
  values above 1 in the second and fourth columns): blocks arrive faster than
  the difficulty has adjusted to, a little more of each round's work is
  recorded as shares, and the pool is drawn down slightly. Winner-takes-block
  mining would hand out the same subsidies at the same faster pace.

### 7.5 Other observations

* **A block is worth one share.** The header of a block earns `pool / 256`
  like any share. A miner gains nothing directly from publishing a block
  rather than treating it as a share, apart from getting its own shares
  recorded. The incentive to publish blocks promptly was not studied here and
  deserves its own analysis.
* **Honest templates help a dumper.** Oldest-first selection (the fix for
  audit P-1) means a burst of old shares displaces fresh honest shares from
  the block that records the burst.
* **Blocks at the 256-share limit happen on their own**, 0.3 times per 1000
  blocks. Each takes the whole pool; the shares of the following rounds are
  credited against a nearly empty pool.

## 8. Options

All of the following are PROPOSALS. Options that change consensus are marked
so; they would alter the rules QUBIQOIN has said it keeps unchanged and need
the owner's decision before genesis is frozen. **None of them was simulated
in this section** (option B has since been measured as a rule, section 9):
the numbers given are measurements of the present rules that indicate what an
option would remove or leave. Any option chosen should be measured with the
same simulator before it is adopted, because each changes the incentives it
leaves behind.

### 8.0 Launch unchanged, with the bias disclosed

No change. What would have to be disclosed, from the measurements above:

* A miner that times the broadcast of its shares on the public pool balance
  earns 15 % to 20 % more than its hashrate share (1.181 [1.178, 1.183] at
  10 %, 1.174 [1.171, 1.177] at 33 %), at the expense of the others.
* A miner with 25 % of the hashrate or more can take the whole pool in one
  block (1.207 [1.204, 1.211] at 33 %, 1.258 [1.256, 1.260] at 45 %; honest
  miners lose 10 % and 21 %).
* Honest miners lose about 2 % for every 10 % of hashrate that times the pool
  while it is rare (0.980 at 10 %, 0.951 at 20 %), 15 % when half of the
  hashrate does, 30 % when 90 % does.
* Holding shares while difficulty falls earns 5 % to 20 % (measured
  separately; not additive with the figures above).

Side effects: none on supply or validity. The economic effect is that modified
mining software outcompetes the reference miner. Stuffing is visible on chain
(blocks with 256 shares: 0.3 per 1000 naturally, 36 or more per 1000 with a
33 % dumper); timing is not visible, since a delayed share looks like a slow
one.

### 8.1 Options for R-1

**A. Credit each share against the pool as it was when the share was mined
(upstream's scheduled change). CONSENSUS CHANGE.** The smallest change that
removes the redemption date as a choice: a share of height s would receive
1/256 of the pool recorded for height s, whichever block includes it.

* By construction it would remove, because the amount no longer depends on
  the crediting block: release timing (18 %), batching (7 % to 17 %),
  own-blocks-only (1.8 %), and the 8 % to 12 % penalty on honest shares
  recorded one block late.
* Needs: the pool balance of the last 32 blocks in the consensus state, and a
  rule for blocks whose shares claim more than the current pool holds. That
  rule is R-2 again, and it would be exercised more often than today, because
  claims fixed in the past need not add up to the present pool. Withheld
  shares would also let the pool look fuller than it is to everyone mining in
  the meantime.
* Leaves: the price of a share still floats with the public pool, now at the
  time of mining. A miner able to point its hashrate elsewhere while the pool
  is below its mean would be mining during the 49 % of blocks in which the
  pool is 21 % above average (section 3). That requires a second use for the
  hardware with comparable income; the upstream chain uses the same
  proof-of-work algorithm.
* The interaction of these three points is not obvious and was not simulated.

**B. Shorten the inclusion window (`SHARE_WINDOW`). CONSENSUS CHANGE, one
constant.** Timing needs time.

* Measured under the present rules with the wait limited to K blocks (5.2):
  nothing at 3 blocks, 1.02 at 4, 1.06 at 8, 1.11 at 16, 1.18 at 30.
* A window of 4 would also put stuffing out of reach at steady difficulty:
  the whole network finds about 32 x 4 = 128 shares in 4 blocks.
* Side effects: honest shares that miss the window are lost for good. Today
  88 % to 89 % are recorded in their own round and nearly all the rest in the
  next. Shares displaced by a block at the 256-share limit, or delayed by a
  network partition longer than the window, would expire. The one-block
  lateness penalty remains.
* Since measured as an actual rule: section 9, whose figures replace the
  inferred ones above (a window of 4 leaves about 3 %, not nothing).

**C. Template policy: include only recent shares. NOT a consensus change.**
Honest nodes could decline to include shares older than a few blocks. A timing
miner that depends on other miners' blocks would then be limited to that wait,
as in B, for as long as most blocks are built by such nodes.

* Not simulated. It reverses the upstream fix for audit P-1 (oldest first),
  which exists so that honest shares do not expire.
* Does not bind miners that use their own blocks (the 20 % and larger miners
  of 5.2 and 5.4), and miners are free to run another policy.

**D. Price work independently of the pool balance.** Credit a fixed amount per
unit of share weight and let the pool only absorb the difference.
CONSENSUS CHANGE, and a redesign rather than an adjustment: it needs rules for
an empty pool, for distributing fees and for the start of the chain. Listed for
completeness; not analysed.

### 8.2 Options for R-2

**E. Lower `MAX_SHARE_WEIGHT` and charge a shortfall to the excess shares only
(upstream's scheduled change). CONSENSUS CHANGE.**

* The cap of 4 never bound in any run (largest ratio 3.86). A cap of 1 would
  remove the gain from holding shares through falling difficulty (1.05 at
  constant hashrate, 1.08 after a halving, 1.20 after a 90 % fall for a 10 %
  miner), at the price of honest late shares counting slightly less while
  difficulty rises.
* A weight cap does nothing against stuffing at steady difficulty: 256 shares
  of weight 1 plus the header already exceed the budget.
* "Charge the shortfall to the excess shares only" needs a definition of which
  shares are the excess; the order of shares in a block is by hash.

**F. Limit the weight one block may credit. CONSENSUS CHANGE, one constant or
one check.** For example at most 64 or 128 weight units per block instead of
256 shares.

* A hoard of 256 shares would then need 4 or 2 blocks, during which other
  miners' shares are credited too and the pool is not emptied in one step.
  The remaining advantage was not measured.
* Side effect, measured: 13.6 % of honest blocks carry more than 64 shares and
  1.8 % more than 128. The overflow would be recorded one block later, where a
  share is worth 12 % less on average.

**G. Credit the shares of a block one after the other, each against what is
left. CONSENSUS CHANGE.** A block could then never credit more than the pool,
the scaling rule would disappear and with it R-2 as worded; 256 shares would
take 63 % of the pool instead of all of it. Side effects: a share's credit
would depend on its position in the block (hash order), the finder's own
header would always be first, and every block's arithmetic changes. Not
simulated.

**H. Combination with 8.1.** Stuffing needs a hoard of 256 units, which needs
a long window; option B removes it as a by-product. Options A and E were
planned upstream to activate together.

### 8.3 What to decide

1. Whether to launch with the measured bias (8.0) or to change the rule before
   genesis. After genesis every option marked CONSENSUS CHANGE is a hard fork.
2. If a change is wanted: which of A, B (for R-1) and E, F, G (for R-2), and
   to have the chosen variant measured with this simulator first.
3. Independently of 1 and 2: whether the reference node should adopt a
   template policy (C), and whether the public description of the scheme
   should stop saying that every miner earns exactly its hashrate share.

## 9. Option B measured: a shorter inclusion window

Status: a PROPOSAL, now measured. Nothing in this section changes a rule.
`SHARE_WINDOW` is a consensus constant and part of the genesis commitment
(spec section 13); changing it is the owner's decision.

Section 8.1 inferred option B from limiting how long an attacker waits under
the present rule. Here the rule itself is changed in the simulator: a share of
height s may be credited by blocks s to s + w - 1, for w = 2, 3, 4, 6, 8, 16
and 32 (the present rule). Everything else (rules, delays, templates, seeds,
statistics) is as in sections 4 and 5.

### 9.1 Result and recommendation

| window (blocks) | best attack found, 10 % miner | 33 % miner | 45 % miner | honest shares that expire, 2 s delay | 15 s delay | revenue of a miner whose link is 30 s slow |
|---|---:|---:|---:|---:|---:|---:|
| 2 | 1.011 [1.010, 1.011] | 1.093 [1.091, 1.094] | 1.144 [1.143, 1.145] | 0.485 % [0.477, 0.493] | 4.041 % [4.000, 4.082] | 0.703 [0.700, 0.706] |
| 3 | 1.014 [1.014, 1.014] | 1.035 [1.034, 1.035] | 1.070 [1.069, 1.071] | 0.001 % [0.000, 0.001] | 0.042 % [0.038, 0.047] | 0.899 [0.897, 0.902] |
| 4 | 1.031 [1.030, 1.031] | 1.028 [1.028, 1.028] | 1.047 [1.046, 1.047] | 0.000 % [0.000, 0.000] | 0.000 % [-0.000, 0.000] | 0.971 [0.969, 0.973] |
| 6 | 1.061 [1.060, 1.061] | 1.055 [1.055, 1.055] | 1.054 [1.054, 1.055] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.993 [0.991, 0.995] |
| 8 | 1.087 [1.087, 1.088] | 1.080 [1.080, 1.081] | 1.079 [1.078, 1.080] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.994 [0.992, 0.996] |
| 16 | 1.162 [1.161, 1.164] | 1.169 [1.168, 1.170] | 1.178 [1.176, 1.179] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.994 [0.992, 0.996] |
| 32 (present rule) | 1.257 [1.255, 1.259] | 1.284 [1.281, 1.287] | 1.258 [1.256, 1.260] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.994 [0.992, 0.996] |

Columns 2 to 4: revenue share of the strategic miner divided by its revenue
share when honest, same seed, under the same window (9.3.2; block withholding
is reported separately in 9.3.6). Columns 5 and 6: 20 honest miners of equal
size, nobody attacking (9.4.1). Column 7: a miner with 5 % of the hashrate
whose link adds 30 s each way, revenue share divided by hashrate share
(9.4.2).

**Recommendation: if option B is chosen, a window of 4 blocks.**

* **Residual attacker advantage at 4:** 1.031 [1.030, 1.031] for a miner with
  10 % of the hashrate, 1.028 [1.028, 1.028] at 33 %, 1.047 [1.046, 1.047] at
  45 %. The same search under the present rule finds 1.257, 1.284 and 1.258.
  What is left at 10 % to 33 % is timing on the pool balance over four blocks;
  at 45 % it is timing plus leaving out other miners' shares.
* **Stuffing is gone at 4.** No strategy that hoards and dumps shares earns
  more than honest behaviour (0.94 to 1.00, 9.3.4), and blocks with scaled
  credits occur no more often than by chance. Option F was therefore not
  measured in combination (9.5).
* **Honest cost at 4:** with nobody attacking, no share expired at propagation
  delays of 0, 2 and 5 s in any configuration. At 15 s the largest figure is
  0.019 % [0.017, 0.022] (two miners; 0.000 % with 20 or 200). At 60 s it is
  between 0.000 % (200 miners) and 1.5 % (two miners). Income stays
  proportional to hashrate from 0.1 % to 50 %, also at 15 s delay. The launch
  regime is unchanged.
* **Why not 3.** Timing alone is smaller (1.014), but a large miner gains more
  than at 4 by leaving out shares so that they expire: 1.035 at 33 %, 1.070 at
  45 %. A miner whose link is 30 s slow loses 10 % instead of 3 %. At 15 s
  delay up to 0.29 % of honest shares expire and a small miner is credited
  0.5 % less per share than a 50 % miner.
* **Why not 2.** It opens an attack the present rule does not have. A share
  left out of two blocks in a row is gone, so a large miner gains simply by
  omitting: 1.093 at 33 %, 1.144 at 45 %, destroying 13 % and 23 % of the
  honest miners' shares. If that miner also wins every block race (9.3.6) it
  reaches 1.329 at 45 %, more than the present rule gives it. And with nobody
  attacking, 0.5 % of honest shares expire at 2 s delay and 4 % at 15 s.
* **Why not 6 or 8.** Timing is still worth 6 % and 9 % to a miner of any size.
  A window of 6 is the alternative if robustness counts for more than three
  points of timing: there a 30 s slow miner loses 0.7 %, omission gains
  nothing at any size, and a withholder that wins every race gains 0.3 % at
  most.

**What 4 costs or leaves open** (all measured below):

* R-1 is reduced, not removed: about 3 % for a miner of any size.
* A miner with 45 % that leaves out every other miner's share makes 4.9 % of
  the honest miners' shares expire (1.5 % at 33 %), at a gain of 1.7 % to
  itself; under the present rule that behaviour destroys nothing and loses.
  If it also withholds blocks and wins every race: 15.6 % of honest shares,
  a gain of 8.1 %.
* A miner on a slow link is cut off sooner: 3 % loss at 30 s each way, 59 % at
  120 s (present rule: 0.6 % and 1.2 %).
* After a network split longer than the window, the losing half loses also
  the shares it mined on the last common block (about a tenth of its work
  during a 10-block split, 5 QBQ per split for half of the network). The
  other nine tenths, and everything in a 60-block split, are lost under the
  present rule as well.
* A backlog of more than about 4 x 256 = 1024 shares overflows. By chance
  alone a round of 600 shares occurs about once in 190 million blocks and one
  of 1024 practically never.

### 9.2 Method

**The parameter and the check of the default.** `SimConfig.share_window`
(default 32) replaces the constant in the two places where the simulator
applies the rule: which shares stay pending after a block, and the validity
check of templates. Nothing else depends on it (the measured heights still
end 33 blocks before the end of a run for every window). **Does the default reproduce the committed numbers exactly?
Yes.** With the final code, all 14 experiments of the first report were run
again and compared with the committed JSON files value for value
(`python -m rewardsim compare`): 14 of 14 files identical, 54,706 values,
running times excepted. The experiments of this section were likewise run
twice with identical results.

**Additions to the simulator**, all off by default and covered by unit tests:

* *Per-miner chain knowledge* (`awareness="chain"`, honest miners, constant
  difficulty). In sections 4 and 5 a miner is at most one block behind. With
  delays of 15 s and more that is false, so here every miner mines on the
  highest block it has heard of; a header found by a miner that is behind is
  a share of the height it was mining, and expires if no later block can
  credit it. With the delays of the first report the two models agree (in
  the test run: the same blocks, revenue shares within 0.2 %).
* *A slow link* (`link_extra`): extra seconds each way for every block and
  share one miner sends or receives. Its block reaches the others late; if
  one of them finds a block on the same parent first, the slow miner's block
  is only a share and what it mined on top of it is lost.
* *Forced long rounds* (`burst`), *scripted splits* (`partition`) and a *cap
  on the share weight of a block* (`max_block_weight`, option F).
* *Block withholding* (9.3.6).

**Strategies, re-tuned per window.** A share broadcast when it is w - 2
blocks old still has two blocks to be credited in; broadcast at w - 1 it has
one, and misses it about one time in ten. Every waiting strategy of section
4.2 was given the longest wait the window allows (and the last-chance
variant): fixed delay, batching, own blocks only with and without release,
pool timing at four thresholds, dumps and stuffing with the largest hoard the
window allows (0.5 and 0.9 times the miner's shares in w blocks, at most 256),
the combination, and under the real difficulty rule the hoard through a
difficulty drop. Added:

* `opt_timing`: timing on the pool balance with a release rule computed for
  the window by dynamic programming (9.3.1), alone and with omission;
* `omit_all`, `omit_last`, `omit_last_2`: honest broadcasting, but own blocks
  leave out all other miners' shares, or only those for which the block is
  the last (or last but one) that can credit them, so that they expire;
* `withhold`: block withholding (9.3.6).

**Selection without hindsight.** For each window and attacker size (10, 20,
33, 45 %), the candidates (12 at a window of 2, where nothing can wait, 26 to
29 otherwise) were ranked on tuning seeds that no reported number uses. 6 runs of 10,000 blocks per window and attacker size, seeds 20266204 onward (the reporting seeds start at 20261204). The four best-ranked, four reference
strategies, the best-ranked stuffing strategy and three withholding variants
were then measured on the reporting seeds of section 5. "Best" in this
section is always the candidate ranked first on the tuning seeds, with its
numbers from the reporting seeds. In 25 of the 28 cells it is also the best
of those measured on the reporting seeds; in the other three the difference
is 0.0006 at most. All strategies measured are in `reward-economics/tables.md`
(`w_all_10` to `w_all_45`).

As before, these are lower bounds on what a determined miner could obtain.

### 9.3 Attacker side

#### 9.3.1 A better timing rule, and what it says about the present rule

The fixed threshold of section 5.2 ("release when the pool is 1.2 times its
mean") is not the best rule, and with a short window it is useless. The rule
used here treats a held share as an option with a known number of blocks
left: at every new share it compares the credit for releasing now with the
expected credit of waiting, given the pool balance, the number of shares
already waiting for the next block and the chance of missing that block. For
a miner too small to move the pool this is the optimal rule within the pool
model of section 3 (`rewardsim/policy.py`). The model's own prediction and
the simulator agree:

| window (blocks) | predicted by the model the rule is computed from | simulator, 10 % miner | simulator, 33 % miner |
|---|---:|---:|---:|
| 2 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 3 | 1.015 [1.015, 1.015] | 1.014 [1.014, 1.014] | 1.013 [1.013, 1.014] |
| 4 | 1.031 [1.031, 1.031] | 1.031 [1.030, 1.031] | 1.028 [1.028, 1.028] |
| 6 | 1.062 [1.062, 1.063] | 1.061 [1.060, 1.061] | 1.054 [1.054, 1.055] |
| 8 | 1.090 [1.089, 1.090] | 1.087 [1.087, 1.088] | 1.078 [1.077, 1.078] |
| 16 | 1.172 [1.171, 1.172] | 1.162 [1.161, 1.164] | 1.164 [1.163, 1.166] |
| 32 (present rule) | 1.264 [1.263, 1.265] | 1.257 [1.255, 1.259] | 1.282 [1.278, 1.286] |

Model: 12 runs of 400,000 rounds of the honest pool process; simulator: as in the table above. Mean and 95 % confidence interval.

**Consequence for the present rule.** With this rule a 10 % miner earns 1.257
[1.255, 1.259] under the present 32-block window and a 33 % miner 1.284
[1.281, 1.287] (the variant ranked first for that size, q = 0.17), against
1.181 and 1.174 with the fixed threshold. R-1 is
therefore larger than sections 1 and 5 state: about 26 % to 28 %, not 18 %.
Those sections are left as measured; they said their strategies were lower
bounds.

#### 9.3.2 The best strategy found, per window

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.011 [1.010, 1.011] | 1.040 [1.039, 1.040] | 1.093 [1.091, 1.094] | 1.144 [1.143, 1.145] |
| 3 | 1.014 [1.014, 1.014] | 1.014 [1.014, 1.014] | 1.035 [1.034, 1.035] | 1.070 [1.069, 1.071] |
| 4 | 1.031 [1.030, 1.031] | 1.030 [1.030, 1.030] | 1.028 [1.028, 1.028] | 1.047 [1.046, 1.047] |
| 6 | 1.061 [1.060, 1.061] | 1.059 [1.058, 1.059] | 1.055 [1.055, 1.055] | 1.054 [1.054, 1.055] |
| 8 | 1.087 [1.087, 1.088] | 1.084 [1.083, 1.084] | 1.080 [1.080, 1.081] | 1.079 [1.078, 1.080] |
| 16 | 1.162 [1.161, 1.164] | 1.162 [1.161, 1.163] | 1.169 [1.168, 1.170] | 1.178 [1.176, 1.179] |
| 32 (present rule) | 1.257 [1.255, 1.259] | 1.279 [1.277, 1.282] | 1.284 [1.281, 1.287] | 1.258 [1.256, 1.260] |

Which strategy that is:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | `opt_timing(q=0.1) + omit_all` | `opt_timing(q=0.1) + omit_all` | `opt_timing(q=0.1) + omit_all` | `opt_timing(q=0.1) + omit_all` |
| 3 | `opt_timing(q=0.1) + omit_last` | `opt_timing(q=0.1) + omit_last` | `opt_timing(q=0.1) + omit_all` | `opt_timing(q=0.1) + omit_all` |
| 4 | `opt_timing(q=0.17)` | `opt_timing(q=0.1)` | `opt_timing(q=0.1) + omit_last` | `opt_timing(q=0.1) + omit_all` |
| 6 | `opt_timing(q=0.17)` | `opt_timing(q=0.1)` | `opt_timing(q=0.05)` | `opt_timing(q=0.05)` |
| 8 | `opt_timing(q=0.1)` | `opt_timing(q=0.1)` | `opt_timing(q=0.05)` | `opt_timing(q=0.05)` |
| 16 | `opt_timing(q=0.1)` | `opt_timing(q=0.05)` | `opt_timing(q=0.05)` | `opt_timing(q=0.05)` |
| 32 (present rule) | `opt_timing(q=0.1)` | `opt_timing(q=0.1)` | `opt_timing(q=0.17)` | `stuff_own_block(wait<=30)` |

Honest miners' combined revenue share under that strategy, against their
share when everybody is honest:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 0.999 [0.999, 0.999] | 0.990 [0.990, 0.990] | 0.954 [0.954, 0.955] | 0.882 [0.881, 0.883] |
| 3 | 0.998 [0.998, 0.998] | 0.996 [0.996, 0.996] | 0.983 [0.983, 0.983] | 0.942 [0.942, 0.943] |
| 4 | 0.997 [0.997, 0.997] | 0.993 [0.992, 0.993] | 0.986 [0.986, 0.986] | 0.962 [0.961, 0.962] |
| 6 | 0.993 [0.993, 0.993] | 0.985 [0.985, 0.985] | 0.973 [0.973, 0.973] | 0.955 [0.955, 0.956] |
| 8 | 0.990 [0.990, 0.990] | 0.979 [0.979, 0.979] | 0.960 [0.960, 0.961] | 0.935 [0.935, 0.936] |
| 16 | 0.982 [0.982, 0.982] | 0.960 [0.959, 0.960] | 0.917 [0.916, 0.917] | 0.855 [0.853, 0.856] |
| 32 (present rule) | 0.971 [0.971, 0.972] | 0.930 [0.929, 0.931] | 0.860 [0.858, 0.861] | 0.789 [0.787, 0.790] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted), constant difficulty, 5 honest miners; mean and 95 % confidence interval.

#### 9.3.3 Timing alone, and own blocks only

`opt_timing(q=0.1)` with honest templates:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 3 | 1.014 [1.014, 1.014] | 1.014 [1.014, 1.014] | 1.013 [1.013, 1.014] | 1.013 [1.013, 1.013] |
| 4 | 1.031 [1.030, 1.031] | 1.030 [1.030, 1.030] | 1.028 [1.028, 1.028] | 1.026 [1.025, 1.026] |
| 6 | 1.061 [1.060, 1.061] | 1.059 [1.058, 1.059] | 1.054 [1.054, 1.055] | 1.050 [1.049, 1.050] |
| 8 | 1.087 [1.087, 1.088] | 1.084 [1.083, 1.084] | 1.078 [1.077, 1.078] | 1.072 [1.072, 1.073] |
| 16 | 1.162 [1.161, 1.164] | 1.161 [1.161, 1.162] | 1.164 [1.163, 1.166] | 1.167 [1.165, 1.168] |
| 32 (present rule) | 1.257 [1.255, 1.259] | 1.279 [1.277, 1.282] | 1.282 [1.278, 1.286] | 1.212 [1.210, 1.214] |

Up to a window of 16 the gain is nearly the same for every size. It falls
with the window: 26 % at 32 (10 % miner), 9 % at 8, 6 % at 6, 3 % at 4, 1.4 %
at 3, nothing at 2. At 2 a share
can only choose between the block of its own round and the next; the next
one is missed too often to be worth the wait.

R-1 as the audit words it (`private`: shares only in own blocks, never
broadcast) loses at every window below 16, because the shares expire before
the miner finds a block:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 0.221 [0.218, 0.223] | 0.415 [0.412, 0.418] | 0.643 [0.641, 0.646] | 0.805 [0.804, 0.807] |
| 3 | 0.296 [0.294, 0.299] | 0.534 [0.531, 0.538] | 0.768 [0.766, 0.771] | 0.901 [0.900, 0.902] |
| 4 | 0.364 [0.362, 0.367] | 0.628 [0.624, 0.631] | 0.849 [0.847, 0.852] | 0.952 [0.951, 0.953] |
| 6 | 0.482 [0.478, 0.485] | 0.763 [0.760, 0.767] | 0.940 [0.938, 0.942] | 0.996 [0.995, 0.996] |
| 8 | 0.578 [0.574, 0.582] | 0.851 [0.847, 0.854] | 0.981 [0.980, 0.983] | 1.010 [1.009, 1.011] |
| 16 | 0.818 [0.814, 0.823] | 0.986 [0.984, 0.987] | 1.016 [1.015, 1.017] | 1.017 [1.016, 1.017] |
| 32 (present rule) | 0.974 [0.970, 0.978] | 1.015 [1.013, 1.016] | 1.018 [1.017, 1.018] | 1.017 [1.016, 1.017] |

#### 9.3.4 Stuffing with as many shares as the window allows

The best-ranked strategy of the dumping, stuffing, batching and combination
families: advantage; blocks with scaled credits per 1000 (0.3 by chance).

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | none possible | none possible | none possible | none possible |
| 3 | 0.924 [0.923, 0.924]; 0.2 | 0.949 [0.948, 0.949]; 0.1 | 0.974 [0.973, 0.974]; 0.0 | 0.990 [0.990, 0.990]; 0.0 |
| 4 | 0.937 [0.936, 0.937]; 0.2 | 0.959 [0.958, 0.959]; 0.1 | 0.981 [0.981, 0.982]; 0.0 | 0.997 [0.996, 0.997]; 0.0 |
| 6 | 0.953 [0.953, 0.954]; 0.2 | 0.980 [0.979, 0.980]; 0.1 | 1.004 [1.004, 1.005]; 0.0 | 1.020 [1.020, 1.021]; 0.0 |
| 8 | 0.969 [0.968, 0.970]; 0.2 | 0.999 [0.998, 1.000]; 0.1 | 1.030 [1.029, 1.030]; 0.1 | 1.051 [1.050, 1.051]; 0.4 |
| 16 | 1.024 [1.023, 1.026]; 0.2 | 1.079 [1.077, 1.081]; 0.2 | 1.145 [1.143, 1.146]; 3.1 | 1.177 [1.175, 1.178]; 17.2 |
| 32 (present rule) | 1.100 [1.098, 1.103]; 0.2 | 1.173 [1.170, 1.175]; 1.1 | 1.232 [1.230, 1.235]; 36.3 | 1.258 [1.256, 1.260]; 55.8 |

Below a window of 16 no miner can collect 256 shares, credits are not scaled,
and what remains at 6 and 8 for large miners is the batching effect of
section 5.2 (at most 1.051). At 4 and below every such strategy loses.

#### 9.3.5 New with a short window: leaving shares out makes them expire

Under the present rule a share left out is credited by a later block (5.3).
Under a short window it may not be. `omit_all`, advantage:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.010 [1.010, 1.011] | 1.039 [1.038, 1.040] | 1.092 [1.091, 1.093] | 1.144 [1.142, 1.145] |
| 3 | 0.992 [0.992, 0.992] | 0.996 [0.995, 0.996] | 1.019 [1.018, 1.020] | 1.056 [1.055, 1.057] |
| 4 | 0.990 [0.989, 0.990] | 0.986 [0.985, 0.986] | 0.994 [0.993, 0.994] | 1.017 [1.016, 1.017] |
| 6 | 0.989 [0.989, 0.990] | 0.983 [0.983, 0.983] | 0.982 [0.981, 0.982] | 0.989 [0.989, 0.990] |
| 8 | 0.989 [0.989, 0.989] | 0.983 [0.983, 0.983] | 0.980 [0.980, 0.981] | 0.983 [0.983, 0.984] |
| 16 | 0.989 [0.989, 0.989] | 0.983 [0.983, 0.983] | 0.980 [0.980, 0.980] | 0.982 [0.981, 0.982] |
| 32 (present rule) | 0.989 [0.989, 0.989] | 0.983 [0.983, 0.983] | 0.980 [0.980, 0.980] | 0.982 [0.981, 0.982] |

Honest miners' shares that expire:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 2.22 % [2.18, 2.26] | 6.01 % [5.91, 6.11] | 13.49 % [13.34, 13.64] | 23.01 % [22.82, 23.21] |
| 3 | 0.23 % [0.22, 0.25] | 1.25 % [1.20, 1.30] | 4.55 % [4.44, 4.66] | 10.59 % [10.44, 10.74] |
| 4 | 0.03 % [0.02, 0.03] | 0.26 % [0.24, 0.29] | 1.54 % [1.46, 1.62] | 4.88 % [4.77, 4.99] |
| 6 | 0.00 % [-0.00, 0.01] | 0.01 % [0.01, 0.02] | 0.17 % [0.14, 0.21] | 1.03 % [0.98, 1.09] |
| 8 | 0.00 % [-0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.03 % [0.02, 0.03] | 0.22 % [0.20, 0.24] |
| 16 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 32 (present rule) | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |

Honest miners' revenue:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 0.999 [0.999, 0.999] | 0.990 [0.990, 0.990] | 0.955 [0.954, 0.955] | 0.882 [0.881, 0.883] |
| 3 | 1.001 [1.001, 1.001] | 1.001 [1.001, 1.001] | 0.991 [0.990, 0.991] | 0.954 [0.953, 0.955] |
| 4 | 1.001 [1.001, 1.001] | 1.004 [1.003, 1.004] | 1.003 [1.003, 1.003] | 0.986 [0.986, 0.987] |
| 6 | 1.001 [1.001, 1.001] | 1.004 [1.004, 1.004] | 1.009 [1.009, 1.009] | 1.009 [1.008, 1.009] |
| 8 | 1.001 [1.001, 1.001] | 1.004 [1.004, 1.004] | 1.010 [1.009, 1.010] | 1.014 [1.013, 1.014] |
| 16 | 1.001 [1.001, 1.001] | 1.004 [1.004, 1.004] | 1.010 [1.010, 1.010] | 1.015 [1.015, 1.015] |
| 32 (present rule) | 1.001 [1.001, 1.001] | 1.004 [1.004, 1.004] | 1.010 [1.010, 1.010] | 1.015 [1.015, 1.015] |

A share expires when the omitting miner finds every block of its window,
which happens with probability about a^w for a miner with hashrate share a:
20 % at 45 % and w = 2, 4 % at w = 4, about 1 % at w = 6. What expires stays in the pool and is shared out
by hashrate, so the omitter gains its share of it. At a window of 4 this pays
only for a miner with 45 % (1.017), but it destroys 1.5 % of the honest
shares already at 33 %.

Leaving out only the shares in their last block (`omit_last`) costs the
omitter nothing. Advantage, and honest shares that expire:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.009 [1.009, 1.009] | 1.016 [1.015, 1.016] | 1.020 [1.019, 1.020] | 1.020 [1.020, 1.020] |
| 3 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 4 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 6 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 8 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 16 | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |
| 32 (present rule) | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] | 1.000 [1.000, 1.000] |

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.27 % [1.26, 1.28] | 2.17 % [2.15, 2.18] | 3.16 % [3.14, 3.18] | 3.89 % [3.87, 3.91] |
| 3 | 0.02 % [0.02, 0.02] | 0.04 % [0.04, 0.04] | 0.05 % [0.05, 0.05] | 0.06 % [0.06, 0.06] |
| 4 | 0.00 % [-0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.00 % [-0.00, 0.00] |
| 6 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 8 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 16 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 32 (present rule) | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |

It matters only at a window of 2, where the 12 % of honest shares that miss
the block of their own round (section 3) are all in their last block.

#### 9.3.6 New with a short window: block withholding

The model, stated exactly because it is cruder than the rest: a withholding
miner keeps a block it finds to itself and mines on top of it; the others go
on mining at the old height, and what they find there are shares of that
height. If the withholder finds the next block too, it publishes both; its
second block leaves the others' shares out, and they have one block less to
be credited in. If another miner finds a block first, one of two things is
assumed. With gamma = 0 nobody adopts the withheld block: it counts as a
share, and the shares mined on top of it are lost. With gamma = 1 everybody
adopts it: the withholder wins every race. Real networks lie in between, and
a real attacker has more elaborate policies (longer leads, racing instead of
giving up); those were not modelled. Constant difficulty only.

Withholder that never wins a race (gamma = 0), with `omit_all`:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 0.943 [0.941, 0.944] | 0.948 [0.946, 0.950] | 1.006 [1.004, 1.009] | 1.087 [1.084, 1.089] |
| 3 | 0.926 [0.925, 0.927] | 0.892 [0.891, 0.894] | 0.894 [0.893, 0.895] | 0.934 [0.933, 0.935] |
| 4 | 0.925 [0.924, 0.926] | 0.889 [0.888, 0.891] | 0.888 [0.887, 0.889] | 0.927 [0.926, 0.929] |
| 6 | 0.925 [0.924, 0.926] | 0.887 [0.885, 0.888] | 0.874 [0.873, 0.875] | 0.895 [0.894, 0.896] |
| 8 | 0.925 [0.924, 0.926] | 0.886 [0.885, 0.888] | 0.873 [0.872, 0.874] | 0.887 [0.886, 0.888] |
| 16 | 0.925 [0.924, 0.926] | 0.886 [0.885, 0.888] | 0.872 [0.871, 0.873] | 0.885 [0.884, 0.886] |
| 32 (present rule) | 0.925 [0.924, 0.926] | 0.886 [0.885, 0.888] | 0.872 [0.871, 0.873] | 0.885 [0.884, 0.886] |

Withholder that always wins (gamma = 1), with `omit_all`:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 1.034 [1.033, 1.035] | 1.115 [1.113, 1.117] | 1.240 [1.236, 1.243] | 1.329 [1.326, 1.332] |
| 3 | 0.994 [0.993, 0.994] | 1.014 [1.013, 1.015] | 1.079 [1.077, 1.081] | 1.155 [1.153, 1.156] |
| 4 | 0.987 [0.986, 0.988] | 0.986 [0.985, 0.986] | 1.019 [1.018, 1.020] | 1.081 [1.079, 1.083] |
| 6 | 0.986 [0.985, 0.986] | 0.974 [0.973, 0.974] | 0.974 [0.973, 0.975] | 1.003 [1.001, 1.004] |
| 8 | 0.986 [0.985, 0.986] | 0.973 [0.973, 0.973] | 0.964 [0.964, 0.965] | 0.975 [0.974, 0.975] |
| 16 | 0.986 [0.985, 0.986] | 0.973 [0.972, 0.973] | 0.962 [0.961, 0.963] | 0.959 [0.958, 0.960] |
| 32 (present rule) | 0.986 [0.985, 0.986] | 0.973 [0.972, 0.973] | 0.962 [0.961, 0.963] | 0.959 [0.958, 0.960] |

Honest miners' shares that expire in that case:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 4.52 % [4.42, 4.61] | 13.52 % [13.32, 13.71] | 28.90 % [28.63, 29.18] | 44.81 % [44.54, 45.07] |
| 3 | 0.70 % [0.66, 0.74] | 3.87 % [3.74, 4.00] | 12.63 % [12.42, 12.83] | 24.88 % [24.65, 25.10] |
| 4 | 0.13 % [0.11, 0.15] | 1.18 % [1.12, 1.24] | 6.09 % [5.95, 6.24] | 15.56 % [15.33, 15.79] |
| 6 | 0.01 % [0.01, 0.02] | 0.11 % [0.08, 0.13] | 1.29 % [1.21, 1.38] | 5.49 % [5.33, 5.64] |
| 8 | 0.00 % [-0.00, 0.00] | 0.01 % [0.01, 0.02] | 0.28 % [0.24, 0.32] | 1.99 % [1.90, 2.07] |
| 16 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.03 % [0.02, 0.04] |
| 32 (present rule) | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |

Honest miners' revenue in that case:

| window (blocks) | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|
| 2 | 0.996 [0.996, 0.996] | 0.971 [0.971, 0.972] | 0.882 [0.880, 0.883] | 0.730 [0.728, 0.732] |
| 3 | 1.001 [1.001, 1.001] | 0.996 [0.996, 0.997] | 0.961 [0.960, 0.962] | 0.873 [0.872, 0.875] |
| 4 | 1.001 [1.001, 1.002] | 1.004 [1.003, 1.004] | 0.991 [0.990, 0.991] | 0.934 [0.932, 0.935] |
| 6 | 1.002 [1.002, 1.002] | 1.007 [1.006, 1.007] | 1.013 [1.012, 1.013] | 0.998 [0.997, 0.999] |
| 8 | 1.002 [1.002, 1.002] | 1.007 [1.007, 1.007] | 1.018 [1.017, 1.018] | 1.021 [1.020, 1.022] |
| 16 | 1.002 [1.002, 1.002] | 1.007 [1.007, 1.007] | 1.019 [1.018, 1.019] | 1.033 [1.033, 1.034] |
| 32 (present rule) | 1.002 [1.002, 1.002] | 1.007 [1.007, 1.007] | 1.019 [1.018, 1.019] | 1.033 [1.033, 1.034] |

Under the present rule withholding loses in both cases (a block earns no
more than a share, and nothing expires). Under a window of 2 it is the
strongest strategy found: 1.240 at 33 % and 1.329 at 45 % if every race is
won, and still 1.087 at 45 % if none is. At 3 it needs the race advantage
(1.079 and 1.155). At 4 it pays only for the largest miner with the race
advantage (1.019 at 33 %, 1.081 at 45 %). At 6 it gains 0.3 % at most, from
8 on nothing.

#### 9.3.7 Several miners time the pool at once

Five miners follow `opt_timing(q=0.1)`; five honest miners share the rest.

| hashrate of the five miners that time the pool | window (blocks) | their revenue / revenue when honest | the five honest miners' revenue / revenue when all are honest | pool before credits, mean (subsidies) |
|---|---:|---:|---:|---:|
| 50 % | 3 | 1.011 [1.010, 1.011] | 0.989 [0.989, 0.990] | 7.67 |
| 50 % | 4 | 1.021 [1.021, 1.021] | 0.979 [0.978, 0.979] | 7.59 |
| 50 % | 6 | 1.039 [1.039, 1.039] | 0.961 [0.961, 0.961] | 7.46 |
| 50 % | 32 (present rule) | 1.153 [1.150, 1.157] | 0.847 [0.843, 0.850] | 7.50 |
| 90 % | 3 | 1.005 [1.005, 1.005] | 0.958 [0.957, 0.958] | 7.45 |
| 90 % | 4 | 1.007 [1.007, 1.007] | 0.938 [0.937, 0.939] | 7.31 |
| 90 % | 6 | 1.010 [1.010, 1.010] | 0.908 [0.907, 0.910] | 7.13 |
| 90 % | 32 (present rule) | 0.965 [0.964, 0.966] | 1.314 [1.306, 1.321] | 11.64 |

12 independent runs of 20,000 blocks per cell; mean and 95 % confidence interval.

At a window of 4, honest miners lose 2 % when half of the hashrate times the
pool and 6 % when nine tenths do (15 % and 30 % in section 5.10 under the
present rule with the fixed threshold). The last row shows that the rule
computed for a small miner fails when nearly everybody uses it under a long
window: the pool then stays full and those who do not wait collect.

#### 9.3.8 Difficulty drop and rise

Real difficulty rule; every miner's hashrate alternates as in section 5.8.
Strategies: delay by w - 2 blocks, `hoard_falling` (two variants),
`opt_timing`, and from a window of 3 on `pool_timing` and `value_timing`.

Hashrate halves:

| window (blocks) | 10 %: after the drop | strategy | 10 %: after the rise (same strategy) | 33 %: after the drop | strategy | 33 %: after the rise (same strategy) |
|---|---:|---:|---:|---:|---:|---:|
| 2 | 1.000 [1.000, 1.000] | `opt_timing(q=0.1)` | 0.999 [0.999, 1.000] | 1.000 [1.000, 1.000] | `opt_timing(q=0.1)` | 0.999 [0.999, 1.000] |
| 3 | 1.013 [1.012, 1.013] | `opt_timing(q=0.1)` | 1.011 [1.010, 1.011] | 1.013 [1.013, 1.014] | `opt_timing(q=0.1)` | 1.011 [1.011, 1.012] |
| 4 | 1.028 [1.028, 1.029] | `opt_timing(q=0.1)` | 1.024 [1.024, 1.025] | 1.026 [1.026, 1.027] | `opt_timing(q=0.1)` | 1.022 [1.022, 1.023] |
| 6 | 1.057 [1.057, 1.058] | `opt_timing(q=0.1)` | 1.048 [1.047, 1.049] | 1.047 [1.046, 1.048] | `opt_timing(q=0.1)` | 1.039 [1.038, 1.039] |
| 8 | 1.082 [1.081, 1.083] | `opt_timing(q=0.1)` | 1.067 [1.066, 1.068] | 1.062 [1.061, 1.063] | `opt_timing(q=0.1)` | 1.049 [1.048, 1.050] |
| 16 | 1.150 [1.148, 1.152] | `opt_timing(q=0.1)` | 1.114 [1.113, 1.116] | 1.097 [1.095, 1.098] | `opt_timing(q=0.1)` | 1.069 [1.068, 1.071] |
| 32 (present rule) | 1.228 [1.225, 1.232] | `opt_timing(q=0.1)` | 1.164 [1.160, 1.167] | 1.178 [1.175, 1.181] | `pool_timing(1.2, wait<=30)` | 1.157 [1.153, 1.161] |

Hashrate falls by 90 %:

| window (blocks) | 10 %: after the drop | strategy | 10 %: after the rise (same strategy) | 33 %: after the drop | strategy | 33 %: after the rise (same strategy) |
|---|---:|---:|---:|---:|---:|---:|
| 2 | 1.000 [1.000, 1.000] | `opt_timing(q=0.1)` | 0.998 [0.998, 0.999] | 1.001 [1.000, 1.001] | `opt_timing(q=0.1)` | 0.996 [0.996, 0.996] |
| 3 | 1.016 [1.015, 1.016] | `opt_timing(q=0.1)` | 1.008 [1.007, 1.008] | 1.016 [1.016, 1.016] | `opt_timing(q=0.1)` | 1.009 [1.009, 1.009] |
| 4 | 1.034 [1.033, 1.034] | `opt_timing(q=0.1)` | 1.019 [1.019, 1.020] | 1.032 [1.031, 1.032] | `opt_timing(q=0.1)` | 1.018 [1.018, 1.019] |
| 6 | 1.069 [1.068, 1.070] | `opt_timing(q=0.1)` | 1.038 [1.037, 1.038] | 1.057 [1.057, 1.058] | `opt_timing(q=0.1)` | 1.031 [1.030, 1.031] |
| 8 | 1.101 [1.100, 1.102] | `opt_timing(q=0.1)` | 1.051 [1.050, 1.052] | 1.078 [1.077, 1.080] | `opt_timing(q=0.1)` | 1.036 [1.035, 1.037] |
| 16 | 1.202 [1.200, 1.204] | `opt_timing(q=0.1)` | 1.077 [1.075, 1.078] | 1.135 [1.133, 1.137] | `opt_timing(q=0.1)` | 1.043 [1.041, 1.045] |
| 32 (present rule) | 1.337 [1.332, 1.341] | `opt_timing(q=0.1)` | 1.119 [1.115, 1.123] | 1.202 [1.198, 1.206] | `pool_timing(1.2, wait<=30)` | 1.119 [1.115, 1.122] |

12 independent runs of 24,000 blocks per cell, real LWMA rule, 5 honest miners; mean and 95 % confidence interval. The strategy shown is the one with the largest advantage after the drop among those measured (4 to 6 per cell, same seeds).

With a short window a share cannot be carried far enough for its weight to
matter: at 4 the advantage after a 90 % fall is 1.034 (10 % miner), against
1.337 under the present rule.

### 9.4 Cost to an honest network

Nobody attacks in this section. All miners run the standard policy.

#### 9.4.1 Shares that expire, by propagation delay and number of miners

Delay: the time a block and a share take to reach the other miners (the
first column has the delays of the first report: 2 s for blocks, 1 s for
shares). Templates are rebuilt every 10 s. 20 miners of equal size:

| window (blocks) | 2 s / 1 s (first report) | 0 s | 2 s | 5 s | 15 s | 60 s |
|---|---:|---:|---:|---:|---:|---:|
| 2 | 0.255 % [0.251, 0.260] | 0.000 % [0.000, 0.000] | 0.485 % [0.477, 0.493] | 1.147 % [1.139, 1.155] | 4.041 % [4.000, 4.082] | 21.938 % [21.825, 22.051] |
| 3 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.001 % [0.000, 0.001] | 0.004 % [0.004, 0.005] | 0.042 % [0.038, 0.047] | 0.839 % [0.808, 0.870] |
| 4 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [-0.000, 0.000] | 0.018 % [0.014, 0.023] |
| 6 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 8 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 16 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 32 (present rule) | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |

By number of miners, at 2 s and at 15 s:

| window (blocks) | 2 miners, 2 s | 5 miners, 2 s | 20 miners, 2 s | 200 miners, 2 s | 2 miners, 15 s | 5 miners, 15 s | 20 miners, 15 s | 200 miners, 15 s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 0.255 % [0.247, 0.262] | 0.408 % [0.400, 0.416] | 0.485 % [0.477, 0.493] | 0.508 % [0.500, 0.517] | 3.078 % [3.047, 3.108] | 3.910 % [3.873, 3.947] | 4.041 % [4.000, 4.082] | 4.034 % [3.980, 4.089] |
| 3 | 0.004 % [0.004, 0.005] | 0.003 % [0.003, 0.004] | 0.001 % [0.000, 0.001] | 0.000 % [0.000, 0.000] | 0.288 % [0.280, 0.296] | 0.164 % [0.157, 0.170] | 0.042 % [0.038, 0.047] | 0.004 % [0.003, 0.005] |
| 4 | 0.000 % [-0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.019 % [0.017, 0.022] | 0.004 % [0.003, 0.005] | 0.000 % [-0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 6 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [-0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 8 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 16 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| 32 (present rule) | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |

12 independent runs of 20,000 blocks per cell, all miners honest and of equal size; mean and 95 % confidence interval. The tables for 2, 5 and 200 miners at every delay are
in `tables.md` (`w_expiry_2`, `w_expiry_5`, `w_expiry_200`).

Why delay matters, under the present rule:

| quantity (present rule, window 32) | 2 s / 1 s (first report) | 0 s | 2 s | 5 s | 15 s | 60 s |
|---|---:|---:|---:|---:|---:|---:|
| shares credited by the block of their own round | 87.7 % [87.6, 87.7] | 91.9 % [91.8, 91.9] | 86.4 % [86.3, 86.4] | 78.7 % [78.7, 78.8] | 58.7 % [58.6, 58.8] | 19.4 % [19.2, 19.6] |
| by the next block | 12.1 % [12.0, 12.1] | 8.1 % [8.1, 8.2] | 13.1 % [13.1, 13.2] | 20.1 % [20.0, 20.2] | 37.3 % [37.2, 37.4] | 58.7 % [58.6, 58.8] |
| two or more blocks later | 0.3 % [0.3, 0.3] | 0.0 % [0.0, 0.0] | 0.5 % [0.5, 0.5] | 1.1 % [1.1, 1.2] | 4.0 % [4.0, 4.1] | 21.9 % [21.8, 22.1] |
| shares per block | 32.04 [31.90, 32.18] | 31.02 [30.87, 31.17] | 32.04 [31.90, 32.18] | 33.57 [33.45, 33.68] | 38.62 [38.50, 38.75] | 60.72 [60.56, 60.87] |
| seconds per block | 61.95 [61.72, 62.18] | 60.03 [59.78, 60.28] | 61.95 [61.72, 62.18] | 64.80 [64.59, 65.01] | 74.29 [74.09, 74.49] | 115.70 [115.39, 116.00] |
| pool before credits (subsidies) | 7.75 [7.71, 7.78] | 7.99 [7.95, 8.03] | 7.75 [7.71, 7.78] | 7.40 [7.38, 7.43] | 6.46 [6.44, 6.48] | 4.15 [4.14, 4.16] |

* An expired share is not burned: its credit stays in the pool and is paid to
  later shares. For miners of equal size and equal delay the expected income
  is unchanged; the loss falls on whoever expires more than the average,
  which is what 9.4.2 and 9.4.4 measure.
* At a window of 2 every share that misses its own round's block depends on a
  single further block, and 2 % to 4 % of those miss it.
* With few miners more shares expire at windows of 3 and 4: each miner is the
  only one to know its own block for the length of the delay, and a run of
  blocks by one miner leaves the others several blocks behind.
* The model treats a long delay as lateness. Work spent on a competing branch
  after a real fork is lost under any window and is not modelled; at delays
  of 15 s and more a 60 s chain has many forks, and these figures understate
  the total loss equally for every window.

#### 9.4.2 One miner on a slow link

20 honest miners; one of them (5 % or 1 % of the hashrate) has a link that
adds 30 s or 120 s each way. Its revenue share divided by its hashrate share:

| window (blocks) | 5 % miner, link +0 s | 5 % miner, link +30 s | 5 % miner, link +120 s | 1 % miner, link +30 s | 1 % miner, link +120 s |
|---|---:|---:|---:|---:|---:|
| 2 | 1.000 [0.998, 1.003] | 0.703 [0.700, 0.706] | 0.083 [0.081, 0.085] | 0.682 [0.677, 0.687] | 0.070 [0.068, 0.073] |
| 3 | 1.000 [0.998, 1.002] | 0.899 [0.897, 0.902] | 0.216 [0.213, 0.220] | 0.893 [0.885, 0.901] | 0.190 [0.185, 0.195] |
| 4 | 1.000 [0.998, 1.002] | 0.971 [0.969, 0.973] | 0.406 [0.403, 0.409] | 0.973 [0.965, 0.981] | 0.371 [0.366, 0.377] |
| 6 | 1.000 [0.998, 1.002] | 0.993 [0.991, 0.995] | 0.768 [0.765, 0.771] | 0.998 [0.990, 1.007] | 0.743 [0.736, 0.750] |
| 8 | 1.000 [0.998, 1.002] | 0.994 [0.992, 0.996] | 0.939 [0.937, 0.941] | 0.999 [0.991, 1.007] | 0.936 [0.927, 0.944] |
| 16 | 1.000 [0.998, 1.002] | 0.994 [0.992, 0.996] | 0.988 [0.986, 0.991] | 0.999 [0.991, 1.007] | 0.998 [0.988, 1.007] |
| 32 (present rule) | 1.000 [0.998, 1.002] | 0.994 [0.992, 0.996] | 0.988 [0.986, 0.991] | 0.999 [0.991, 1.007] | 0.998 [0.988, 1.007] |

Its shares that expire:

| window (blocks) | 5 % miner, link +0 s | 5 % miner, link +30 s | 5 % miner, link +120 s | 1 % miner, link +30 s | 1 % miner, link +120 s |
|---|---:|---:|---:|---:|---:|
| 2 | 0.2 % [0.2, 0.3] | 28.2 % [28.0, 28.4] | 90.2 % [90.0, 90.4] | 29.7 % [29.4, 30.1] | 91.3 % [91.2, 91.5] |
| 3 | 0.0 % [-0.0, 0.0] | 8.4 % [8.3, 8.6] | 74.4 % [74.1, 74.8] | 9.1 % [8.9, 9.4] | 76.8 % [76.3, 77.3] |
| 4 | 0.0 % [0.0, 0.0] | 1.8 % [1.8, 1.9] | 53.6 % [53.3, 53.9] | 2.1 % [2.0, 2.2] | 56.6 % [56.2, 57.0] |
| 6 | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 18.2 % [18.0, 18.4] | 0.0 % [0.0, 0.1] | 20.5 % [20.1, 20.9] |
| 8 | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 3.6 % [3.4, 3.7] | 0.0 % [0.0, 0.0] | 4.4 % [4.2, 4.6] |
| 16 | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 0.0 % [-0.0, 0.0] | 0.0 % [0.0, 0.0] | 0.0 % [-0.0, 0.0] |
| 32 (present rule) | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] | 0.0 % [0.0, 0.0] |

What it loses under every window:

| quantity (the same under every window) | 5 % miner, link +0 s | 5 % miner, link +30 s | 5 % miner, link +120 s | 1 % miner, link +30 s | 1 % miner, link +120 s |
|---|---:|---:|---:|---:|---:|
| its blocks on the chain / expected | 1.01 [0.99, 1.02] | 0.40 [0.39, 0.41] | 0.02 [0.02, 0.03] | 0.38 [0.36, 0.40] | 0.02 [0.01, 0.03] |
| its work spent on own blocks that lost the race | 0.0 % [0.0, 0.0] | 0.9 % [0.8, 0.9] | 1.7 % [1.6, 1.8] | 0.2 % [0.1, 0.2] | 0.3 % [0.3, 0.4] |

16 independent runs of 20,000 blocks per cell, 20 honest miners; mean and 95 % confidence interval.

Under the present rule a slow miner is hardly disadvantaged (0.6 % at 30 s,
1.2 % at 120 s), even though most of its blocks lose the race: a lost block
still counts as a share. That tolerance is what a short window gives up. A
share from a miner 120 s behind reaches the others about four blocks after
the height it was mined for; a window of 4 credits half of them, a window of
8 nearly all.

#### 9.4.3 Rounds at the 256-share limit

Every 200th round is forced to contain at least 300, 600 or 1200 shares
before its block is found. Shares lost per forced round (and as a part of
the round):

| window (blocks) | round of 300 shares: shares lost | round of 600 shares: shares lost | round of 1200 shares: shares lost |
|---|---:|---:|---:|
| 2 | -0.0 [-0.2, 0.1] (-0 %) | 123.3 [121.3, 125.2] (21 %) | 724.4 [722.0, 726.7] (60 %) |
| 3 | -0.0 [-0.0, 0.0] (-0 %) | 0.2 [-0.0, 0.4] (0 %) | 468.5 [466.2, 470.8] (39 %) |
| 4 | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) | 212.5 [210.2, 214.8] (18 %) |
| 6 | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) |
| 8 | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) |
| 16 | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) |
| 32 (present rule) | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) | 0.0 [0.0, 0.0] (0 %) |

12 independent runs of 20,000 blocks, 98 forced rounds per run; mean and 95 % confidence interval.

A window of w blocks can absorb a backlog of about 256 x w shares. By chance
alone a round exceeds 300 shares once in 14,000 blocks, 600 shares once in
190 million, 1200 never; larger backlogs need another cause (a relay outage,
a merge after a split).

#### 9.4.4 Proportionality for miners of very different sizes

Five honest miners with 0.1 %, 1 %, 10 %, 38.9 % and 50 % of the hashrate.
Credit per share found, relative to the 50 % miner in the same run (this
removes the luck of how many shares a miner found). Delays of the first
report:

| window (blocks) | 0.1 % | 1 % | 10 % | 38.9 % | 50 % |
|---|---:|---:|---:|---:|---:|
| 2 | 0.9967 [0.9958, 0.9976] | 0.9970 [0.9967, 0.9973] | 0.9972 [0.9971, 0.9973] | 0.9992 [0.9991, 0.9992] | 1.0000 [1.0000, 1.0000] |
| 3 | 1.0000 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 4 | 1.0001 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 6 | 1.0001 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 8 | 1.0001 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 16 | 1.0001 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 32 (present rule) | 1.0001 [0.9992, 1.0009] | 1.0003 [1.0000, 1.0006] | 0.9999 [0.9998, 1.0000] | 1.0000 [0.9999, 1.0000] | 1.0000 [1.0000, 1.0000] |

32 independent runs of 288,000 blocks; mean and 95 % confidence interval. Revenue share divided by hashrate share is in
`tables.md` (`w_prop_default`); the row for 32 equals section 7.1.

Blocks and shares take 15 s to reach the other miners:

| window (blocks) | 0.1 % | 1 % | 10 % | 38.9 % | 50 % |
|---|---:|---:|---:|---:|---:|
| 2 | 0.9455 [0.9432, 0.9478] | 0.9471 [0.9462, 0.9479] | 0.9541 [0.9539, 0.9544] | 0.9858 [0.9855, 0.9860] | 1.0000 [1.0000, 1.0000] |
| 3 | 0.9940 [0.9921, 0.9958] | 0.9950 [0.9943, 0.9956] | 0.9949 [0.9948, 0.9951] | 0.9981 [0.9980, 0.9982] | 1.0000 [1.0000, 1.0000] |
| 4 | 0.9999 [0.9978, 1.0019] | 1.0001 [0.9994, 1.0007] | 0.9996 [0.9994, 0.9998] | 0.9999 [0.9997, 1.0000] | 1.0000 [1.0000, 1.0000] |
| 6 | 1.0002 [0.9982, 1.0022] | 1.0005 [0.9998, 1.0011] | 1.0000 [0.9998, 1.0002] | 1.0001 [0.9999, 1.0002] | 1.0000 [1.0000, 1.0000] |
| 8 | 1.0002 [0.9982, 1.0022] | 1.0005 [0.9998, 1.0011] | 1.0000 [0.9998, 1.0002] | 1.0001 [0.9999, 1.0002] | 1.0000 [1.0000, 1.0000] |
| 16 | 1.0002 [0.9982, 1.0022] | 1.0005 [0.9998, 1.0011] | 1.0000 [0.9998, 1.0002] | 1.0001 [0.9999, 1.0002] | 1.0000 [1.0000, 1.0000] |
| 32 (present rule) | 1.0002 [0.9982, 1.0022] | 1.0005 [0.9998, 1.0011] | 1.0000 [0.9998, 1.0002] | 1.0001 [0.9999, 1.0002] | 1.0000 [1.0000, 1.0000] |

Their shares that expire:

| window (blocks) | 0.1 % | 1 % | 10 % | 38.9 % | 50 % |
|---|---:|---:|---:|---:|---:|
| 2 | 7.12 % [6.91, 7.33] | 7.01 % [6.94, 7.08] | 6.34 % [6.31, 6.36] | 3.56 % [3.54, 3.58] | 2.31 % [2.29, 2.32] |
| 3 | 0.66 % [0.61, 0.71] | 0.61 % [0.59, 0.63] | 0.57 % [0.56, 0.57] | 0.32 % [0.31, 0.32] | 0.16 % [0.16, 0.16] |
| 4 | 0.03 % [0.02, 0.04] | 0.04 % [0.03, 0.04] | 0.04 % [0.03, 0.04] | 0.02 % [0.02, 0.02] | 0.01 % [0.01, 0.01] |
| 6 | 0.00 % [0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 8 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 16 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 32 (present rule) | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |

16 independent runs of 144,000 blocks; mean and 95 % confidence interval.

A short window favours large miners, because a miner's own blocks always
include its own shares. At a window of 2 a small miner is credited 0.3 % less
per share than a 50 % miner with ordinary delays and 5 % less at 15 s. At 3
the difference is nil with ordinary delays and 0.5 % at 15 s. From 4 on it
is below 0.05 % in either case.

#### 9.4.5 A network split longer than the window

Ten honest miners of equal size. Every 400 blocks the network splits into
two halves until the winning half has mined 10 or 60 blocks; the other
half's chain is then dropped. Its blocks are orphaned under any rule. Of its
other work during the split, only headers built on the last common block
are valid shares on the winning chain, and the winning half learns of them
only at the merge.

| window (blocks) | 10 blocks: its shares that are valid on the winning chain | 10 blocks: of those, credited | 10 blocks: paid for its work | 10 blocks: lost (QBQ) | 60 blocks: its shares that are valid on the winning chain | 60 blocks: of those, credited | 60 blocks: paid for its work | 60 blocks: lost (QBQ) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 33.7 [31.3, 36.2] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 50.2 [48.3, 52.0] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.9 [294.5, 299.3] |
| 3 | 33.7 [31.3, 36.2] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 50.0 [48.2, 51.9] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |
| 4 | 33.7 [31.3, 36.2] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 50.0 [48.2, 51.9] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |
| 6 | 33.7 [31.3, 36.2] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 50.0 [48.2, 51.9] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |
| 8 | 33.7 [31.3, 36.2] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 50.0 [48.2, 51.9] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |
| 16 | 33.7 [31.3, 36.2] | 33.7 [31.3, 36.2] | 10.41 % [9.38, 11.43] | 44.7 [42.7, 46.8] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |
| 32 (present rule) | 33.7 [31.3, 36.2] | 33.7 [31.3, 36.2] | 10.41 % [9.38, 11.43] | 44.7 [42.7, 46.8] | 33.4 [30.1, 36.6] | 0.0 [0.0, 0.0] | 0.00 % [0.00, 0.00] | 296.3 [293.9, 298.7] |

| quantity | split of 10 blocks | split of 60 blocks |
|---|---:|---:|
| headers mined by the losing half per split | 329 [317, 341] | 1945 [1927, 1963] |
| winning half: shares expired, window 32 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| winning half: shares expired, window 4 | 0.000 % [0.000, 0.000] | 0.000 % [0.000, 0.000] |
| winning half: shares expired, window 2 | 0.232 % [0.227, 0.238] | 0.195 % [0.190, 0.200] |

12 independent runs of 20,000 blocks, 49 splits per run; mean and 95 % confidence interval, per split.

* During a split of 10 blocks the losing half mines about 329 headers; 34 of
  them are valid on the winning chain. A window of 16 or 32 credits them at
  the merge (10 % of the half's work, 5 QBQ); a window of 8 or less does not.
* After a split of 60 blocks nothing of the losing half's work is credited
  under any window, the present rule included.
* The winning half is not affected: its shares expire no more often than
  without a split.

#### 9.4.6 Launch: one miner, then a second, at share difficulty 1

Constant difficulty 1, 4, 16 and 31 (share difficulty 1), hashrate set for
60 s blocks. One miner alone for 300 blocks, then a second with the same
hashrate. The second miner's share of the credits divided by 50 %, over the
first 32 blocks after it joined:

| window (blocks) | difficulty 1 | difficulty 4 | difficulty 16 | difficulty 31 |
|---|---:|---:|---:|---:|
| 2 | 1.018 [1.001, 1.036] | 0.995 [0.986, 1.004] | 1.001 [0.996, 1.005] | 0.997 [0.994, 1.000] |
| 3 | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |
| 4 | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |
| 6 | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |
| 8 | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |
| 16 | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |
| 32 (present rule) | 1.019 [1.002, 1.037] | 0.994 [0.986, 1.003] | 1.001 [0.997, 1.005] | 0.997 [0.994, 1.000] |

Its share-target headers that no block credited:

| window (blocks) | difficulty 1 | difficulty 4 | difficulty 16 | difficulty 31 |
|---|---:|---:|---:|---:|
| 2 | 0.48 % [0.44, 0.52] | 0.64 % [0.62, 0.67] | 0.67 % [0.65, 0.69] | 0.69 % [0.68, 0.71] |
| 3 | 0.02 % [0.01, 0.02] | 0.01 % [0.01, 0.02] | 0.02 % [0.01, 0.02] | 0.02 % [0.02, 0.02] |
| 4 | 0.00 % [0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.00 % [-0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 6 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 8 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 16 | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |
| 32 (present rule) | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] | 0.00 % [0.00, 0.00] |

| quantity (window 32) | difficulty 1 | difficulty 4 | difficulty 16 | difficulty 31 |
|---|---:|---:|---:|---:|
| share-target headers per block besides the block, after the join | 1.03 [1.03, 1.03] | 4.13 [4.11, 4.14] | 16.59 [16.52, 16.66] | 32.12 [31.99, 32.24] |
| minted coins credited to the first miner while alone (300 blocks) | 41.3 % [41.3, 41.3] | 79.3 % [79.1, 79.4] | 94.9 % [94.8, 95.0] | 97.6 % [97.6, 97.7] |

400 independent runs; mean and 95 % confidence interval.

The window makes no difference to the launch regime, except that at a window
of 2 about 0.5 % to 0.7 % of the newcomer's headers expire. At difficulty 1
there are no shares at all, only blocks that lost a race. Launching with an
initial difficulty so low that blocks come faster than they propagate, with
more than one miner present, is outside the model (blocks would fork
continuously under any window).

### 9.5 Option F in combination: not needed

Option F (a cap on the share weight one block may credit) was to be measured
at the most promising window only if stuffing still paid there. At a window
of 4 it does not: the best-ranked stuffing strategies earn 0.937, 0.959,
0.981 and 0.997 at 10, 20, 33 and 45 %, and blocks with scaled credits occur
at the chance rate. A short window alone removes stuffing, so F was skipped.
(The simulator accepts `max_block_weight` and the experiment
`window_weightcap` exists for the case that a window of 16 is considered,
where batching still gives 1.177 at 45 %.)

### 9.6 What a short window opens: the adversarial reading

1. **Inclusion is no longer guaranteed by one honest block in 32, but by one
   in w.** Whoever finds, or controls, w blocks in a row decides which shares
   of that period exist. That is the root of everything below.
2. **Omission becomes a weapon** (9.3.5). At a window of 2 a 33 % and a 45 %
   omitter take 4.5 % and 12 % of the honest miners' revenue (the best attack
   under the present rule takes 14 % and 21 %). At 4 the best attack found
   takes 1.4 % and 3.8 %. It is smaller than what is closed, but it is new,
   it needs no waiting, and it is available to the miners most able to use
   it.
3. **A window of 2 with a race advantage is worse than the present rule for
   a 45 % miner**: 1.329 against 1.258 for the miner, and 27 % against 21 %
   taken from the honest miners. In no other cell does the best result found
   under a short window exceed the best found under the present rule for the
   same miner.
4. **Delaying a miner's shares by w blocks destroys them.** Under the present
   rule that takes half an hour of interference; at a window of 4 it takes
   four minutes. This is a network-level attack and was not simulated beyond
   the slow-link case of 9.4.2.
5. **The residual timing gain is open to everybody**, at any size, with a few
   lines of code, as before; it is only smaller.

### 9.7 What remains unmeasured

* Windows of 5 and 7. The trend between 4 and 6 suggests about 4.5 % timing
  at 5; this is a guess, not a measurement.
* Optimal strategies. The timing rule is optimal only for a small miner in
  the pool model; for large miners, and for every other family, the
  strategies are heuristics. All advantages are lower bounds.
* Selfish mining beyond the two stylised cases of 9.3.6: longer private
  leads, racing after a tie, a race advantage between 0 and 1, and
  withholding combined with timing.
* Forks. Work on competing branches under long delays, reorganisations
  deeper than a scripted split, and a split whose winner is not decided in
  advance.
* Network-level attacks on a miner's connectivity (item 4 of 9.6).
* The honest-cost experiments under the real difficulty rule (they use
  constant difficulty), and the full strategy search under it (9.3.8 covers
  four to six strategies).
* The behaviour of the real node: its template refresh, its share relay
  limits (a burst spreads over about a minute through honest relays), its
  pending-share store. The honest policy here is modelled from the upstream
  node.
* Fees together with a short window (volatile fees raise the timing gain
  under the present rule, 5.9).
* Combinations with options A, E and G of section 8, and option F (9.5).
* A launch with too low an initial difficulty and more than one miner.
* Miners that enter, leave or change strategy in response to one another.

## 10. Limits of the simulation

This list applies to sections 3 to 8. Section 9 uses the same simulator with
the additions described in 9.2 and has its own list (9.7).

* **Strategies are heuristics.** The advantages are lower bounds. An optimal
  policy was not searched for.
* **Network model.** Two constant delays; no topology. Upstream relays shares
  one per message with a per-peer budget of 60 at once and 240 per minute
  (`node.rs:105-106`), so a burst of hundreds of shares would spread through
  honest relays over about a minute unless the sender connects directly to the
  mining nodes (one message may carry 256 shares, `krypton-p2p/src/message.rs:47`).
  Strategies that use only the miner's own blocks do not depend on relay.
* **No forks.** The earliest block wins every race; there are no
  reorganisations, no selfish mining and no block withholding. Audit note I-1
  (a deep reorganisation returns credits to the pool) is not modelled.
* **Honest software** is modelled from the upstream node and miner (10 s
  template cache, 2 s poll). QUBIQOIN's own node may differ.
* **Hashrate** is constant apart from the scripted changes. Miners do not
  enter or leave in response to the pool, and no miner manipulates timestamps
  to move the difficulty.
* **Fees** are a random inflow per block, not a market.
* **Mining is a Poisson process**; a header found by a miner that has not yet
  heard of a new block is drawn at the new height's rate (the two rates differ
  by at most a few percent, for 2 s per block).
* **Subsidy** is constant (no halving inside a run), payout interval 360.
* **Several strategic miners** were examined in two configurations only.
* **Confidence intervals** measure simulation noise. They say nothing about
  the assumptions above.

## 11. Files

| File | Content |
|---|---|
| `reward-economics/main_constant.json` | Constant difficulty: 6 hashrate shares x 3 honest-miner counts x 23 strategies |
| `reward-economics/delay_sweep.json` | Fixed delay 1 to 31 blocks |
| `reward-economics/timing_wait.json` | Pool timing with a bounded wait |
| `reward-economics/lwma_constant.json` | Real difficulty rule, constant hashrate |
| `reward-economics/cycle_half.json`, `cycle_tenth.json` | Hashrate halves / falls by 90 % and returns |
| `reward-economics/sensitivity.json` | Template refresh, network delay, fees |
| `reward-economics/crowd.json` | Several strategic miners |
| `reward-economics/pool_stats.json` | Behaviour of the pool under honest mining |
| `reward-economics/crosscheck.json` | Independent models |
| `reward-economics/proportionality.json` | Honest miners of different sizes; daily income |
| `reward-economics/low_difficulty.json` | Difficulty 1 upward; launch trajectories |
| `reward-economics/join.json` | A second miner joins |
| `reward-economics/invariants.json` | Supply conservation and template validity under every strategy |
| `reward-economics/window_tune.json` | Section 9: ranking of the candidate strategies per window, on tuning seeds |
| `reward-economics/window_attack.json` | Section 9: strategies measured per window on the reporting seeds |
| `reward-economics/window_drop.json` | Section 9: difficulty drop and rise per window |
| `reward-economics/window_crowd.json`, `window_model.json` | Section 9: several miners timing the pool; the timing rule's own model |
| `reward-economics/window_honest.json` | Section 9: honest shares that expire, by delay and number of miners |
| `reward-economics/window_slow.json`, `window_burst.json` | Section 9: a miner on a slow link; rounds beyond the 256-share limit |
| `reward-economics/window_prop.json` | Section 9: proportionality per window |
| `reward-economics/window_partition.json`, `window_launch.json` | Section 9: network splits; launch at share difficulty 1 |
| `reward-economics/tables.md` | Every table, generated from the JSON files |
| `reward-economics/*.png` | Three figures |

Each JSON file records the number of runs, the blocks per run, the base seed,
the per-run revenue shares and the aggregated means with their intervals.

## Appendix: unpaired figures

Revenue share divided by hashrate share, without pairing against the honest
run (constant difficulty, 5 honest miners). The first row is the baseline.

| strategy | 1 % | 5 % | 10 % | 20 % | 33 % | 45 % |
|---|---:|---:|---:|---:|---:|---:|
| `honest` | 1.002 [0.994, 1.010] | 1.000 [0.997, 1.002] | 0.999 [0.998, 1.001] | 1.000 [0.998, 1.001] | 1.000 [1.000, 1.001] | 1.000 [1.000, 1.001] |
| `private` | 0.297 [0.288, 0.305] | 0.807 [0.800, 0.814] | 0.974 [0.970, 0.977] | 1.014 [1.012, 1.016] | 1.018 [1.017, 1.019] | 1.017 [1.016, 1.017] |
| `pool_timing_1.2` | 1.184 [1.175, 1.193] | 1.178 [1.174, 1.182] | 1.180 [1.177, 1.183] | 1.194 [1.190, 1.198] | 1.174 [1.171, 1.178] | 1.154 [1.152, 1.156] |
| `omit` | 1.001 [0.993, 1.008] | 0.994 [0.991, 0.996] | 0.989 [0.987, 0.990] | 0.983 [0.981, 0.984] | 0.981 [0.980, 0.981] | 0.982 [0.981, 0.982] |
| `dump256_age30_own` | 0.997 [0.990, 1.003] | 1.030 [1.027, 1.033] | 1.073 [1.069, 1.077] | 1.169 [1.164, 1.174] | 1.233 [1.230, 1.236] | 1.249 [1.246, 1.251] |

20 independent runs of 20,000 blocks per cell (headers mined at heights 301 to 19,967 are counted); mean and 95 % confidence interval.
