# QBQ / BTC · Mainnet request archive

[Open Exchanger](https://qubiqoin.com/exchange/) · [Archive feed](https://api.qubiqoin.com/v1/market) · [Security review](security/market-cancel-only.md)

**The Mainnet market relay accepts cancellations only.** Earlier requests recorded interest without a deposit. You can inspect retained records and withdraw your own interest before the original expiry. Publications, new matches, maker check-ins, Quick Swap and settlement are closed. The relay enforces this policy for every client, including older wallets.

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

The public feed carries no verified QBQ price, price history, funded orders or trades. Optional Bitcoin conversion estimates are independent of the archive. Ordinary QBQ and Bitcoin transfers and existing on-chain contracts follow their own rules. The [V3 experiments](swap-v3.md) use QBQ devnet and Bitcoin regtest only.
