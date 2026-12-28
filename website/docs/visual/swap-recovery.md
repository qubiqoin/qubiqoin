# Recover a swap from its ticket

{{visual:swap-recovery}}

**Test networks only.** These steps use QBQ devnet and Bitcoin regtest. Mainnet locks created in Windows use a separate [encrypted return file]({{doc:visual-backup}}). A V2 reservation creates no swap ticket. Earlier V1 requests never locked funds.

An Exchanger ticket identifies the two contract deposits. Recovering it lets your desktop check what happened on QBQ devnet and Bitcoin regtest. **Recovery never moves money by itself.** Keep the original ticket even if you cancelled the offer or moved to another computer.

## Gather the records

| Record | Why you need it |
|---|---|
| Encrypted QBQ wallet file and its password | The seller's original file holds the random secret. The recovery phrase alone cannot recreate it. |
| Public terms and QBQ descriptor | The terms identify both participants, amounts and deadlines. The descriptor helps the wallet locate the locked QBQ. |
| Complete ticket | Includes the original offer side and each funding transaction ID with its output index. |
| Confirmed spending transaction IDs | Let the wallet check a claim or refund against the exact deposit it consumed. |
| Separate Bitcoin Core backup | Restores the wallet that funded Bitcoin or received a payout. |

A ticket is public contract data, but it links activity on the two ledgers. Share it directly with your partner. Never attach recovery words, passwords, wallet files, the secret or an RPC cookie.

## Example of an interrupted purchase

You paid **0.00100000 BTC for 1 QBQ**. The seller claimed Bitcoin and you closed the desktop before saving the updated status. Your records show that the QBQ lock is output **1** of its funding transaction and the Bitcoin lock is output **0** of a different transaction.

The seller sends a third transaction ID for the Bitcoin claim. That is the **BTC spend**. It is different from the original BTC funding ID. Do not add an output index to a spending ID. The QBQ output is still locked, so the **QBQ spend** field stays empty.

## Check an existing record first

1. Unlock the wallet whose keys appear in the ticket. Wait for local Full DNA synchronization and [connect Bitcoin Core]({{doc:visual-bitcoin}}) with the regtest transaction index ready.
2. Look in **Your swaps** and **Refunds**. Expand **Public ticket and transaction IDs** and compare the complete ticket against your backup.
3. If the ticket exists, choose **Verify spends**. Enter the confirmed BTC claim ID and verify both chains. The wallet refuses a second copy of an existing ticket or funding outpoint.

## Restore a missing ticket

1. Open **Publish an offer**, choose your original role and paste the complete ticket. Choose **Inspect terms**. Compare both public key pairs, amounts, hash, destinations and deadlines.
2. Save the descriptor, choose **Import descriptor** and allow the wallet to rescan. If you only have the original terms, also enter both outpoints manually as `txid:index`. Use the exact indexes in your records.
3. Under **Funded offer**, expand **Recovery with existing claims or refunds**. Supply each confirmed spending transaction ID. Empty fields mean those outputs are still unspent.
4. Choose **Recover ticket**. The desktop marks the recovered entry cancelled so it stays out of the active order book. This label does not mean either deposit was refunded.

## Read the result

In the example, after six BTC confirmations the expected states are **BTC claimed** and **QBQ locked**. Return before day 49, refresh both chains and [claim QBQ]({{doc:visual-swap-claims}}) as soon as the QBQ lock expires. On day 50 the seller's refund path also opens.

If verification fails, check the network, the transaction index, block confirmations and the difference between funding and spending IDs. A spend still in the mempool may temporarily prevent verification. Recheck after a chain reorganization. Never invent a missing transaction ID or send another deposit to make the record appear.

If only the seller funded QBQ, the two-deposit ticket cannot be reconstructed. Follow [the unfilled deposit refund procedure]({{doc:visual-swap-refunds}}) after the original deadline. A seller who has already received BTC must leave the buyer's QBQ claim intact.
