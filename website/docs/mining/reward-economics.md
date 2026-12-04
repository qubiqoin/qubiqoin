# Measured reward economics

## The findings, plainly

QUBIQOIN pays miners out of a shared reward pool. Every share earns 1/256 of whatever is in the pool at the moment a block records it. The project rebuilt these rules exactly, in integer arithmetic, inside a simulator, measured what different behaviours earn, and then changed one constant because of the result.

1. **Honest mining is proportional.** When every miner runs the reference software, miners with 0.1, 1, 10 and 50 percent of the hashrate each receive their fraction of the rewards, within a measurement noise of under 1 percent.
2. **The inherited rule rewarded timing.** With the upstream {{spec:share_window_upstream}}-block window a miner running modified software could earn about {{spec:measured_timing_upstream_pct}} percent more than its share, and a miner with about a quarter of the hashrate could empty the pool by filling one of its blocks with saved-up shares.
3. **QUBIQOIN's share inclusion window is {{spec:share_window}} blocks.** With it the best strategy found earns about {{spec:measured_timing_pct}} percent more than its share. That figure is a lower bound from simulation with heuristic strategies. It was not measured on a live network.
4. **The short window has a price.** A miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent of its income. At {{spec:measured_very_slow_link_seconds}} seconds it loses {{spec:measured_very_slow_link_loss_pct}} percent.

**Status: decided on 2026-12-04, taking effect at genesis.** It is the one deliberate change to the reward rules inherited from the upstream project. The reward rule is proportional when miners follow the reference software. It is not strategy-proof.

Wherever these sites call rewards proportional, the condition is that of result 1: every miner on the reference software. Results 3 and 4 are the measured exceptions that remain.

## Why timing pays at all

Three facts of the rule combine:

- A share is credited when a block **records** it, not when it was found, and it is credited a fixed fraction of the pool **as it is then**.
- The pool balance is public and is not constant. It swings by about a quarter around its average.
- A share stays valid for a number of blocks, so a miner may hold one back and choose the moment.

A miner that waits for a fuller pool before publishing is therefore paid more per share than one that publishes at once. This needs no extra hashrate, only a change of when shares are sent, and it uses public information. The longer a share stays valid, the more there is to gain by waiting. That is why the window is the constant that was changed.

## The window, measured

The simulator ran every window from 2 to {{spec:share_window_upstream}} blocks. Each figure is the strategic miner's income divided by its income when honest, with the same random seed: 1.00 is exactly proportional. The table is quoted from the decision record.

{{include:docs/decisions/0002-share-window-is-4-blocks.md#Measurements|table:1}}

"Honest shares expiring" is the fraction of shares lost with nobody attacking, when blocks and shares take 15 seconds to spread.

Shorter is not simply better. Below 4 blocks a different attack appears: a large miner leaves other miners' shares out of its blocks until they expire. At 2 blocks that is worse than the problem being fixed, and honest shares are lost even when nobody attacks.

## The decision, as recorded

{{include:docs/decisions/0002-share-window-is-4-blocks.md#Decision}}

{{include:docs/decisions/0002-share-window-is-4-blocks.md#Consequences}}

## What is not at risk

No coin was created or lost in any run. The supply invariant held everywhere: the findings move rewards between miners, they do not change how many coins exist. A small honest miner's daily income also varied about five times less than it would with winner-takes-block mining. See [the supply invariant]({{doc:money-invariant}}).

## What this means for a miner

- The reference miner publishes every share at once. Against software that changes only the timing, it is at a disadvantage of a few percent at most by these measurements.
- Shares must reach the network quickly. On a connection that is tens of seconds behind, shares expire. With a 60-second block target such a connection is unsuitable for mining anyway.
- The [calculator]({{com}}/mining/#calculator) assumes that every miner follows the reference software and that no share is lost. It says nothing about whether mining pays for its electricity.

## Limits of the measurement

{{include:docs/decisions/0002-share-window-is-4-blocks.md#What this does not claim}}

It is a simulation, not a running network, and its authors list further limits:

- The network model has two constant delays and no topology.
- Hashrate is constant apart from scripted changes. Miners do not join or leave in response to the pool.
- Fees are a random inflow per block, not a market, and the subsidy is constant within a run.
- Several strategic miners at once were examined in two configurations only.
- The confidence intervals measure simulation noise. They say nothing about these assumptions.

Every row is reproducible from the repository: the simulator is in `tools/sim/rewardsim`, the decision is [docs/decisions/0002-share-window-is-4-blocks.md]({{repo}}/blob/main/docs/decisions/0002-share-window-is-4-blocks.md), and the full note with every table is [docs/research/reward-economics.md]({{repo}}/blob/main/docs/research/reward-economics.md).

## Related

- [How mining rewards work]({{doc:rewards}})
- [Shares and the reward pool, with worked numbers]({{doc:mining-shares}})
- [Specification: shares]({{doc:spec-shares}})
- [Known findings inherited from the reference]({{doc:sec-findings}})
