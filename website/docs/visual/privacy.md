# Where your wallet data goes

{{visual:privacy}}

Imagine a customer asks whether an invoice arrived. The payment is public. The fact that your browser just looked up that particular address is extra information. Choose the tool according to who should see the lookup.

## Follow the data

DNA is what QUBIQOIN Network calls a node. A Full DNA on your computer checks the chain locally. You can use it for wallet queries without giving a public API host the list of addresses you are checking.

| Action | Who can learn what |
|---|---|
| Look up a transaction in the public explorer | The API host receives the transaction ID, your IP address and the request time. A server can keep access logs. |
| Read QBQ/BTC quotes | The relay sees your IP and access time. No wallet ID is required. The public relay checks QBQ locally and queries Blockstream and mempool.space for Bitcoin transaction and output data from its own IP. |
| Track an existing Mainnet lock | For a BTC deposit the built-in wallet queries Blockstream and can submit a previously signed return there. Checks can continue while that wallet is active and unlocked, even if live balance checks are off. QBQ uses your local Full DNA. |
| Find my returns | Automatic discovery checks local backups. **Find my returns** also requests the same public list of QBQ outputs for everyone. The relay sees the caller’s IP and request time. Windows matches keys and checks Full DNA locally without sending a wallet ID, address, key or specific output to the relay. Bitcoin return checks can reveal transaction IDs to Blockstream. |
| Back up a return | Windows 1.3.15 saved an encrypted `.qbqlock` return under `quote-backups` in the network data directory. A QBQ ask also has an encrypted `.qbqdesc` file. The folder and filenames expose the wallet ID and public deposit ID. Keep an offline copy and protect recovery words separately. |
| List a lock in Windows | The relay receives a signed proof. The owner’s key ID or public key, transaction, output number, amounts and deadlines become public. An earlier reservation can link both public quotes. The website groups active quotes with the same public key in **Top traders**. |
| Read the earlier request archive | The relay sees your IP when you refresh it. Checking a signature sends the request ID. The wallet no longer sends presence updates. |
| Cancel an earlier request | Public keys, IDs, amounts, times and signatures can link past activity. Anyone may keep a copy after cancellation or expiry. |
| Check the built-in Bitcoin balance | Blockstream receives your fixed Bitcoin address and IP. Checks start in manual mode. Optional live checks run about every 15 seconds while Exchanger or Bitcoin is visible, including the deposit window. Use **Stop live balance** to return to manual checks. |
| Review or send built-in Bitcoin | Blockstream sees your Bitcoin address, IP, requested transaction IDs and any signed payment you broadcast. It reports confirmation status. |
| Sign in Chrome | The encrypted QBQ wallet stays in your browser profile. The public node sees the addresses queried and signed transactions submitted. |
| Use Exchanger in Chrome | Quotes and the earlier archive refresh separately every 15 seconds while visible. To cancel an earlier request, Chrome retrieves the public signatures by ID. Chrome stores the public market ID and any unresolved signed cancellation in your profile. |
| Watch a balance in Chrome | The public API receives the address, recent activity requests and any name you ask it to resolve. Chrome stores the watched address, optional name and sound preference in your browser profile. |
| Check History through your local Full DNA | Local wallet queries stay on your computer. Direct network peers can still see the node’s IP address and connection times. |
| Switch wallets on Android | Wallet names can appear while locked. Only the selected wallet syncs. A node can associate separate sessions with the same IP address. |
| Choose a funding address on Android | The address list and labels stay on the phone. A broadcast payment reveals its inputs. Auto can link several of your addresses in one transaction. |
| Open a paired Chrome tab | Someone with access to that tab can read wallet information, including labels and balances, for the duration of the grant. |
| Send a Q-ID card | A recipient can copy the address, inspect its history and forward the image. The QR code contains the address. |
| Write in Talks | Everyone in the public chat can see your username, message and posting time. The service uses your IP address for abuse controls. |

## Check an invoice privately on your computer

1. Open your desktop wallet. Check which wallet and network are selected. Confirm that it is using your local Full DNA and that synchronisation has finished. A remote observer can see the requests you send to it.
2. Open **History**. Find the payment by amount and time, then compare its destination and transaction ID with the invoice. Check the confirmation count. A matching amount alone can identify the wrong payment.
3. Reply through the customer’s existing private channel. Confirm only the information they need. A full History screenshot may reveal other customers, balances or labels.

In Windows and Android History, copying a transaction ID or mainnet explorer link puts it on your clipboard. The explorer opens only on request. Opening it sends a separate transaction or block lookup to the public service. Other apps may have clipboard access. A watched address in the Chrome extension can also trigger a public lookup, even when the desktop wallet is running a local node.

Windows estimates block position locally from the queue reported by your node. At any fee rate, reusing change can involve checks of earlier pending transactions. A remote node can associate those transaction IDs with your connection. Q-Split places all recipients and amounts in the same public transaction. The eye button changes what appears on screen. It has no effect on the public ledger or API requests.

## Share a useful support report

For a map problem, try “Windows, QBQ 1.3.3, Network map. The country list is empty but the block height is increasing.” That gives someone enough information to start checking the observer and its country data. There is no reason to include a payment address, pairing code, wallet file or screenshot of your console.

Before attaching an image, check its edges for account names, notifications and other tabs. Remove QR codes as well as address text. A readable QR code can expose the same information as the text you covered.

## End each connection separately

- **Android wallets.** If you enabled **Keep wallets unlocked**, use **Lock all** or leave the app to close all unlocked sessions. This keeps your saved wallets on the phone.
- **Chrome watch list.** Choose **Forget this address** below Activity, or **Stop watching and return to my wallet** if you have a local wallet. This clears the watched entry from the extension. A saved image, a browser history entry or a server log may remain.
- **Paired tab.** Use **Revoke access** in the desktop Chrome screen or lock the wallet. The read-only session otherwise lasts up to 15 minutes.
- **Talks.** Choose **Sign out and unlink** on the website to end the browser session and revoke any link to an older desktop wallet. The browser session lasts up to eight hours. Public messages can remain for up to 30 days, and other readers may keep copies longer.

Confirmed blockchain data remains public after you remove an extension, sign out or change a Q-ID. Read [what peers can see]({{doc:dna-privacy}}) and the [site privacy notice]({{org}}/privacy/) before deciding what to share.
