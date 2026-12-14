# Check a wallet from the console

Suppose someone sends you a transaction ID and your balance appears unchanged. Open **Console** on the desktop. Use the commands below one at a time in the wallet that should have received the payment. No private key or recovery phrase is needed.

{{visual:console}}

## Find a command

Windows 1.2.10 lists 44 commands in the desktop wallet. Search for a word like `pending` or select **Payments** in the category menu. Select a command to fill the input, review it and press Enter. The Developer Center also offers nine examples with **Prepare in Console**. Preparing a command sends no request.

| Question | Command |
| --- | --- |
| Is this wallet caught up? | `getsyncstatus` |
| What incoming payments can my node see? | `getincoming` |
| How much change is eligible for another payment? | `getchangeinfo` |
| Which outputs can the wallet spend? | `listspendable 5` |
| How many qubits are in 1.25 QBQ? | `toqubits 1.25` |

**Copy result** places the latest response on the clipboard. Locking or changing wallets clears the local console history. A copied result can remain available to other programs.

## Establish where you are

`help` lists the commands supported by this version. Use `help getbalance` for a single command. To see the current network and height, enter the following commands separately.

```
getblockchaininfo
getblockcount
getnetworkinfo
getconnectioncount
```

Check the network against the address you shared. If the wallet is behind the block that includes the payment, let it catch up. A connection count of zero deserves a look at the DNA page. In light mode, check the configured remote node as well.

## Locate the payment

Run `listtransactions 5` to inspect recent activity. For a known ID, enter `gettransaction` followed by a space and the transaction ID. A block hash and a receiving address are different identifiers. Copy the transaction ID in full.

- **Present with confirmations.** Compare the recipient amount and the block height. A received payment can coexist with a lower spendable balance if other outputs are pending or locked.
- **Present without a confirmed block.** Check again after the next block. Avoid sending a second payment based solely on a delay.
- **Absent from this wallet.** Check the selected wallet, network and exact destination. A sender's screenshot alone cannot establish receipt.

## Share only what is needed

A support message can include the app version, network, height and a redacted error. Remove private file paths, session codes, addresses and transaction details you want to keep confidential. Never paste a stranger's script into a system shell. The desktop command set is listed in the [wallet handbook]({{doc:wallet-handbook}}).
