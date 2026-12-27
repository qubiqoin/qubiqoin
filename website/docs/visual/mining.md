# From a share to a spendable payout

A miner can see a credit before a spendable output appears. The network first accounts for accepted work, then pays eligible accounts from a queue. A final waiting period applies to the payout itself. The mainnet example below assumes the first credit arrives at height 10,000.

{{visual:mining}}

## Check a mining address

Open [Top miners in QBQ Explorer]({{com}}/explorer/#/miners) and choose **25 blocks**, **100 blocks** or **200 blocks**. The table ranks payout addresses by blocks found and links to each address and its latest block. A miner can earn credits without finding a header during that period. Search for the full payout address in [QBQ Explorer]({{com}}/explorer/) to check its account directly.

## Work backwards from the payout

Set the slider to seven blocks to reproduce the picture. The queue delay is an example you can change. Its actual length depends on which accounts are waiting.

| Event | Height | What changes |
|---|---|---|
| First recorded credit | 10,000 | The account begins accumulating credits. |
| Eligibility | 10,360 | The 360-block wait is complete. |
| Payout in a block | 10,367 | The payout is recorded on the active chain. |
| Maturity | 10,467 | The 100-block wait after the payout is complete. |

For a payout at 10,390, maturity moves to 10,490. Start that final count from the block that actually paid the account. A wall-clock estimate can drift because individual block intervals vary.

## Why reported work can differ from credit

The miner measures work on your device. The chain records valid shares included within the allowed window. A share found locally may reach a block producer too late. A credited share receives a portion of the reward pool according to the consensus formula. The pool includes the current block subsidy and fees as well as the amount carried over from previous blocks.

## If a payment looks late

Compare your node's verified height with the network, check the payout destination and look for the actual payout block. If the block changed after a [reorganization]({{doc:visual-confirmations}}), calculate again on the active branch. The [mining reward specification and examples]({{doc:rewards}}) explain the share window and the queue in detail.
