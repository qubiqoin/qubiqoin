# Fair launch and the flow of fees

Two questions decide whether a coin's distribution is fair: who had coins before anyone could mine, and where the money that users pay goes. This page answers both for QUBIQOIN.

## Nobody starts with coins

- **The genesis block creates no coins.** Its subsidy is zero and it has no outputs to spend.
- **There is no premine.** No block before public mining pays anyone.
- **There is no founder allocation.** The founder holds the coins the founder mines or buys, like anyone else.
- **There is no developer tax.** No fraction of any block goes to a project address, a foundation or a treasury. No such address exists in the rules.

Every QBQ enters circulation the same way: as a block subsidy, into the reward pool, and from there to miners.

## What that costs

A project with no treasury has no protocol income. Development is paid for by whoever chooses to pay for it, and nothing in the rules makes that sustainable. This is a real cost of the choice, and the project states it.

## What "fair" cannot mean

A fair launch means equal rules, not equal outcomes.

- Whoever mines first mines at the lowest difficulty. No rule of consensus can change that; only an openly announced start can make it less of an advantage.
- Miners with better hardware or cheaper electricity earn more.
- The reward rule itself has measured exceptions to proportionality. See [measured reward economics]({{doc:mining-economics}}).

## Where every fee goes

{{diagram:reward-flow}}

A transaction's fee is the difference between what its inputs hold and what its outputs create. All of it enters the **reward pool**, together with the block subsidy. From the pool it is credited to miners by shares. Nothing is burned, and nothing goes to the project.

| Money a user pays | Where it goes |
|---|---|
| Transaction fee | The reward pool |
| Q-ID registration or renewal fee: {{spec:name_fee_qbq.3}}, {{spec:name_fee_qbq.4}} or {{spec:name_fee_qbq.5}} QBQ | Part of the transaction fee, so the reward pool |
| Price of a name sold between two users | The seller. Not a fee |

## There is no coinbase transaction

In Bitcoin the miner of a block writes itself a transaction that pays subsidy and fees. QUBIQOIN has none. Reward outputs are created by the consensus rules when an account is paid, and they are not signed by anyone. A block finder therefore cannot pay itself more than the rules credit, and cannot redirect another miner's reward.

## Fees and the minimum

Each node (DNA) applies its own relay policy before forwarding a transaction. A node can decline to forward a low-fee payment and still accept a valid block that includes it.

Starting in 1.2.9, the node program normally offers two lower rates for ordinary single-owner PAY transactions with up to 1,001 outputs including change. It counts the waiting transactions and the new payment, adding four framing bytes to each. Up to half the available transaction space in a block, the lowest rate is 1 qubit per 1,000 signed bytes. Above half and up to one full block, it is 10. Above one full block, it is 1,000. These rates leave the dust threshold and the rules for replacing a payment in force.

The `--legacy-fees` option retains the original 1,000 rate. Older clients can still read the original rates at the top level of `/v1/fee`. Upgraded clients can also inspect `adaptive` for the current rates and capacity. See the [mempool and relay policy]({{doc:spec-mempool}}) for eligibility and limits.

## Related

- [Supply schedule]({{doc:money-schedule}})
- [The supply invariant]({{doc:money-invariant}})
- [How mining rewards work]({{doc:rewards}})
