# Claim both sides of a swap

{{visual:swap-claims}}

**Test networks only.** These steps use QBQ devnet and Bitcoin regtest. A Mainnet V2 reservation closes two listings and gives neither owner a claim to the other asset. Earlier V1 requests never locked funds.

In Exchanger the seller collects Bitcoin first. That transaction makes a secret public. The buyer needs the secret **and** the buyer's own QBQ signatures to collect QBQ on day 49. The buyer must return to finish the swap.

This walkthrough uses a [funded test offer]({{doc:visual-swap-funding}}) for 1 QBQ and 0.00100000 BTC on QBQ devnet and Bitcoin regtest. Only the desktop wallet can approve the claims.

## Read the clock before selecting an offer

Call the agreed listing time **T**. If T is Monday at 12:00 UTC, the wallet's BTC claim window closes on Tuesday at 06:00 UTC. The entire seven-week schedule runs from T, even if the seller claims BTC later that afternoon.

| When | What becomes possible |
|---|---|
| From T until just before T plus 18 hours | The seller can approve the BTC claim in the wallet. |
| After T plus 24 hours on Bitcoin | The buyer can refund BTC if it remains unspent. |
| T plus 49 days on QBQ | The buyer can use the revealed secret to collect QBQ. |
| T plus 50 days on QBQ | The seller's refund path opens. A late buyer can lose the QBQ. |

The two chains each measure time from recent blocks. A wall clock is an estimate. If the private networks have been idle, produce new blocks and refresh the wallet before relying on a date shown on screen.

## Select the whole offer

1. Choose **Your swaps → Verify spends**. The Exchanger book groups offers by maker and hides them after five minutes without a fresh check. **Quick Swap** shows your side of the contract. If you locked QBQ, choose **Sell QBQ**. If you paid Bitcoin, choose **Buy QBQ**.
2. Select the agreed offer. Compare its full ticket, both outpoints and the amounts with your saved copy. A similar price or a shortened identifier cannot identify the correct contract on its own.
3. After T, choose **Review swap → Check both deposits**. Selection is local to the active wallet. The seller also needs to select the ticket on the seller's desktop. This step does not broadcast a payment.

## Seller — claim Bitcoin

1. Open **Your swaps**. Check that the intended sale is selected and both deposits remain locked with six or more confirmations. Verify that the connected Bitcoin Core wallet belongs to you.
2. Choose **Claim Bitcoin**. Review the amount and fee. The transaction pays a new address in your connected Core wallet, with the fee deducted from the 0.00100000 BTC deposit.
3. Choose **Sign and broadcast** only if you are ready to disclose the secret. Anyone who sees that transaction may learn it, even before a block includes it.
4. Open **Public ticket and transaction IDs**, copy the **BTC spend** ID and send it to the buyer. Wait for six confirmations. Keep the ID even if the wallet closes.

## Buyer — verify now and claim on day 49

Open **Your swaps → Verify spends**. Enter the BTC spending transaction ID. Leave the QBQ spend empty while that deposit remains unspent. After six BTC confirmations the expected states are **BTC claimed** and **QBQ locked**. The wallet verifies the spending transaction and checks its secret against the agreed hash.

Return before day 49. Keep both nodes synchronized and recheck the spends when the QBQ chain reaches the deadline. Choose **Claim QBQ** and complete the signing review. Share the QBQ spend ID. After both participants verify six confirmations of each claim, the swap belongs in **Trade history**.

**A delayed claim is a real risk.** The seller's refund becomes possible one day later. No background service guarantees that your transaction will win that race. If a claim was interrupted, [recover the ticket]({{doc:visual-swap-recovery}}) and check the chain before trying again.
