# Supply schedule

Every QBQ that will ever exist is issued by one formula. This page shows the formula, every era it produces, and the totals, computed from the consensus specification when this site was built.

## The formula

The subsidy of the block at height `h` is

```
subsidy(0) = 0
subsidy(h) = 500,000,000 >> ((h - 1) / 2,100,000)      in qubit, for h from 1
```

`>>` is a right shift of an integer and the division is an integer division: each era halves the subsidy and drops any fraction of a qubit. After 29 eras the shift leaves nothing, so the subsidy is zero from block 60,900,001 on. The genesis block, height 0, issues nothing. There is no other source of coins: no premine, no founder allocation, no developer tax, and names and fees create nothing.

## The picture

{{emission}}

## Every era

{{eras_table}}

An era is {{spec:halving_interval}} blocks. At the target of {{spec:target_spacing}} seconds per block that is about four years, but block times are irregular and the schedule is defined in blocks, not in dates.

## The totals

- **Nominal cap:** 21,000,000 QBQ. No rule can issue more than this.
- **Issued by the schedule:** {{spec:total_issuance_qbq}} QBQ, which is {{spec:total_issuance}} qubit.
- **Last block with a subsidy:** height {{spec:last_subsidy_height}}.
- **Eras:** {{spec:subsidy_eras}}, numbered from 0.

The schedule falls short of the nominal cap by 0.273 QBQ because each halving rounds down to a whole qubit. That shortfall is never issued.

## Why these numbers

The schedule is Bitcoin's shape at a different scale: one tenth of the subsidy, ten times as many blocks per era, one tenth of the block time. A year of QUBIQOIN blocks therefore issues about as many coins as a year of Bitcoin blocks did at the same age. It was taken unchanged from the upstream project.

## After the last subsidy

From block 60,900,001 the reward pool is fed by fees alone. That is more than a century away at the target block time, and what it means for security is discussed on [long-term security]({{doc:money-longterm}}).

## Checking it yourself

- The reference implementations compute the subsidy with the shift above and nothing else.
- Every DNA checks the [supply invariant]({{doc:money-invariant}}) after every block, so the sum of all coins always equals the sum of all subsidies so far. DNA is what QUBIQOIN Network calls a node.
- The mining calculator on qubiqoin.com uses the same integer arithmetic, and its tests compare it with the totals on this page.

## Related

- [Monetary policy]({{doc:monetary}})
- [Specification: rewards and supply]({{doc:spec-rewards}})
