# Receive QBQ and verify a payment

{{visual:receive}}

Give the sender a public address for the correct network. When the sender reports success, use your own wallet to check the amount, destination and block. These steps follow a payment of 2.50 QBQ.

## Choose the receiving address on Android

On **Wallet**, tap **Switch** to select a wallet. Open **My addresses** and filter by **Receive**. Select a receiving address and tap **Use for receiving** or **Show receiving QR**. You can also create a **New address**. Check the wallet name and network before sharing the QR.

Search the address book by address or label to find an earlier deposit. Labels stay on the phone. Reserve invoice addresses for their requests and change addresses for funds returned from your payments.

## Choose the receiving wallet on Windows

1. Open the wallet selector at the top of the desktop app. If several wallets are open, choose the one that should receive the payment. Check its name again on Overview.
2. Check the network. Addresses beginning with `qbq1` belong to mainnet. The prefixes `tqbq1` and `dqbq1` identify testnet and devnet. Coins stay on their own chain.
3. Check your backup in Security. Make sure you can still find your offline recovery words. You never need to reveal those words to receive a payment.
4. Open DNA to check the verified height and connection status. DNA is what QUBIQOIN Network calls a node. Give a newly restored wallet time to catch up before deciding that an old payment is missing.

## Share one address

Open **Receive**. The QR code and the address beside it describe the same destination. For a new request, use an unused address. If you already gave the current address to somebody else, choose **New address** first.

Enter a short private label such as `Invoice 24` and select **Save label**. This helps you recognise the request later. The sender needs the amount and the public address. They do not need the label. Anyone with read-only access to wallet details may see local labels, so keep sensitive customer information elsewhere.

Use **Copy address** to send text or **Share address card** to create a PNG. Compare the entire pasted or decoded address with the address in Receive. Ask the sender to repeat the comparison on their review screen. A shortened address is useful for recognising an entry in a list, but two different addresses can share the same beginning and ending.

For a recurring customer, share a verified Q-ID if you prefer a memorable name. Ask the sender to check the current destination each time. A saved QR image keeps pointing to the address encoded when you made it.

## Verify the amount and confirmations

Open **History**, choose **Received** and select the payment. Check the transaction ID against the one supplied by the sender. Look for an output paying your address the agreed amount. A transaction can pay several people and return change to the sender. Its total output value can therefore be much larger than the amount you requested.

Suppose the output to your address is 2.50 QBQ and the transaction first appears in block 8,410. If your verified chain has reached 8,412 and still contains that block, count the inclusion block itself.

| Verified height | What your wallet can establish |
|---|---|
| 8,409 | The payment may be pending. It has zero confirmations. |
| 8,410 | Your payment appears in the newly verified block. It has one confirmation. |
| 8,411 | Another block extends the same chain. The payment has two confirmations. |
| 8,412 | The payment has 8,412 − 8,410 + 1 = 3 confirmations. |

Three is the result of this example. Decide what confirmation depth you need for the particular payment. A chain reorganisation can reduce the count or remove a transaction from the current chain. Check [amounts and confirmations]({{doc:int-amounts}}) before automating that decision.

## Track down a missing payment

| What you see | Check next |
|---|---|
| Receive now shows a different address | Review **Addresses of this wallet** and match the previous address to the original request. The wallet can issue a new address after receiving a payment. |
| The sender has a screenshot but you see no entry | Ask for the transaction ID and exact network. Compare them in History. Never accept a screenshot alone as proof of payment. |
| The payment is pending for longer than expected | Check your sync status and whether the sender’s transaction is still pending. Agree on the next action before asking for a second payment. |
| The transaction says Reorganised out | Wait for your wallet to follow the current chain and inspect the transaction again. Record its new block if it returns. |
| The total is correct but the available amount differs | Compare pending change, incoming payments, mining maturity and funds held by names in Overview. |

The public [explorer]({{com}}/explorer/) can help locate a transaction. A lookup reveals your query to the site and its API. For more on verification and privacy, read [address encoding]({{doc:tx-addresses}}) and [verification levels]({{doc:light-levels}}).
