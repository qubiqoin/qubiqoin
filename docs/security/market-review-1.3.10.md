# QBQ 1.3.10 market security review

This internal source review covers the Mainnet QBQ/BTC request path. Its scope excludes independent certification, live infrastructure, installed binaries and the security of a compromised device.

## What a request authorizes

**A signed request or match locks zero BTC and zero QBQ.** It records interest on the [public board](../public-market.md). The market signature covers the action and its terms. It grants no authority to spend a transaction output. Cancellation closes the request and requires no blockchain refund. Never send coins directly based on a listing, match, receipt or screenshot.

An independent client, including a command-line client, can submit valid signed interest without proving a balance. Another device can spend the same coins separately. A node enforces the spending conditions of actual outputs. The public request creates no such conditions. A wallet limit cannot guarantee funding across clients.

## Where checks apply

| Boundary | Controls and limits |
| --- | --- |
| [Desktop](../../apps/qubiqoin-wallet/src/market.rs) | The native wallet checks capacity before signing and again before a new submission. It keeps the signed event in native memory and gives the webview a temporary ticket tied to the exact action and current unlock session. A retry can acknowledge the same recorded event. |
| [Request budget](../../apps/qubiqoin-wallet/src/market/capacity.rs) | Open and matched obligations count once per paying asset, including offline requests. QBQ requires a ready node and a wallet scan matching the refreshed tip. The built-in BTC account requires a confirmed balance check less than 30 seconds old. [Bitcoin payment reviews](../../apps/qubiqoin-wallet/src/bitcoin.rs) also bind to the wallet and unlock session. |
| [Chrome](../../integrations/chrome/README.md) and website | Chrome checks eligible QBQ through a public node. It supports the QBQ-paying side and cancellations. It sends no maker check-ins. The website prepares unsigned drafts. Its optional budget stays local. |
| [Relay](../../apps/qubiqoin-market/src/book.rs) | The server verifies signed events, serializes updates, permits one distinct taker and limits cancellation to participants. Exact retries preserve recorded outcomes. New matches require a signed maker check-in less than 90 seconds old. A restart clears availability. Cancellation and receipt retries remain possible. |
| [Feed](../../apps/qubiqoin-wallet/src/market/snapshot.rs) | Clients require settlement off, empty funded orders and trades, a null verified price and agreement between active requests and activity. A consistent feed can still omit records from both lists. Quotes and check-ins cannot prove liquidity. |

## Release risks and settlement gates

Older clients may display requests that the relay will decline to match. A Chrome maker needs a compatible desktop wallet checking in for the same market ID. Relay quotas limit activity per signing identity. One person can hold multiple identities. Concurrent devices, changing balances and incomplete provider data can invalidate a request budget.

Keep Mainnet settlement disabled. The [V3 test-network design](../swap-v3.md#remaining-risks) still has risks from early secret disclosure and competing claim and refund spends. A participant could lose the full payment. Before considering real funds, require independent verification of both deposits, durable cross-device reservations, reorganization-aware spend tracking, fee recovery, unattended claim and refund handling, outage testing and independent review.

## Targeted offline checks

Run from the repository root with dependencies cached. These checks cover local rules and fixtures. They cannot establish live settlement safety.

```sh
cargo test --offline --locked -p qubiqoin-market
cargo test --offline --locked -p qubiqoin-wallet-core --lib market::tests
cargo test --offline --locked -p qubiqoin-wallet --lib market::
cargo test --offline --locked -p qubiqoin-wallet --lib bitcoin::tests::review_commits_to_inputs_recipient_change_and_fee -- --exact
node --test integrations/chrome/market.test.mjs website/tests/market-window.test.mjs
```
