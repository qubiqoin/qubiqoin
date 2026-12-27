# Create and use a Chrome wallet

{{visual:chrome}}

The extension can sign ordinary QBQ mainnet payments with a local key. It can also watch a public address and open a separate read-only session with the desktop wallet. Check the heading above the balance before giving anyone a receiving address.

## Install and verify

1. Open the [Chrome download page]({{org}}/chrome/) and download the QBQ extension ZIP. Compare its SHA-256 with the published digest for that exact version. Stop if any character differs.
2. Extract the verified ZIP into a permanent folder. Open `chrome://extensions`, enable **Developer mode** and choose **Load unpacked**. Select the folder containing `manifest.json`.
3. Review the permissions for local storage and `api.qubiqoin.com`. Pin QBQ in the Extensions menu. Use the expand button to open the wallet in a full tab.

The ZIP installs manually. For an update, check your offline backup first. Verify the new ZIP, replace the files in the same folder and choose **Reload** on the extension page. Users upgrading from the watch-only extension can create a separate wallet using the key icon. An address you watch stays a public lookup.

For `qubiqoin-chrome-1.3.10.zip` only, the SHA-256 digest is `cd26dac0ada700ee12ffc12ca239378b672a93559765ef432b74a469390de176`.

The extension is distributed separately from the desktop wallet. Updating the desktop wallet leaves the extension unchanged. For a source rebuild, use the matching release tag, such as the [v1.3.10 source tag]({{repo}}/tree/v1.3.10/integrations/chrome) for version 1.3.10. The published checksum applies to the downloadable ZIP. A different build directory or newer Rust dependencies can change the checksum of a local build.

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

Open **Exchanger** in the popup or [expand it into a tab]({{org}}/chrome/#exchange). You can browse without loading a wallet. The [public market]({{com}}/exchange/) refreshes every 15 seconds while Exchanger is visible. A failed refresh or data older than 90 seconds blocks signing.

1. Choose **Buy QBQ** to see sellers or **Sell QBQ** to see buyers. In **Quick Swap**, select QBQ or BTC and enter the amount under **You pay** or **You receive**. An exact whole request comes first. Otherwise, the planner suggests up to three whole requests that come closest without exceeding your amount. A larger request appears separately when available. Use **Review match** for each eligible buy request, or paste an ID or link under **Find a request**.
2. To publish a sale, select **Sell QBQ**. Enter the QBQ amount and total BTC, then check the price per QBQ and expiry. The default is 24 hours, with choices from one hour to 30 days. Publishing makes the terms and your separate market ID public. An older wallet may first ask for its password to derive that ID locally.
3. Review the terms, public IDs and expiry. Chrome checks the original signature before matching. Publishing, matching and cancellation each require the wallet password. A match cannot prove funds or move coins. Never send a payment based on a match.
4. Check **My activity** for recent requests. Select one to copy a public link or cancel. Either participant can cancel a match. If the reply was lost, check the ID first. An explicit retry resends the same signed message.

Chrome checks how much QBQ you can offer through the public node. The node sees your address and IP. Open and matched QBQ amounts reduce Max, including requests hidden by the online filter. If the active requests disagree with the activity list, wait for a fresh feed. Use Windows to sign a request that pays BTC. Chrome can compare prices on either side and cancel previous requests.

Quick Swap and new matches require **Online** status. A signed check-in lasts up to 90 seconds. Clearing **Online only** lets you inspect offline makers and those with unknown status. Chrome does not send check-ins. To receive matches on a Chrome publication, open Exchanger in an active, unlocked [Windows wallet]({{doc:wallet-handbook}}) with the same market ID. A check-in gives no assurance of funds or a response. Windows sellers can publish up to four separately signed lots. Review each ID and both amounts before matching.

**History** separates closed requests from settled trades. Requests require no deposit, so there is nothing to refund. Manage any test swap and refund in the original desktop wallet.

## Watch a public address

Choose **Watch an address** or use the initial watch form. Enter a public address or a Q-ID ending in `.q`. Chrome pins the address it resolves. If the alias changes or expires, the extension hides the alias and keeps the original address. **Open my wallet** returns to your local funds. Watching someone’s address does not give you spending rights.

The public API sees your IP address, address and name lookups, and any signed transactions you submit. The eye button hides amounts on screen. The **Network** tab shows one observer’s country totals and the current height. Sound effects are optional.

## Pair the desktop wallet

1. On your own computer, unlock the intended desktop wallet. Check the selected network. Select **Chrome** and **Create pairing code**.
2. In the extension, open **Link**, paste your new code and choose **Open paired tab** within 90 seconds. Keep the code out of chats and screenshots.
3. A separate tab opens at the wallet’s local address on `127.0.0.1`. Review the wallet name and the read-only state. This tab can show labels, balances, history, swaps and network details. Sign desktop payments in the desktop app.

The session ends after 15 minutes. A new pairing replaces the previous session. Choose **Revoke access**, lock the desktop wallet or switch wallets to end it early. Use the desktop app for Bitcoin. [Exchanger]({{com}}/exchange/) contracts use test networks only.
