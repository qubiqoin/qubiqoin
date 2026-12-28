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

In your Windows mainnet wallet, confirm your backup in **Security**. Choose **Bitcoin → Add Bitcoin**. Check the wallet name, network and full address before sharing the QR code. The built-in account displays one fixed address offline. Reuse can link your payments. Never send funds to an address in a screenshot.

**Refresh balance** checks once. **Enable live balance** saves your choice for this wallet. While **Bitcoin** or **Exchanger** is visible, including the deposit window, the wallet checks about every 15 seconds. **Stop live balance** returns to manual checks. Both types of check share your IP and Bitcoin address with Blockstream. A pending amount can disappear. Verify the transaction and its confirmations separately.

Choose **Bitcoin wallet** to review a payment. The built-in account uses up to eight confirmed inputs. Check the full recipient address, amount, fee, change and total before entering your password. The separate Bitcoin Core option requires its own backup. See [Bitcoin fees, privacy and recovery]({{doc:visual-bitcoin}}).

**Recovering a Bitcoin address from Android 1.2.0?** The Bitcoin screen was removed in 1.2.1. The recovery phrase and funds are unchanged. Restore your original 24 QUBIQOIN tokens in a verified Windows mainnet wallet. Open **Bitcoin → Add Bitcoin** and compare the full address with the old receiving address. Stop if they differ. No transfer from the phone is needed. Never enter recovery words on a website.

## Exchanger

### Read a locked quote

Open **Exchanger → Order book** in Windows or inspect the [public QBQ/BTC book]({{com}}/exchange/). Each V2 quote identifies one existing time-locked output. Select a quote to compare its transaction ID and output number, owner, amounts, confirmations, last check and deadlines. The unit price comes from the two proposed totals. A dollar conversion is an estimate.

**Funding a new lock spends real money.** The deposit stays under the original owner's control until the chain permits a return. Matching two offers closes both listings. Neither owner receives the other asset. Mainnet swap execution remains unavailable. Never send a separate payment to complete a reservation.

| New Windows lock | Which funds are used | Earliest return condition |
| --- | --- | --- |
| Sell QBQ | Confirmed, spendable QBQ on a connected, synchronized Full DNA | QBQ median time reaches 50 days from review |
| Buy QBQ | Confirmed BTC in the built-in Bitcoin account | Bitcoin median time passes the review time plus the chosen lifetime plus 24 hours |

Each listed output must remain unspent and have at least six confirmations. The relay checks its local QBQ node and compares Bitcoin observations from Blockstream and mempool.space. Both Bitcoin sources must agree. A stale check, outage or chain reorganization can hide a quote. **Ready** indicates recent checks. It cannot guarantee a listing or finality.

### Read the chart and compare offers

The chart groups **currently open quotes** by the time each owner placed them. Choose **15m**, **1h**, **4h** or **1D**. Each candle shows the first, highest, lowest and last proposed price during that interval. The bars beneath it count the QBQ listed. No completed trades contribute to these candles. A candle can change or disappear as offers close or checks expire.

- Switch between BTC and USD when a current conversion is available. The dollar chart applies today’s conversion to all visible quotes. It cannot show what BTC was worth when someone listed an offer.
- Choose **Depth** to compare cumulative amounts on each side of the book. Choose **Expand** for more space.
- **Recent quotes** sorts open offers by placement time. **Expiring soon** puts the nearest closing deadline first. Neither list contains earlier archived requests.
- On the website, [Top traders]({{com}}/exchange/#top-traders) ranks up to five active public keys per side. Each total counts only BTC locked in open bids or QBQ locked in open asks. One person can use multiple keys. The ranking provides no evidence of a completed trade or a full wallet balance.
- In **Order book**, search for a quote ID or select a row to inspect the time lock. A missing quote can mean the relay could not check it.

### Plan a whole quote

On Windows and the public website, **Trade** calculates a proposal. Choose **Buy QBQ** or **Sell QBQ**, set the QBQ amount and enter a total in BTC or the available USD equivalent. **Use best ask** or **Use best bid** copies both amounts from one opposite quote. The proposed price is the ratio of the two amounts. Changing the expiry or calculating a price never creates a lock.

**Quick Swap** searches for a whole opposite quote. Enter either amount, or enter both to require both exact totals. Choose **Inspect matching quote** to see the output, deadlines and confirmations. A partial amount cannot split an offer. Inspecting a match neither reserves it nor executes a swap.

### Lock funds from your own balance

1. Select your Windows Mainnet wallet and confirm your backup in **Security**. Open **Exchanger → Trade**. To buy QBQ, use the built-in Bitcoin account. Choose **Refresh balance** under **Bitcoin** if the amount is missing. To sell QBQ, wait for Full DNA to synchronize.
2. Enter the two totals. **Max** fills the amount you can lock in one transaction after its funding fee. The percentage buttons use that same limit. On a buy they fill BTC and on a sale they fill QBQ. Enter the other amount yourself. The minimum totals are 0.001 QBQ and 0.00002000 BTC. Fees and available inputs can limit the amount further.
3. Choose a lifetime and **Review lock**. Compare the total debit, both fees, **Back to you** and **Earliest return**. Open **Addresses and recovery** to verify the contract and return addresses. For a sale, record the full QBQ descriptor and owner key path. Cancel here if you only wanted to check the cost.
4. Enter your wallet password once. The **Lock** button shows the amount you are about to commit. Pressing it authorizes a real deposit. Windows saves and verifies an encrypted return before trying to send. If it cannot verify the file, it stops before submission.
5. Open **Locks and returns → Details** and record both transaction IDs. Choose **Save another copy** to keep the encrypted `.qbqlock` file off this computer. The automatic backup in `quote-backups` under your network data directory could be lost with the wallet.

**Example.** A 30-day buy quote locks Bitcoin for 31 days from review. It takes longer if Bitcoin's chain clock lags or the return waits for confirmation. A 30-day sell quote locks QBQ for 50 days from review. Shortening a sell quote does not shorten the QBQ lock.

### Check publication and reservations

Keep the wallet selected, open, unlocked and connected. Within the first 24 hours from review, the wallet needs six confirmations and fresh relay checks to list the deposit. A seller must have at least 49 days remaining at admission. The quote lifetime starts when the wallet prepares the listing. Missing that window still leaves a real deposit subject to its original time lock.

- **Locks and returns → Details** shows the deposit and return IDs. A quote ID identifies a separate relay record. If a deposit status is unknown, check its ID before preparing another payment.
- **Stop auto-list** stops a pending listing. **Your quotes → Cancel quote** closes an active listing. A cancelled deposit cannot be relisted here while locked.
- To reserve a quote, open an opposite offer and choose **Reserve with** your matching quote. Review both IDs and select **Sign reservation**. For example, a sale of 120 QBQ for 0.00036000 BTC requires a bid for exactly 120 QBQ and 0.00036000 BTC. A bid for half cannot reserve half the sale. A successful reservation closes both listings.
- **List existing lock** is a separate option for a compatible output you already control. It requires the original lock details and six confirmations. A height-based Vault or an ordinary Bitcoin receiving address cannot qualify. Keep the original spending software and backup. This path does not create a return file.

### Get your deposit back

A failed listing, cancellation, expiry or reservation leaves the same return schedule. Keep the correct wallet selected and unlocked when the lock matures. If it was offline or you switched wallets, reopen it and reconnect. QBQ requires synchronized Full DNA. Bitcoin uses Blockstream. The wallet tries to submit the signed return once chain time permits. **A submitted return still needs confirmation.** Check its ID on the appropriate chain.

To recover on another computer, restore the original wallet, let it sync and open **Exchanger → Locks and returns → Restore return file**. Select your `.qbqlock` backup, choose **Restore return** and compare both IDs. This restores the return without making a new deposit or publishing another quote. Earlier files can still be imported. Use Windows 1.3.15 or newer for new QBQ locks and their recovery. The [backup guide]({{doc:visual-backup}}) explains where to find the files and owner key path.

Fees, outages and reorganizations can delay or prevent a return. Check for a pending return before considering another spend. For a mature QBQ deposit, keep the descriptor for withdrawal through Vault. Never pay an unlocking fee to another person. The [Bitcoin guide]({{doc:visual-bitcoin}}) explains the built-in account's fees. The [privacy guide]({{doc:visual-privacy}}) explains which queries are public.

Chrome and the website can inspect V2 quotes. Only the Windows wallet can create a lock, schedule a return or reserve matching quotes. Read the [technical notes]({{repo}}/blob/main/docs/security/market-locked-quotes.md) before committing funds.

### Withdraw an earlier request

The V1 archive still rejects new requests, matches and check-ins. **Earlier requests never locked either asset.** An earlier match recorded interest only.

1. Open the original Windows wallet. Open **Exchanger**, expand **Request archive** below the chart and choose **Mine**. Use **All** to inspect another record, or paste a request ID or public link.
2. Check the amounts, request ID and expiry. **Check signatures** verifies the signed terms. A signature cannot prove a deposit.
3. For an open or matched record, choose **Cancel request**, review the details and select **Sign cancellation**. Only an original participant can do this before expiry. Use the desktop app for this step if you have a paired read-only view.
4. If a reply is lost, refresh and check the status. **Retry cancellation** resends the same signed cancellation while valid. Closed records may remain public. Expiry and cancellation move no coins. Never send money to complete a match or claim a refund.

![Windows Exchanger with sample quotes in the chart, order book and calculator](/s/img/wallet-exchanger-activity.png)

The screenshot uses sample quotes. The live book stays empty until eligible offers pass the relay checks.

For requests from an independent Chrome wallet, use the [Chrome archive guide]({{doc:visual-chrome}}). Review the [security notes]({{org}}/security/#release-1311) for the limits of the archive.

### Recover a test swap

The following instructions apply only to test coins on QBQ devnet and Bitcoin regtest. Check the [test ticket timeline]({{repo}}/blob/main/docs/swap-v2.md) before evaluating an offer.

- Review the exact offer, counterparty keys, amounts on both chains, secret hash and deadlines. A listing alone cannot prove that either chain has a funded contract.
- Verify the funding outputs against the reconstructed contracts and check that both remain unspent and sufficiently confirmed. A secret revealed on Bitcoin is public.
- The buyer’s QBQ claim is locked for 49 days after listing. Cancelling a listing cannot shorten that delay. The seller’s refund path opens one day later, 50 full days from listing.
- Check Refunds for unresolved contracts. Bitcoin’s refund path opens after one day. Refunds require a valid spend, a fee and confirmation. Follow both networks and monitor for reorganisations.

The seller can receive BTC on day one and still race the buyer's QBQ claim on day 50. A Bitcoin claim that never confirms can also reveal the secret, leaving the buyer able to claim QBQ and recover BTC. Read the [timing experiment]({{repo}}/blob/main/docs/swap-v2.md) and [hash time locks]({{doc:c-htlc}}).

Keep a separate backup for the Bitcoin Core regtest wallet. The [reference price]({{doc:echange-price}}) needs evidence of completed swaps. Always check the actual amount quoted by the selected offer.

## Talks and News

Visit [Talks]({{com}}/talks/) to read the public conversation. Sign in with a separate website account to participate. The wallet’s **News** action opens the project journal in your browser.

On the website, choose **Add reaction** to see the emoji choices. Only reactions in use show counts. **Reply** quotes a message and **Cancel** removes the quote. Select an author or type part of an `@username` to mention someone, including in a reply. Mentions are public and may go unnoticed. See the [Talks guide]({{doc:visual-talks}}) for keyboard controls, moderation and account security.

Read the [QBQ 1.3.15 announcement]({{com}}/news/#release-1315) in [News]({{com}}/news/). Check the signed manifest before installing stable software.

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
