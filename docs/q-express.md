# How much will a QBQ payment cost?

In Windows 1.2.8, start with **Minimum** in **Send** or **Q-Split**. The largest figure in the fee box is the cost in QBQ. Review the exact fee, total and change before signing. You can leave the default **Advanced fee limit** in place. The wallet blocks a fee above that limit.

![Windows Send showing a fee, total, returned change and queue status](images/wallet-send.png)

## Follow 5 QBQ from a 10 QBQ balance

Suppose one spendable input holds 10 QBQ. At the usual relay minimum of 1,000 qubits per 1,000 bytes, one byte costs one qubit. One QBQ contains 100,000,000 qubits.

| Part of the payment | Size |
| --- | ---: |
| Transaction overhead | 6 bytes |
| One standard funding input including its signatures | 37,156 bytes |
| Recipient output | 41 bytes |
| Your change output | 41 bytes |
| **Total** | **37,244 bytes** |

| Where the value goes | QBQ |
| --- | ---: |
| Recipient | 5.00000000 |
| Network fee | 0.00037244 |
| Returned to your wallet | 4.99962756 |
| **Accounted for** | **10.00000000** |

The total leaving the wallet is 5.00037244 QBQ. The network fee is about **0.00745%** of 5 QBQ. For a 0.01 QBQ payment with the same size and rate, that fee takes **3.7244%**. This percentage is a way to compare costs. The node computes the fee from the size and rate.

### One small payment

For **0.0004 QBQ** (40,000 qubits) and spendable change, the same base fee is **93.11%** of the amount. The total debited is **0.00077244 QBQ**. To send from one exact input without change you need 77,203 qubits. A balance of just 40,000 qubits cannot cover both the payment and its fee. The node’s default minimum amount for a standard output is 37,156 qubits. Reducing the payment to cover the fee may push the output below that threshold.

![An individual 0.0004 QBQ test payment showing a 93.11% fee](images/wallet-small-payment.png)

### Can the network relay cheaper transfers?

The [isolated admission test](../apps/qubiqoind/tests/node/pool.rs) submitted one payment of 40,000 qubits with change to two Devnet nodes. Both enforced the same 37,156-qubit minimum output. Only one node had its relay rate changed. Each row starts from the same ledger.

| Rate per 1,000 bytes | Network fee | Share of 0.0004 QBQ | Standard node before mining | Standard node after mining |
| ---: | ---: | ---: | --- | --- |
| 1,000 | 0.00037244 QBQ | 93.11% | Accepted | Block valid |
| 100 | 0.00003725 QBQ | 9.3125% | Rejected | Block valid |
| 10 | 0.00000373 QBQ | 0.9325% | Rejected | Block valid |
| 1 | 0.00000038 QBQ | 0.095% | Rejected | Block valid |

For each rate the experimental node rejected a transaction paying one qubit less. Both nodes agreed on the chain tip, recipient and change after mining. **Only the 1,000 rate is the default in this release.** The lower rates are experiments. They need support from relays and miners before wallets can rely on them. The test measures validity and admission. It cannot predict public throughput or resistance to spam.

## Ways to pay less

- **Keep Minimum** if the transaction already fits in the next estimated block. Raising the rate cannot schedule a block.
- **Leave input selection automatic** unless you need specific funds. The wallet tries confirmed inputs first. Each extra standard input adds 37,156 bytes. If a small leftover would raise the fee, the wallet tries a different selection with the same input count to return usable change. Manual selection stays exact.
- **Combine payments to distinct recipients** when making the destinations public together is acceptable. Each added recipient takes 41 bytes. Combining payments can also require more inputs. Compare the final review.

| Recipients | Separate sends | One Q-Split batch |
| ---: | ---: | ---: |
| 2 | 0.00074488 QBQ | 0.00037285 QBQ |
| 10 | 0.00372440 QBQ | 0.00037613 QBQ |
| 100 | 0.03724400 QBQ | 0.00041303 QBQ |
| 1,000 | 0.37244000 QBQ | 0.00078203 QBQ |

These examples assume sufficient funds, one standard input and a change output in each transaction, at the usual minimum. For ten recipients a single batch saves about **89.9%**. Each recipient still gets their full amount.

![Q-Split with one network fee for two recipients](images/wallet-split.png)

## What determines the fee?

The base fee in qubits is `ceil(signed bytes × rate / 1,000)`. If a remainder cannot pay for a change output and reach the minimum spendable change, the review includes it in the fee. An exact payment with one standard input and one recipient uses 37,203 bytes. A 500-qubit remainder on that payment can bring the fee to 37,703 qubits. If a suitable larger input is available, returning change costs just 37,244 qubits and saves 459 qubits.

The [node relay policy](../apps/qubiqoind/src/mempool.rs) determines which payments a node accepts and forwards. [Consensus validation](../crates/qubiqoin-core/src/consensus.rs) governs which transactions a block may include. A lower relay floor would require participating nodes and miners to accept those payments. The stock node can reject an underpriced payment even with an empty queue. This release keeps the network rules intact.

## How to read the estimate

1. Windows checks the selected node’s minimum, the signed size estimate, and the local queue. The wallet uses a floor of 1,000 and an upper bound of 10,000 qubits per 1,000 bytes.
2. The [queue model](../apps/qubiqoin-wallet/src/spend.rs) compares exact fee per byte. Existing transactions win ties. It accounts for block overhead, reserved space, transaction framing and the space left as each block fills.
3. **Next block possible** means the payment fits in the model’s first block. If a higher rate improves the block position, the wallet offers the cheapest rate for that position. **Priority** selects the earliest estimated block within twice the minimum rate, the absolute rate bound and your fee limit. Check the added cost. The wallet checks paid priority again during review, before signing and before submission.
4. A missing, incomplete or inconsistent queue cannot justify a premium. A congested queue with uncertain dependencies also suppresses a prediction. The node lists at most 500 entries. A Light DNA provider can still give a misleading snapshot.
5. For an observed average of 52.6 seconds over 120 intervals the display would estimate about 105 seconds for two blocks or 53 seconds for one. With no sample, it gives no estimate in seconds. Other miners may see different transactions and block intervals vary. Early detection and confirmation are separate events.

For example, in the controlled test with 120 independent transactions of 41,000 bytes at the minimum, a 37,244-byte payment at 1,000 was estimated for the second block. A rate of 1,001 cost **0.00037282 QBQ**, just 38 more qubits, and moved it to the first estimated block. An empty queue left only Minimum available.

## Fast payments and other clients

The [funded channel experiment](spec/fast-vouchers.md) uses a confirmed deposit and pre-signed vouchers. Its local acknowledgement can be fast. Settlement still needs a block. The prototype is test-only. No ordinary Windows fee option activates it.

Android 1.2.6 retains **Standard** and the optional [Q-Express rate](../crates/qubiqoin-client/src/express.rs). That version can quote a rate 25–100% above its base, up to 10,000 qubits per 1,000 bytes. It uses the ordinary blockchain.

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

Enter 2–16 recipients individually
or paste up to **1,000 distinct recipients** in a bulk list. Use one
`address, amount` pair per line, decimal points and up to eight decimal
places. Android accepts up to 32 Q-ID names in one list. Check each resolved
address and amount. The fee is added separately.

A batch creates one public transaction. Look it up in History by its single
transaction ID. Each recipient gets a separate output, and anyone can see
the payments together. All outputs confirm together. Two separately signed
sends have independent IDs and history entries, even if the second spends
change from the first.

With one standard input, 1,000 recipients and change, a transaction is
78,203 bytes. The 1 MiB transaction limit allows up to 27 standard
inputs in this batch. Fragmented balances can require a smaller batch.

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
cargo test --locked --release -p qubiqoin-wallet-core --test wallet ordinary_selection_saves_dust
cargo test --locked --release -p qubiqoin-wallet --lib spend::tests
node --test apps/qubiqoin-wallet/tests/express.test.mjs
cargo test --locked -p qubiqoind --test node -- pool::lower_relay_rates_change_admission_but_not_block_validity --exact
```
