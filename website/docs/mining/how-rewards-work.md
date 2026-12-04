# How mining rewards work

## The short version

You are credited for the shares you prove, block by block, by consensus itself. Rewards are **proportional when miners follow the reference software**; see the [measured exceptions]({{doc:mining-economics}}): a miner that times the release of its shares earns about 18 percent more, and a miner with about a quarter of the hashrate can take the whole pool in one block. A payout becomes **eligible** 360 blocks after your account's first credit, is then paid from a **queue**, and **matures** 100 blocks later. Eligibility and maturity are rules about block counts. They are not a promise of a payment every six hours.

## Shares

A miner hashes block headers. A header whose hash meets the block target is a block. A header whose hash meets a target **32 times easier** is a **share**: proof that the miner did about one thirty-second of a block's work.

- The network finds about 32 shares for every block.
- A block carries the shares its finder has seen, up to 256, and credits each of them.
- A share can be credited by any block less than 32 heights above the height it was mined on, so a share that arrives a little late still counts. A share is credited once.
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

- With a fraction `s` of the network's hashrate you expect a fraction `s` of the subsidy and fees in the long run, as long as every miner follows the reference software. If others time or hoard their shares, a miner on the reference software receives less than `s`.
- In any short period the number of shares you find is random. A small miner can go a day without one. The [calculator]({{com}}/mining/#calculator) shows a range for this, from a Poisson model.
- Difficulty, network hashrate and fees change. No estimate holds for long, and nothing here says mining covers its electricity.

## Other networks

The figures above are mainnet values. Test networks use shorter ones:

| | Mainnet | Testnet | Devnet |
|---|---:|---:|---:|
| Payout eligibility (blocks) | 360 | 360 | 4 |
| Reward maturity (blocks) | 100 | 20 | 2 |

## Measured exceptions

The reward rules are taken from the upstream project unchanged, including its exact integer arithmetic. The upstream project itself reported two economic findings against them. The QUBIQOIN project rebuilt the rules in a simulator and measured both:

- **Honest mining is proportional.** When every miner runs the reference software, miners with 0.1, 1, 10 and 50 percent of the hashrate each receive their fraction.
- **Timing pays about 18 percent more.** A share is worth more when the pool is fuller, the pool balance is public, and a share may be held back for up to 31 blocks. A miner that publishes its shares only when the pool is high earns 15 to 20 percent more than its hashrate.
- **About a quarter of the hashrate can take the whole pool.** A miner that large can save up 256 shares and place them in one of its own blocks, which pays out the entire pool.

**Status: disclosed.** A change of the rule is being evaluated and is not decided. Nothing in the rules has been changed. The numbers and their limits are on [Measured reward economics]({{doc:mining-economics}}).
