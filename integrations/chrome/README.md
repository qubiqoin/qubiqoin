# QUBIQOIN for Chrome

Create a mainnet wallet, recover an existing Chrome backup, receive QBQ, sign payments, check recent history and share a Q-ID card. The Manifest V3 extension bundles the Rust wallet engine and all assets. A running desktop wallet is optional.

## Install and update

1. Download `qubiqoin-chrome-1.1.1.zip` from the [v1.1.1 release](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.1.1). Compare its SHA-256 with the [published digest](https://qubiqoin.org/chrome/) before extracting to a permanent folder.
2. Open `chrome://extensions`. Enable **Developer mode** and choose **Load unpacked**. Select the extracted folder containing `manifest.json`.
3. Pin QUBIQOIN. Open it and use the expand button for a full tab.

Updates are manual. Check your offline backup, verify the new ZIP, replace the contents of the same folder and click **Reload**. Removing the extension or clearing the profile can erase its encrypted key. An existing watch-only user can open the key icon to create a local wallet. Public addresses stay watch-only.

## Make and recover your wallet

Select **Create wallet** and write down all 24 word-number pairs offline, in order. Confirm the requested positions and set a unique password of at least 14 characters. The key icon opens **Wallet security**. Your password is required for every signature and backup check. The recovery display closes after a minute or when you leave the tab.

Select **Restore** in a clean profile to recover a Chrome wallet from its pairs. Check the full address against your records. This wallet uses a single mainnet address at account 0, receive index 0, without an extra passphrase. Change returns to the same address. Use the desktop app to recover a desktop backup with its other accounts, addresses and change paths.

The extension encrypts the 48-byte recovery entropy using Argon2id with 64 MiB, three passes, one lane and a fresh 32-byte salt. XChaCha20-Poly1305 authenticates the ciphertext with a fresh 24-byte nonce and a domain bound to this network and derivation path. One disposable worker runs each operation. Secrets must pass through browser memory while in use. Keep your computer and browser profile private. The extension has no protection against malware on your computer.

## Receive and pay

**Receive** shows the full address. **Save PNG** creates a 1200 × 700 payment card locally. The QR code contains only the public address. The eye button hides amounts in the interface. **Explorer** opens history beyond the five most recent entries.

For **Send**, enter a mainnet address or Q-ID and up to eight decimal places. Verify the full address with the recipient and check the network fee, total debit and change before entering your password. The wallet rechecks the destination and funding inputs, signs both post-quantum signatures and verifies the transaction with the core verifier. It selects up to eight mature ordinary payment outputs from the first 100 records and caps the absolute fee at 0.01 QBQ. The relay sees the signed transaction.

Chrome saves the transaction ID before submitting and blocks another payment while awaiting confirmation. If the popup closes or the reply is missing, check the transaction ID and your recipient’s wallet. The extension never retries automatically. Only clear an unresolved warning after independently verifying that the payment failed. Clearing a warning cannot reverse a transaction.

The [visual guide](https://qubiqoin.org/docs/visual-guides/chrome/) covers each step.

## Watch, link and explore

- **Watch an address** accepts a public `qbq1…` address or an active Q-ID ending in `.q`. Chrome checks address checksums locally and pins the original resolved address even if a Q-ID moves. Select **Open my wallet** to return.
- **Link** accepts a one-time code from the Chrome screen of your own unlocked desktop wallet within 90 seconds. The separate loopback tab gets read-only access for 15 minutes. Lock the desktop wallet or revoke access to end the session. Never enter a code supplied by another person.
- **Network** shows counts from a single observer and country flags. The sound button toggles local tones.
- **Exchange** describes test swaps on QBQ devnet and Bitcoin regtest. The desktop app handles Bitcoin. Chrome does not initiate swaps or sign Bitcoin transactions.

## Data and permissions

Chrome stores the encrypted wallet, public address, optional Q-ID, audio preference and pending payment details in local extension storage. The pairing code is cleared on submission and never saved there. The extension does not request access to other websites, tabs or browsing history. No content scripts, analytics or remote executable code are used.

The only host permission is `https://api.qubiqoin.com/*`. The public node sees your IP address, lookups and any signed transactions you submit. Chrome refreshes visible views every 60 seconds and relies on this node for balances, Q-ID resolution, funding outputs, fees and confirmation status. Local signature verification cannot replace independent chain validation. Use a full node for that.

The proxy accepts JSON only on the exact POST path `/v1/tx`, with an extension origin and `X-QBQ-Wallet: chrome-v1`. The 600 KiB limit accommodates eight inputs. These public headers are request filters. The node enforces rate limits and validates transactions. See [API specification](../../docs/spec/api.md).

## Build and test

Use Python 3.10 or newer and the [pinned Rust toolchain](../../rust-toolchain.toml) at repository root. The engine is a separate locked Cargo workspace. The build requires wasm-bindgen CLI 0.2.130, matching its Rust crate.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
python integrations/chrome/build.py
python -m pip install playwright
python -m playwright install chromium
python integrations/chrome/test_chrome.py
```

The build writes `.local/preview/chrome/` and `.local/preview/qubiqoin-chrome-1.1.1.zip`. It packages only listed files, normalizes text line endings, remaps build paths and fixes ZIP timestamps and permissions. Record the printed SHA-256 for the release. Set `QBQ_WASM_BINDGEN` to override the CLI path or `QBQ_WASM_TARGET` to select a separate build directory. Neither path belongs in the archive. Use the same OS, toolchain, Python and compression library to compare binary builds.

The default test loads the ZIP into a temporary Chrome profile. It tests create, backup, restore, approval, wrong passwords, moved names, signing, a simulated broadcast and confirmation. It also checks address handling, offline mode, QR card export, sound, country rendering and pairing navigation. It never submits test transactions to a public node.

- `--live` uses one public address and saves the observed Network view in `docs/images/chrome.png`. Payment tests are skipped.
- `--desktop` pairs with a disposable Windows devnet wallet. Build release binaries for the wallet, node and miner first. Set `QUBIQOIN_WALLET_TEST_BIN_DIR` to their folder if outside `target/release`. Ports 42960 and 42961 must be free.
- `python deploy/caddy/test_wallet_proxy.py` tests the proxy against a disposable loopback server. Supply Caddy 2.6.2 on PATH or set the `CADDY` environment variable.
