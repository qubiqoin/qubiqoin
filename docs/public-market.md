# QBQ / BTC · Locked quotes and earlier requests

[Open Exchanger](https://qubiqoin.com/exchange/) · [Live checks](https://api.qubiqoin.com/v1/market/locked) · [Admission and limits](security/market-locked-quotes.md)

**Mainnet quotes cannot be bought or sold.** Windows 1.3.17 blocks new Exchanger deposits. An existing V2 quote identifies an output that only its original owner can spend after a deadline. Selecting the quote shows its details. Nothing moves between the two wallets. Never send BTC or QBQ separately to complete an exchange or unlock a deposit.

## Read the Exchanger screen

- **Price per QBQ** groups current offers into 15-minute, hourly, four-hour or daily candles. Depth shows cumulative quantities. The amounts describe offers that are still open. A cancellation can therefore change a past candle. No completed trades contribute to the chart. USD uses the current conversion rate where available.
- **Order book** lists the lowest asks and highest bids first. The two lists scroll separately. Use the ID field to filter the book. Select a row to inspect the corresponding lock.
- **[Top traders](https://qubiqoin.com/exchange/#top-traders)** on the website shows up to five public owner keys per side. It adds the BTC locked in active bids or the QBQ locked in active asks for each key. It groups by full key before shortening labels. One person can use several keys. These amounts reveal neither a person’s wallet balance nor completed trade volume. The ranking requires fresh checks on both chains.
- **Calculator** shows the implied unit price for the proposed totals. **Asks** are sellers’ quotes. **Bids** are buyers’ quotes.
- **Find quotes** searches for a whole quote by amount. Checking a result moves no funds. The Mainnet interface no longer offers new reservations.
- **Request archive** keeps earlier unfunded records separate. Expand it to review or cancel an old request.

## If you approved a lock in an earlier version

Select and unlock the original Windows wallet. Open **Exchanger → Locks and returns**. Windows 1.3.17 checks its local backups for saved BTC and QBQ returns automatically. If a deposit is missing, select **Find my returns**. You can do this without choosing a file.

Open **Details** and check the deposit ID on its own chain. A saved return can exist even if the original deposit never reached the network. The wallet checks earlier Bitcoin deposits without resending uncertain funding transactions. Never send a second payment to recover a missing record.

**Quote expiry and lock maturity are different dates.** Expiry removes a listing. Maturity determines when the original owner can spend the output. Use the time shown for your specific lock. These were the rules for deposits created in Windows 1.3.15.

| Existing deposit | Earliest chain condition for return |
| --- | --- |
| QBQ backing an ask | QBQ median time reaches the review time plus 50 days |
| BTC backing a bid | Bitcoin median time passes the review time plus the selected quote lifetime plus 24 hours |

For an earlier deposit with automatic listing enabled, keep the original wallet selected, unlocked and connected. The wallet needs six confirmations and fresh relay checks within the first 24 hours from review. A seller must have at least 49 days left on the lock at admission. Missing this window leaves the original return schedule intact.

## If the book says Bitcoin unavailable

The relay could not verify a current Bitcoin tip with both providers. This can happen during a rate limit or while the sources report different blocks. The board hides quotes until both checks are current. The message says nothing about your balance. Changing the amount or paying a higher fee cannot resolve it.

![The public book hides quotes during a Bitcoin provider outage](images/mainnet/bitcoin-checks-unavailable.png)

A previously signed return can still be submitted at maturity without the quote relay, provided the wallet has working access to the original chain. Check the deposit in **Locks and returns**.

## Follow the deposit and restore a return

Open **Locks and returns → Details** to compare the deposit ID, return ID and any quote ID. Each identifies a different event. A [relay receipt](security/market-locked-quotes.md#read-the-result) records listing activity only. Use **Save another copy** to store the encrypted `.qbqlock` file on separate offline media. Check the return transaction on its own chain before counting the money as available.

- **Stop auto-list** withdraws permission to publish a pending quote. **Your quotes → Cancel quote** closes an existing listing. Neither action shortens a lock.
- A reservation made in an earlier wallet closed two opposite quotes with identical QBQ and BTC totals. The deposits remain separate and cannot be split. The same relay will not relist a cancelled output while it remains locked.
- After maturity the selected, unlocked wallet tries to submit the signed return regardless of whether the quote listed, expired, was reserved or was cancelled. If the wallet was offline, reopen it and check the original chain. QBQ needs Full DNA. Bitcoin checks use Blockstream. Network outages, fee changes and chain reorganizations can delay or prevent confirmation.
- After six confirmations of the return, **Recheck return** can check its status again if the chain changes.

### Where to find the recovery copy

The active records live in `quote-returns`. For deposits approved in Windows 1.3.15, the wallet also saved an encrypted return before submitting the deposit. Windows 1.3.17 looks in the original wallet’s network data directory for `quote-backups/<wallet-id>/QBQ-<deposit-id>.qbqlock` for both coins. It checks the file against the selected wallet and the original transaction. It cannot search another computer or recreate a missing signature from a quote ID.

If the return already appears, skip import. Otherwise try **Find my returns** in the original wallet. If you have a separate copy, restore and sync the original wallet first. In **Locks and returns**, expand **Advanced · Import a backup**, choose **Restore return file**, select the matching `.qbqlock` and choose **Restore return**. Verify both IDs in **Details**. Restoring tracking cannot publish a quote, send a new deposit or change the unlock time.

### If no signed return is available

For QBQ, sync **Full DNA** in the original Windows wallet. **Find my returns** also checks for previously listed deposits with no tracked automatic return. The wallet downloads the same [public output list](security/market-locked-quotes.md#qbq-recovery-hints) as every other caller. It matches your receive keys locally and verifies the actual unspent outputs against Full DNA. The relay sees the network request and your IP address. The wallet sends no address, key, wallet ID or selected output to the relay.

1. Compare the QBQ amount, transaction ID, output index and unlock time with your records. For a saved contract, select **Open Vault**. For a missing one, choose **Restore to Vault** and confirm **Restore contract** only if the details match. Wait for the wallet to sync.
2. Check **Vault → Saved contracts**. Restoring a contract saves its spending conditions. It cannot move funds, shorten the lock or recreate an automatic return. Use **View descriptor** to keep a separate copy.
3. Once network time reaches the threshold, check for pending or confirmed returns. If the output is still unspent and has no tracked return, use **Review return**. Verify the original owner's receiving address and fee before signing.

If the search finds nothing, check **Vault → Saved contracts** directly. The list covers previously published QBQ offers only through 24 hours after each lock opens. A missing local key, an unavailable relay or an incomplete sync can also prevent a match. A missing result alone cannot tell you whether funds moved.

Keep the encrypted `.qbqdesc` file and owner key path if available. A descriptor records spending conditions. The return importer takes only a signed `.qbqlock` backup. The Vault fallback applies to QBQ only. Keep the original spending tools for manually listed Bitcoin outputs. Never share recovery words with anyone who offers to unlock a deposit.

## Check an existing lock

Windows can list an eligible lock that you already control. An ask requires a backed-up, single-owner QBQ timestamp lock. A bid requires the exact Bitcoin P2WSH output and lock time. The relay checks ownership, value, six confirmations and expiry before admitting either quote. Keep the original contract details and recovery software. Manually listing a lock does not prepare a return file for it.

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
