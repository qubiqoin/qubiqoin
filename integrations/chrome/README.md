# QBQ for Chrome

Create a mainnet wallet, recover an existing Chrome backup, receive QBQ, sign payments, check recent history and share a Q-ID card. The Manifest V3 extension bundles the Rust wallet engine and all assets. A running desktop wallet is optional.

## Install and update

Version 1.3.17 bundles `fips204` 0.5.2 in the WebAssembly wallet engine. See the [security update in 1.3.1](../../docs/releases/1.3.1.md#security-update).

1. Find `qubiqoin-chrome-1.3.17.zip` in the [project releases](https://github.com/qubiqoin/qubiqoin/releases). Verify the [published SHA-256](https://qubiqoin.org/chrome/) before extracting to a permanent folder. The SHA-256 for 1.3.17 is `1ea5efb753986605b206405e98f58a93016a6ef1be97e1662c5c1374e7716b6e`.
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

In 1.3.17, the read-only **QBQ/BTC quote book** shows the relay’s V2 checks of existing time locks. A bid reports BTC locked by a buyer. An ask reports QBQ locked by a seller. Expand a quote for the public key or key ID, transaction ID, output index, confirmations, expiry and lock threshold. Each quote needs at least six confirmations on its funding chain.

Chrome checks the format and freshness of the response. The public relay uses a local QBQ node and compares Bitcoin observations from Blockstream and mempool.space. These hosted services can fail or report incorrect data. Chrome does not independently verify either chain.

In the full tab, choose **Calculator** to compare proposed totals or **Find quotes** to inspect a whole quote by amount. Choose **Asks** for offers backed by QBQ and **Bids** for offers backed by BTC. These controls replace **Trade** and **Quick Swap** on Mainnet. The compact popup keeps the short quote list.

**Mainnet settlement is unavailable.** The interface no longer offers new reservations. Earlier reservations only closed two listings. No participant acquired a claim on the other asset. Never pay a quote directly.

Windows 1.3.17 keeps new market deposits disabled. To recover an existing lock, unlock the [original Windows wallet](../../docs/public-market.md#follow-the-deposit-and-restore-a-return) and open **Exchanger → Locks and returns**. Windows searches its local backups automatically. **Find my returns** repeats the check. Chrome cannot import a `.qbqlock` file or submit a return, even when paired.

**Request archive** works separately. Earlier requests, including matched requests, never locked QBQ or BTC. Their amounts are historical terms. Only the original participants can sign a cancellation. Never send money for a quote or archived record.

1. Open **Exchanger → My requests** with the same wallet you used to publish or match the request. Choose **Archive** to inspect other records or **History** to see closed records. You can search by ID.
2. Check the original amounts, request ID and expiry. Either original participant can withdraw an open or matched request before it expires.
3. Choose **Review cancellation**. After checking the details, enter your wallet password and select **Sign and cancel**. Chrome checks the archived signatures locally. A stale feed or a change to the terms stops signing.
4. If a reply is lost, refresh and check the request ID. **Retry identical cancellation** resends only the same signed cancellation while valid. Dismissing a local reminder leaves the public record unchanged. An expired or cancelled request needs no payment.

[Popup](../../docs/images/chrome-exchange-popup.png) · [Expanded Exchanger](../../docs/images/chrome-exchange-tab.png) · [Public quotes and archive](https://qubiqoin.com/exchange/)

## Data and permissions

Chrome stores the encrypted wallet, public address, optional Q-ID, sound and theme preferences and pending payment details in local extension storage. The pairing code is cleared on submission and never saved there. The extension does not request access to other websites, tabs or browsing history. No content scripts, analytics or remote executable code are used.

The only host permission is `https://api.qubiqoin.com/*`. The public node sees your IP address, lookups and any signed transactions you submit. While the balance or receiving card is visible, Chrome refreshes the address about five seconds after the previous reply. The pending payment view checks the transaction ID at the same interval. Other network indicators refresh every 60 seconds. Chrome relies on this node for balances, Q-ID resolution, funding outputs, fees and confirmation status. Local signature verification cannot replace independent chain validation. Use a full node for that.

The extension posts JSON to `/v1/tx` for payments and `/v1/market` for signed cancellations, with an extension origin and `X-QBQ-Wallet: chrome-v1`. The 600 KiB payment limit accommodates eight inputs. These public headers are request filters. The node enforces rate limits and validates transactions. See [API specification](../../docs/spec/api.md).

While Exchanger is visible, Chrome reads the quote book at `/v1/market/locked` and the archive at `/v1/market` every 15 seconds. The quote request includes no wallet or account ID. If either chain observer is unavailable, a funding check exceeds 30 seconds or a quote expires, Chrome clears the displayed quotes until a valid refresh. The archive can still be used independently. A failed archive refresh or an archive 90 seconds old disables cancellation signing. The service sees your IP, requests for public proofs and signed cancellations. Chrome stores the public market ID with the encrypted wallet and saves any unresolved signed cancellation locally.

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

The build writes `.local/preview/chrome/` and `.local/preview/qubiqoin-chrome-1.3.17.zip`. It packages only listed files, normalizes text line endings, remaps build paths and fixes ZIP timestamps and permissions. Record the printed SHA-256 for the release. Set `QBQ_WASM_BINDGEN` to override the CLI path or `QBQ_WASM_TARGET` to select a separate build directory. Neither path belongs in the archive. Use the same OS, toolchain, Python and compression library to compare binary builds.

The Exchanger test uses a loopback relay, disposable Chrome profiles and a local fixture of earlier requests. It checks archive filtering, signing by participants, recovery from a lost reply and cancellation without a payment. Set `QBQ_MARKET_BIN`, `QBQ_MARKET_FIXTURE_BIN` and `QBQ_CHROME_TEST_ZIP` to override the paths. The `test_market.py --capture` mode uses the same isolated test data.

The default test loads the ZIP into a temporary Chrome profile. It checks signed output values for all three rates, rejects a changed queue before relay and simulates a lost submission reply. It also tests backup, restore, wrong passwords, moved names, confirmation, offline mode, QR card export, sound, country rendering and pairing navigation. It never submits test transactions to a public node.

- `--live` uses one public address and saves the observed Network view in `docs/images/chrome.png`. Payment tests are skipped.
- `--desktop` pairs with a disposable Windows devnet wallet. Build release binaries for the wallet, node and miner first. Set `QUBIQOIN_WALLET_TEST_BIN_DIR` to their folder if outside `target/release`. Ports 42960 and 42961 must be free.
- `python deploy/caddy/test_wallet_proxy.py` tests the proxy against a disposable loopback server. Supply Caddy 2.6.2 on PATH or set the `CADDY` environment variable.
