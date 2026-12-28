# Create and use a Chrome wallet

{{visual:chrome}}

The extension can sign ordinary QBQ mainnet payments with a local key. It can also watch a public address and open a separate read-only session with the desktop wallet. Check the heading above the balance before giving anyone a receiving address.

## Install and verify

1. Open the [Chrome download page]({{org}}/chrome/) and download the QBQ extension ZIP. Compare its SHA-256 with the published digest for that exact version. Stop if any character differs.
2. Extract the verified ZIP into a permanent folder. Open `chrome://extensions`, enable **Developer mode** and choose **Load unpacked**. Select the folder containing `manifest.json`.
3. Review the permissions for local storage and `api.qubiqoin.com`. Pin QBQ in the Extensions menu. Use the expand button to open the wallet in a full tab.

The ZIP installs manually. For an update, check your offline backup first. Verify the new ZIP, replace the files in the same folder and choose **Reload** on the extension page. Users upgrading from the watch-only extension can create a separate wallet using the key icon. An address you watch stays a public lookup.

For `qubiqoin-chrome-1.3.17.zip` only, the SHA-256 digest is `1ea5efb753986605b206405e98f58a93016a6ef1be97e1662c5c1374e7716b6e`.

The extension is distributed separately from the desktop wallet. Updating the desktop wallet leaves the extension unchanged. For a source rebuild, use the matching release tag, such as the [v1.3.17 source tag]({{repo}}/tree/v1.3.17/integrations/chrome) for version 1.3.17. The published checksum applies to the downloadable ZIP. A different build directory or newer Rust dependencies can change the checksum of a local build.

## Create a local wallet

1. Select **Create wallet** and **Generate recovery words**. Write every word and the number attached to it on paper in order. Keep all 24 pairs private. Avoid screenshots, cloud notes and clipboard managers.
2. Select **I wrote down all 24 pairs**. Read the requested positions from your paper and type each complete pair including the hyphen.
3. Choose a unique password of at least 14 characters. Confirm it and select **Save encrypted wallet**. Under **My wallet**, choose **Backup & security** to check the recovery words in private.

The password protects the copy in your Chrome profile. The recovery words alone can authorize spending. If the wallet closes before you save it, return to **Restore** using your written backup. If you missed any pairs and the wallet was never saved or funded, start again.

## Receive and share

Open **Receive** from **My wallet**. Check the full mainnet address beginning with `qbq1`. Copy the address or use **Save PNG** to create a payment card. The QR code contains the public address. Never send your recovery words to someone who asks for a receiving address.

The wallet shows the confirmed balance and up to five recent entries. Rewards need to mature before you can spend them. **Explorer** opens more history. If Chrome shows **Offline**, a dash means the result is unavailable. Check your connection and refresh.

## Review a payment

1. Select **Send** and enter a verified mainnet address or active Q-ID. Enter the amount in QBQ with a decimal point and up to eight fractional digits.
2. Choose **Economy**, **Standard** or **Compatible**. The first two rates need space in the queue and upgraded relays and miners. Compatible uses the original rate accepted by older nodes.
3. Select **Review payment**. Compare the complete address with your recipient over a trusted channel. A Q-ID can move. Chrome checks the destination again before signing.
4. Check the amount, fee, total debit and change. Sending 1.2 QBQ with one ordinary input and change costs 38 qubits at Economy, 373 at Standard or 37,244 at Compatible. At Economy the total debit is 1.20000038 QBQ. Change returns to your original address.
5. Enter the wallet password and select **Sign and send QBQ**. Keep the popup or tab open. Each approval lasts two minutes. A changed quote requires a new review.
6. Save the transaction ID. **Payment submitted** means the relay accepted the signed transaction. Wait for a block confirmation before sending again.

The extension signs both post-quantum signatures locally. The public node supplies spendable outputs, fees, Q-ID targets and confirmations. Chrome checks the transaction against that data without validating the full blockchain. It considers up to eight mature inputs from the first 100 outputs returned by the node. Its maximum fee is 0.01 QBQ. Some fragmented balances need a desktop wallet.

## If the relay does not respond

Keep the transaction ID. A network timeout can happen after a successful submission. Open **Check in Explorer**, verify the recipient’s wallet and wait for the public node to catch up. Chrome keeps a local warning between sessions and never automatically resubmits. Sending the same amount a second time can pay twice.

Use **Review an unconfirmed payment** only after independently checking what happened. If the transfer failed, wait at least five minutes and enter the last eight characters of the transaction ID to clear the local warning. Clearing it cannot cancel a payment or recover funds.

## Restore a Chrome backup

In a fresh profile, install the verified extension and choose **Restore**. Enter the 24 pairs in order and choose a new password. Compare the full receiving address against your offline record before sending funds.

Chrome uses only the first receive address of account 0, without an additional passphrase. It reuses this address for change. **Use the desktop app for a desktop backup.** Other accounts, change paths and additional passphrases can control funds the extension cannot see. Removing the extension or deleting its Chrome profile can erase the encrypted copy.

## Use Exchanger

Open **Exchanger** in the popup or [expand it into a tab]({{org}}/chrome/#exchange). The [public book]({{com}}/exchange/) shows V2 locked quotes. Expand a bid to inspect a Bitcoin lock or an ask to inspect a QBQ lock. Compare the transaction ID, output index, confirmations, last check and two deadlines. Quote expiry closes a listing. The original lock threshold controls when a spend can become valid.

Chrome refreshes the book every 15 seconds while visible. The relay checks its local QBQ node and compares Bitcoin data from Blockstream and mempool.space. If either chain cannot be checked, the book can become unavailable. Chrome does not verify the chains independently.

For a larger chart, open the extension in a full tab or visit the [website Exchanger]({{com}}/exchange/). The candles group open offers by placement time. USD uses today’s conversion rate. Compare **Recent quotes** and **Expiring soon**. Choose **Calculator** to compare amounts or **Find quotes** to inspect a whole quote in **Asks** or **Bids**.

**Mainnet quotes cannot exchange BTC and QBQ.** The interface no longer offers new reservations. An earlier reservation only closed the listings. Chrome cannot fund a lock, submit a return or import a `.qbqlock` backup, even in a paired tab.

Windows 1.3.17 keeps new market deposits paused. Select and unlock the [original Windows wallet]({{doc:wallet-handbook}}) and open **Exchanger → Locks and returns**. Windows automatically looks for saved returns. If a record is missing, choose **Find my returns**.

### Cancel a request from the earlier archive

Earlier requests and matches never locked coins. The archive remains separate from V2 quotes.

1. Choose **My requests** in the original Chrome wallet. Open your market ID if prompted. Use **Archive** to inspect earlier requests, **History** to see closed records or **Find a request** to paste an ID or link.
2. Review the request ID, original amounts and expiry. Either participant can withdraw a request before it expires. Choose **Review cancellation**, enter your wallet password and choose **Sign and cancel**. The wallet checks the original signatures locally and requires a fresh archive.
3. If the service does not reply, check the record again. **Retry identical cancellation** can resend the same signature while valid. Dismissing the local reminder leaves the public record unchanged.

Cancellation and expiry move no funds. No refund transaction or separate payment is needed.

## Watch a public address

Choose **Watch an address** or use the initial watch form. Enter a public address or a Q-ID ending in `.q`. Chrome pins the address it resolves. If the alias changes or expires, the extension hides the alias and keeps the original address. **Open my wallet** returns to your local funds. Watching someone’s address does not give you spending rights.

The public API sees your IP address, address and name lookups, and any signed transactions you submit. The eye button hides amounts on screen. The **Network** tab shows one observer’s country totals and the current height. Sound effects are optional.

## Pair the desktop wallet

1. On your own computer, unlock the intended desktop wallet. Check the selected network. Select **Chrome** and **Create pairing code**.
2. In the extension, open **Link**, paste your new code and choose **Open paired tab** within 90 seconds. Keep the code out of chats and screenshots.
3. A separate tab opens at the wallet’s local address on `127.0.0.1`. Review the wallet name and the read-only state. This tab can show labels, balances, history, swaps and network details. Sign desktop payments in the desktop app.

The session ends after 15 minutes. A new pairing replaces the previous session. Choose **Revoke access**, lock the desktop wallet or switch wallets to end it early. Use the desktop app for Bitcoin. For an earlier desktop request, cancel from the original Windows wallet.
