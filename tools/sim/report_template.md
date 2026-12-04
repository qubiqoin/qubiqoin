# Reward economics: measuring R-1 and R-2 by simulation

Status: research note for the project owner, written before the reward rules
are frozen. It measures; it does not change any rule. Every option in section 8
is a PROPOSAL that would need the owner's decision. Section 9 measures one of
them, option B (a shorter share inclusion window), as an actual rule.

Date: 2026-12-04; section 9 added later the same day. Simulator:
`tools/sim/rewardsim` (see `tools/sim/README.md` for how to reproduce every
table). Raw results: `docs/research/reward-economics/*.json`.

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

{{table:headline}}

{{table:meta_main}} Rows on the real difficulty rule: 16 runs of 20,000 or 24,000 blocks.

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

{{table:pool_stats}}

{{table:meta_pool_stats}}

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

{{table:baseline}}

{{table:meta_main}}

### 5.2 R-1: withholding and delay

Constant difficulty, 5 honest miners. Columns: hashrate share of the strategic
miner.

{{table:r1}}

{{table:meta_main}}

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

{{table:crosscheck_private}}

{{table:meta_crosscheck}}

* **A fixed delay loses, unless it is long.** Broadcasting one block late
  costs 3 % to 10 %, for the reason given in section 3. The loss fades as the
  delay grows and turns into a small gain (at most 1 %) beyond 17 to 19
  blocks, when the pool has forgotten the round the share came from. A delay
  of 31 blocks leaves a single block to be included in, and 12 % of the shares
  of a 10 % miner miss it. Full sweep:

{{table:delay}}

{{table:meta_delay}} Figure: `reward-economics/delay_sweep.png`.

* **Timing on the pool balance is the real exposure.** Holding shares until
  the pool is at least 1.2 times its mean yields 15 % to 20 % at every size
  tested. The strategy needs no hashrate, no block of its own and no private
  information. The independent model gives the same number:

{{table:crosscheck_timing}}

* **Batching.** Releasing everything at once makes the miner's own shares
  drain a pool that its own absence has let fill up. The effect grows with
  size: `batch31` gives 7 % at 10 % and 17 % at 20 %. Beyond that a batch
  exceeds 256 shares and part of it lands in an emptied pool.
* **How much of the timing gain needs the long window?** The same strategy,
  with the wait limited to K blocks:

{{table:timing_wait}}

{{table:meta_timing_wait}} 10 % strategic miner. With a wait of at most 3
blocks almost nothing is gained (0.5 %); more than half of the gain needs a
wait longer than 12 blocks.

The number of honest miners does not matter (2, 5 or 20):

{{table:nh}}

### 5.3 Omission

{{table:omit}}

{{table:meta_main}}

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

{{table:r2_worded}}

**Constructed from the rules.** What the rules do permit is to create the
excess. 256 hoarded shares plus the block header are 257 units against a
budget of 256: the block takes the whole pool. A miner needs `256 / (32 * 32)`
= 25 % of the hashrate to collect 256 shares inside the window at steady
difficulty.

{{table:r2}}

Blocks with scaled credits per 1000 blocks:

{{table:scaled_main}}

{{table:meta_main}}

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

{{table:combo}}

{{table:meta_main}}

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

{{table:honest_effect}}

Every gain is paid by the honest miners in proportion to their hashrate: a
strategic miner with fraction a and advantage A leaves them
`(1 - a*A) / (1 - a)`.

Pool, inclusion lag and payouts, 10 % strategic miner:

{{table:effects_10}}

33 % strategic miner:

{{table:effects_33}}

{{table:meta_main}}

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

{{table:lwma}}

{{table:meta_lwma}}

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

{{table:cycle_half_drop}}

After the rise:

{{table:cycle_half_rise}}

Hashrate falls by 90 %. After the drop:

{{table:cycle_tenth_drop}}

After the rise:

{{table:cycle_tenth_rise}}

Scaled blocks, shares above the 4x cap and the largest weight ratio seen
(weight divided by the difficulty of the crediting block). Hashrate halves:

{{table:cycle_half_stats}}

Hashrate falls by 90 %:

{{table:cycle_tenth_stats}}

{{table:meta_cycle_half}}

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

{{table:sensitivity_10}}

33 % strategic miner:

{{table:sensitivity_33}}

{{table:meta_sensitivity}}

Template refresh interval, network delay and fees move the results by one to
three points. Volatile fees add to the pool's swings and therefore to the
timing gain: 1.19 with exponential fees averaging half the subsidy, 1.23 with
fees averaging twice the subsidy (10 % miner).

### 5.10 Several strategic miners at once

Five miners of equal size use the same strategy; five honest miners share the
rest.

{{table:crowd}}

{{table:meta_crowd}}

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

{{table:prop_constant}}

Real difficulty rule:

{{table:prop_lwma}}

{{table:meta_prop}}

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

{{table:variance_constant}}

{{table:meta_prop}} The LWMA figures are the same to two digits (appendix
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

{{table:lowd}}

{{table:meta_lowd}}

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

{{table:launch}}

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

{{table:join}}

{{table:meta_join}}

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

{{table:w_summary}}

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
29 otherwise) were ranked on tuning seeds that no reported number uses. {{table:w_meta_tune}} The four best-ranked, four reference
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

{{table:w_model}}

{{table:w_meta_model}}

**Consequence for the present rule.** With this rule a 10 % miner earns 1.257
[1.255, 1.259] under the present 32-block window and a 33 % miner 1.284
[1.281, 1.287] (the variant ranked first for that size, q = 0.17), against
1.181 and 1.174 with the fixed threshold. R-1 is
therefore larger than sections 1 and 5 state: about 26 % to 28 %, not 18 %.
Those sections are left as measured; they said their strategies were lower
bounds.

#### 9.3.2 The best strategy found, per window

{{table:w_best}}

Which strategy that is:

{{table:w_best_names}}

Honest miners' combined revenue share under that strategy, against their
share when everybody is honest:

{{table:w_best_honest}}

{{table:w_meta_attack}}

#### 9.3.3 Timing alone, and own blocks only

`opt_timing(q=0.1)` with honest templates:

{{table:w_timing}}

Up to a window of 16 the gain is nearly the same for every size. It falls
with the window: 26 % at 32 (10 % miner), 9 % at 8, 6 % at 6, 3 % at 4, 1.4 %
at 3, nothing at 2. At 2 a share
can only choose between the block of its own round and the next; the next
one is missed too often to be worth the wait.

R-1 as the audit words it (`private`: shares only in own blocks, never
broadcast) loses at every window below 16, because the shares expire before
the miner finds a block:

{{table:w_private}}

#### 9.3.4 Stuffing with as many shares as the window allows

The best-ranked strategy of the dumping, stuffing, batching and combination
families: advantage; blocks with scaled credits per 1000 (0.3 by chance).

{{table:w_stuffing}}

Below a window of 16 no miner can collect 256 shares, credits are not scaled,
and what remains at 6 and 8 for large miners is the batching effect of
section 5.2 (at most 1.051). At 4 and below every such strategy loses.

#### 9.3.5 New with a short window: leaving shares out makes them expire

Under the present rule a share left out is credited by a later block (5.3).
Under a short window it may not be. `omit_all`, advantage:

{{table:w_omit_all}}

Honest miners' shares that expire:

{{table:w_omit_all_expired}}

Honest miners' revenue:

{{table:w_omit_all_honest}}

A share expires when the omitting miner finds every block of its window,
which happens with probability about a^w for a miner with hashrate share a:
20 % at 45 % and w = 2, 4 % at w = 4, about 1 % at w = 6. What expires stays in the pool and is shared out
by hashrate, so the omitter gains its share of it. At a window of 4 this pays
only for a miner with 45 % (1.017), but it destroys 1.5 % of the honest
shares already at 33 %.

Leaving out only the shares in their last block (`omit_last`) costs the
omitter nothing. Advantage, and honest shares that expire:

{{table:w_omit_last}}

{{table:w_omit_last_expired}}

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

{{table:w_withhold0}}

Withholder that always wins (gamma = 1), with `omit_all`:

{{table:w_withhold1}}

Honest miners' shares that expire in that case:

{{table:w_withhold1_expired}}

Honest miners' revenue in that case:

{{table:w_withhold1_honest}}

Under the present rule withholding loses in both cases (a block earns no
more than a share, and nothing expires). Under a window of 2 it is the
strongest strategy found: 1.240 at 33 % and 1.329 at 45 % if every race is
won, and still 1.087 at 45 % if none is. At 3 it needs the race advantage
(1.079 and 1.155). At 4 it pays only for the largest miner with the race
advantage (1.019 at 33 %, 1.081 at 45 %). At 6 it gains 0.3 % at most, from
8 on nothing.

#### 9.3.7 Several miners time the pool at once

Five miners follow `opt_timing(q=0.1)`; five honest miners share the rest.

{{table:w_crowd}}

{{table:w_meta_crowd}}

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

{{table:w_drop_half}}

Hashrate falls by 90 %:

{{table:w_drop_tenth}}

{{table:w_meta_drop}}

With a short window a share cannot be carried far enough for its weight to
matter: at 4 the advantage after a 90 % fall is 1.034 (10 % miner), against
1.337 under the present rule.

### 9.4 Cost to an honest network

Nobody attacks in this section. All miners run the standard policy.

#### 9.4.1 Shares that expire, by propagation delay and number of miners

Delay: the time a block and a share take to reach the other miners (the
first column has the delays of the first report: 2 s for blocks, 1 s for
shares). Templates are rebuilt every 10 s. 20 miners of equal size:

{{table:w_expiry_20}}

By number of miners, at 2 s and at 15 s:

{{table:w_expiry_miners}}

{{table:w_meta_honest}} The tables for 2, 5 and 200 miners at every delay are
in `tables.md` (`w_expiry_2`, `w_expiry_5`, `w_expiry_200`).

Why delay matters, under the present rule:

{{table:w_lag}}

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

{{table:w_slow_revenue}}

Its shares that expire:

{{table:w_slow_expired}}

What it loses under every window:

{{table:w_slow_fixed}}

{{table:w_meta_slow}}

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

{{table:w_burst}}

{{table:w_meta_burst}}

A window of w blocks can absorb a backlog of about 256 x w shares. By chance
alone a round exceeds 300 shares once in 14,000 blocks, 600 shares once in
190 million, 1200 never; larger backlogs need another cause (a relay outage,
a merge after a split).

#### 9.4.4 Proportionality for miners of very different sizes

Five honest miners with 0.1 %, 1 %, 10 %, 38.9 % and 50 % of the hashrate.
Credit per share found, relative to the 50 % miner in the same run (this
removes the luck of how many shares a miner found). Delays of the first
report:

{{table:w_prop_pershare_default}}

{{table:w_meta_prop_default}} Revenue share divided by hashrate share is in
`tables.md` (`w_prop_default`); the row for 32 equals section 7.1.

Blocks and shares take 15 s to reach the other miners:

{{table:w_prop_pershare_delay15}}

Their shares that expire:

{{table:w_prop_expired_delay15}}

{{table:w_meta_prop_delay15}}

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

{{table:w_partition}}

{{table:w_partition_fixed}}

{{table:w_meta_partition}}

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

{{table:w_launch_32}}

Its share-target headers that no block credited:

{{table:w_launch_expired}}

{{table:w_launch_fixed}}

{{table:w_meta_launch}}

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

{{table:unpaired}}

{{table:meta_main}}
