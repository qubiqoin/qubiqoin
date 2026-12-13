# QUBIQOIN Wallet 1.1 preview

[ქართული ინსტრუქცია](wallet-preview-ka.md) · [Release](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.1.0-preview.1) · [Wallet handbook](https://qubiqoin.org/docs/wallet-handbook/) · [Report a security issue](https://github.com/qubiqoin/qubiqoin/security)

Use a disposable test wallet. Do not restore a phrase that controls real funds. This Windows x64 portable preview and the unpacked Chrome companion have checksums and are separate from the signed mainnet release channel. The original [1.0.2 downloads](https://qubiqoin.org/download/) remain available.

## Start on Windows

1. Download the Windows ZIP and `SHA256SUMS` from the same release. In PowerShell, use `Get-FileHash .\QUBIQOIN-1.1.0-preview.1-windows-x64-portable.zip -Algorithm SHA256`. Compare the complete value. Repeat for the Chrome ZIP. A matching digest checks the file against the published checksum. A compromised source could replace both. No stable-channel release signature is attached to these archives.
2. Extract into a new directory. Keep the node, wallet, miner and `geo` directory together. Open `qubiqoin-wallet.exe`. Use the default devnet and check the test-coins label. The default preview data directory has its own `preview-1.1` subdirectory. Never point `--data-dir` at an existing wallet.
3. Choose a separate password. Back up the test phrase offline and finish the confirmation step. Keep inbound connections and router mapping off unless needed. Wait for your DNA to be ready. Mining on your private devnet can generate disposable test funds. Payouts need time to mature.
4. Use **Receive** to copy an address or save an address card. For a registered name, choose **Q-ID → Q-ID card → Save PNG**. The QR code contains the address. A name can expire or point elsewhere later. Sharing the picture also tells others which address you use.
5. **Settings** controls desktop sounds. Chrome has its own sound control. The browser may defer audio until the first interaction. Closing a browser tab or killing the application can interrupt an exit tone.

## Echange and Bitcoin

Follow the [step-by-step contract lab](spec/echange-protocol.md). It sets up a separate local Bitcoin Core regtest wallet and includes the exact PowerShell commands. The example uses a private QBQ chain and Bitcoin regtest. Bitcoin Core owns the BTC keys. Back up both wallets, the public terms, descriptor, funding output references and spending transaction IDs. Keep secrets and authentication cookies private.

- **Bitcoin** shows the local Core wallet, creates a receiving address and prepares an unsigned withdrawal PSBT. Check every recipient, change output and fee independently in Bitcoin Core before signing.
- **Publish an offer** builds public terms for an agreed pair of participants. Inspect the terms, import the descriptor, fund the two contracts, and verify both deposits. The local order book requires six confirmations on each chain. Exchange the public ticket with your partner privately. It may reveal the relationship between your addresses.
- **Quick Swap** lets you select one whole funded offer. Selecting it records a local decision. Both participants still need to coordinate, monitor their own nodes and approve the required transactions. The wallet has no public order relay, escrow service or automatic claim service.
- **Your swaps** tracks the two spends. Use **Verify spends** with confirmed spending transaction IDs. **Trade history** includes only swaps with two verified claims. A single ask or bid cannot create a reference price. See the [price rules and limitations](spec/echange-price.md).
- **Refunds** lists cancelled and expired tickets. Cancelling a listing leaves on-chain deadlines unchanged. Refunds require a valid spend and a fee. Import a lost ticket with **Recover ticket**. Use the separate unfilled QBQ path only if BTC was never received.

| Time measured from the agreed opening | Action |
|---|---|
| Before 18 hours | Seller may claim BTC following verification. The claim exposes the secret. |
| After 24 hours | Buyer can refund unclaimed BTC when Bitcoin permits it. |
| Day 49 | Buyer should claim QBQ as soon as its chain clock permits. Allow confirmation time. |
| Day 50 | Seller refund becomes valid. After this point the competing spends can race. |

**A buyer who misses day 49 can lose the payment.** Do not rely on the wall clock, a cancelled listing or a notification. Check both chains. The safety cutoff is wallet policy. Unconfirmed transactions and reorganizations can change the result.

## Link a browser or join the community

Open `chrome://extensions` and enable Developer mode. Choose **Load unpacked** and select the extracted extension directory containing `manifest.json`. Use a public address or name to watch a mainnet balance. This sends that lookup to the public API. For a private local view, choose **Chrome → Create pairing code** on the desktop and use **Link** in the companion within 90 seconds. The local tab has read access for 15 minutes. Revoke it on the desktop or lock the wallet. See the [Chrome guide](https://qubiqoin.org/chrome/).

[Talks](https://qubiqoin.com/talks/) is a centrally hosted public chat. Register with a separate, unique password. Generate a one-use linking code on the site and enter it under **Talks** in the desktop wallet within three minutes. The code is separate from Chrome pairing. Use **Disconnect** and sign out on the site. Never share recovery words, private tickets, login codes or wallet credentials in a post.

[News](https://qubiqoin.com/news/) and the [Developer Center](https://qubiqoin.org/developers/) are public. The network map groups observed nodes by country. Geolocation is approximate. Empty country data on a private chain is normal.

## Console

Use Tab to complete a command, arrows for history and `clear` to clear the session. Only listed read operations are available. The console cannot run shell commands, arbitrary RPC, key export or spending commands. Wallet output may be sensitive.

| Command | Result |
|---|---|
| `help` or `help getbalance` | Command list or a short explanation |
| `getblockchaininfo`, `getblockcount`, `getnetworkinfo`, `getconnectioncount` | Chain, verification and connectivity |
| `getmininginfo` | Local miner status |
| `getwalletinfo`, `getbalance`, `getaddress` | Balances and receiving address |
| `listtransactions 5`, `gettransaction <id>` | Recent activity or one transaction |
| `listnames`, `resolve aurora.q`, `validateaddress <address>` | Names, resolution and address checks |
| `getmarketinfo`, `getbtcinfo` | Local tickets and connected Bitcoin Core wallet |

## Build and check the preview

Use the pinned Rust toolchain on Windows, Python 3 and Node.js 24. Run from the repository root. See the [integration test instructions](spec/echange-protocol.md#repeatable-tests) for Bitcoin Core requirements.

```powershell
cargo build --release --locked -p qubiqoin-wallet -p qubiqoind -p qubiqoin-miner --features qubiqoin-wallet/preview
python integrations/chrome/build.py
python tools/dev/package-wallet-preview.py --stable-zip .\QUBIQOIN-1.0.2-windows-x64-portable.zip
node --test apps/qubiqoin-wallet/tests/price.test.mjs deploy/talks/api.test.mjs
cargo test --release --locked -p qubiqoin-wallet -p qubiqoin-swap
cargo deny --locked check
```

Package immediately after the preview build. The packaging script takes only the DB-IP table from the pinned historical ZIP. The wallet, miner and node executables come from the new build. The release artifact list excludes configuration, wallet data, test fixtures, local signing material and service databases.
