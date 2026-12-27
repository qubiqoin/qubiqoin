# QBQ for Chrome

Create a mainnet wallet, recover an existing Chrome backup, receive QBQ, sign payments, check recent history and share a Q-ID card. The Manifest V3 extension bundles the Rust wallet engine and all assets. A running desktop wallet is optional.

## Install and update

Version 1.3.10 bundles `fips204` 0.5.2 in the WebAssembly wallet engine. See the [security update in 1.3.1](../../docs/releases/1.3.1.md#security-update).

1. Find `qubiqoin-chrome-1.3.10.zip` in the [project releases](https://github.com/qubiqoin/qubiqoin/releases). Verify the [published SHA-256](https://qubiqoin.org/chrome/) before extracting to a permanent folder. The SHA-256 for 1.3.10 is `cd26dac0ada700ee12ffc12ca239378b672a93559765ef432b74a469390de176`.
2. Open `chrome://extensions`. Enable **Developer mode** and choose **Load unpacked**. Select the extracted folder containing `manifest.json`.
3. Pin QBQ (previously QUBIQOIN in 1.2.9). Open it and use the expand button for a full tab.

Updates are manual. Check your offline backup, verify the new ZIP, replace the contents of the same folder and click **Reload**. Removing the extension or clearing the profile can erase its encrypted key. An existing watch-only user can open the key icon to create a local wallet. Public addresses stay watch-only.

## Make and recover your wallet

Select **Create wallet** and write down all 24 word-number pairs offline, in order. Confirm the requested positions and set a unique password of at least 14 characters. The key icon opens **Wallet security**. Your password is required for every signature and backup check. The recovery display closes after a minute or when you leave the tab.

Select **Restore** in a clean profile to recover a Chrome wallet from its pairs. Check the full address against your records. This wallet uses a single mainnet address at account 0, receive index 0, without an extra passphrase. Change returns to the same address. Use the desktop app to recover a desktop backup with its other accounts, addresses and change paths.

The extension encrypts the 48-byte recovery entropy using Argon2id with 64 MiB, three passes, one lane and a fresh 32-byte salt. XChaCha20-Poly1305 authenticates the ciphertext with a fresh 24-byte nonce and a domain bound to this network and derivation path. One disposable worker runs each operation. Secrets must pass through browser memory while in use. Keep your computer and browser profile private. The extension has no protection against malware on your computer.

## Receive and pay

**Receive** shows the full address. **Save PNG** creates a 1200 × 700 payment card locally. The QR code contains only the public address. The eye button hides amounts in the interface. A nonzero **Pending net** shows the node’s currently reported unconfirmed payments into this address minus its unconfirmed spends. It can include change, can disappear and never increases the confirmed balance. **Explorer** opens history beyond the five most recent entries.

For **Send**, enter a mainnet address or Q-ID and up to eight decimal places. Verify the full address with the recipient and check the network fee, total debit and change before entering your password. The wallet rechecks the destination and funding inputs, signs both post-quantum signatures and verifies the transaction with the core verifier. It selects up to eight mature ordinary payment outputs from the first 100 records and caps the absolute fee at 0.01 QBQ. The relay sees the signed transaction.

Choose a fee rate per 1,000 bytes. Here is one 37,244-byte payment of 0.00040000 QBQ with change.

| Rate | Qubits per 1,000 bytes | Network fee | Total debit |
| --- | ---: | ---: | ---: |
| Economy | 1 | 0.00000038 QBQ | 0.00040038 QBQ |
| Standard | 10 | 0.00000373 QBQ | 0.00040373 QBQ |
| Compatible | 1,000 | 0.00037244 QBQ | 0.00077244 QBQ |

Economy is selected initially when available. Standard and Compatible require an explicit choice. An older node offers only Compatible. Economy and Standard need upgraded relays and miners, so confirmation can take longer. No rate guarantees inclusion.

The extension checks the transaction size against the node’s queue at review, at approval and after signing. If the selected rate becomes unavailable, refresh rates and review the payment again. Chrome never raises the rate automatically. If a remainder is too small to return, Economy and Standard stop for a new amount. Compatible shows any such remainder in the fee before signing.

Chrome saves the transaction ID before submitting and blocks another payment while awaiting confirmation. If the popup closes or the reply is missing, check the transaction ID and your recipient’s wallet. The extension never retries automatically. Only clear an unresolved warning after independently verifying that the payment failed. Clearing a warning cannot reverse a transaction.

The [visual guide](https://qubiqoin.org/docs/visual-guides/chrome/) covers each step.

## Watch, link and explore

- **Watch an address** accepts a public `qbq1…` address or an active Q-ID ending in `.q`. Chrome checks address checksums locally and pins the original resolved address even if a Q-ID moves. Select **Open my wallet** to return.
- **Link** accepts a one-time code from the Chrome screen of your own unlocked desktop wallet within 90 seconds. The separate loopback tab gets read-only access for 15 minutes. Lock the desktop wallet or revoke access to end the session. Never enter a code supplied by another person.
- **Network** shows counts from a single observer and country flags. The sound button toggles local tones.
- **Appearance** toggles the dark and light themes. **News** opens [the public site](https://qubiqoin.com/news/) in a separate tab.

## Exchanger

**Exchanger** opens the public QBQ/BTC market. The expand button opens a wider view. **Buy QBQ** shows sellers and **Sell QBQ** shows buyers. A request expresses interest without proving funds. It cannot set a verified price, reserve coins, start a swap or settle a trade. Never send coins directly based on a request.

Chrome rejects a Mainnet v1 feed that reports settlement, funded orders, settled trades or a verified QBQ price. The open and matched requests must agree with the active entries in the same feed’s history. If the check fails, market actions pause until a fresh, consistent response arrives. This check cannot detect requests omitted from both lists.

**Online only** is checked by default. Clear the checkbox above the book to view requests from offline makers or makers with unknown status. Quick Swap and new matches always require a current signed maker check-in reported by the relay. Chrome does not send check-ins. To receive matches on a Chrome publication, the same market ID must check in through QBQ desktop. Cancellation and retrieval of an existing match receipt remain available without a new check-in.

**Chrome can publish sell requests and match buy requests.** To spend BTC, use QBQ desktop. Chrome can compare BTC and USD prices and draft a purchase, but it has no Bitcoin balance to verify.

For sales, **Max** and the percentage slider in **Trade** or **Quick Swap** use the QBQ available for new requests before fees. The extension checks your public address with the node and counts up to eight mature payment outputs among the first 100 records. It subtracts your active sales, including requests you matched as the seller. Online filters do not affect the limit. For example, 10 spendable QBQ and 4 QBQ in open sales leave room to request another 6 QBQ. All 10 QBQ remain spendable.

Chrome checks your address again before signing a sale, submitting it and retrying it. A pending payment, a stale market feed or an unverifiable balance can block new requests. Cancelling an existing request needs no balance check. The calculation limits requests made by this wallet. It cannot guarantee another participant’s funds or stop coins being spent separately.

When the public feed includes a recent BTC/USD quote from at least two distinct supported sources, Chrome shows dollar estimates for Bitcoin, the price per QBQ in each request, and the requested total. Quick Swap also shows the estimated dollar value of the suggested BTC total. These estimates disappear if the feed is stale or the quote reaches two minutes old. No extra host permission is required. The signed amounts stay in QBQ and BTC.

[Popup](../../docs/images/chrome-exchange-popup.png) · [Expanded market](../../docs/images/chrome-exchange-tab.png) · [30-day request form](screenshots/chrome-publish-30-days.png)

1. Open **Trade**, choose a side and enter the QBQ amount and total BTC. With a fresh quote, select **USD** to enter a dollar total. Each edit converts to BTC once, rounding down to eight decimals. Later quotes leave that BTC amount unchanged. If the quote expires, switch to **BTC** to review the fixed amount or wait for a fresh quote. Select **Expires in** for 1, 6, 12 or 24 hours, or 3, 7, 14 or 30 days. The default is 24 hours. Check the exact UTC expiry, amounts, rate and public market ID before signing. Review sets the deadline, so waiting to sign shortens the remaining listing time. The BTC amount stays fixed even if market prices move. Publishing reveals your terms and a stable, separate market ID derived locally from this wallet. Older wallets need a password once to derive that ID.
2. In **Quick Swap**, pick **QBQ** or **BTC** and enter what you want to pay or receive. Funded orders and open requests have separate totals. The planner favors an exact whole request, then the closest total within your amount using up to three requests. At equal totals it favors the best rate. A larger request is marked as above your amount. Check the maker ID and terms with **Review match** for each request separately. Chrome verifies the original announcement signature locally before signing a match. Publishing, matching and cancellation each require explicit review and the wallet password.
3. **My activity** shows open requests and recent updates for your market ID. Select a row to share its public link or cancel an open or matched request. Either participant may cancel a match. Anyone can look up an ID or link in the current feed.
4. **History** separates recent request activity from settled trades. No deposits or refunds occur in this view. Manage any existing desktop contracts in the original desktop wallet.

The book shows local expiry times. Matching and cancellation keep the original signed expiry. Expired requests drop out of Quick Swap. To change the amount or deadline of an open request, cancel it and check the result before publishing a new one.

If a reply is lost, check the request ID. During the 90-second freshness window, an explicit retry rechecks the request and can resend the identical signed announcement. A request already in the book counts only once. Clearing a local reminder cannot cancel a published request. Expired and cancelled announcements can remain visible in public history.

## Data and permissions

Chrome stores the encrypted wallet, public address, optional Q-ID, sound and theme preferences and pending payment details in local extension storage. The pairing code is cleared on submission and never saved there. The extension does not request access to other websites, tabs or browsing history. No content scripts, analytics or remote executable code are used.

The only host permission is `https://api.qubiqoin.com/*`. The public node sees your IP address, lookups and any signed transactions you submit. While the balance or receiving card is visible, Chrome refreshes the address about five seconds after the previous reply. The pending payment view checks the transaction ID at the same interval. Other network indicators refresh every 60 seconds. Chrome relies on this node for balances, Q-ID resolution, funding outputs, fees and confirmation status. Local signature verification cannot replace independent chain validation. Use a full node for that.

The extension posts JSON to `/v1/tx` for payments and `/v1/market` for signed market announcements, with an extension origin and `X-QBQ-Wallet: chrome-v1`. The 600 KiB payment limit accommodates eight inputs. These public headers are request filters. The node enforces rate limits and validates transactions. See [API specification](../../docs/spec/api.md).

While Exchanger is visible, Chrome requests the public feed every 15 seconds. A failed refresh or feed older than 90 seconds disables signing. The service sees your IP, requests for public proofs and signed announcements. Chrome stores the public market ID with the encrypted wallet and saves any unresolved signed announcement locally.

## Build and test

Use Python 3.10 or newer and the [pinned Rust toolchain](../../rust-toolchain.toml) at repository root. The engine is a separate locked Cargo workspace. The build requires wasm-bindgen CLI 0.2.130, matching its Rust crate.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
python integrations/chrome/build.py
python -m pip install playwright
python -m playwright install chromium
python integrations/chrome/test_chrome.py
node --test integrations/chrome/market.test.mjs
cargo build --locked --release -p qubiqoin-market
python integrations/chrome/test_market.py
```

The build writes `.local/preview/chrome/` and `.local/preview/qubiqoin-chrome-1.3.10.zip`. It packages only listed files, normalizes text line endings, remaps build paths and fixes ZIP timestamps and permissions. Record the printed SHA-256 for the release. Set `QBQ_WASM_BINDGEN` to override the CLI path or `QBQ_WASM_TARGET` to select a separate build directory. Neither path belongs in the archive. Use the same OS, toolchain, Python and compression library to compare binary builds.

The Exchanger test launches the local market binary on loopback with disposable storage and two fresh Chrome profiles. It checks 30-day publication, exact signed deadlines, stale quotes, removal of expired requests, recovery from a future-dated feed, signature verification, retry after a lost reply, exact matching, cancellation and changes in spendable funds between signing and submission. Set `QBQ_MARKET_BIN` to override the binary location. The separate `test_market.py --capture` mode takes read-only screenshots of the current public book with no wallet loaded.

The default test loads the ZIP into a temporary Chrome profile. It checks signed output values for all three rates, rejects a changed queue before relay and simulates a lost submission reply. It also tests backup, restore, wrong passwords, moved names, confirmation, offline mode, QR card export, sound, country rendering and pairing navigation. It never submits test transactions to a public node.

- `--live` uses one public address and saves the observed Network view in `docs/images/chrome.png`. Payment tests are skipped.
- `--desktop` pairs with a disposable Windows devnet wallet. Build release binaries for the wallet, node and miner first. Set `QUBIQOIN_WALLET_TEST_BIN_DIR` to their folder if outside `target/release`. Ports 42960 and 42961 must be free.
- `python deploy/caddy/test_wallet_proxy.py` tests the proxy against a disposable loopback server. Supply Caddy 2.6.2 on PATH or set the `CADDY` environment variable.
