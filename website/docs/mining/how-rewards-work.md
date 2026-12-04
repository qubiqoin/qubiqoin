# How mining rewards work

## The short version

You are credited for the shares you prove, block by block, by consensus itself. Rewards are **proportional when miners follow the reference software**; see the [measured exceptions]({{doc:mining-economics}}): with the share inclusion window of {{spec:share_window}} blocks, the best share-timing strategy found in simulation earns about {{spec:measured_timing_pct}} percent more than its share, and a miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent. A payout becomes **eligible** 360 blocks after your account's first credit, is then paid from a **queue**, and **matures** 100 blocks later. Eligibility and maturity are rules about block counts. They are not a promise of a payment every six hours.

## Shares

A miner hashes block headers. A header whose hash meets the block target is a block. A header whose hash meets a target **32 times easier** is a **share**: proof that the miner did about one thirty-second of a block's work.

- The network finds about 32 shares for every block.
- A block carries the shares its finder has seen, up to 256, and credits each of them.
- A share mined at height `s` can be credited by a block at height `h` only if `s + 4 > h`: by the block at its own height or one of the next three. A share that arrives a little late still counts; one that no block records in time is lost. A share is credited once.
- The header's `miner` field names the policy commitment that is credited. It is inside the proof-of-work input, so nobody can re-point someone else's share.

## The reward pool

Each block adds its subsidy and all its fees to a reward pool held by consensus. Then every credited share takes a slice of the pool:

```
credit of one share = pool x share weight / (8 x 32 x block difficulty)
```

An ordinary share has the weight of the block difficulty, so it receives one 256th of the pool. With the expected 32 shares, a block credits about one eighth of the pool and the rest carries over. The pool therefore smooths rewards across blocks: over time it pays out what flows into it.

The block's own header counts as one more share, credited to the miner that found the block. Finding the block earns no separate prize.

## Credits and accounts

A credit is added to the **account** of the share's payout address. An account remembers the height of its first credit since its last payout. Credits are not coins yet: they cannot be spent, and the explorer shows them as unpaid credits.

## Stage 1: eligibility, 360 blocks

An account becomes eligible for payout when its first credit is 360 blocks old. At the 60-second target that is about six hours. Blocks arrive irregularly, so it can be shorter or longer.

## Stage 2: the queue

In each block, the eligible accounts are ordered by the age of their first credit and paid in full, **at most 64 accounts per block**. With many miners an eligible account waits here until its turn. A paid account is removed, and starts again with its next credit.

## Stage 3: maturity, 100 blocks

A payout creates a reward output for the account's address. It can be spent from 100 blocks after the block that paid it, about 100 minutes at the target. Until then wallets and the explorer show it as immature. After that it is an ordinary output, spent with both post-quantum signatures like any other.

## No coinbase transaction

Reward outputs are created by the consensus rules, not by a transaction, and mining involves no miner signature. Each reward output is identified by the parent block's hash and the block height, so it is different on every branch of the chain.

## What to expect

- With a fraction `s` of the network's hashrate you expect a fraction `s` of the subsidy and fees in the long run, as long as every miner follows the reference software. If others time the release of their shares, a miner on the reference software receives slightly less than `s`.
- In any short period the number of shares you find is random. A small miner can go a day without one. The [calculator]({{com}}/mining/#calculator) shows a range for this, from a Poisson model.
- Difficulty, network hashrate and fees change. No estimate holds for long, and nothing here says mining covers its electricity.

## Other networks

The figures above are mainnet values. Test networks use shorter ones:

| | Mainnet | Testnet | Devnet |
|---|---:|---:|---:|
| Payout eligibility (blocks) | 360 | 360 | 4 |
| Reward maturity (blocks) | 100 | 20 | 2 |

## Measured exceptions

The reward rules are taken from the upstream project with its exact integer arithmetic and **one changed constant**. The upstream project itself reported two economic findings against its rules. The QUBIQOIN project rebuilt the rules in a simulator, measured both, and shortened the share inclusion window because of the result:

- **Honest mining is proportional.** When every miner runs the reference software, miners with 0.1, 1, 10 and 50 percent of the hashrate each receive their fraction.
- **Timing pays about {{spec:measured_timing_pct}} percent more.** A share is worth more when the pool is fuller, and the pool balance is public. With the upstream {{spec:share_window_upstream}}-block window a miner running modified software could earn about {{spec:measured_timing_upstream_pct}} percent more than its share. QUBIQOIN's share inclusion window is {{spec:share_window}} blocks; the best strategy found earns about {{spec:measured_timing_pct}} percent more. That is a lower bound from simulation, not measured on a live network.
- **A slow connection costs more than upstream.** A miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent, because shares that are not recorded within {{spec:share_window}} blocks are lost.
- **Filling a block with saved-up shares no longer pays.** Emptying the pool needs 256 shares in one block; in {{spec:share_window}} blocks the whole network finds about 128.

**Status: decided.** The window of {{spec:share_window}} blocks is in the consensus specification (section 8.6) and takes effect at genesis. The rule is not strategy-proof. The numbers and their limits are on [Measured reward economics]({{doc:mining-economics}}).
