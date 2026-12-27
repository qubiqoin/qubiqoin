# QBQ / BTC · Public requests and Quick Swap

[Open Exchanger](https://qubiqoin.com/exchange/) · [Quick Swap](https://qubiqoin.com/exchange/#quick) · [Read the feed](https://api.qubiqoin.com/v1/market) · [V3 tests and remaining risks](swap-v3.md)

Anyone can compare public requests. Windows can publish, match or cancel requests. Chrome can sign requests that offer QBQ and cancel existing requests. Use Windows for the BTC-paying side. Only the wallet holder can sign for their market ID. The relay is a centralized communication service. It holds no deposits and can be unavailable or hide messages.

> [!WARNING]
> **Mainnet atomic settlement is unavailable.** A request records interest. A match reserves neither asset. Neither operation proves a balance or creates a contract. Never pay someone directly on the strength of a request, screenshot or chat message.

You pay no network fee to publish, match or cancel a public request. The signature authorizes a message to the market relay. It neither spends QBQ nor broadcasts a Bitcoin transaction. The [QBQ payment rates](q-express.md) apply when sending coins. They leave settlement and the terms of existing contracts unchanged.

## Size and availability

**Trade** on Windows uses the spendable QBQ balance for sales and a recently checked BTC balance for purchases. Use the percentage slider, shortcuts such as 30% and 50%, or Max beside the amount you pay. Choose USD to enter a dollar total with up to two decimal places. Conversion rounds down to eight BTC decimal places. A refresh never reprices the draft. Check the BTC amount in review. When an entered quote expires, explicitly convert again or switch to BTC. A new amount can change the other field. Check both amounts before signing. Chrome can size a QBQ sale. The website accepts an optional local budget. If you set one, correct any invalid or excessive amount before copying the draft. Quick Swap percentages use the largest combination of up to three eligible whole requests.

Windows 1.3.5 sellers can opt into two, three or four separately signed lots. A draft ending in `720h x3` proposes three 30-day lots. A sale of 12 QBQ for 0.00012000 BTC can become three requests for 4 QBQ against 0.00004000 BTC each. Any indivisible remainder goes to the first lots. Each request must meet the minimums. Each can be matched or cancelled independently. Publication is sequential. Earlier lots stay active if a later one fails. Check Activity before retrying.

Publishing on Windows starts automatic signed check-ins for the active, unlocked wallet. A check-in covers that market ID’s open and matched requests, including while minimized. Switching wallets, locking, idle lock and exit stop renewal. An observed signal expires within 90 seconds. **Unknown** means the relay has no usable signal, including after a relay restart. **Online only** starts checked in Windows, Chrome and the public order book. Clear it to see all requests. Quick Swap and best-price suggestions require a current check-in. Chrome sends no check-ins. A signal can reveal when the wallet is active. It proves neither a balance nor a future response.

## Read the balance strip

On Windows, the chart, order book and ticket stay in place. Use **Activity** to filter by request ID or select **Mine**. Open **Settlement & refunds** to review active requests. Press **Esc** or select the close button to return to your draft. A request ID identifies a message on the relay. It cannot be used as a Bitcoin transaction ID.

![Sample BTC request budget on Windows](images/wallet-exchanger-balance.png)

| Example field | Amount | Meaning |
| --- | ---: | --- |
| Bitcoin · Confirmed balance | 0.00100000 BTC | Last confirmed balance of the built-in account |
| Buy requests | 0.00080000 BTC | What this wallet has already offered, counting each active request once |
| For new requests | 0.00020000 BTC | The amount Max can put in the next buy request before fees |
| Locked by requests | 0 BTC | No Mainnet contract was funded |

The example assumes a fresh balance, no other commitments and a BTC/USD quote of $49,870. The newly available amount is worth about $9.97. If the request expires or is cancelled, that amount returns to the request budget without a blockchain refund. The BTC wallet balance changes only when chain activity changes it.

A dash indicates that a value cannot be calculated. Refresh the built-in account or enable its live checks to use the BTC limit. Those checks share your public Bitcoin address and IP with Blockstream. A Bitcoin Core balance belongs to a separate account and cannot size a public buy request. A separate payment can reduce the amount available to cover your requests. Check **Activity** before sending.

### How much can I request?

Windows 1.3.8 and later subtract every unexpired open or matched amount you owe on the paying side from your confirmed spendable balance. A maker buying QBQ and a taker matching a QBQ sale both owe BTC. The reverse side owes QBQ. Each lot counts once even when it also appears in Activity. Offline lots still count. Cancellation or expiry removes that request from the calculation. Max sizes the new request before network fees.

For example, at $50,000 per BTC, a $50 buy uses 0.001 BTC of the request budget. With 0.002 BTC confirmed, Max for another buy becomes 0.001 BTC. The original 0.002 BTC remains in your wallet. The comparison uses integer asset amounts, so a change in the USD quote cannot free room.

Windows checks the public book again on submission. The BTC check must be less than 30 seconds old. For QBQ, immature rewards, pending change, reserved inputs and contract outputs are excluded. Chrome checks eligible QBQ through the public node, which can see your address and IP. It has no Bitcoin balance and cannot sign new BTC-paying requests. Cancellations work without a balance check.

These are wallet checks. Concurrent devices, other clients, later spends and an incomplete relay feed can invalidate the estimate. The relay does not independently check coins. No request can count as a funded order or a settled trade. The [test-network V3 flow](swap-v3.md) checks actual deposit outputs separately.

## Publish from Windows

1. In **Exchanger → Trade**, choose **Buy QBQ** or **Sell QBQ** and enter both totals. The Bitcoin amount is for the whole request.
2. To copy a current rate once, choose **Use best ask** when buying or **Use best bid** when selling. The wallet excludes your own requests. Entering a QBQ quantity first scales the total down to a whole satoshi when buying or up when selling. Entering only BTC or USD preserves that budget and fills in the QBQ amount. Leave both inputs empty to copy both totals. A market update never reprices your draft.
3. Select 1, 6, 12 or 24 hours, or 3, 7, 14 or 30 days. The default is 24 hours. Choose **Review request**. Check the side, both totals and expiry, then confirm with the wallet password. **Sign and submit** publishes a signed public message.
4. To respond to an open request, use its **Buy** or **Sell** action in the order book. The wallet checks the original terms before showing the match review. Check the amounts before signing. **Activity** also provides details, proof verification and cancellation.

The [public page](https://qubiqoin.com/exchange/) accepts the same **Trade** inputs. Choose **Copy draft for wallet** and paste the plain text into **Request ID, link or draft** in the Windows order book. Choose **Find** to import it on Windows 1.3.3 or newer. The clipboard keeps the original hour notation. For example, 30 days appears as `720h`. Version 1.3.2 accepts the four original choices through 24 hours. The page has no wallet identity and may include your own requests. Review every field again, especially if another program may have changed the clipboard. Importing a draft neither signs it nor submits it.

## Duration, expiry and cancellation

A request can remain open for at most **30 days** from the signed creation time. The unsigned draft shows an estimated UTC expiry. Review sets the absolute timestamp, so the final review takes priority. Signing later does not extend it. A match or cancellation repeats the original expiry and cannot renew the request. To change the terms, cancel the original and publish a new one.

Existing requests retain their signed expiry. Earlier wallets may display a longer request but reject its proof. Both parties should update to 1.3.3 before matching or cancelling requests longer than one day. A closed request can still appear in activity until 24 hours after the original expiry. Others may archive it indefinitely.

## Read the chart

- **Depth** adds up open requests by rate on each side. The buy and sell percentages below the chart use current QBQ quantities. An unfunded request can change these percentages without any transfer.
- **7D** and **30D** show the relay’s last observation of the best requested bid and ask on each UTC day. Today can change. Missing dates and missing sides remain gaps. The chart starts with the observations actually recorded by the relay.
- Switch **BTC** to **USD** to use the BTC/USD rate saved with each observation. A missing or stale historical rate leaves a gap in the USD view. Hover or focus the chart and use the left and right arrow keys to inspect values.
- The order book filters **All**, **Buy** and **Sell** refer to the maker’s side. The action on a row shows your opposite side and approximate time remaining. Use the exact timestamp on the review screen.

## Read a dollar price

The market feed includes an automatic BTC/USD estimate when enough sources agree. **Quick Swap** accepts dollar amounts when that estimate is current. An expired quote hides dollar conversions and clears the dollar input so it cannot be read as BTC.

| Display | What it means |
| --- | --- |
| Best sell request | Lowest asking rate for one QBQ |
| Best buy request | Highest bid for one QBQ |
| Total BTC | The entire Bitcoin amount in that signed request |
| QBQ / BTC | A verified reference that stays blank without sufficient settled trades |

The [market relay](../deploy/market/README.md) uses an isolated collector to check [Bitstamp](https://www.bitstamp.net/api/), [Kraken](https://docs.kraken.com/api-reference/market-data/get-recent-trades) and [Gemini](https://developer.gemini.com/trading/rest-api/market-data/list-trades) every 30 seconds. The relay receives your IP address when you read the market. The price sources see the collector’s IP. The wallet sends them no address, ID, balance or amount. At least two distinct sources must agree within 2%. Every contributing timestamp must be less than 120 seconds old. Ambiguous pairs are discarded.

Checking your own Bitcoin balance is separate. **Enable live balance** saves consent for the selected wallet to share its public Bitcoin address and IP with Blockstream, then checks automatically while the relevant view is open. **Stop live balance** stops those checks.

For example, a request for 5 QBQ against 0.0001 BTC at an illustrative BTC/USD price of $60,000 would show $6 total and $1.20 per QBQ. The signed amount remains 0.00010000 BTC. Dollar budgets round down to eight BTC decimal places. Prices may change between selection and review. Recheck the actual BTC and QBQ amounts before signing.

## Find an amount

1. Choose **Buy QBQ** to compare sell requests, or **Sell QBQ** to compare buy requests.
2. Enter an amount in QBQ, BTC or, when available, USD. For example, buying with a BTC amount sets a spending limit. Buying with a QBQ amount sets a target quantity. The calculation stays on the device.
3. Check both totals. **Open interest** is the sum of eligible requests. **Funded** measures eligible contract liquidity. In this release that value is zero on the public market, even when requests are present. An unavailable feed does not establish zero liquidity.
4. Compare each component price and expiry. The wallets exclude their own ID, previously matched requests and expired or cancelled entries. The public page has no wallet identity and can include your requests.
5. Select a component to see its full terms. Each match is independent. One participant may withdraw before another request is matched. After any change, read the board again.

### How the calculator chooses

The wallets compare integer qubits and satoshis. Each coin has 100,000,000 base units. The rate shows BTC per QBQ with a USD estimate when current. The calculator marks repeating decimals with an approximation sign. The wallet keeps the original integer totals for review and signing.

Windows examines combinations of up to three whole requests. It maximizes the quantity covered without going over the input, then chooses the best total price and breaks any remaining tie using fewer signatures. For example, two requests for 4 and 6 QBQ at 1,000 sat each per QBQ beat a single 10 QBQ request at 1,050 sat per QBQ. Max uses the largest feasible combination, which may be smaller than total open interest.

Chrome and the website still prefer an exact single request. Otherwise the calculator tries combinations of up to three whole requests, minimizes the remainder and uses the best total price on ties. It never splits a signed amount. A larger alternative appears separately and requires its own review.

| Example only · Buy 10 QBQ | Requested price | Result |
| --- | ---: | --- |
| 6 QBQ for 6,000 sat | 1,000 sat/QBQ | First part |
| 4 QBQ for 4,400 sat | 1,100 sat/QBQ | Second part |
| 12 QBQ for 10,800 sat | 900 sat/QBQ | Larger than the requested amount |

The first two requests total 10 QBQ for 10,400 sat. If the second request expires, 6 QBQ remain within the target and 4 QBQ are unmatched. This hypothetical calculation excludes fees and is not a market quote.

## After a disconnection

**Online** reports a signed check-in. It reveals no balance and proves no payment. The relay requires a current signed check-in when accepting a new match. Restarting the relay clears presence. Clear **Online only** to see unknown and offline requests. They remain ineligible for new matches until the maker checks in. Participants can still cancel, and identical retries of already recorded actions retain their original outcome. A match records interest only.

| Situation | What to do |
| --- | --- |
| Windows wallet minimized | Leave the active wallet unlocked if you want its authorized check-ins to continue. The idle lock still applies. |
| You switched, locked or restarted | Activate and unlock the original wallet. Open Exchanger once to discover older requests. The wallet verifies the maker signature before resuming check-ins. Do not republish. |
| Submission interrupted | Check **Activity** for the original ID. Retry the identical signed message only while valid. A repeated receipt cannot reopen a cancelled request. |
| Counterparty disappeared after matching | Open **Settlement & refunds** and select the match. Either participant can cancel before expiry without the other party. The relay must be reachable. |
| Missing or expired check-in | The default filter hides the row. **Your requests** and **Settlement & refunds** still list active requests for their participants. A missing feed is distinct from an empty list. |

No public request takes a deposit. A separate payment cannot be reversed by cancellation. Test-only swap tickets have different rules. Save the ticket, transaction identifiers and recovery data, then recheck both chains after reconnecting. A deadline alone does not broadcast a refund. The [V3 recovery observer](swap-v3.md) has no unattended broadcaster.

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

In Windows, open a request in **Activity** and choose **Verify signatures**, or use **Console** and run `verifyrequest` followed by the 64-character request ID. Use `getmarketinfo` for the current public feed. The client checks the publication ID, both signature schemes, participant roles, totals and expiry. A valid proof cannot establish that the relay returned every later event.

| Read-only endpoint | Information |
| --- | --- |
| [GET /v1/market](https://api.qubiqoin.com/v1/market) | Mainnet, QBQ/BTC, version, timestamp, requests, activity, funded orders, trades, settlement status, optional daily observations, BTC/USD estimate and verified price |
| `GET /v1/market/{request_id}` | Signed publication and any recorded match or cancellation |

The [wallet signing module](../crates/qubiqoin-wallet-core/src/market.rs) derives a dedicated identity from the wallet's recovery material and signs a domain-separated digest with ML-DSA-87 and SLH-DSA-SHAKE-256s. Publication links public amounts, timestamps, keys and signatures to a persistent market ID. Anyone can archive them. The relay can observe IP addresses. No balances, payment keys, private messages or address fields are required. Never paste recovery words into a website.

The feed refreshes roughly every 15 seconds while visible. The relay accepts signed lifetimes from 600 to 2,592,000 seconds, inclusive. The wallet offers a shorter list of presets. Signed actions have a 90-second clock tolerance. A wallet can participate in up to eight active requests and publish up to 32 per day. A maker with 64 publications still retained by the relay must wait for a record to age out before publishing another. Cancelling or matching a request does not remove it from this retained count. These limits do not shorten existing requests. The relay serves up to 1,024 records and removes each from public results 24 hours after expiry. Local disk cleanup can occur later. A network error is distinct from an empty feed.

## Price and contracts

Unfunded requests have no weight in the [price calculation](spec/echange-price.md). This API version reports no verified price or settled trades. The existing [test swap tickets](spec/echange-protocol.md) and their original refund conditions are separate. A future funded market needs two-chain verification, durable recovery after disconnection and a way to handle competing spends, chain reorganizations and changing fees. The [V3 experiment](swap-v3.md) tests a separate seven-week seller prelock before Bitcoin funding. No consensus rule has changed.
