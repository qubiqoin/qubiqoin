# Fund a QBQ and Bitcoin swap

{{visual:swap-funding}}

**Test networks only.** These steps use QBQ devnet and Bitcoin regtest. To recover an existing Mainnet owner-only deposit, use the [Windows handbook]({{doc:wallet-handbook}}). The [Mainnet quote book]({{com}}/exchange/) cannot settle a swap. Earlier V1 requests never locked funds.

The seller and buyer agree to exchange **1 QBQ for 0.00100000 BTC**. Before the offer opens, each wallet must be able to find two matching deposits with six confirmations each.

Swap tickets use **QBQ devnet and Bitcoin regtest**. These are test coins. Use the desktop wallet, a synchronized local Full DNA and a [connected Bitcoin Core wallet]({{doc:visual-bitcoin}}). The two participants must already know how to reach each other. Publishing saves a ticket in your own wallet. There is no public trading service to find a buyer for you.

## Decide whether you can meet the deadlines

The desktop sets the start time 90 minutes after the seller builds the terms. Call that time **T**. For a start at 12:00 UTC, the seller builds the terms at 10:30 UTC. Both deposits must clear before noon. A private chain may need someone to mine new blocks.

The buyer must also be ready to claim QBQ 49 days after T. On day 50 the seller can compete for the same output. Neither party can release the QBQ early by cancelling the listing.

## Exchange public keys

1. Both participants open **Publish an offer**, choose their own role and select **Generate public keys**. Use fresh keys for every offer.
2. The buyer sends the **QBQ key ID** and **BTC public key** to the seller through a channel where they can verify each other's identity. A receiving address cannot replace either key.
3. The seller selects **Sell QBQ**, enters `1` QBQ and `0.001` BTC, adds the buyer's public keys and chooses **Build terms**. The seller's wallet keeps a random secret and includes its hash in the terms.
4. The seller shares **Copy terms**. The buyer chooses **Buy QBQ**, pastes those exact terms and selects **Inspect terms**. Rebuilding the terms can change the start time and both contract addresses.
5. Compare both amounts, all four keys, the seller hash, the two lock addresses and every deadline. Both wallets should show the same values. Under **Descriptor and refund times**, save the descriptor and use **Import descriptor**. Wait for the rescan to finish.

Keep an offline backup of the public terms, the descriptor and the encrypted wallet file after generating the keys. The seller's phrase alone cannot reproduce the random secret. Back up Bitcoin Core separately. Never send a phrase, wallet file or secret to your partner.

## Fund in the right order

| Who | Desktop action | What the other wallet must verify |
|---|---|---|
| Seller | Confirm the backup and choose **Review QBQ funding**. Review the address, amount and fee before signing. | A `dqbq1` contract output holds exactly 100,000,000 qubits. |
| Buyer | Enter the confirmed **QBQ outpoint** and choose **Prepare BTC PSBT**. Inspect the payment and change, then sign and broadcast in Bitcoin Core. | A `bcrt1` contract output holds exactly 0.00100000 BTC. |
| Both | Wait for six confirmations of each deposit and compare the two outpoints. | Both outputs are still unspent and match the reconstructed contracts. |

An **outpoint** identifies one output of one transaction. Copy the full transaction ID and its zero-based output index as `txid:index`. A payment can have a change output. In this example the QBQ deposit might be output 1 and the BTC deposit output 0. Read the actual indexes from the transactions.

The wallet saves the terms when it prepares funding and checks them again before listing. If you lose the unsigned PSBT, first check Bitcoin Core for pending or confirmed payments. Choose **Replace unsigned PSBT** only after discarding every previous copy and confirming no payment was sent. An older copy could still be signed. The desktop stops preparing deposits at T.

## Save the funded offer

The seller enters both outpoints and chooses **Verify and publish locally**. Under **Your swaps → Public ticket and transaction IDs**, the seller copies the complete ticket to the buyer. The buyer pastes it in **Publish an offer**, checks the populated fields and verifies it locally before T.

If a deposit is late, check its status before attempting another payment. A missed listing can still be [recovered from its ticket]({{doc:visual-swap-recovery}}). If both wallets accepted the ticket on time, continue with [claiming both sides]({{doc:visual-swap-claims}}).
