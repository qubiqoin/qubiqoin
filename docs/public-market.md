# QBQ / BTC · Locked quotes and earlier requests

[Open Exchanger](https://qubiqoin.com/exchange/) · [Live checks](https://api.qubiqoin.com/v1/market/locked) · [Admission and limits](security/market-locked-quotes.md)

**No Mainnet execution.** The relay lists quotes tied to existing time locks. You can reserve two matching quotes together. This only closes the two records. Neither owner can take the other person's funds. Never send a separate payment to settle a quote or unlock a deposit.

## Read the 1.3.13 Exchanger screen

- **Price per QBQ** groups current offers into 15-minute, hourly, four-hour or daily candles. Depth shows cumulative quantities. The amounts describe offers that are still open. A cancellation can therefore change a past candle. The chart is not a history of executed prices. USD uses the current conversion rate where available.
- **Order book** lists the lowest asks and highest bids first. The two lists scroll separately. Use the ID field to filter the book. Select a row to inspect the corresponding lock.
- **Trade** calculates the implied price. Copy both exact amounts with **Use best ask** or **Use best bid**. The Windows balance presets help with planning. The signature review still requires an eligible existing output.
- **Quick Swap** finds an exact whole quote for inspection. It cannot make a payment, split a lock or execute a swap.
- **Request archive** keeps earlier unfunded records separate. Expand it to review or cancel an old request.

## Check an existing lock

1. Open **Exchanger** in Windows 1.3.13. The website and Chrome also display the book. Both network indicators must be ready for quotes to appear. An empty book means there are no visible, recently checked quotes.
2. Use **List existing lock** only if you already control a qualifying output and have a separate recovery procedure. Ordinary Bitcoin deposits, spendable QBQ and height-based vaults do not qualify. The Exchanger cannot create or recover these time locks. Do not lock money to try this feature.
3. A bid needs an existing Bitcoin output with the exact buyer key, amount and time condition. An ask needs an existing single-owner, backed-up QBQ time lock with at least 49 days remaining at acceptance. Each output must have six confirmations. Expiry must precede the lock opening.
4. Check the full amount of each asset, output, public details and expiry before signing. A single output can back only one listing, even if you cancel it. The relay rechecks the chain. An unconfirmed response does not prove publication.
5. A reservation requires two opposite, open quotes with identical totals. It removes both from the book. No partial fills, execution, payment, early unlock or automatic refund can follow from this action.

Closing the wallet never overrides an on-chain time lock. After a disconnect check the [receipt endpoint](security/market-locked-quotes.md#read-the-result) for your quote. A receipt only records relay activity. Keep the original contract, backups and access to the original spending tools. When the lock matures, its owner still has to spend the output under the original rules.

## Earlier requests

[Archive feed](https://api.qubiqoin.com/v1/market) · [Archive security review](security/market-cancel-only.md)

The earlier V1 archive accepts participant cancellations only. Archived records can never appear in the new book.

> [!WARNING]
> **Never pay a counterparty or an unlocking fee for an archived request.** No QBQ or BTC was locked. The archive cannot refund a payment you sent separately. Keep recovery words and wallet passwords off websites.

## Find your request

Open the [request archive](https://qubiqoin.com/exchange/) and search for the request ID. Select a record to copy the full 64-character ID. This identifies the original signed message. To track an actual payment, look up its transaction ID in your wallet’s transaction history.

| Record | Meaning | What you can do |
| --- | --- | --- |
| Archived · open | One person signed the original request | The maker can cancel before expiry |
| Archived · matched | A second participant signed the same terms | Either participant can cancel before expiry |
| Cancelled | The relay recorded a participant’s withdrawal | Inspect the cancellation while retained |
| Expired | The original deadline passed | No action is required |

The original signed lifetime was between ten minutes and 30 days. Each separately signed lot has its own ID. Neither a match nor a cancellation extends the original expiry.

## Cancel from your wallet

1. Open the original wallet in an updated Windows or Chrome installation. Select **Exchanger**. The website can show a record but cannot sign for you.
2. Locate the same ID. In Chrome, open your market ID to see **My requests**. Check the full ID, side, QBQ and BTC amounts and original expiry against your records.
3. Review the cancellation. Confirm only if you recognize the request. Sign inside the wallet. Cancellation requires no balance lookup, network fee or approval from the other participant.
4. Refresh the archive and check for **Cancelled**. Repeat for any other lots you want to close. A closed request cannot reopen.

If you no longer have access to the signing wallet, the request expires on its original schedule. There is no deposit to recover. An older wallet may show obsolete controls or an empty book. [Update the wallet](wallet-guide.md#update-an-existing-wallet) to inspect the archive.

## Read the balance strip

Suppose the Bitcoin account shows **0.00100000 BTC** and an older buy request lists **0.00080000 BTC**. That wallet might previously have displayed **0.00020000 BTC** of remaining request capacity. This was a local calculation. The request locked **0 BTC** and **0 QBQ**. Cancelling leaves the confirmed Bitcoin balance unchanged. Check the Bitcoin account separately for actual payments, fees and pending transactions.

## After a disconnection

The relay can record a cancellation before the reply reaches your wallet. Reconnect, refresh the same ID and inspect its status. If the wallet offers a retry, use the original signed cancellation. An identical retry can return the original receipt while the relay retains the record. A missing or stale response leaves the outcome unknown.

A counterparty can be offline during cancellation. The relay must be reachable. There is no need to keep the wallet open for a refund. Private test-network tickets have separate [recovery conditions](swap-v3.md#remaining-risks).

## Verification and privacy

On Windows, open **Console** and use `getmarketinfo` for the current archive or `verifyrequest <id>` with the full request ID to check a retained proof. A verified signature establishes who signed the terms. It cannot show that the relay returned every later event, prove ownership of coins or establish a trade price.

The relay returns records until 24 hours after the original expiry. Public records link amounts, times, signatures and participant IDs. Others can retain copies indefinitely. The network service can observe your IP address. An archive lookup requires no payment credentials.

## Price and contracts

The V1 archive carries no verified QBQ price, price history, funded orders or trades. Optional Bitcoin conversion estimates are independent of the archive. Ordinary QBQ and Bitcoin transfers and existing on-chain contracts follow their own rules. The [V3 experiments](swap-v3.md) use QBQ devnet and Bitcoin regtest only.
