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
The panel disappears as soon as there are no current incoming matches.
A payment missed by the node can still appear in verified history. Check
the amount, height and transaction ID in **History**. Use the adjacent controls to copy the
transaction ID, copy its mainnet explorer link or open the explorer.

Open an incoming row to see the transaction ID and outputs in Q-Verify.
Verified history replaces the pending entry after confirmation. **No longer
seen** means the node stopped listing it before the wallet verified a
block containing it. The transaction could have been dropped or replaced.
**Unavailable** and **Partial scan** mean the wallet cannot establish a
complete pending total. The wallet clears temporary observations on lock
or wallet switch.

### Live detection on Windows

Open **Receive** to see the connection status. **Live detection on** means
the wallet listens for public transaction, block and reorganization
events from the selected node. An event triggers a fresh scan. The wallet
checks the transaction ID and matches receiving addresses locally. It
sends no address list to the event stream. **Automatic checks on** means
the wallet is checking periodically. A slow or offline node can delay
or miss an early notice in either mode.

All QBQ fee choices use the same detection path. The
sender needs time to sign and broadcast. Seeing a pending row early
does not make it final. Wait for verified confirmations before releasing
goods, especially if the payment is large or the node is unfamiliar.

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

## Reusing change and choosing a fee

On Windows and Android, after a send the wallet verifies the change against its own signed transactions and the current node. Verified, unreserved change can fund another payment. Neither a payment from another wallet nor a missing parent qualifies. A chain can contain up to eight unconfirmed transactions. Even a Compatible payment needs every unconfirmed parent known to the node. An older node may lack an earlier Economy or Standard payment. Wait for it to confirm or use independent confirmed inputs. Chrome uses confirmed inputs. If the previous submission is uncertain, check the transaction ID in History before sending again.

For ordinary payments on Windows, Android and Chrome 1.2.9, **Economy** costs 1 qubit per 1,000 signed bytes, **Standard** costs 10 and **Compatible** costs 1,000. Economy requires the queue and payment to fit in half the next block template. Standard requires them to fit in one template. Both depend on upgraded relays and miners. Choose Compatible for older nodes. Windows calls the legacy floor **Minimum** when connected to a legacy node.

For a 0.0004 QBQ invoice paid with one standard input and change, the measured transaction size is 37,244 bytes. Its base fee is 38, 373 or 37,244 qubits respectively. The recipient gets the full invoice amount. Check the actual fee and total in review. Windows can include a tiny remainder in the minimum fee and displays it. Android and Chrome stop an Economy or Standard payment if the remainder would increase that fee. If the rate becomes unavailable, wait or review a new choice. **Priority** on Windows requires a better estimated block position. It cannot guarantee a confirmation time. Compare [fees and batch savings](https://github.com/qubiqoin/qubiqoin/blob/v1.2.9/docs/q-express.md).

## Q-Split

Open **Q-Split** under Payments or from **Send**. Enter 2 to 16 distinct
addresses or Q-ID names. Set amounts individually
or enter a total and choose **Divide equally**. The first recipients get
one extra qubit each until the remainder is allocated. The fee is added
separately. Each recipient must get at least 37,156 qubits (0.00037156 QBQ)
under current relay policy. Duplicate destinations are rejected.

For larger payouts, open **Bulk list** and paste up to 1,000 distinct destinations, one `address, amount` per line. The amount is in QBQ and may have up to eight decimal places. A batch with many small funding inputs may exceed the transaction size limit. Split the list into smaller batches if needed.

Select **Review split** and check every resolved address, amount, fee and
total before approving. All recipients appear together in one public
transaction.
