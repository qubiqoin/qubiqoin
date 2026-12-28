# QBQ / BTC · Locked quotes and earlier requests

[Open Exchanger](https://qubiqoin.com/exchange/) · [Live checks](https://api.qubiqoin.com/v1/market/locked) · [Admission and limits](security/market-locked-quotes.md)

**Mainnet locks use real money.** Windows 1.3.15 can put BTC or QBQ into an output that only the original owner can spend after a deadline. The relay can pair two quotes. It cannot exchange the assets. A reservation gives neither person a claim on the other deposit. Never pay another person to settle a quote or unlock funds.

## Read the Exchanger screen

- **Price per QBQ** groups current offers into 15-minute, hourly, four-hour or daily candles. Depth shows cumulative quantities. The amounts describe offers that are still open. A cancellation can therefore change a past candle. No completed trades contribute to the chart. USD uses the current conversion rate where available.
- **Order book** lists the lowest asks and highest bids first. The two lists scroll separately. Use the ID field to filter the book. Select a row to inspect the corresponding lock.
- **[Top traders](https://qubiqoin.com/exchange/#top-traders)** on the website shows up to five public owner keys per side. It adds the BTC locked in active bids or the QBQ locked in active asks for each key. It groups by full key before shortening labels. One person can use several keys. These amounts reveal neither a person’s wallet balance nor completed trade volume. The ranking requires fresh checks on both chains.
- **Trade** calculates the implied price. Copy both exact amounts with **Use best ask** or **Use best bid**. In Windows, **Max** fills the amount available for one lock after its funding fee. A percentage uses the same limit. You still choose the amount of the other asset.
- **Quick Swap** finds an exact whole quote for inspection. It cannot make a payment, split a lock or execute a swap.
- **Request archive** keeps earlier unfunded records separate. Expand it to review or cancel an old request.

## Fund from a Windows wallet

Confirm your backup in **Security**. Select the correct Mainnet wallet and open **Exchanger → Trade**. Both relay checks must be ready. If you only want to compare prices, stop before signing.

| Action | Which balance funds the lock | Earliest chain condition for a new return |
| --- | --- | --- |
| Buy QBQ | Confirmed BTC in the built-in account, using up to eight inputs | Bitcoin median time must pass the review timestamp plus the selected quote lifetime plus 24 hours |
| Sell QBQ | Confirmed QBQ verified by your connected, synchronized Full DNA | QBQ median time must reach the review timestamp plus 50 days |

1. Enter both totals and choose a lifetime of one hour, one day, seven days or 30 days. The minimum totals are 0.001 QBQ and 0.00002000 BTC. Fees, output size and input limits can make a given amount unavailable. USD is an estimate. Review the exact BTC amount.
2. Choose **Review lock**. Compare the total debit, funding fee, return fee, **Back to you** and **Earliest return**. Expand **Addresses and recovery** to verify the contract and destination. For a sale, save the full QBQ descriptor and owner key path separately. Cancel here to leave without funding.
3. Enter your wallet password once. **Lock** followed by the amount authorizes a real deposit. The wallet signs locally, saves and verifies an encrypted return, then attempts submission. If the backup cannot be verified, the wallet stops before sending. If the submission status is unknown, check the original deposit ID before retrying.
4. Open **Locks and returns**. Record the deposit and return IDs under **Details**. Use **Save another copy** to store the encrypted `.qbqlock` file on separate offline media. Losing the computer can cost you both the wallet and its local recovery copy.
5. Keep the wallet selected, open, unlocked and connected for automatic listing. Six confirmations and fresh relay checks are required within the first 24 hours from review. A seller must have at least 49 days left on the lock at admission. The quote lifetime starts when the wallet prepares the listing. Missing the window leaves the deposit locked.

For example, one confirmed input worth **0.00100000 BTC** can fund a **0.00050000 BTC** lock at the current wallet policy. The funding fee is 0.00000308 BTC and change is 0.00049692 BTC. The scheduled return pays 0.00049774 BTC to the same wallet after a 0.00000226 BTC fee. Both fees apply even if no one reserves the quote. Always check the actual review.

### Example screens

These two screenshots illustrate different choices for a test balance of 0.001 BTC. **Max** selects 0.00099754 BTC for a single input. Entering 0.00050000 BTC instead leaves change and produces the review on the right. Both show sample data.

| Max after the funding fee | Review a smaller lock |
| --- | --- |
| ![Max with one test input](images/wallet-lock-max.png) | ![Sample review with the funding fee, return fee and date](images/wallet-lock-review.png) |

## If the book says Bitcoin unavailable

The relay could not verify a current Bitcoin tip with both providers. This can happen during a rate limit or while the sources report different blocks. The board hides quotes and Windows checks readiness again before funding. The message says nothing about your balance. Changing the amount or paying a higher fee cannot resolve it.

![The public book hides quotes during a Bitcoin provider outage](images/mainnet/bitcoin-checks-unavailable.png)

Wait for **Quote feed live** before reviewing a new deposit. If you already approved one, check **Locks and returns** and the original transaction ID first. Do not send a second payment. Your signed return can still be submitted at maturity without the quote relay, provided the wallet has working access to the original chain.

## Follow the deposit and restore a return

Open **Locks and returns → Details** to compare the deposit ID, return ID and any quote ID. Each identifies a different event. A [relay receipt](security/market-locked-quotes.md#read-the-result) records listing activity only. Check the return transaction on its own chain before counting the money as available.

- **Stop auto-list** withdraws permission to publish a pending quote. **Your quotes → Cancel quote** closes an existing listing. Neither action shortens a lock.
- A reservation closes two opposite quotes with identical QBQ and BTC totals. The deposits remain separate and cannot be split. The same relay will not relist a cancelled output while it remains locked.
- After maturity the selected, unlocked wallet tries to submit the signed return regardless of whether the quote listed, expired, was reserved or was cancelled. If the wallet was offline, reopen it and check the original chain. QBQ needs Full DNA. Bitcoin checks use Blockstream. Network outages, fee changes and chain reorganizations can delay or prevent confirmation.
- After six confirmations of the return, **Recheck return** can check its status again if the chain changes.

### Where to find the recovery copy

Under the wallet’s network data directory, `quote-backups/<wallet-id>/QBQ-<deposit-id>.qbqlock` contains the encrypted signed return. A QBQ sale also creates an encrypted `.qbqdesc` descriptor backup there. Use the `.qbqlock` file for import. A file can exist even if submission failed. Verify the transaction on its own chain.

On another computer, restore and sync the original Windows wallet. In **Exchanger → Locks and returns → Restore return file**, choose the matching `.qbqlock` and select **Restore return**. Compare both transaction IDs with your records. Import restores return monitoring only. It cannot send a deposit or publish a new quote.

Earlier return files can still be imported. Use Windows 1.3.15 or newer to create and restore new QBQ locks. Their files include the owner key path (`owner_path`) so the wallet can locate the signing key after a restore. Keep the complete QBQ descriptor and path for a possible withdrawal through **Vault** after maturity. Check for pending spends before trying another withdrawal.

## Check an existing lock

**List existing lock** is a separate path for an output you already control. A sale requires a backed-up, single-owner QBQ timestamp lock. For a purchase, supply the exact Bitcoin P2WSH output and lock time. The relay checks ownership, value, six confirmations and expiry before admitting either quote. Keep the original contract details and recovery software. Manually listing a lock does not prepare a return file for it.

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

A counterparty can be offline during cancellation. The relay must be reachable. An archived V1 request has no deposit to recover. Private test-network tickets have separate [recovery conditions](swap-v3.md#remaining-risks).

## Verification and privacy

On Windows, open **Console** and use `getmarketinfo` for the current archive or `verifyrequest <id>` with the full request ID to check a retained proof. A verified signature establishes who signed the terms. It cannot show that the relay returned every later event, prove ownership of coins or establish a trade price.

The relay returns records until 24 hours after the original expiry. Public records link amounts, times, signatures and participant IDs. Others can retain copies indefinitely. The network service can observe your IP address. An archive lookup requires no payment credentials.

## Price and contracts

The V1 archive carries no verified QBQ price, price history, funded orders or trades. Optional Bitcoin conversion estimates are independent of the archive. Ordinary QBQ and Bitcoin transfers and existing on-chain contracts follow their own rules. The [V3 experiments](swap-v3.md) use QBQ devnet and Bitcoin regtest only.
