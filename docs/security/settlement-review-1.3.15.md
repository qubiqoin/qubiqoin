# QBQ / BTC settlement review for 1.3.15

**Mainnet settlement remains unavailable.** Windows can commit real money to an owner-only lock. Two matching quotes do not give either participant a right to spend the other deposit. Do not fund these locks to buy or sell coins.

## What a password can authorize

| Action | Actual effect |
| --- | --- |
| Fund a new bid | The [Bitcoin script](../../apps/qubiqoin-market/src/collateral/bitcoin.rs) checks a time lock and the buyer's signature. Only that owner controls the locked BTC. |
| Fund a new ask | The [QBQ verifier](../../apps/qubiqoin-market/src/collateral/qbq.rs) expects a one-key timestamp policy committed to the seller's key. Only that owner controls the locked QBQ. |
| List, reserve or cancel | The [signed intent](../../crates/qubiqoin-wallet-core/src/locked_quote.rs) changes the [relay journal](../../apps/qubiqoin-market/src/collateral/journal.rs). A reservation closes two opposite whole quotes with equal totals. It creates no transaction. |
| Return a wallet-created deposit | The [return worker](../../apps/qubiqoin-wallet/src/market/funding.rs) can submit the owner's signed return after maturity, including after cancellation, expiry, reservation or failed listing. The owner pays network fees. |

For a new Bitcoin lock, the threshold is the review time plus the selected lifetime and one day. Bitcoin median time must pass that threshold. [BIP 65](https://github.com/bitcoin/bips/blob/master/bip-0065.mediawiki) and [BIP 113](https://github.com/bitcoin/bips/blob/master/bip-0113.mediawiki) describe the checks. New QBQ locks use 50 days, leaving a day to satisfy the 49-day minimum at admission. Neither cancellation nor a password can shorten these on-chain conditions.

The wallet saves and verifies the signed return before submitting a deposit. A local backup can therefore exist even if funding failed. Check the deposit ID on its chain before retrying. Keep a separate encrypted recovery copy away from the device. The worker needs the original wallet selected, unlocked and connected. QBQ returns require synchronized Full DNA. Outages, fee changes and reorganizations can delay return. Check the return transaction on its own chain.

## Why reservations cannot become trades

The [V3 experiment](../../crates/qubiqoin-swap/src/v3.rs) requires fresh matched contracts, a buyer recovery packet and separate deadlines after the seller's initial hold. Its Mainnet mode supports offline reconstruction and verification only. The [wallet observer](../../apps/qubiqoin-wallet/src/observer/v3.rs) scans Bitcoin regtest history up to height 4,096. The public quote feed cannot supply that spend history. A public key can identify activity on the book, but cannot prove a completed trade or identify a unique person.

Before enabling settlement, require a separately reviewed agreement for both chains, durable reservation and recovery across restarts, detection of pending and confirmed spends through reorganizations, and a tested fee and outage recovery plan. In particular, a Bitcoin claim can disclose a secret before confirmation, and a late QBQ claim can compete with a refund. See [V3 remaining risks](../swap-v3.md#remaining-risks). Count a settled trade only after validating both claim spends. Recheck that status after a chain change.

## Checks and limits

The review used disposable keys and synthetic observations. The following checks passed without broadcasting a transaction or starting a node. They cannot establish live settlement or guarantee a refund time.

| Test selection | Passed | Coverage |
| --- | ---: | --- |
| `cargo test --offline --locked -p qubiqoin-market -- collateral::` | 22 | Exact scripts and amounts, stale evidence, confirmation count, reservation across restart, cancellation |
| [Swap escrow tests](../../crates/qubiqoin-swap/src/escrow.rs) | 9 | Conflicting records, incomplete recovery data, deadlines and reorganizations |
| [Bid tests](../../crates/qubiqoin-swap/tests/bid.rs) | 4 | Cancellation, matched deposit, rejected Mainnet request and simulated buyer recovery |
| [Two offline V3 tests](../swap-v3.md#reproduce-the-offline-checks) | 2 | Chain identities and a Bitcoin-only refund after restart |

## Single approval and recovery checks

- The native handler accepts one reviewed ID and a one-use token bound to the selected wallet. The previous separate sign and fund calls are rejected. Incorrect passwords, a different ID, an expired review, a wallet switch or a failed backup prevent funding.
- The automatic backup is under `quote-backups` in the wallet data directory. Windows reads it back and checks the signed return before submitting the parent. The export omits the BTC funding witness. A restored copy cannot authorize a new deposit. A file can exist even when no deposit reached a node.
- A new QBQ file includes the receive key path. Imports reject a different account, a different purpose or a key ID that does not match the lock. The wallet only expands a small gap. Sync the original wallet first for a more distant key. Older files without a recorded path remain readable.
- A lost network response means the result may be unknown. Check the original transaction before trying again. A copy on the same device cannot protect against losing the device. Store a separate encrypted copy and keep the recovery words safe.

The Windows wallet library passed 185 tests with three optional tests skipped. The relay passed 29 tests. Browser checks covered both sides of the ticket, double clicks, cancelling, a failed backup and a lost response. The active wallet ranking clears on stale observations. This is an internal review, with no live-fund deposit or cross-chain payment.
