# Desktop payment tools

Unlock the intended wallet, check the network and open **Payments**.
**Pending** means the node reports a transaction in its mempool. It can
disappear or be replaced. Only payments in blocks the wallet has verified
count toward the confirmed total.

## Track incoming payments

While the desktop wallet is unlocked, **Overview** and **History** show
**Pending incoming** separately from **Available to spend**. Full DNA and
Light DNA check automatically, even when Q-Alert notifications are off.
One transaction paying several receiving addresses appears once, with
the amounts added together. Pending incoming payments cannot be spent.

Open an incoming row to see the transaction ID and outputs in Q-Verify.
Verified history replaces the pending entry after confirmation. **No longer
seen** means the node stopped listing it before the wallet verified a
block containing it. The transaction could have been dropped or replaced.
**Unavailable** and **Partial scan** mean the wallet cannot establish a
complete pending total. The wallet clears temporary observations on lock
or wallet switch.

## Q-Pay

1. Enter the amount in QBQ with up to eight decimal places. An optional
   label is visible to anyone with the request. Leave private details out.
2. Choose 15 minutes, 1 hour, 1 day or 7 days and select **Create invoice**.
   Each invoice gets a fresh address. After 20 consecutive unused addresses,
   the wallet pauses issuance to keep recovery scanning reliable.
3. Show the QR code, select **Save QR** for a PNG or **Copy payment request**
   for a link. The wallet generates the code locally. Use **Invoices** to
   reopen the request or check its status.

The payer can paste the full `qubiqoin:` request into **Send → Recipient**.
Check the destination independently, then review the amount and fee. The
amount stays fixed while the request is present. The wallet checks expiry
again before signing. Expiry cannot prevent a transfer to the address.

The encrypted wallet file holds the invoice details. Restoring from a
recovery phrase alone recovers keys but cannot recreate those details.

## Q-Verify

Paste a full request, a 32-character invoice ID or a 64-character transaction
ID. To check a specific transaction against an invoice, enter the transaction
ID, select the invoice and choose **Verify**. A pasted request must match
the original terms saved in this wallet.

Check the matching output amount and confirmation count. The invoice total
includes all confirmed incoming payments to that address, even if you later
spent the coins. The wallet flags partial payments, overpayments and payments
completed after expiry according to block time. A chain reorganization can
remove confirmations. If sync is interrupted, results reflect the last
verified history.

## Q-Alert

Enable in-app alerts for incoming payments, new receiving addresses or
network changes. Choose one receiving address or monitor all of them.
Locking or switching wallets clears the alert log and resets these choices.

Early detection can take seconds. The wallet checks public mempool IDs and
matches outputs locally, without sending receiving addresses to the node.
It checks up to 500 listed transactions, fetching at most eight new bodies
per pass and skipping transactions with more than 512 inputs or outputs. A busy or
unreachable node can delay or miss a pending alert.

## Q-Split

Open **Q-Split** under Payments or from **Send**. Enter 2 to 16 distinct
addresses or Q-ID names. Set amounts individually
or enter a total and choose **Divide equally**. The first recipients get
one extra qubit each until the remainder is allocated. The fee is added
separately. Duplicate destinations and amounts below the relay minimum are
rejected.

Select **Review split** and check every resolved address, amount, fee and
total before approving. All recipients appear together in one public
transaction.
