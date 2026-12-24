# How much will a QBQ payment cost?

A 1.2.9 wallet can send **0.0004 QBQ for a fee of 0.00000038 QBQ**
when the payment uses one standard input and change and Economy is available.
Check the fee and total on the final review. The Windows **Advanced fee
limit** defaults to 1 QBQ. That is the maximum fee the wallet will allow.
You pay only the fee shown for the transaction.

![Windows Send showing a fee, total, returned change and queue status](images/wallet-send.png)

## Choose a rate

Windows, Android and Chrome 1.2.9 support three rates for ordinary QBQ
payments. One QBQ is 100,000,000 qubits. The rate is in **qubits per
1,000 signed bytes**.

| Choice | Rate | When to use it |
| --- | ---: | --- |
| Economy | 1 | The queue including your payment fits in half of the node's next block template. |
| Standard | 10 | The queue including your payment fits in one template. |
| Compatible | 1,000 | The lower rates are unavailable or you need relay through older nodes. |

The two lower rates depend on upgraded relays and miners. Different nodes
can see different queues. A payment may stay pending longer or fail to
propagate. A node running older software or `--legacy-fees` uses the
Compatible minimum. Older wallets keep receiving the original fee quote
even on an upgraded node. A valid block containing a discounted payment
can still be verified by older nodes.

- **Windows** shows the choices for your payment in **Send** or **Q-Split**.
  A legacy node labels its lowest rate **Minimum**. See below for **Priority**.
- **Android** offers the three rates under **Network fee** in the payment
  form. A rate can become unavailable when the wallet checks the actual
  transaction size.
- **Chrome** checks the public node when loading its rate menu. Refresh
  the rates after a change in availability. A larger payment can exceed
  the displayed starting tier.

If the rate stops qualifying, wait for space or explicitly select a new
rate and review the cost again. A wallet cannot reserve block space. The
[relay rules](spec/mempool-policy.md) limit discounts to payments spending
standard single-owner PAY inputs with full signatures and creating up to
1,001 PAY outputs including change. A send to a resolved Q-ID address can
qualify. Registering or renewing a name has a separate consensus price.

## One small payment

An [isolated Devnet test](../apps/qubiqoind/tests/node/pool.rs) measured
37,244 signed bytes for a **40,000-qubit** payment with change. The
transaction uses six bytes of overhead, one 37,156-byte input including
its signatures, a 41-byte recipient output and a 41-byte change output.

| Rate choice | Fee in qubits | Fee in QBQ | Fee as share of payment | Total leaving wallet in QBQ |
| --- | ---: | ---: | ---: | ---: |
| Economy | 38 | 0.00000038 | 0.095% | 0.00040038 |
| Standard | 373 | 0.00000373 | 0.9325% | 0.00040373 |
| Compatible | 37,244 | 0.00037244 | 93.11% | 0.00077244 |

The test varied relay rates against a legacy peer. That peer declined the
discounted transactions before mining and accepted the valid blocks
afterward. Separate [adaptive tests](../apps/qubiqoind/src/mempool/adaptive_tests.rs)
cover capacity boundaries, concurrent submissions and reorganizations.
These are local checks. Confirmation time and public adoption can vary.

![Chrome review of a 0.0004 QBQ test payment](images/chrome-economy.png)

The base fee is `ceil(signed bytes × rate / 1,000)` qubits. A payment
of 5 QBQ from one 10 QBQ input has the same size as this example. At
Economy, 5 QBQ goes to the recipient, 0.00000038 QBQ goes to the fee and
**4.99999962 QBQ** returns to your wallet. At Compatible, the change is
4.99962756 QBQ.

Each PAY output must still reach **37,156 qubits** (0.00037156 QBQ) under
current relay policy. If a remainder cannot fund usable change, Windows
can include it in the fee at the minimum rate and shows the extra amount.
Android and Chrome stop an Economy or Standard payment if that remainder
would increase the fee. Check the inputs or adjust the payment if appropriate.
With Compatible, check any extra amount included in the review.

One exact input with no change needs only 37,203
signed bytes. At Economy, 40,038 qubits in that input can pay 40,000 qubits
plus the fee. A balance of exactly 40,000 qubits cannot.

## Ways to pay less

- Choose **Economy** when the node supports it and you can tolerate relay
  delays. Raising the rate cannot schedule a block.
- Leave input selection automatic unless you need specific funds. Windows
  tries confirmed inputs first. Each extra standard input adds 37,156 bytes.
  If a small remainder would raise the fee, the wallet tries a different
  selection with the same input count to return usable change. Manual
  selection stays exact.
- Combine payments to distinct recipients when disclosing the destinations
  together is acceptable. Each added recipient costs 41 bytes. Large
  batches can also require more inputs and may cross a fee threshold.

| Recipients in one Q-Split | Signed bytes | Economy fee in qubits | Standard fee in qubits | Compatible fee in qubits |
| ---: | ---: | ---: | ---: | ---: |
| 2 | 37,285 | 38 | 373 | 37,285 |
| 10 | 37,613 | 38 | 377 | 37,613 |
| 100 | 41,303 | 42 | 414 | 41,303 |
| 1,000 | 78,203 | 79 | 783 | 78,203 |

These examples assume one standard input, enough funds to return change
and sufficient queue space for the chosen rate. Ten separate Economy sends
at 38 qubits each cost 380 qubits. One batch costs 38 qubits, saving 90%.

![Q-Split with one network fee for two recipients](images/wallet-split.png)

## How to read the Windows estimate

The [queue model](../apps/qubiqoin-wallet/src/spend.rs) compares actual fee
per byte, with existing entries winning ties. It accounts for block
overhead, reserved space, transaction framing and the space left as each
block fills. **Next block possible** means the payment fits in the first
modeled block. Estimates in seconds depend on observed block intervals.

**Priority** is offered only when a premium improves the estimated block
position. Windows keeps the cheapest rate for each earlier block. The
Priority cap is 20 qubits per 1,000 bytes at an Economy or Standard
floor and 2,000 at a legacy floor. The separate Compatible
choice remains available at 1,000 for older relays. Your absolute fee
limit still applies. Windows checks a paid improvement again before
signing and submission.

For example, a controlled queue with 120 independent 41,000-byte
transactions at 1,000 put a 37,244-byte payment at the same rate in the
second block. At 1,001 the fee was **0.00037282 QBQ**, 38 additional
qubits, and the payment fit in the first estimated block. An empty queue
gives no reason to pay for Priority.

An incomplete or inconsistent queue cannot justify a premium. The node
lists at most 500 entries. A congested queue with uncertain dependencies
can also prevent an estimate. A remote node may give misleading data.
Other miners may see different transactions, and block intervals vary.
A pending notification alone cannot establish confirmation.

The [funded channel experiment](spec/fast-vouchers.md) uses a confirmed
deposit and pre-signed vouchers. The prototype is test-only. It has a
separate acknowledgement step, and settlement still needs a block.

## When change can be reused

On Windows and Android, the [wallet](../crates/qubiqoin-wallet-core/src/wallet.rs)
considers only unspent payments back to its own keys from transactions it fully funded,
including all pending ancestors. A third party's pending deposit and a
jointly funded payout stay unavailable. Reserved or conflicting inputs
cannot contribute twice.

The [client](../crates/qubiqoin-client/src/change.rs) compares the node's
network and tip with the wallet's verified scan. It checks the exact signed
bytes of each required parent, its pool status, output values, addresses
and spending links. A missing or mismatched parent blocks its branch.
Stale or failed checks cannot authorize spending. The wallet rechecks
payment inputs before signing and submission. Chrome uses confirmed inputs.

A Compatible child spending change from an unconfirmed Economy or Standard
payment still depends on that earlier payment. A node missing the parent
cannot validate the child. Paying a higher rate for the child alone cannot
make an older relay accept its discounted parent. Wait for confirmation or
use independent confirmed inputs.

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
cargo test --locked --release -p qubiqoin-wallet-core --lib relay::
cargo test --locked --release -p qubiqoind --lib adaptive_tests::
cargo test --locked --release -p qubiqoin-client --lib change::
cargo test --locked --release -p qubiqoin-wallet-core --test wallet ordinary_selection_saves_dust
cargo test --locked --release -p qubiqoin-wallet --lib spend::tests
node --test apps/qubiqoin-wallet/tests/express.test.mjs
cargo test --locked -p qubiqoind --test node -- pool::lower_relay_rates_change_admission_but_not_block_validity --exact
```
