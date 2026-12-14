# QBQ / BTC · Public requests and Quick Swap

[Open Exchange](https://qubiqoin.com/exchange/) · [Quick Swap](https://qubiqoin.com/exchange/#quick) · [Read the feed](https://api.qubiqoin.com/v1/market) · [V3 tests and remaining risks](swap-v3.md)

Anyone can compare public requests. Windows and Chrome 1.2.9 can publish, match or cancel them. Only the wallet holder can sign for their market ID. The relay is a centralized communication service. It holds no deposits and can be unavailable or hide messages.

> [!WARNING]
> **Mainnet atomic settlement is unavailable.** A request records interest. A match reserves neither asset. Neither operation proves a balance or creates a contract. Never pay someone directly on the strength of a request, screenshot or chat message.

You pay no network fee to publish, match or cancel a public request. The signature authorizes a message to the market relay. It neither spends QBQ nor broadcasts a Bitcoin transaction. The [QBQ payment rates](q-express.md) in version 1.2.9 apply when sending coins. They leave settlement and the terms of existing contracts unchanged.

## Read a dollar price on Windows

Choose **Enable USD** in Exchange, or select **USD** in Quick Swap. This setting lasts until you turn it off, switch wallets or lock. If the BTC/USD quote goes stale, switch to BTC or QBQ. Changing currency clears the input to prevent reinterpreting a dollar amount as bitcoin.

| Display | What it means |
| --- | --- |
| Bitcoin / USD | A recent estimate of dollars for one BTC |
| Best sell request | Lowest asking rate for one QBQ |
| Best buy request | Highest bid for one QBQ |
| Total BTC | The entire Bitcoin amount in that signed request |
| QBQ / BTC | A verified reference that stays blank without sufficient settled trades |

The wallet checks recent [Bitstamp](https://www.bitstamp.net/api/), [Kraken](https://docs.kraken.com/api-reference/market-data/get-recent-trades) and [Gemini](https://developer.gemini.com/trading/rest-api/market-data/list-trades) public prices directly. Providers see your IP address. No wallet address, ID or amount is sent. At least two distinct fresh sources must agree within 2%. A source timestamp must be less than 120 seconds old. Ambiguous pairs are discarded.

For example, a request for 5 QBQ against 0.0001 BTC at an illustrative BTC/USD price of $60,000 would show $6 total and $1.20 per QBQ. The signed amount remains 10,000 satoshis. Dollar budgets round down to whole satoshis. Prices may change between selection and review. Recheck the actual BTC and QBQ amounts before signing.

## Find an amount

1. Choose **Buy QBQ** to compare sell requests, or **Sell QBQ** to compare buy requests.
2. Enter an amount in QBQ or BTC. For example, buying with a BTC amount sets a spending limit. Buying with a QBQ amount sets a target quantity. The calculation stays on the device.
3. Check both totals. **Open interest** is the sum of eligible requests. **Funded** measures eligible contract liquidity. In this release that value is zero on the public market, even when requests are present. An unavailable feed does not establish zero liquidity.
4. Compare each component price and expiry. The wallets exclude their own ID, previously matched requests and expired or cancelled entries. The public page has no wallet identity and can include your requests.
5. Select a component to see its full terms. Each match is independent. One participant may withdraw before another request is matched. After any change, read the board again.

### How the calculator chooses

The wallets compare integer qubits and satoshis. Each coin has 100,000,000 base units. The rate shows satoshis per QBQ, rounded for display. The wallet keeps the original integer totals for review and signing.

Windows examines combinations of up to three whole requests. It maximizes the quantity covered without going over the input, then chooses the best total price and breaks any remaining tie using fewer signatures. For example, two requests for 4 and 6 QBQ at 1,000 sat each per QBQ beat a single 10 QBQ request at 1,050 sat per QBQ. Max uses the largest feasible combination, which may be smaller than total open interest.

Chrome and the website still prefer an exact single request. Otherwise the calculator tries combinations of up to three whole requests, minimizes the remainder and uses the best total price on ties. It never splits a signed amount. A larger alternative appears separately and requires its own review.

| Example only · Buy 10 QBQ | Requested price | Result |
| --- | ---: | --- |
| 6 QBQ for 6,000 sat | 1,000 sat/QBQ | First part |
| 4 QBQ for 4,400 sat | 1,100 sat/QBQ | Second part |
| 12 QBQ for 10,800 sat | 900 sat/QBQ | Larger than the requested amount |

The first two requests total 10 QBQ for 10,400 sat. If the second request expires, 6 QBQ remain within the target and 4 QBQ are unmatched. This hypothetical calculation excludes fees and is not a market quote.

## Follow one request

```mermaid
flowchart LR
  A[Local terms] -->|Review and sign| B[Open]
  B -->|First valid counterparty| C[Matched]
  C -->|Either participant| D[Cancelled]
  B -->|Maker| D
  B -->|Time limit| E[Expired]
  C -->|Time limit| E
  D --> F[Public history]
  E --> F
```

- **Publish** signs a direction from the maker's perspective, both totals, creation and expiry times and a fresh nonce. The wallet never asks for a payment to publish.
- **Match** signs the exact original terms and request ID. The maker cannot match their own request. The relay processes one accepted change at a time and persists it before sending the acknowledgment.
- **Cancel** withdraws active interest. The maker can cancel an open request. Either participant can cancel a matched request. It cannot be reopened. No refund is due because no money moved.
- **Connection lost** means the reply might have been lost after the relay saved the event. Check Activity or retry the identical signed event while valid. Do not submit a second publication to test connectivity.

## Verification and privacy

In Windows, open a request and choose **Verify signatures**, or use **Console** and run `verifyrequest` followed by the 64-character request ID. Use `getmarketinfo` for the current public feed. The client checks the publication ID, both signature schemes, participant roles, totals and expiry. A valid proof cannot establish that the relay returned every later event.

| Read-only endpoint | Information |
| --- | --- |
| [GET /v1/market](https://api.qubiqoin.com/v1/market) | Mainnet, QBQ/BTC, version, timestamp, requests, activity, funded orders, trades, settlement status and verified price |
| `GET /v1/market/{request_id}` | Signed publication and any recorded match or cancellation |

The [wallet signing module](../crates/qubiqoin-wallet-core/src/market.rs) derives a dedicated identity from the wallet's recovery material and signs a domain-separated digest with ML-DSA-87 and SLH-DSA-SHAKE-256s. Publication links public amounts, timestamps, keys and signatures to a persistent market ID. Anyone can archive them. The relay can observe IP addresses. No balances, payment keys, private messages or address fields are required. Never paste recovery words into a website.

The feed refreshes roughly every 15 seconds while visible. The relay accepts new requests with a lifetime of 10 minutes to 24 hours. Signed actions have a 90-second clock tolerance. A wallet can participate in up to eight active requests and publish up to 32 per day. The relay serves up to 1,024 records and removes each from public results 24 hours after expiry. Local disk cleanup can occur later. A network error is distinct from an empty feed.

## Price and contracts

Unfunded requests have no weight in the [price calculation](spec/echange-price.md). This API version reports no verified price or settled trades. The existing [test swap tickets](spec/echange-protocol.md) and their original refund conditions are separate. A future funded market needs two-chain verification, durable recovery after disconnection and a way to handle competing spends, chain reorganizations and changing fees. The [V3 experiment](swap-v3.md) tests a separate seven-week seller prelock before Bitcoin funding. No consensus rule has changed.
