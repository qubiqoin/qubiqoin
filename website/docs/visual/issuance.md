# Explore issuance one era at a time

The genesis block issues zero QBQ. Starting with block 1, the block subsidy follows a schedule measured in blocks. Drag the slider to select one of the 29 eras. The total shown is the cumulative amount created by the **end** of the selected era.

{{visual:issuance}}

## Compare the first three eras

| Era | Block heights | Subsidy per block | Cumulative QBQ |
|---|---|---|---|
| 1 | 1 through 2,100,000 | 5 QBQ | 10,500,000 |
| 2 | 2,100,001 through 4,200,000 | 2.5 QBQ | 15,750,000 |
| 3 | 4,200,001 through 6,300,000 | 1.25 QBQ | 18,375,000 |

The first era produces half the maximum of 21 million QBQ. The second adds another quarter. The green line rises more slowly with each step because each new era adds a smaller amount.

## Find the last qubit

The chain calculates the subsidy in qubits. One QBQ contains {{spec:qubit_per_qbq}} qubits. For each new era, halve the previous integer subsidy and drop any fraction of a qubit. In the last paying era, each block creates a single qubit. From height 60,900,001 the subsidy is zero. The rounding leaves the eventual total slightly below the cap.

For any intermediate height, take the cumulative total at the end of the previous era. Add the number of blocks elapsed in this era multiplied by its subsidy. The [supply schedule]({{doc:money-schedule}}) lists all boundaries.

## Where a subsidy goes

A subsidy enters the reward pool. Fees also enter the pool, but they transfer existing QBQ. They do not create more currency. An individual miner sees credits, a payout and a maturity delay. Follow the [mining credit example]({{doc:visual-mining}}) to see those steps.
