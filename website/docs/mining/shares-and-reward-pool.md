# Shares and the reward pool, with worked numbers

QUBIQOIN does not give a block's reward to whoever finds the block. It puts subsidy and fees into a pool kept by consensus and pays that pool out, a slice at a time, to everyone who proves work. This page walks through the arithmetic.

## What a share is

A share is a block header whose hash meets a target {{spec:share_ratio}} times easier than the block's. A miner that searches for blocks finds shares along the way: on average {{spec:share_ratio}} headers at share level for every one that is also a block.

A share is not sent to a pool operator. It is broadcast, and the next blocks record it in their body, up to {{spec:shares_per_block}} shares per block. A share mined at height `s` can be recorded by the blocks at heights `s` to `s + 3`: the inclusion window is {{spec:share_window}} blocks. A share that none of them records is lost.

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#8.6 Shares}}

## What a share is paid

When a block records a share, the share's miner is credited

```
credit = pool * min(w, 4*d) / (8 * 32 * d)
```

where `pool` is the pool's balance in that block, `w` is the share's weight (the difficulty it was mined at) and `d` is the block's difficulty. For a share mined at the current difficulty, `w = d`, so

```
credit = pool / 256
```

The block's own header counts as one more share, credited to the block's miner first. A block finder therefore gets one credit for its header, exactly like a share, and no bonus.

## Worked example

Take the first era, no fees, and a pool that has reached its long-run level with every miner on the reference software.

| Quantity | Value | Why |
|---|---:|---|
| Inflow per block | 5 QBQ | The subsidy |
| Credits per block, on average | 32 | 31 recorded shares and the block's own header |
| Paid out per block | 32 × pool / 256 = pool / 8 | Each credit is pool / 256 |
| Pool level where outflow equals inflow | 40 QBQ | pool / 8 = 5 |
| One credit at that level | 0.15625 QBQ | 40 / 256, which is 5 / 32 |

So in the long run a share is worth the block's inflow divided by {{spec:share_ratio}}, which is what the [calculator]({{doc:mining-calculator}}) uses.

A miner with 1 percent of the hashrate finds, on average, 1 percent of the shares: about 0.32 per block, about 460 per day, worth about 72 QBQ per day in this example. That is the same as 1 percent of the 7,200 QBQ a day of blocks issues.

## The pool is not constant

The number of shares a block records is random, so the pool rises when a block records few and falls when it records many. Measured in simulation, the balance swings by about a quarter around its average.

That is why the value of a share depends on **when** it is recorded: the same share earns more in a block with a full pool. A miner on the reference software publishes shares at once and takes the average. A miner that waits for a fuller pool earns more, and the window limits how long it can wait: with {{spec:share_window}} blocks the best strategy found earns about {{spec:measured_timing_pct}} percent more than its share, where the upstream {{spec:share_window_upstream}}-block window allowed about {{spec:measured_timing_upstream_pct}} percent. See [measured reward economics]({{doc:mining-economics}}).

## When too many shares arrive

If the credits of a block add up to more than the pool holds, each is scaled down in proportion so that together they equal the pool. With {{spec:shares_per_block}} full-weight shares in one block the sum is the whole pool. Under the upstream window a large miner could save up that many shares and empty the pool in one block. With a window of 4 blocks it cannot: the whole network finds about 128 shares in that time.

A share's weight is capped at four times the block's difficulty, so a share mined at a much higher difficulty is not credited without limit.

## Where the credit goes

Credits are added to an account kept by consensus for the address in the share's header. They are not coins yet. See [eligibility, payout queue and maturity]({{doc:mining-timeline}}).

## The arithmetic is exact

Every step is integer arithmetic in qubit with a defined rounding, taken bit for bit from the upstream project, so that every DNA computes the same credits. DNA is what QUBIQOIN Network calls a node. The complete text, with the definition of the rounding, is in [specification: rewards and supply]({{doc:spec-rewards}}).

## Related

- [How mining rewards work]({{doc:rewards}})
- [Specification: shares]({{doc:spec-shares}})
