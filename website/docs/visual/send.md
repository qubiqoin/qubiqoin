# Review and send QBQ

{{visual:send}}

Before signing, answer three questions. Who will receive the payment? How much leaves your wallet? What happens to the rest of the coins you selected? The review screen gives you the information to check each answer.

## Choose a source on Android

Tap **Switch** to check the active wallet. In **Send** or **Q-Split**, **Auto** can combine funds from several addresses in that wallet. Under **Send from**, tap **Choose address** to restrict all inputs to one address. Confirm the actual addresses under **Paying from** before you approve.

For example, an address with 2.50 QBQ available cannot pay 2.50 QBQ plus a fee. The wallet stops even if a second address could cover the fee. Reduce the amount, pick another address or choose **Auto**. Any change returns to a change address in the same wallet.

## Prepare the recipient and amount on Windows

1. In **Overview**, select the wallet that should pay. Confirm its network, sync status and available balance. Each open wallet has its own addresses and spending authority.
2. Select **Send**. Paste the full receiving address or enter a Q-ID such as `aurora.q`. If you use a name, let the wallet resolve it and read the full destination.
3. Compare the destination with the recipient through a channel you already trust. If a familiar name points somewhere new, pause and ask the recipient to confirm the change. Recheck the characters around any look-alike warning.
4. Enter the amount in QBQ. Compare the decimal point with the original request. For example, `2.5` and `2.50` describe the same amount. Entering `25` pays ten times as much.

Read every Transaction Guard message. The guard can flag unusual details, including a new recipient or a changed name. Only the intended recipient can confirm that you have the right destination.

## Understand the fee

Each input spends a previous output. The wallet must supply the required signatures for every input. Spending several small outputs can take more bytes and more signing work than spending one large output.

Start with automatic selection. Use coin control if you need particular outputs. Open **How this fee is calculated** on Windows to check the inputs, size, rate and when the wallet checked the queue. The default 1 QBQ ceiling is a safety limit. If you see **Fee above your limit**, inspect the selected outputs, size and rate before changing that limit.

The percentage compares the fee with the amount going to the recipient. Suppose you send **0.0004 QBQ** with one ordinary input and change. At 37,244 bytes the fee drops from **93.11%** of the payment with Compatible to **0.095%** with Economy.

| Rate | Fee | Total leaving your wallet |
| --- | ---: | ---: |
| Economy | 0.00000038 QBQ | 0.00040038 QBQ |
| Standard | 0.00000373 QBQ | 0.00040373 QBQ |
| Compatible | 0.00037244 QBQ | 0.00077244 QBQ |

1. Windows starts at the lowest available rate. On Android, choose the rate under **Network fee**. Economy and Standard need upgraded relays and miners. Compatible uses the original rate. **Next block possible** means your payment could already fit. **Timing unavailable** means Windows lacks a reliable estimate.
2. If the queue and your payment exceed a block’s transaction space, Windows may offer **Priority**. Compare the extra fee with the estimated improvement in block position. The slider only offers steps that could move your payment into an earlier block.
3. Check the exact fee and your change in review. A small remainder that cannot be returned as change increases the fee. If the estimate changes and the wallet asks for a new review, check the figures again.

Any estimate in seconds uses recent block intervals. New transactions can arrive and miners decide which payments to include. See [fee limits and examples]({{doc:wallet-handbook}}). For several recipients, **Q-Split** combines up to 1,000 payments in one public transaction. Compare every output and the total fee before signing.

## Reconcile a worked payment

Suppose the wallet selects one spendable output worth 3.00000000 QBQ. The recipient requested 2.50000000 QBQ. The illustration uses a round fee of 0.00040000 QBQ to show the arithmetic. Use the actual fee in your review.

| Entry | QBQ | Where it goes |
|---|---|---|
| Selected input | 3.00000000 | The entire previous output is spent. |
| Payment | 2.50000000 | The recipient controls this output. |
| Network fee | 0.00040000 | The fee enters the network reward system. |
| Change | 0.49960000 | A new output returns to your wallet. |

Your wallet pays **2.50040000 QBQ** including the fee. Check the arithmetic by adding the payment, fee and change. Together they equal the original 3.00000000 QBQ. The change output explains why the sum of the transaction’s inputs exceeds the amount you paid.

If the wallet verifies the earlier payment in your node’s pool, it may offer the change for another send. The recipient still needs a confirmation to spend the incoming payment. The [wallet handbook]({{doc:wallet-handbook}}) explains the limit of eight linked pending transactions.

## Review and sign

Select **Review payment**. Check the recipient, amount, fee and total. Expand the details and compare the input count and outputs with the payment you intended. If an unexpected recipient appears, discard the plan and verify the payment request again.

When the details match, select **Sign and send**. Keep the wallet open through signing and submission. The progress display follows each input. The sound preference can provide feedback, but you should always check the visible result. Save the transaction ID once the wallet reports it.

## Resolve interruptions without paying twice

| Situation | What to do |
|---|---|
| A signing operation is in progress | Use **Show progress** to return to it. Avoid creating a second payment while it runs. |
| You selected **Stop signing** | Wait for the result. The last signature may already have completed. If the wallet confirms it stopped before submission, review the saved plan before continuing or discarding it. |
| The window closed or the network failed | Reopen the same wallet and let it sync. Search History for the recipient, amount and transaction ID before deciding whether to retry. |
| History shows Pending | The wallet knows about the transaction. Monitor confirmations and tell the recipient its ID. |
| History shows Replaced or Conflicted | Inspect the related transactions and their outputs on the verified chain. Resolve which payment survived before sending again. |

See [payment outputs]({{doc:tx-outputs}}), [the witness that authorises a spend]({{doc:tx-witness}}) and [sending to a Q-ID]({{doc:qid-send}}) for the underlying rules.
