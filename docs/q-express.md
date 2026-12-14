# Q-Express v1

**Q-Express changes fee priority.** With either fee option, the recipient can see a pending payment before a block arrives. [Live detection](payment-tools.md#live-detection-on-windows) is automatic. A one-second confirmation is never promised.

Q-Express is an optional wallet protocol for prioritizing ordinary QBQ
payments. Select it in **Send** or **Q-Split**, then review the actual fee,
the destinations and the total before signing. A higher fee rate can improve
the transaction's position in a miner's queue. **It cannot guarantee a
confirmation time.** Standard and Express payments use the same signatures,
transaction format and consensus checks. Both can use eligible change.

## Sending 5 QBQ from a 10 QBQ coin

Suppose the wallet has one confirmed 10 QBQ coin. The payment to the
recipient and the change back to you take two outputs. With one standard
input the signed transaction is 37,244 bytes. If the normal, next-block and
minimum relay quotes are all 1,000 qubits per 1,000 bytes, the wallet shows
the following amounts. One QBQ is 100,000,000 qubits.

| Mode | Rate in qubits per 1,000 bytes | Recipient | Network fee | Your change |
| --- | ---: | ---: | ---: | ---: |
| Standard | 1,000 | 5 QBQ | 0.00037244 QBQ | 4.99962756 QBQ |
| Q-Express | 1,250 | 5 QBQ | 0.00046555 QBQ | 4.99953445 QBQ |

Once the node reports the first transaction in its pool and the wallet
verifies its change, you can use that change for another payment before
the first confirms. Leave room for the second fee. Another full 5 QBQ
payment needs more funds. The recipient of your first 5 QBQ must still
wait for confirmation before spending it.

## How the rate works

The [rate calculation](../crates/qubiqoin-client/src/express.rs) starts
with the largest of the normal six-block estimate, the relay minimum and
1,000 qubits per 1,000 bytes. Call this rate **B**. The wallet uses the
next-block estimate within a range from `ceil(1.25 × B)` to the smaller of
`2 × B` and 10,000. If the range is empty, Express is unavailable.

The fee for a quoted size is `ceil(bytes × rate / 1,000)` qubits. Input
count, change and dust affect the final plan. The wallet also checks its
absolute fee ceiling. A fee premium on a child payment cannot guarantee
that its parent will be included.

## When change can be reused

The [wallet](../crates/qubiqoin-wallet-core/src/wallet.rs) considers only
unspent payments back to its own keys from transactions it fully funded,
including all pending ancestors. A third party's pending deposit and a
jointly funded payout stay unavailable. Reserved or conflicting inputs
cannot contribute twice.

The [client](../crates/qubiqoin-client/src/change.rs) compares the node's
network and tip with the wallet's verified scan. It checks the exact signed
bytes of each required parent, its pool status, output values, addresses
and spending links. A missing or mismatched parent blocks its branch.
Stale or failed checks cannot authorize spending. The wallet rechecks
payment inputs before signing and submission.

The relay limit is **eight unconfirmed transactions along one chain**,
including the proposed transaction. At that limit, wait for a parent to
confirm or use independent confirmed coins. An accepted transaction can
leave the pool. A reorganization can undo a confirmation. If submission
is uncertain, check the original transaction ID in History before trying
again. A public node can observe the requested IDs and withhold information.
Its view of the pool cannot prove settlement.

## Q-Split and History

Q-Split works independently of Express. Enter 2–16 recipients individually
or paste up to **1,000 distinct recipients** in a bulk list. Use one
`address, amount` pair per line, decimal points and up to eight decimal
places. Android accepts up to 32 Q-ID names in one list. Check each resolved
address and amount. The fee is added separately.

A batch creates one public transaction. Look it up in History by its single
transaction ID. Each recipient gets a separate output, and anyone can see
the payments together. All outputs confirm together. Two separately signed
sends have independent IDs and history entries, even if the second spends
change from the first.

With one standard input, 1,000 recipients and one change output, the
transaction is 78,203 bytes. The example rates above give a Standard fee
of **0.00078203 QBQ** or an Express fee of **0.00097754 QBQ**. The 1 MiB
transaction limit allows at most 27 standard inputs for this batch. The
wallet may require a smaller batch if the available coins are fragmented.

## Reproduce the checks

The wallet-core test used one 12 QBQ coin on an isolated, mined devnet.
It signed eight successive batches of 1,000 payments of 0.001 QBQ, rejected
a ninth link, confirmed the eight transactions, rolled back the block,
then rebroadcast and confirmed them again. At the test rate of 1,000 the
eight fees totaled 0.00625624 QBQ. This tests wallet accounting and
consensus validation in memory. It does not measure public network speed.

Run these commands from the repository root.

```sh
cargo test --locked --release -p qubiqoin-wallet-core --lib --test wallet unconfirmed
cargo test --locked --release -p qubiqoin-client --lib express::
cargo test --locked --release -p qubiqoin-client --lib change::
```
