# Payment timing in 1.2.6

One isolated Devnet run on 14 December 2026 used the Windows release programs. No public funds or production wallets were involved. The two receiving wallets shared a test address and the same local node. This measures software behavior on one computer. Internet latency, hardware, input count and node availability can all change the result.

## What the clocks measured

| Milestone | Time from the request to sign | Time from the node event |
| --- | ---: | ---: |
| Node reports transaction | 3,030 ms | 0 ms |
| Full DNA displays Pending | 3,035 ms | 5 ms |
| Light DNA displays Pending | 3,624 ms | 594 ms |

An independent local WebSocket observer timestamped the node's transaction event. The browser timestamped the first update to the visible pending amount in the document. These timings exclude human review, physical screen refresh and time waiting for a block. The sender's status endpoint first reported success after 3,185 ms, sampled at 150 ms intervals. That sample can arrive later than the receiving wallet's notification.

**No payment was spendable at any of these timestamps.** The test started mining only after checking the pending rows. There is no inference about mainnet settlement time. QBQ targets 60 seconds between blocks.

## Single payment check

A separate standard-fee payment of 5 QBQ used one input and a fee of 37,244 qubits. The test used the same programs and instruments with a single recipient through the send planner. The node event arrived at 3,037 ms, Full DNA showed the pending payment at 3,044 ms and Light DNA at 3,719 ms. This was one run on loopback. Pending first appeared 7 ms and 682 ms after the observer saw the transaction.

| Waiting for 5 QBQ | After a block |
| --- | --- |
| ![Pending panel and unmodified available balance](../images/pending-5.png) | ![Confirmation and updated available balance](../images/received-5.png) |

## Checks for the split payment

- A standard-fee Q-Split paid two receiver addresses and one sender address. Each recipient wallet showed 0.03000001 QBQ in one pending row. Its available balance did not increase.
- The Light receiver had payment alerts switched off. Its activity still updated.
- Another view received an empty mempool response throughout. It displayed the verified transaction after mining without inventing a pending receipt.
- On confirmation, the incoming panels on Overview and History cleared. One verified row remained, including after a reload. Narrow-screen and explorer-link checks ran against local fixtures.
- The Receive screen also fell back to periodic checking when provided with an inactive event stream.

## Reproduction

Use [the receipt test](../../apps/qubiqoin-wallet/tests/incoming.py) with the [desktop test harness](../../apps/qubiqoin-wallet/tests/walletctl.py), Python Playwright with Chromium and the optional Python websocket-client package. Set `QUBIQOIN_WALLET_TEST_BIN_DIR` to the extracted Windows programs and `QBQ_STUDIO_DATA` to an isolated funded Devnet fixture created by the desktop end-to-end tests. Set `QBQ_RECEIPT_TIMING=1` for the side observer. Add `QBQ_RECEIPT_SINGLE=1` for the 5 QBQ payment. Run `python -B apps/qubiqoin-wallet/tests/incoming.py` from the repository root.

The harness works on temporary copies. Never use a production wallet as test data.
