# QBQ wallet guide

[Release notes](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.3.2) · [Illustrated guides](https://qubiqoin.org/docs/visual-guides/) · [Wallet handbook](https://qubiqoin.org/docs/wallet-handbook/) · [Report a security issue](https://github.com/qubiqoin/qubiqoin/security)

QBQ Wallet runs on the QUBIQOIN Network. In version 1.3.5, **News** opens the [project journal](https://qubiqoin.com/news/) in your browser. [Talks](https://qubiqoin.com/talks/) is available on the website. The [1.2.10 notes](https://github.com/qubiqoin/qubiqoin/blob/v1.2.10/docs/releases/1.2.10.md) describe the older Windows interface.

## Update an existing wallet

**Windows installed with Setup.** Open Settings → Updates. With automatic updates enabled, the installed wallet checks at startup and normally every 15 minutes with up to five minutes of jitter. Choose Check now to request a fresh check. Wait for a payment review or signing session to finish. The application verifies the signed release and the installer before restarting. Keep your existing wallet directory and unlock it after restart. A normal update never asks for your recovery phrase.

**Portable ZIP, Linux or older test builds.** Install the official distribution manually. A portable folder lacks the installation receipt required for automatic replacement. The earlier isolated development ZIP keeps its test data in a separate profile. Never copy that profile over your mainnet data. For testing, create a new devnet wallet and keep a separate Bitcoin regtest wallet.

If sources are unavailable, check the connection and system clock, then retry. If the signature, checksum or network does not match, stop. Never bypass verification or remove the local rollback record. Read [the update guide](https://qubiqoin.org/docs/visual-guides/updates/) for the full procedure.

## Start on Windows

1. Find the installer in the [signed download list](https://qubiqoin.org/download/). Run `Get-FileHash` in PowerShell with the exact filename and `-Algorithm SHA256`. Compare all digits against the verified manifest. The [verification guide](https://qubiqoin.org/docs/releases/verify-a-download/) explains the signature check.
2. Run the installer or extract the portable ZIP into a fresh folder. Keep the node, wallet, miner and geo directory together. A fresh installation starts on mainnet. Confirm the network before using an address.
3. Securely back up your wallet before use. Write your recovery words offline in order, confirm the backup and choose a unique password. Wait for the node to finish verifying. Never enter recovery words on a website or in a pairing prompt.
4. Use **Receive** to copy an address or save an address card. For a registered name, choose **Q-ID → Q-ID card → Save PNG**. The QR code contains the address. A name can expire or point elsewhere later. Sharing the picture also tells others which address you use.
5. **Settings** controls desktop sounds. Chrome has its own sound control. The browser may defer audio until the first interaction. Closing a browser tab or killing the application can interrupt an exit tone.

## Choose how to verify QBQ

**Windows asks how to connect to mainnet on first launch.** Choose **Start Full DNA** to accept the default and verify every transaction locally. To avoid a full chain download, select **Light DNA**, keep `https://api.qubiqoin.com` or enter your own HTTPS node URL and choose **Use Light DNA**. The project node supports QBQ payments and provides no mining work.

Existing installations keep their settings. Switch later under **DNA**. The wallet keeps downloaded blocks when you switch to Light DNA. Choose **Full DNA** to resume local validation.

**Android is a standalone QBQ light wallet.** New wallets use mainnet without a network prompt. Devnet is a testing option under **Settings**. Check the network before sharing an address. The wallet refreshes while it is open and unlocked. The Network screen still shows DNA activity.

Confirm your offline backup, then open **Pay** to scan a request or enter a recipient. Check every resolved address, amount, fee and total. If you enabled a fingerprint or another strong biometric in Settings, you can use it to unlock the wallet and authorize a reviewed payment. Your wallet password remains available. Keep the password and recovery phrase even if you use biometrics. After a timeout, sync and check the transaction ID before attempting another payment.

Both light wallets check proof of work, compact filters and matching block data. The remote node sees your IP, lookups and transactions you submit. It may withhold data, report stale information or give a misleading fee estimate. Inclusion proofs show where an output was created. They cannot prove that it remains unspent. Read the [verification guide](light-wallet.md) before choosing a node.

Mainnet synchronization was tested with read-only requests. Payment tests used isolated networks. Use a disposable devnet wallet for Android development builds. See [Android setup, recovery and tests](../integrations/android/README.md).

## Sending again

On Windows and Android, **Available to spend** includes change the wallet can safely identify from its own payments. If a single 10 QBQ coin funds a 5 QBQ payment, the change equals 5 QBQ less the fee. After the node accepts the payment and the wallet checks its signed parents, you can spend the change without waiting for a block. Allow room for each fee. Up to eight unconfirmed transactions can depend on one another. If the node drops a parent or the check fails, wait for a refresh or confirmation. Even a Compatible payment needs the node to know its unconfirmed parents. An older relay may be missing an Economy or Standard parent. Chrome spends confirmed inputs.

## Choose a QBQ network fee

Windows, Android and Chrome 1.3.2 offer three rates for ordinary QBQ payments. Check the final fee, total and change before signing. The Windows **Advanced fee limit** of 1 QBQ is a ceiling. The fee below it depends on signed size and your rate.

| Wallet choice | Qubits per 1,000 bytes | Fee for one 37,244-byte payment | When available |
| --- | ---: | ---: | --- |
| Economy | 1 | 0.00000038 QBQ | Queue plus payment fits in half a block template |
| Standard | 10 | 0.00000373 QBQ | Queue plus payment fits in one template |
| Compatible | 1,000 | 0.00037244 QBQ | Original relay rate, including older nodes |

For example, sending 0.0004 QBQ with one input and change at Economy costs 38 qubits, or 0.095% of the payment. The minimum PAY output remains 0.00037156 QBQ. Additional inputs can raise the fee. If change would be too small, Windows can include the remainder in the displayed minimum fee. Android and Chrome stop an Economy or Standard payment if that remainder would add to the fee.

Economy and Standard require upgraded relays and miners with space. A node may accept a payment that another node declines. If your choice becomes unavailable, wait or review a different rate. Windows calls the legacy minimum **Minimum** on older nodes. **Priority** on Windows requires a better estimated block position. Check the extra charge. No fee can guarantee a confirmation time.

Use **Q-Split** on Windows or Android for up to 1,000 distinct recipients in one public transaction. Read the [fee guide](https://github.com/qubiqoin/qubiqoin/blob/v1.3.2/docs/q-express.md) for examples and batch savings.

## Checking a receipt

The experimental [pre-signed channels](https://github.com/qubiqoin/qubiqoin/blob/v1.3.2/docs/spec/fast-vouchers.md) require deposits confirmed in advance. They are available only in private tests. An incoming Mainnet payment remains pending until a block includes it.

On Windows, **Pending incoming** appears only for live matches and clears automatically. **Receive** shows whether the node is delivering live events or the wallet is checking periodically. A transfer can confirm before your node ever reports it as pending. An empty pending list alone tells you nothing about previous receipts. Check the transaction ID, destination, amount and confirmations in **History**. On mainnet, copy the explorer link or open the transaction in your browser. Only opening the link contacts the explorer. Your browser may record the visit and other apps may read the clipboard. The theme switch is at the top right.

## Payment tools

**Pending incoming QBQ is separate from your balance on Android and Windows.** A node may see a transfer before a block includes it. Incoming funds from other senders are unavailable to spend and can disappear if the transaction is dropped or replaced. Check the amount and confirmations in History before treating an invoice as paid.

Open **Payments** on Windows or **Pay** on Android. Create an expiring request with **Q-Pay**, check the amount received with **Q-Verify** or inspect several recipients in one **Q-Split** review. The ledger shows all recipients together. **Q-Alert** reports activity while the wallet is running. A pending notification can disappear. Check confirmations in History.

The [desktop payment guide](payment-tools.md) explains partial payments, expiry and alerts. [Q-Vault, Q-Inheritance and Q-Escrow](payments-contracts.md) require a synchronized local Full DNA and separate descriptor backups. Mainnet signing also requires a connected peer and a recent verified tip. Practice recovery with test coins before funding. These contracts are separate from the test-only Bitcoin swap protocol.

## Bitcoin on mainnet

**Recover a Bitcoin address from Android 1.2.0.** The Bitcoin account screen was removed in Android 1.2.1. The upgrade does not change your recovery phrase or move any funds. Keep the original 24 recovery tokens offline. Restore the same phrase in a verified Windows mainnet wallet, choose **Bitcoin → Add Bitcoin** and compare the full address with your old receiving address. Stop if it differs. You do not need to send BTC from the phone. Never enter recovery words on a website.

Choose **Exchanger → Add Bitcoin** or **Bitcoin → Add Bitcoin** in a backed-up, unlocked desktop wallet. Compare the address before sharing its QR code. The built-in account derives one fixed native SegWit address from your QUBIQOIN recovery words. Generating an address works offline. Saving the address alone cannot restore the key. Use the same QUBIQOIN phrase in the desktop wallet to restore this account. The derivation is specific to QUBIQOIN. Bitcoin uses conventional signatures, separate from the post-quantum QBQ keys.

The QR contains a Bitcoin payment URI for the displayed address. Check the decoded address on the sending device. Only use your own wallet’s QR. An address in a screenshot belongs to someone else.

**Enable live balance** saves your permission for the selected built-in account. Exchanger, Quick Swap, Bitcoin and the deposit display refresh about every 15 seconds while visible and unlocked. **Stop live balance** turns off automatic checks. After an error the wallet slows its retries and marks older data as **Last known**. A pending amount can disappear. Check the transaction and its confirmations before treating a payment as final.

**Refresh balance** asks Blockstream for the unspent outputs and confirmation status. This provider sees your address and IP, can be unavailable and may return incomplete data. Reusing an address links payments. The wallet verifies the amount and script of each selected previous transaction locally. It relies on the provider for chain status.

**Send Bitcoin** accepts a mainnet destination and a fee rate of 1–100 sat/vB. Review the destination, payment, actual fee and total before confirming with the wallet password. The review expires after two minutes. The wallet uses up to eight confirmed inputs and returns change to the same address. It refuses payments below 600 satoshis and fees above 100,000 satoshis or 25% of the payment. A timeout after signing can leave the result unknown. Save the transaction ID and check it before sending again.

**Use Bitcoin Core** opens the separate local RPC wallet. Existing Core funds remain there. Back it up separately. [Bitcoin setup and recovery](https://qubiqoin.org/docs/visual-guides/bitcoin/) covers both modes.

## Keep an eye on your wallet

The top bar shows the active wallet’s spendable QBQ and the network hash rate. Your own mining speed is a separate reading. Hide amounts before sharing your screen. The wallet starts in dark mode. Switch to light in the top bar to save your preference.

In **Console**, type part of a command or select a category. Inspect the command and its result before trying the next one. A command that queries an external Bitcoin provider can disclose your address to that provider.

## Public Exchanger on Mainnet

- Open **Exchanger**. The public feed on [qubiqoin.com](https://qubiqoin.com/exchange/) and the Chrome wallet use the same book. Opening the board contacts the QUBIQOIN relay and reveals your IP to the service. The read request does not include your wallet ID or balances.
- Read BTC/USD directly on the board. The QBQ relay checks public prices from Bitstamp, Gemini and Kraken every 30 seconds. The wallet displays an estimate when at least two prices agree within 2% and the oldest observation is less than two minutes old. It hides stale conversions. The rate cannot sign a payment or set a QBQ market price.
- Read **Bitcoin / USD** as a conversion rate. Each side of the book shows the asking price or bid per QBQ. Dollar values come from that specific request. A request alone cannot establish a verified QBQ price.
- In **Trade**, choose **Buy QBQ** or **Sell QBQ**. Enter a QBQ amount and a BTC total. When there are requests on the other side, you can use the best ask or bid to fill in the total. Choose an expiry between one hour and 30 days. The default is 24 hours. Check the exact totals, rate, expiry and public market ID in the signing review. Confirm with the wallet password. A dedicated signing key is derived locally from the wallet recovery phrase.
- Select **Quick Swap**. Choose Buy QBQ or Sell QBQ. Enter a QBQ quantity, Bitcoin amount or dollar equivalent, or select a row. USD amounts convert to whole satoshis rounded down. Max finds the largest combination of up to three requests. The planner covers as much of the target as possible, then compares total prices and signature counts. Check the remaining amount and each price. The wallet checks the maker's signatures again before asking you to sign. The first accepted match closes the request to other matches.
- Open **Activity → Mine** to copy a public link or withdraw your interest. Either participant can cancel a match before expiry. If a response is lost, retry the same event while it is valid or check Activity before starting again.
- In the chart, **Depth** shows current requests. **7D** and **30D** compare the best bid and ask recorded on each UTC day. Switch between satoshis and the dollar price observed at the time. Missing observations stay blank. The buy and sell percentages measure open QBQ quantities.
- **Trade** accepts a USD total at a current BTC/USD quote. Enter a dollar amount and check the exact BTC total, or choose Max next to the payment amount. Move the slider to size a request. Quick Swap uses up to three eligible requests for its slider.
- **Online only** starts checked. On Windows, publishing starts automatic signed check-ins for the market ID of the active unlocked wallet. Open **Exchanger** once for a request published on an earlier version or another installation. Check-ins continue while minimized and stop when you switch, lock or quit. An observed signal expires within 90 seconds. See **Settlement & refunds** for your own open and matched requests even when a maker is offline.
- **Activity** opens beside the order book. Choose **Mine** or enter part of a request ID. Close the panel with **Esc**. **Settlement & refunds** opens in the same place. The chart and draft remain in view.
- **For new requests** deducts your existing open and matched amounts, including offline lots, from confirmed spendable QBQ for sales or a recent confirmed BTC balance for purchases. A $50 request against $100 in BTC at the same exchange rate leaves about $50 for other requests. Your actual wallet balance only changes after a payment. Check the exact BTC amount because dollar estimates move.
- **Allow partial matches** in Sell QBQ creates up to four independently signed requests. Check each amount. If posting stops, check Activity for completed lots before creating more.
- **All**, **Buy** and **Sell** filter the order book by maker side. Use version 1.3.3 or newer to act on a request longer than 24 hours. Cancelling a request ends the listing without moving funds. Matching cannot extend its lifetime.
- Anyone can save public terms, IDs and signatures and link requests by the same ID. The relay retains records for 24 hours after expiry. A maker with 64 retained publications has to wait for a record to age out before publishing again. Cancellation does not immediately free that slot. Never include recovery words or passwords in a message.

A request cannot lock or transfer money. **Do not pay a matching party.** No Mainnet settlement or refund is created by matching. Neither an advertised price nor a match counts as a completed trade. [Verification, privacy and risks](https://github.com/qubiqoin/qubiqoin/blob/v1.3.9/docs/public-market.md).

## Windows Exchanger on test networks

Follow the [step-by-step contract lab](spec/echange-protocol.md). It sets up a separate local Bitcoin Core regtest wallet and includes the exact PowerShell commands. The example uses a private QBQ chain and Bitcoin regtest. Bitcoin Core owns the BTC keys. Back up both wallets, the public terms, descriptor, funding output references and spending transaction IDs. Keep secrets and authentication cookies private.

- **Bitcoin on devnet** shows the local Core wallet, creates a receiving address and prepares an unsigned withdrawal PSBT. Check every recipient, change output and fee independently in Bitcoin Core before signing.
- **Publish an offer** builds public terms for an agreed pair of participants. Inspect the terms, import the descriptor, fund the two contracts, and verify both deposits. The local order book requires six confirmations on each chain. Exchanger the public ticket with your partner privately. It may reveal the relationship between your addresses.
- **Quick Swap** lets you select one whole funded offer. Selecting it records a local decision. Both participants still need to coordinate, monitor their own nodes and approve the required transactions. The wallet has no public order relay, escrow service or automatic claim service.
- **Your swaps** tracks the two spends. Use **Verify spends** with confirmed spending transaction IDs. **Trade history** includes only swaps with two verified claims. A single ask or bid cannot create a reference price. See the [price rules and limitations](spec/echange-price.md).
- **Refunds** lists cancelled and expired tickets. Cancelling a listing leaves on-chain deadlines unchanged. Refunds require a valid spend and a fee. Import a lost ticket with **Recover ticket**. Use the separate unfilled QBQ path only if BTC was never received.

| Time measured from the agreed opening | Action |
|---|---|
| Before 18 hours | Seller may claim BTC following verification. The claim exposes the secret. |
| After 24 hours | Buyer can refund unclaimed BTC when Bitcoin permits it. |
| Day 49 | Buyer should claim QBQ as soon as its chain clock permits. Allow confirmation time. |
| Day 50 | Seller refund becomes valid. After this point the competing spends can race. |

**A buyer who misses day 49 can lose the payment.** On day 50 a seller who already collected BTC can recover QBQ if the buyer's claim has yet to confirm. An unconfirmed Bitcoin claim can also leak the secret and later disappear, allowing the buyer to claim QBQ and refund BTC. Neither chain enforces settlement on the other. See the [timing experiment](swap-v2.md).

## Chrome wallet and community website

Use the [Chrome wallet page](https://qubiqoin.org/chrome/) and verify the separate ZIP checksum. Open `chrome://extensions` and enable Developer mode. Choose **Load unpacked** and select the extracted extension directory containing `manifest.json`. Create a separate QBQ wallet or restore a supported phrase in the verified extension. Back up all 24 word-number pairs offline before funding. The extension signs locally and uses the public API. Only the first receiving address is supported. Use the desktop to recover other addresses. You can also watch a public address or name. This sends that lookup to the public API. For a private local view, choose **Chrome → Create pairing code** on the desktop and use **Link** in the extension within 90 seconds. The local tab has read access for 15 minutes. Revoke it on the desktop or lock the wallet. See the [Chrome guide](https://qubiqoin.org/chrome/).

[Talks](https://qubiqoin.com/talks/) opens one full-screen public conversation. Anyone can read it. Sign in to post, reply or react. Register with a separate, unique password. Never share recovery words, private tickets, login codes or wallet credentials in a post.

On the website, choose **Add reaction** on a message to see the emoji. Only reactions in use appear with counts. Select yours again to remove it.

Choose **Reply** to quote a post or **Cancel** to remove the quote. To include someone, select **Mention @username**, select the author's name or type a prefix such as `@al` and choose from authors in the loaded conversation. A quoted reply can include a mention. Talks highlights names in public messages. A mention does not guarantee a notification. See the [Talks guide](https://qubiqoin.org/docs/visual-guides/talks/).

Authorized operators can open [Talks moderation](https://qubiqoin.com/talks/#moderation) with their moderator account and second factor. The page address alone grants no access.

[News](https://qubiqoin.com/news/) and the [Developer Center](https://qubiqoin.org/developers/) are public. The network map groups observed nodes by country. Geolocation is approximate. Empty country data on a private chain is normal.

## Developer Center and Console

Choose **Developer Center** for local network status, command examples, node API paths and guides. **Prepare in Console** fills in a command for review. You decide whether to run it. The search field in Console finds both command names and descriptions. The category menu narrows the list.

Some commands make network requests. Resolving a name can disclose it to the node. Checking the Bitcoin account can disclose your IP and Bitcoin address to Blockstream. **Copy result** writes to the system clipboard. Clearing the console does not erase copies elsewhere.

Use Tab to complete a command, arrows for history and `clear` to clear the session. Only listed read operations are available. The console cannot run shell commands, arbitrary RPC, key export or spending commands. Wallet output may be sensitive.

| Command | Result |
|---|---|
| `help` or `help getbalance` | Command list or a short explanation |
| `getblockchaininfo`, `getblockcount`, `getnetworkinfo`, `getconnectioncount` | Chain, verification and connectivity |
| `getmininginfo` | Local miner status |
| `getwalletinfo`, `getbalance`, `getaddress` | Balances and receiving address |
| `listtransactions 5`, `gettransaction <id>` | Recent activity or one transaction |
| `listnames`, `resolve aurora.q`, `validateaddress <address>` | Names, resolution and address checks |
| `getmarketinfo`, `verifyrequest <id>` | Read the public board and check signatures on a request |
| `getbtcinfo` | Built-in Bitcoin balance via Blockstream on mainnet or local Core on regtest |
| `getsyncstatus`, `getmempoolinfo`, `getstorageinfo` | Node progress, pending count and disk usage |
| `getchangeinfo`, `listspendable 5`, `listpending 5` | Change, spendable outputs and pending activity |
| `toqubits 1.25`, `toqbq 125000000` | Exact conversions between QBQ and qubits |

## Build and test from source

Use the pinned Rust toolchain on Windows, Python 3 and Node.js 24. Run from the repository root. See the [integration test instructions](spec/echange-protocol.md#repeatable-tests) for Bitcoin Core requirements.

```powershell
cargo build --release --locked -p qubiqoin-wallet -p qubiqoind -p qubiqoin-miner
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
python integrations/chrome/build.py
node --test apps/qubiqoin-wallet/tests/price.test.mjs deploy/talks/api.test.mjs
cargo test --release --locked -p qubiqoin-wallet -p qubiqoin-swap
cargo deny --locked check
```
