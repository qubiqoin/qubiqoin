# Monetary policy

## In one paragraph

QBQ is issued only by mining. Each block issues a subsidy that starts at 5 QBQ and halves every 2,100,000 blocks. Blocks target 60 seconds. The nominal cap is 21,000,000 QBQ; the exact total the schedule issues is **20,999,999.727 QBQ**. The launch is fair: no premine, no founder allocation, no developer tax. The genesis block creates no coins.

## Units

1 QBQ = 100,000,000 qubit. Consensus counts only in qubit, in whole numbers. There is no floating point anywhere in the rules.

## The schedule

For a block at height `h` (the genesis block is height 0 and issues nothing):

```
era        = (h - 1) / 2,100,000          rounded down
subsidy(h) = 500,000,000 qubit >> era     halved once per era
subsidy(h) = 0                            from era 64 on
```

| Era | Heights | Subsidy per block |
|---:|---|---:|
| 0 | 1 to 2,100,000 | 5 QBQ |
| 1 | 2,100,001 to 4,200,000 | 2.5 QBQ |
| 2 | 4,200,001 to 6,300,000 | 1.25 QBQ |
| 3 | 6,300,001 to 8,400,000 | 0.625 QBQ |
| 4 | 8,400,001 to 10,500,000 | 0.3125 QBQ |
| ... | ... | ... |
| 28 | 58,800,001 to 60,900,000 | 0.00000001 QBQ (1 qubit) |
| 29 and later | from 60,900,001 | 0 |

The halving rounds down to a whole qubit each time, which is why the total falls a little short of 21,000,000: the schedule issues 2,099,999,972,700,000 qubit. The last block with a subsidy is block 60,900,000.

At the target of 60 seconds, 2,100,000 blocks take about four years. Real block times vary, so halvings are defined by height, never by date.

## Where the subsidy goes

The subsidy of a block and all fees of its transactions enter the **reward pool**. Each share a block records credits its miner a slice of the pool, and credits are paid out as reward outputs. Rewards are proportional when miners follow the reference software; see the [measured exceptions]({{doc:mining-economics}}). There is no coinbase transaction. See [How mining rewards work]({{org}}/docs/mining/how-rewards-work/).

## Fees are not burned

- The whole fee of a transaction enters the reward pool.
- Registering or renewing a Q-ID name carries a minimum fee (50, 10 or 1 QBQ by name length). It is part of the transaction fee, so it also goes to the pool. Q-ID creates no coins.
- DATA outputs carry no value. Nothing is ever burned by consensus.

## The supply invariant

DNA is what QUBIQOIN Network calls a node. After every block, every DNA can check:

```
issued(h) = reward pool + unpaid mining credits + value of all unspent outputs
```

where `issued(h)` is the sum of the subsidies of blocks 1 to `h`. Unspent outputs include immature reward outputs and the outputs that hold names. Because the ledger is transparent, this is an addition anyone can redo; the [explorer]({{com}}/explorer/#/distribution) shows the four figures and whether they add up.

## What does not exist

- No premine: the genesis block has no transactions and creates no coins.
- No founder allocation and no developer tax: every block pays miners only.
- No key that can mint: a block that issues more than the schedule allows is invalid for every DNA.

## Changing the policy

The schedule is part of consensus and is bound into the genesis block. Nobody holds a key that can change it. A change to any consensus rule activates only when miners signal for it, and DNA operators choose which software they run.
