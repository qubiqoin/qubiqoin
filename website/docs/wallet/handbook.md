# Windows and Android wallet handbook

Windows and Android sign QBQ payments on your device. The [download page]({{org}}/download/) lists current versions, the desktop manifest and the separate Android APK digest and certificate. Earlier release notes include [Windows 1.3.4]({{repo}}/releases/tag/v1.3.4) and [Android 1.3.3]({{repo}}/releases/tag/v1.3.3).

## Install and back up

**Already have a wallet?** If Windows 1.3.3 stays on the loading screen, [update it manually]({{doc:visual-updates}}). Keep your existing wallet data. An update never requires your recovery words.

For a first installation, follow these steps.

1. Check the version, file name and checksum before running the Windows installer. See [verify a download]({{doc:rel-verify}}).
2. Create a new wallet or restore an existing one. For a new wallet, write the 24 recovery words in order on paper and complete the wallet’s backup check. Keep the paper separate from your computer.
3. Choose a unique wallet password. Lock the wallet when you finish. Never type recovery words into Talks, a website, the console or a pairing form.

The password protects the local file. Anyone with the recovery words can spend the coins. If you use contracts, save their recovery information separately. A recovery phrase by itself may be insufficient.

## Choose a node

On first launch Windows asks how to connect to mainnet. **Full DNA** is selected by default and checks every block and transaction locally. For **Light DNA**, keep the project node or enter your own HTTPS endpoint, then choose **Use Light DNA**. Switch later under **DNA**. The local node stops when you switch to Light and its downloaded blocks stay on disk.

The [native Android wallet]({{org}}/wallet/#android) uses light verification. Both clients sign QBQ locally. A light wallet checks proof of work, filters and matching block data. A remote node can see your IP, requested blocks, name lookups and submissions. It can withhold data or show a stale tip. Proof of creation cannot show that an output remains unspent. See [Full and Light DNA]({{repo}}/blob/main/docs/light-wallet.md).

## Android setup and approval

The [standalone Android app]({{org}}/download/#android) handles QBQ only. New wallets use mainnet automatically. For testing, choose Devnet in Settings before creating a wallet. Existing wallets keep their network. Use **Wallet**, **Pay**, **Network** and **More** to navigate. Use the upper-right theme control to switch between light and dark.

Set up **More → Settings → Biometric security** separately for each wallet. A supported fingerprint or other strong biometric can unlock that wallet. New enrollments also enable **Approve payments**. You can switch this off or enable it for an older enrollment. Each payment needs separate approval after review. Keep the wallet password available as a fallback. See [Android privacy]({{org}}/privacy/#android).

## Switch wallets on Android

1. In **Wallet**, tap **Switch** next to the wallet name. As on Windows, the selector shows which wallet is active. On upgrade, look for your existing wallet under **Main wallet**.
2. Select a saved wallet, or enter a unique name and tap **Add wallet** to create a wallet or restore a backup. Keep a separate offline copy of all 24 recovery tokens for each wallet. Use **Rename current wallet** to change its name on this phone.
3. Unlock the selected wallet and let it sync before checking the balance or paying. Only the selected wallet syncs. The app remembers your selection when you reopen it.

Switching normally locks the previous wallet. **Keep wallets unlocked** lets you switch between up to four unlocked wallets while the app stays in the foreground. Use **Lock all** before handing over your phone. Locking or leaving the app clears all unlocked sessions and turns this option off. Your saved wallets remain on the phone.

## Choose an Android address

Open **Wallet → My addresses** or **Receive → Address book**. This list contains the selected wallet’s own addresses. Search by address or label, or filter for funded, receiving, change or invoice addresses. Open a row to check the full address and available balance. **Save label** stores a note only on this phone. Restoring a phrase cannot recover labels or wallet names.

For a deposit, choose **New address** or open a receiving address and tap **Use for receiving**. Check the QR and full address in **Receive**. Keep Q-Pay invoice addresses for their requests. Change addresses hold funds returned to your wallet after payments.

In **Send** or **Q-Split**, choose how to fund the payment under **Send from**.

- **Auto** can combine funds from multiple addresses in the selected wallet. Spending from several addresses links them in the public transaction.
- **Choose address** limits every input to one address. You can also open a funded address and tap **Pay from here**. That address must cover all recipients plus the fee. If it falls short, reduce the amount, pick another address or explicitly choose **Auto**.

Check **Paying from** during review, then compare every recipient, amount, fee and total before approving. Any change goes to a change address in the same wallet, so the original address may show less than the wallet balance. **Available** already includes eligible pending change.

## Home and history

Check which wallet and network are selected. Switch wallets before copying an address or preparing a payment. Wait for the wallet to finish syncing. DNA is what QUBIQOIN Network calls a node. Full mode checks the chain locally. A remote data source gives you a different level of verification.

The selected Android wallet updates automatically while open and unlocked. The incoming panel appears only for pending payments. When the panel disappears, open **History** to check the transaction status. On Windows, **Receive** shows the current detection mode. A live event prompts a local scan. Periodic checks continue if the node has no event stream. Detection works at any fee rate. QBQ targets 60 seconds between blocks. The actual time to confirmation varies and can span multiple blocks. An incoming payment becomes available after confirmation. A node may miss a transfer, and a pending payment can be replaced or dropped. Mining rewards must mature.

Open **History** to check the amount, ID and confirmations. **Copy ID** copies the identifier. On mainnet you can also copy the explorer link. Neither action opens a website. Choose **Explorer** to open [qubiqoin.com]({{com}}/explorer/) in a browser. The site’s API receives the selected transaction ID or the block height for a mining payout. A pending payment may take time to appear.

## Receive and share a Q-ID

Use Receive for the public address and QR code. Confirm the network before sharing. A mainnet address starts with `qbq1`, a testnet address with `tqbq1`, and a devnet address with `dqbq1`.

A Q-ID is a renewable name. For a new name, commit first and wait for the required number of blocks before revealing. Monitor the registration until confirmed. Read [the Q-ID guide]({{doc:qid}}) before transferring or renewing a name.

The desktop wallet and the [Q-ID lookup]({{com}}/q-id/) can produce a PNG payment card. The card contains public information. The QR encodes the address at the time the image was created. A name may later change hands, expire or point to another address. Resolve it again before sending.

## Send

Paste an address or enter a Q-ID. Check the network and the full resolved address with the recipient through a trusted channel. Review the amount in QBQ and the fee separately. Windows coin control lets you choose specific spendable outputs. More inputs mean a larger transaction and more signatures.

Read every warning in the transaction review. Confirm only if you recognise the destination and amount. If broadcasting appears to fail, check History and your node before retrying to avoid paying twice.

## Choose a network fee

On Windows, **Send** and **Q-Split** start at the lowest available rate. On Android and Chrome, choose a rate and check the total. An older node may offer only the original rate, shown as **Minimum** on Windows. If a lower rate becomes unavailable, review the new cost before choosing another.

Suppose you send 5 QBQ from one confirmed 10 QBQ output. One ordinary input, a payment and a change output take 37,244 signed bytes. Multiply the size by the rate, divide by 1,000 and round up to a whole qubit. There are 100,000,000 qubits in one QBQ.

| Choice | Qubits per 1,000 bytes | Fee in qubits | Fee in QBQ | Change in QBQ |
| --- | ---: | ---: | ---: | ---: |
| Economy | 1 | 38 | 0.00000038 | 4.99999962 |
| Standard | 10 | 373 | 0.00000373 | 4.99999627 |
| Compatible | 1,000 | 37,244 | 0.00037244 | 4.99962756 |

For a smaller payment with the same two outputs, the byte cost is the same. If the recipient gets 0.0004 QBQ, the fee drops from **93.11%** with Compatible to **0.095%** with Economy. More inputs increase the size. A remainder too small to return as change can increase the final fee. Check the exact figures in review. Windows blocks a payment if the fee exceeds your safety limit, initially 1 QBQ.

### When the lower rates are available

An upgraded node adds your payment to the size of its queue. It counts four extra bytes per transaction, including yours, when checking available block space. Those four bytes do not increase the fee. Economy is available up to half the block space reserved for transactions. Standard remains available up to the full amount. Beyond that, the minimum is the Compatible rate.

**Economy and Standard require upgraded relays and miners.** Older nodes may decline to forward these payments. Compatible uses the original rate and can reach older nodes. Check History before retrying a payment. If the node accepted it, a slow confirmation can still mean the payment is pending.

### When Priority can help on Windows

Once the queue and payment exceed a block’s transaction space, **Priority** is available only if a higher rate could move the payment into an earlier estimated block. For example, behind 120 independent transactions of 41,000 bytes each paying the Compatible rate, the 37,244-byte payment above could move from the second block to the next at 1,001 qubits per 1,000 bytes. The extra cost is 38 qubits.

Windows needs a complete queue of at most 500 transactions for this estimate. Uncertain dependencies can disable Priority. Any time estimate uses recent block intervals. Nodes can see different queues, and miners choose what to include. No rate guarantees a confirmation time.

## Spend eligible change

Both wallets can reuse eligible change after checking earlier payments with your node. The next payment also needs a fee. A chain can contain up to eight unconfirmed transactions including the new payment. If a parent is missing or the limit is reached, wait for confirmation or use independent confirmed coins.

## Pay several recipients with Q-Split

1. Open **Q-Split**. Enter 2–16 recipients individually or paste a bulk list of up to 1,000 distinct destinations. Use one `address, amount` pair per line. Android allows up to 32 Q-ID names per batch.
2. Enter each amount or use **Divide equally** for a shared total in the individual form. Check every resolved address and amount. The network fee is added separately.
3. Review the fee and final total. One ordinary input, 1,000 recipients and change take 78,203 bytes. The batch costs 79 qubits at Economy, 783 at Standard or 78,203 at Compatible. More inputs increase the fee and may require a smaller batch.
4. Approve the batch once. Look for one transaction ID in History. Every recipient has a separate output. Anyone can see all outputs together and they confirm in the same block.

## Request and verify payments

Open **Payments** on Windows or **Pay** on Android. **Q-Pay** creates an invoice with a dedicated address, amount and expiry. An expired request can still receive a transfer sent directly to the address.

Use **Q-Verify** to compare the requested amount with confirmed payments. **Q-Alert** can report activity before confirmation. A pending transaction can disappear.

The [desktop payment guide]({{repo}}/blob/main/docs/payment-tools.md) covers partial payments and expiry. [Q-Vault, Q-Inheritance and Q-Escrow]({{repo}}/blob/main/docs/payments-contracts.md) require a synchronized local desktop Full DNA on either network. Try the full recovery path on devnet before using real QBQ. Keep separate backups of contract descriptors.

## Mining and the network map

Choose an available CPU or GPU in Mining. Confirm the reward address and monitor shares, pending rewards and maturity separately. Stop mining before changing hardware settings. The [calculator]({{com}}/mining/#calculator) estimates expected output from hashrate and network conditions.

The [network map]({{com}}/network/) shows country totals when an observer provides them. Flags indicate countries, and the marks sit at country centres. Individual node locations are not disclosed. An unavailable observer does not mean zero nodes.

In [QBQ Explorer]({{com}}/explorer/), search your payout address for mining credits. [Top miners]({{com}}/explorer/#/miners) ranks addresses by blocks found in the last 25, 100 or 200 blocks. The percentage measures block share. Actual rewards depend on credited work.

## Bitcoin

In your Windows mainnet wallet, confirm your backup in **Security**. Choose **Add Bitcoin** directly on **Exchanger** or **Bitcoin**. Check the wallet name, network and full address before sharing the QR code. The built-in account displays one fixed address offline. Reuse can link your payments. Never send funds to an address in a screenshot.

**Refresh balance** checks once. **Enable live balance** saves your choice for this wallet. While **Exchanger**, **Quick Swap** or **Bitcoin** is visible, including the deposit window, the wallet checks about every 15 seconds. **Stop live balance** returns to manual checks. Both types of check share your IP and Bitcoin address with Blockstream. A pending amount can disappear. Verify the transaction and its confirmations separately.

Choose **Bitcoin wallet** to review a payment. The built-in account uses up to eight confirmed inputs. Check the full recipient address, amount, fee, change and total before entering your password. The separate Bitcoin Core option requires its own backup. See [Bitcoin fees, privacy and recovery]({{doc:visual-bitcoin}}).

**Recovering a Bitcoin address from Android 1.2.0?** The Bitcoin screen was removed in 1.2.1. The recovery phrase and funds are unchanged. Restore your original 24 QUBIQOIN tokens in a verified Windows mainnet wallet. Open **Bitcoin → Add Bitcoin** and compare the full address with the old receiving address. Stop if they differ. No transfer from the phone is needed. Never enter recovery words on a website.

## Exchanger

Read the [public QBQ/BTC market]({{com}}/exchange/) without connecting a wallet. Sell requests come from makers offering QBQ. The **Buy** action opens your response. A **Sell** action answers a buy request. Select a request to see its amounts, public IDs, status and expiry. Copy the full request ID and check the same details in **Exchanger** on desktop or Chrome. Use your wallet to publish, match or cancel a request.

To publish on Windows, open **Trade**, select your side, set the totals and choose 1, 6, 12 or 24 hours, or 3, 7, 14 or 30 days. Then choose **Review request**. To copy a rate once, use **Use best ask** or **Use best bid**. The market refreshes without changing either amount. If you prepared a request on the site, choose **Copy draft for wallet**, paste the text into the Windows order book search and choose **Find**. Importing leaves the draft unsigned. Review every field before **Sign and submit**.

**30%**, **50%** and **Max** fill in a share of your available balance. Buyers need a recent Bitcoin balance for these shortcuts. Sellers use available QBQ. Check both amounts before signing.

### Offer smaller amounts on Windows

Under **Sell QBQ**, choose **Allow partial matches**. Keep **Whole request** or select two, three or four separate lots. Each lot needs at least 0.001 QBQ and 0.00002000 BTC.

For example, split 120 QBQ for 0.00036000 BTC into four requests. Each offers 30 QBQ for 0.00009000 BTC. Small remainders go to the first lots so the totals stay the same.

Review every lot before choosing **Sign and submit**. The wallet signs and publishes each request separately. Each has its own ID and can be matched or cancelled independently. If publication stops partway through, earlier lots stay open. Check **Activity** before trying again to avoid duplicate requests.

### Share availability

On Windows, publishing a request starts automatic signed check-ins. The active unlocked wallet renews a single signal for its market ID, including while minimized. Others can see when that ID is active.

- **Online** means the relay received a recent signed check-in. It expires within 90 seconds unless renewed.
- **Offline** means a previous signal expired. The planner skips these requests when making recommendations.
- **Unknown** means there is no usable signal, including after a relay restart. **Online only** starts checked. Clear it to inspect offline makers and those with no signal. Quick Swap and new matches still require a current check-in.

Open **Exchanger** once to pick up a request made on another installation or in an earlier version. On later unlocks the wallet rechecks the original signed publication. It never republishes the request. Check-ins stop when you lock, switch wallets or quit.

After a disconnect, check **Settlement & refunds** before sending another request. Either side can cancel a match before expiry once the relay is reachable. No deposit is collected. Separate Bitcoin and QBQ payments cannot be reversed this way.

### Keep the order book in view

On Windows open **Activity** next to the live indicator. Choose **Mine**, filter by a request ID, then press **Esc** to return to the same chart and ticket. **Settlement & refunds** opens in the same side panel. A request alone cannot create a refund.

![Windows Activity panel with sample requests](/s/img/wallet-exchanger-activity.png)

### Calculate the remaining amount

The Windows wallet checks the amount before signing and again before submitting. For QBQ, wait until the wallet has scanned the verified chain tip. For Bitcoin, use a confirmed balance checked less than 30 seconds ago. If the balance is stale, refresh it in the built-in account. If the market lists disagree, wait for a fresh feed and check **Activity** before retrying. Cancelling a request needs no balance check.

With 0.001 BTC confirmed and 0.0008 BTC in active buy requests, **For new requests** shows 0.0002 BTC before fees. **0 BTC locked by requests** means the wallet has no market deposit to recover. The available limit requires a fresh built-in account balance. Bitcoin Core is a separate account.

![Sample request capacity with an existing buy request](/s/img/wallet-exchanger-balance.png)

**For new requests** subtracts open and matched amounts, including offline lots, from the confirmed spendable balance on the paying side. Max, percentage buttons and Quick Swap use the remaining budget. If your BTC is worth $100 and you already requested $50 of QBQ, you can request about $50 more at the same price. No BTC leaves your wallet. Check the exact amount in BTC before signing. Cancellation and expiry free request capacity. An ordinary payment can change your balance independently. These checks do not guarantee another wallet holds the advertised amount.

### Read prices and history

**Depth** shows current signed interest. **7D** and **30D** compare the last observed best bid and ask on each UTC day. Missing observations leave gaps. Switch to **USD** to see the stored conversion at each point. The bar below the chart shows each side’s share of current QBQ requests.

Use Windows or Chrome 1.3.10 for the [latest request checks]({{org}}/security/#release-1310). The review shows the exact expiry. Existing requests keep their original deadline. The relay can show cancelled requests until 24 hours after their original expiry. Each maker can have up to 64 retained publications. Cancellation does not immediately release a publication slot.

The [homepage market panel]({{com}}/#prices) shows the lowest ask and highest bid per QBQ. Each price includes the underlying BTC amount and, when a fresh conversion is available, a USD estimate. Changes in the dollar estimate leave the signed terms unchanged. The [chart guide]({{doc:visual-swap-price}}) explains daily observations and the [test-network reference price]({{doc:echange-price}}).

Use **Quick Swap** to compare up to three whole requests against the amount you enter. Check the remainder and each request separately. The depth chart adds the amounts requested at each price. Request prices can change or disappear and do not establish a verified settlement price.

Publishing a signed request makes your interest public. A match reserves no coins and creates no payment or verified price. Expiration and cancellation move no funds. No refund is owed on a request. **Mainnet swaps are disabled.** Never send a deposit to someone who promises to complete a match.

### Recover a test swap

The following instructions apply only to test coins on QBQ devnet and Bitcoin regtest. Check the [test ticket timeline]({{com}}/exchange/#recovery) before evaluating an offer.

- Review the exact offer, counterparty keys, amounts on both chains, secret hash and deadlines. A listing alone cannot prove that either chain has a funded contract.
- Verify the funding outputs against the reconstructed contracts and check that both remain unspent and sufficiently confirmed. A secret revealed on Bitcoin is public.
- The buyer’s QBQ claim is locked for 49 days after listing. Cancelling a listing cannot shorten that delay. The seller’s refund path opens one day later, 50 full days from listing.
- Check Refunds for unresolved contracts. Bitcoin’s refund path opens after one day. Refunds require a valid spend, a fee and confirmation. Follow both networks and monitor for reorganisations.

The seller can receive BTC on day one and still race the buyer's QBQ claim on day 50. A Bitcoin claim that never confirms can also reveal the secret, leaving the buyer able to claim QBQ and recover BTC. Read the [timing experiment]({{repo}}/blob/main/docs/swap-v2.md) and [hash time locks]({{doc:c-htlc}}).

Keep a separate backup for the Bitcoin Core regtest wallet. The [reference price]({{doc:echange-price}}) needs evidence of completed swaps. Always check the actual amount quoted by the selected offer.

## Talks and News

Visit [Talks]({{com}}/talks/) to read the public conversation. Sign in with a separate website account to participate. The wallet’s **News** action opens the project journal in your browser.

On the website, choose **Add reaction** to see the emoji choices. Only reactions in use show counts. **Reply** quotes a message and **Cancel** removes the quote. Select an author or type part of an `@username` to mention someone, including in a reply. Mentions are public and may go unnoticed. See the [Talks guide]({{doc:visual-talks}}) for keyboard controls, moderation and account security.

Read the [QBQ 1.3.10 announcement]({{com}}/news/#release-1310) in [News]({{com}}/news/). Check the signed manifest before installing stable software.

## Console and preferences

The desktop Console exposes wallet and node diagnostics. Start with `help` to see the available commands. Check the selected network and sync status before interpreting a result. Console output may contain private information. Avoid posting it publicly. For public requests without a wallet use the [Developer Center]({{org}}/developers/).

Use Tab for suggestions and the Up and Down arrows for command history. Enter `clear` to clear the display.

| Question | Commands |
|---|---|
| Which chain and peers am I using? | `getblockchaininfo`, `getblockcount`, `getnetworkinfo`, `getconnectioncount` |
| Is my miner active? | `getmininginfo` |
| Which wallet and balance am I viewing? | `getwalletinfo`, `getaddress`, `getbalance` |
| What are the last ten transactions? | `listtransactions 10` |
| Which names are registered? | `listnames`, `resolve alex.q` |
| Which Exchanger features are available? | `getmarketinfo`, `getbtcinfo` |

Settings lets you change appearance and interface sounds. The wallet offers sounds on opening, navigation, button clicks, payment success and locking or closing. Browser audio may require a first click. The extension has a sound button at the top. Chrome can stop playback when closing its popup. Always use the visible transaction status to confirm a payment.

## Chrome wallet

The [Chrome wallet]({{org}}/chrome/) can create its own encrypted wallet, sign payments and watch a public address. Only the first address is supported for signing. Use a separate password. Keep the offline backup safe. Read [the Chrome guide]({{doc:visual-chrome}}) for restoration limits.

Select Chrome in the desktop wallet and choose Create pairing code. Paste the code into Link in your own extension within 90 seconds. Read-only access expires after 15 minutes. Revoke access from the desktop wallet, lock it or switch wallets to disconnect early.
