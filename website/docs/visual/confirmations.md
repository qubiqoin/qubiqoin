# Count confirmations across a reorganization

When your transaction first appears in a block on the active chain, it has one confirmation. Each following block on that branch adds another. Move the slider to count confirmations for a transaction included at height 8,410. Assume it stays in the same block for this calculation.

{{visual:confirmations}}

## Calculate the count

Subtract the inclusion height from the current tip and add one. The extra one counts the block containing the payment.

| Active tip | Inclusion height | Confirmations |
|---|---|---|
| 8,410 | 8,410 | 1 |
| 8,411 | 8,410 | 2 |
| 8,415 | 8,410 | 6 |

The calculation requires the inclusion block to be on the active branch. A block hash uniquely identifies a particular block. The same height can refer to different blocks at different times.

## When two branches compete

The drawing shows two possible successors to block 8,409. The upper branch used to be active. The lower branch has become the chain selected by the node. A change of active branches is called a reorganization.

Suppose the old block at 8,410 contained your payment. Look up the transaction ID again after the change.

- If it appears in the new block at 8,410 and the new tip is 8,412, it has three confirmations.
- If it appears only at 8,412, it has one.
- If neither active block history nor the node's pending transactions contains it, check for a conflict or a synchronization issue. Reusing the old count could cause you to accept a missing payment.

## Check each chain separately

A two-chain contract has two independent histories. Bitcoin confirmations cannot increase the QBQ count. Inspect each funding output and refresh the evidence before acting on a ticket. For a desktop example, see [Check a wallet from the console]({{doc:visual-console}}).
