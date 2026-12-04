# Eligibility, payout queue and maturity

Between finding a share and holding spendable QBQ there are three stages. Each is a rule about block counts. None is a promise of a payment at a fixed time.

{{diagram:payout-timeline}}

## The three stages on mainnet

| Stage | Rule | At the target block time |
|---|---|---|
| Eligibility | An account can be paid {{spec:payout_interval.mainnet}} blocks after its first credit since its last payout | About 6 hours |
| Queue | Due accounts are paid in full, oldest first, at most {{spec:payouts_per_block}} per block | Usually the next block; longer with many miners |
| Maturity | A reward output can be spent {{spec:maturity.mainnet}} blocks after the block that paid it | About 100 minutes |

Block times are irregular. "About 6 hours" is the average when blocks arrive every {{spec:target_spacing}} seconds; it is not what a clock will show on a given day.

## Stage 1: eligibility

Credits collect in an account per payout address. The account remembers the height of its **first credit since its last payout**. When that height is {{spec:payout_interval.mainnet}} blocks in the past, the account is due.

- The interval counts from the first credit, not from the last. A miner that keeps finding shares is paid about every {{spec:payout_interval.mainnet}} blocks, not never.
- A payout pays the account's whole balance, including credits earned in the paying block itself, and removes the account. The next credit starts a new interval.
- There is no minimum amount. An account with one small credit is paid when it is due.

## Stage 2: the queue

Each block pays at most {{spec:payouts_per_block}} accounts. The due accounts are ordered by the height of their first credit, oldest first, and by address within the same height.

With few miners every due account is paid in the first block after it becomes due. With many thousands of active payout addresses, more than {{spec:payouts_per_block}} can become due per block, and an account waits. The capacity is {{spec:payouts_per_block}} accounts per block, which is 92,160 per day at the target block time.

The order is fixed by consensus. A block finder cannot put its own account first or leave someone out: the payouts are committed in the block header and every DNA recomputes them. DNA is what QUBIQOIN Network calls a node.

## Stage 3: maturity

A payout creates a reward output. It can be spent from {{spec:maturity.mainnet}} blocks after the block that paid it. Until then a wallet shows it as immature.

The reason is reorganizations. If the block that paid a reward is replaced, the reward on the abandoned branch never existed. Waiting {{spec:maturity.mainnet}} blocks keeps coins from such a branch out of circulation.

After maturity a reward output is an ordinary output. Spending it needs both signatures, like anything else.

## The rule, from the specification

{{include:docs/spec/consensus-v1.md#10.1 Reward outputs}}

## Other networks

{{network_table}}

The short intervals of testnet and devnet exist so that tests do not wait six hours. They say nothing about mainnet.

## What a miner sees

- **Unpaid:** credits in the account. Not coins. The API reports them for an address, with the height since which they count and the height at which a payout is due.
- **Immature:** a paid reward that cannot be spent yet.
- **Confirmed:** spendable.

## What this is not

- **Not a schedule of payments every six hours.** If you stop mining, you receive one last payout and nothing afterwards.
- **Not a guarantee of an amount.** What an account holds when it is paid depends on the shares found and on the pool's balance in the blocks that recorded them.
- **Not instant.** From a first share to spendable coins takes at least {{spec:payout_interval.mainnet}} plus {{spec:maturity.mainnet}} blocks: about 7 hours and 40 minutes at the target, and longer in practice.

## Related

- [Shares and the reward pool]({{doc:mining-shares}})
- [How mining rewards work]({{doc:rewards}})
