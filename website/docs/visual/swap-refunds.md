# Cancel an offer and track refunds

{{visual:swap-refunds}}

**Test networks only.** These steps use QBQ devnet and Bitcoin regtest. Closing a Mainnet V2 quote cannot unlock or refund its underlying output. The owner must retain the original keys and lock details. See the [Windows handbook]({{doc:wallet-handbook}}).

**Earlier Mainnet requests.** Open **Exchanger** in the original wallet to review the record. Either participant can cancel before expiry. An archived request or match holds no coins. Never make a separate payment to recover one.

## Legacy test tickets

**Cancel listing** removes an offer from your local Exchanger book. The contract addresses, owners and deadlines stay the same. Tell your partner directly and keep the ticket. The other wallet has its own copy.

These instructions apply to QBQ devnet and Bitcoin regtest. A refund requires a separate transaction on the chain that holds the unspent deposit.

## What cancellation changes

Suppose a seller locks 1 QBQ and the buyer locks 0.00100000 BTC. The offer starts at noon. The seller cancels two hours later, before claiming any Bitcoin.

| Event | Buyer | Seller |
|---|---|---|
| Cancellation at hour 2 | BTC remains in the contract. | QBQ remains in the contract. |
| Bitcoin chain time passes hour 24 | Can request a BTC refund if the deposit is unspent. | Keeps the ticket and confirms the refund ID. |
| QBQ chain time reaches day 49 | Can claim QBQ only with the required secret and signatures. | Must still wait for the refund deadline. |
| QBQ chain time reaches day 50 | A previously paid buyer now faces a race. | Can seek a refund of an unpaid, unspent QBQ deposit. |

The clock starts at the agreed listing time. Cancelling at hour 2 does not restart it. A private network that stops producing blocks can leave a refund pending past the displayed wall-clock time.

## Check both deposits before acting

1. On the desktop, open **Your swaps** and expand **Public ticket and transaction IDs**. Save the ticket and all available spending transaction IDs.
2. If you intend to withdraw the offer, choose **Cancel listing** and confirm. Tell your partner. The ticket appears in **Refunds**, where you can follow its original deadlines.
3. Use **Verify spends**. Enter the confirmed spending transaction ID for each output already spent. Leave a field empty only when that deposit remains unspent. A pending transaction can temporarily prevent verification.
4. Check which action fits the actual chain state. A cancellation flag alone gives no evidence that the seller was unpaid.

## Buyer — return unclaimed Bitcoin

Bitcoin's median time past must be **strictly later** than the start plus 24 hours. With a saved ticket, select **Check and refund Bitcoin**. Check the connected Bitcoin Core wallet and approve **Sign and broadcast**. The wallet verifies the active Bitcoin chain, deadline and exact unspent deposit with six confirmations. This check can run even while Full DNA is offline. The refund pays a fresh local receiving address with the fee deducted.

If submission times out, check the **BTC spend** ID in Bitcoin Core. The wallet saves it before submitting the transaction. A timeout can occur even when Core accepts a payment. Wait for pending spends to confirm. Clear the saved ID in **Verify spends** only if Core shows the deposit is unspent and no payment is pending.

Keep the BTC refund ID. After it confirms, share it with the seller so both wallets can check the same spend. If the seller has already claimed BTC, follow the [QBQ claim procedure]({{doc:visual-swap-claims}}) promptly.

## Seller — recover an unpaid QBQ deposit

If both sides funded the contract, verify the BTC refund and the remaining QBQ output. At or after day 50 on the QBQ chain, use **Refund QBQ** and review the payment before signing. A pending or confirmed BTC claim blocks the usual seller refund action.

If the buyer never funded Bitcoin, there is no second outpoint. Choose **Refunds → Recover an unfilled deposit**. Select **Sell QBQ**, inspect the original terms, import the descriptor and enter the QBQ outpoint. Confirm the backup. Use **Unfilled QBQ refund** after day 50 only when you have verified you never received BTC.

**Never use the unfilled recovery path for a paid sale.** A recorded ticket blocks this shortcut even if cancelled. When no ticket exists, the wallet relies on your declaration. The QBQ chain cannot look up a Bitcoin payment. If the record is incomplete, [restore the evidence]({{doc:visual-swap-recovery}}) before deciding.
