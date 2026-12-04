# Measured reward economics

## The findings, plainly

QUBIQOIN pays miners out of a shared reward pool. Every share earns 1/256 of whatever is in the pool at the moment a block records it. The project rebuilt these rules exactly, in integer arithmetic, inside a simulator and measured what different behaviours earn. Three results matter to every miner:

1. **Honest mining is proportional.** When every miner runs the reference software, miners with 0.1, 1, 10 and 50 percent of the hashrate each receive their fraction of the rewards, within a measurement noise of under 1 percent.
2. **Timing the release of shares earns about 18 percent more.** A miner that holds its shares back and publishes them when the pool is high earns 15 to 20 percent more than its hashrate: 18 percent for a miner with 10 percent of the hashrate. The miners on the reference software pay for it.
3. **About a quarter of the hashrate can take the whole pool.** A miner with roughly 25 percent or more can save up 256 shares and fill one of its own blocks with them. That block pays out the entire pool.

**Status: disclosed. A rule change is being evaluated. It is not decided, and nothing in the consensus rules has been changed.**

Wherever these sites say that rewards are proportional, they mean result 1: proportional when miners follow the reference software. Results 2 and 3 are the measured exceptions.

## Why timing pays

Three facts of the rule combine:

- A share is credited when a block **records** it, not when it was found, and it is credited a fixed fraction of the pool **as it is then**.
- The pool balance is public and is not constant. It swings by about a quarter around its average.
- A share stays valid for {{spec:share_window}} blocks, so a miner may hold one back for up to 31 blocks and choose the moment.

A miner that waits for a full pool before publishing is therefore paid more per share than one that publishes at once. This needs no extra hashrate, only a change of when shares are sent, and it uses public information.

## The numbers

Every figure is the strategic miner's share of all rewards divided by its share in a run where everybody is honest, with the same random seed. 1.00 is exactly proportional. Brackets are confidence intervals.

| Behaviour of one miner | 10 percent of hashrate | 33 percent of hashrate |
|---|---:|---:|
| Publish shares only when the pool is high | 1.181 [1.178, 1.183] | 1.174 [1.171, 1.177] |
| The same, with the real difficulty rule | 1.164 [1.161, 1.166] | 1.168 [1.166, 1.170] |
| Fill an own block with 256 hoarded shares | 1.010 [1.008, 1.011] | 1.207 [1.204, 1.211] |
| The same, with broadcast dumps as well | 1.074 [1.070, 1.077] | 1.232 [1.230, 1.235] |
| Leave other miners' shares out of own blocks | 0.989 | 0.980 |
| Hide shares and use them only in own blocks | 0.974 [0.970, 0.978] | 1.018 [1.017, 1.018] |

At 45 percent of the hashrate, filling a block with hoarded shares measured 1.258. At 10 percent it cannot be done: such a miner does not find 256 shares within the window.

Two behaviours do **not** pay. Leaving other miners' shares out of a block costs the miner that does it up to 2 percent. Hiding shares and using them only in one's own blocks, the behaviour the upstream project described, earns under 2 percent, and only for a miner with a fifth of the hashrate or more.

## What the others lose

Rewards are a fixed flow, so what one miner gains the rest lose.

- When one miner with 33 to 45 percent fills blocks with hoarded shares, it gains 21 to 26 percent and the honest miners lose 10 to 21 percent.
- When many miners time their shares, each of them gains less, and those who stay on the reference software lose more: about 15 percent when half of the hashrate times its shares, about 30 percent when nine tenths do.

## What is not at risk

No coin was created or lost in any run. The supply invariant held everywhere: the findings move rewards between miners, they do not change how many coins exist. A small honest miner's daily income also varied about five times less than it would with winner-takes-block mining. See [the supply invariant]({{doc:money-invariant}}).

## What is being decided

Removing the advantage needs a change of a consensus rule, which is cheapest before the genesis block is built. The research note lists the options with their side effects, including launching unchanged with the bias disclosed. Those options are proposals. They have not been simulated to the same standard as the findings, and the project owner has not decided between them.

Until a decision is published:

- the reference miner publishes every share at once, and is therefore at a disadvantage of roughly 15 to 20 percent against software that changes only the timing;
- the [calculator]({{com}}/mining/#calculator) assumes that every miner follows the reference software;
- these pages will say what was decided, and when, as soon as it is.

## Limits of the measurement

It is a simulation, not a running network, and its authors list its limits:

- The strategies are heuristics. An optimal one was not searched for, so the advantages are lower bounds.
- The network model has two constant delays and no topology.
- There are no forks: no reorganizations, no selfish mining, no block withholding.
- Hashrate is constant apart from scripted changes. Miners do not join or leave in response to the pool.
- Fees are a random inflow per block, not a market, and the subsidy is constant within a run.
- Several strategic miners at once were examined in two configurations only.
- The confidence intervals measure simulation noise. They say nothing about these assumptions.

Every row is reproducible from the repository: the simulator is in `tools/sim/rewardsim`, and the full note with every table is [docs/research/reward-economics.md]({{repo}}/blob/main/docs/research/reward-economics.md).

## Related

- [How mining rewards work]({{doc:rewards}})
- [Shares and the reward pool, with worked numbers]({{doc:mining-shares}})
- [Known findings inherited from the reference]({{doc:sec-findings}})
