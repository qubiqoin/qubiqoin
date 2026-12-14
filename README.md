<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/assets/icons/readme-banner-dark.png">
    <img src="design/assets/icons/readme-banner-light.png" alt="QUBIQOIN. Post-quantum money. Built on qubits." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="docs/releases/1.2.9.md"><img alt="Android 1.2.9" src="https://img.shields.io/badge/Android-1.2.9-077e78?style=flat-square"></a>
  <a href="docs/releases/1.2.10.md"><img alt="Wallet 1.2.10" src="https://img.shields.io/badge/wallet-1.2.10-077e78?style=flat-square"></a>
  <img alt="Signatures: ML-DSA-87 and SLH-DSA-SHAKE-256s" src="https://img.shields.io/badge/every%20spend-ML--DSA--87%20%2B%20SLH--DSA--SHAKE--256s-096c75?style=flat-square">
  <img alt="Premine: none" src="https://img.shields.io/badge/premine-none-0b1222?style=flat-square">
  <img alt="Review: internal only, not independently audited" src="https://img.shields.io/badge/review-internal%20only-6b7280?style=flat-square">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0b1222?style=flat-square">
</p>

<p align="center">
  <a href="https://qubiqoin.com">qubiqoin.com</a> ·
  <a href="https://qubiqoin.com/explorer/">Explorer</a> ·
  <a href="https://qubiqoin.org">Wallet and software</a> ·
  <a href="https://qubiqoin.org/docs/">Documentation</a> ·
  <a href="docs/spec/consensus-v1.md">Consensus specification</a> ·
  <a href="SECURITY.md">Security</a>
</p>

# QUBIQOIN

**Post-quantum money. Built on qubits.**

[Signed downloads](https://qubiqoin.org/download/) · [Android APK](https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.9/QUBIQOIN-1.2.9-android.apk) · [Verify Android](integrations/android/README.md) · [Chrome](https://qubiqoin.org/chrome/) · [Illustrated guides](https://qubiqoin.org/docs/visual-guides/) · [Developer Center](https://qubiqoin.org/developers/)

**QUBIQOIN (QBQ) is a mineable, transparent, post-quantum cryptocurrency with
its own network, the QUBIQOIN Network.** Every spend must carry two
NIST-standardised post-quantum signatures, ML-DSA-87 (FIPS 204) **and**
SLH-DSA-SHAKE-256s (FIPS 205), and consensus refuses a spend that lacks
either. The QBQ signature profile has no single-signature mode and uses no elliptic curve. QBQ is mined
on CPUs and GPUs with KryptoHash, rewards are kept by consensus in a share-based
pool so no mining pool is needed, the supply is capped at 21,000,000 QBQ with
no premine, and readable Q-ID names such as `alex.q` stand for addresses. The
ledger is public: amounts and addresses are visible to everyone.

> [!IMPORTANT]
> **Status: mainnet launched on 2026-12-05 16:42 UTC.** Genesis block `35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d`, anchored to Bitcoin block 978903 (`00000000000000000000f64a8cb7cd7e138008a84e5fcaa2dfbbe04d28d3526c`). Release [v1.0.0](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.0.0). Release key fingerprint `1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009`, root key fingerprint `ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94`.
> QUBIQOIN is **internally reviewed, not independently audited**.

## Android 1.2.9

[Download the signed APK](https://github.com/qubiqoin/qubiqoin/releases/download/v1.2.9/QUBIQOIN-1.2.9-android.apk) · [Verify the upgrade](integrations/android/README.md) · [Release notes](docs/releases/1.2.9.md) · [Mobile gallery](https://qubiqoin.org/wallet/#android)

Choose **Switch** above your balance to add, restore or rename a wallet. Each wallet has its own keys and backup. Switching normally locks the previous wallet. **Keep wallets unlocked** lets you move between up to four while the app stays open. Only the selected wallet refreshes. Leaving the app locks them all.

Open **My addresses** to label a receiving address or check where your QBQ is available. In **Send** and **Q-Split**, **Choose address** limits the entire payment and fee to a single address. **Auto** can use several addresses. Check **Paying from** before approving.

<p align="center">
  <img src="integrations/android/screenshots/android-home.png" width="24%" alt="Android home with wallet switcher and My addresses">
  <img src="integrations/android/screenshots/android-wallets.png" width="24%" alt="Two separate wallets in the foreground">
  <img src="integrations/android/screenshots/android-addresses.png" width="24%" alt="Wallet address labels and spendable balances">
  <img src="integrations/android/screenshots/android-source.png" width="24%" alt="Choose a single payment source or use Auto">
</p>

## Wallet 1.2.10

**Talks on Windows and the web** · Quote a message, mention someone or open the emoji choices on that message. Only reactions people have used appear with counts. The stable release also includes Windows and Linux nodes and HiveOS binaries. Network rules are unchanged. Android and Chrome remain at 1.2.9.

[Release notes](docs/releases/1.2.10.md) · [Read the announcement](https://qubiqoin.com/news/#release-1210) · [Open Talks](https://qubiqoin.com/talks/) · [See mention suggestions](docs/images/site-talks-mention.png)

**QBQ payment fees** · Choose Economy, Standard or Compatible for ordinary transfers. Check the exact amount, fee and total before approving. Windows offers Priority only when it can improve the estimated block position. [How the queue estimate works](docs/q-express.md)

[![The Windows wallet shows the estimated fee, total, change and local queue before review](docs/images/wallet-send.png)](docs/q-express.md)

Sending **0.0004 QBQ** with one ordinary input and change uses 37,244 signed bytes. The fee depends on size and the rate you approve.

| Rate | Fee in QBQ | Total in QBQ | Fee as a share of this payment |
| --- | ---: | ---: | ---: |
| Economy | 0.00000038 | 0.00040038 | 0.095% |
| Standard | 0.00000373 | 0.00040373 | 0.9325% |
| Compatible | 0.00037244 | 0.00077244 | 93.11% |

[View the small payment](docs/images/wallet-small-payment.png) · [Compare fee choices](docs/releases/1.2.9.md) · [Check live node policy](https://api.qubiqoin.com/v1/fee)

The two lower rates require upgraded nodes and miners. Availability depends on the local queue, including the size of your payment. Wait for a block before treating a payment as confirmed. A node can still reject a payment if the queue changes. The [relay policy](docs/spec/mempool-policy.md) preserves block validation, replacement costs and the 37,156-qubit minimum ordinary output.

**Windows Exchange** pairs both balances with the public book. Choose **Enable USD** to see the Bitcoin price, dollar totals and per-QBQ bids and asks. A quote needs agreement across independent providers. Confirmed trades are still required for a verified QBQ reference.

**Developer Center** includes nine command examples, six API paths and seven guides. Search the [Console](docs/images/wallet-console.png) by task or browse 44 desktop commands. Selecting a command prepares it for review.

**GitHub profile PNGs** · [Dark](design/assets/brand/png/qubiqoin-github-dark-1024.png) · [Extra margin](design/assets/brand/png/qubiqoin-github-wide-1024.png) · [Light](design/assets/brand/png/qubiqoin-github-light-1024.png) · [Mint](design/assets/brand/png/qubiqoin-github-mint-1024.png)

**Payment speed** · [Pre-signed voucher experiment](docs/spec/fast-vouchers.md) measures the time to accept a conditional payment right. A forwarding test uses two independently funded channels on a private test chain. A Mainnet payment still needs a block to confirm.

**Live incoming payments.** Windows checks new node events automatically. Open **Receive** to see whether live detection or periodic checks are active. Overview shows incoming QBQ only while a payment is pending. On confirmation, the row stays in History and the banner disappears. Android refreshes while unlocked and Chrome checks the visible wallet. [How the wallet checks payments](docs/payment-tools.md#live-detection-on-windows)

**How fast is a QBQ payment?** A node can report an incoming transaction before a miner includes it in a block. Signing, relay and confirmation take separate amounts of time. QBQ [targets 60 seconds between blocks](docs/spec/consensus-v1.md). Paying a higher fee does not guarantee one-second settlement.

**Graphite dark mode** uses neutral surfaces across the websites, desktop, Android and Chrome. Mint highlights mark actions and status. The light palette is unchanged.

[Open Exchange](https://qubiqoin.com/exchange/) · [Public feed](https://api.qubiqoin.com/v1/market) · [Verification guide](docs/public-market.md)

**Quick Swap** shows what is available for the amount you enter. Choose **Buy QBQ** or **Sell QBQ** and type a quantity in QBQ or BTC. Windows also accepts a USD budget. It compares up to three whole requests, gives priority to the largest fill, chooses the best price on ties and shows the remainder. Windows and Chrome sign each match locally. The public page requires no account.

**Mainnet settlement is unavailable.** Signed requests are public expressions of interest. No funds are locked or transferred. Never send money directly to a matching party.

![Quick Swap in Windows with the live request book and a QBQ amount](docs/images/quick-swap.png)

**Receive Bitcoin from Exchange.** Choose **Add Bitcoin** to open your wallet’s QR code. Turn on **Enable live balance** to see confirmed and pending amounts as the provider reports them. This setting applies to the selected wallet. [See the changes and privacy controls](docs/releases/1.2.7.md).

**Sending again before the first block.** Windows and Android can spend verified change from your own payments. A 5 QBQ payment from one 10 QBQ coin leaves 4.99999962 QBQ with a 38-qubit fee. The wallet checks that the previous payment is still in the node’s queue. Older nodes can miss that payment and its children until confirmation.

**Q-Split** can pay up to 1,000 distinct recipients with a single transaction and fee. All recipients and amounts are public together. [Review the fee and change examples](docs/q-express.md).

One QBQ equals 100,000,000 qubits. A qubit is the smallest unit recorded in this ledger. The post-quantum description refers to QBQ signature algorithms. Bitcoin uses its own signature scheme. Read the [security model](https://qubiqoin.org/docs/visual-guides/signatures/) and [release limitations](docs/releases/1.2.10.md#release-scope) before moving funds.

[Windows guide](docs/wallet-guide.md) · [Full or Light DNA](docs/light-wallet.md) · [Payment tools](docs/payment-tools.md) · [Release verification](https://qubiqoin.org/docs/releases/verify-a-download/)

**Windows** asks how to connect to mainnet before downloading blocks. **Full DNA** is selected by default and validates every block locally. Choose **Light DNA** to use the project node or your own HTTPS endpoint. Both modes sign QBQ payments locally. Existing installations keep their settings.

**Android** is a standalone QBQ light wallet. New wallets use mainnet automatically. Devnet is optional in Settings before creation. You can unlock with a fingerprint or another strong biometric, then authorize a reviewed payment with a separate prompt. Password approval remains available. The phone signs locally and updates while open and unlocked. [Android privacy](https://qubiqoin.org/privacy/#android) · [Recover a Bitcoin address from Android 1.2.0](integrations/android/README.md#recover-a-bitcoin-address-from-android-120).

<p align="center">
  <img src="integrations/android/screenshots/android-receive.png" width="24%" alt="A selected receiving address on Android">
  <img src="integrations/android/screenshots/android-payments.png" width="24%" alt="Android payment requests and recipient tools">
  <img src="integrations/android/screenshots/android-network.png" width="24%" alt="Android network globe and country breakdown">
  <img src="integrations/android/screenshots/android-more.png" width="24%" alt="Android wallet tools and settings">
</p>

**Light client limits.** Your device verifies headers, filters and matching block data. A public node sees your IP, requests and submitted transactions. It can withhold data or show a stale chain. A proof of an output's creation cannot establish that it remains unspent.

Use **Q-Pay** for an invoice, **Q-Verify** to match incoming payments, **Q-Split** to pay several recipients and **Q-Alert** for notifications. Windows and Android display pending incoming QBQ separately from the spendable balance. A pending transfer can disappear. Check confirmations in History. [Q-Vault, Q-Inheritance and Q-Escrow](docs/payments-contracts.md) use a synchronized desktop Full DNA. Back up each contract descriptor and signing wallet before funding on either network.

![Wallet after confirmation on a private test network](docs/images/wallet-overview.png)

[Follow a 5 QBQ payment](https://qubiqoin.org/wallet/#incoming) · [View the matching History entry](docs/images/wallet-history.png) · [Android bulk payments](integrations/android/screenshots/android-batch.png) · [Fee and change examples](docs/q-express.md)

**Updating Windows?** Open **Settings → Updates → Check now**. A Setup installation verifies the signed mainnet manifest and installer before updating while idle. Portable installations require a manual update. The [Chrome wallet](https://qubiqoin.org/chrome/) has its own checksum. Keep your wallet backup offline. An update never asks for recovery words.

### Bitcoin on desktop

Open **Exchange → Add Bitcoin** or **Bitcoin → Add Bitcoin** to display the address and QR code after confirming your wallet backup. No node is required for the built-in account. The desktop derives one native SegWit address per QBQ wallet, reviews payments and signs locally. Blockstream provides balance information and broadcast. It sees your address and IP. Using one address links transactions. **Use Bitcoin Core** selects a separate wallet with a separate backup. [Receiving, signing and recovery](https://qubiqoin.org/docs/visual-guides/bitcoin/).

**Refresh balance** checks once. With live balance enabled, the built-in account checks about every 15 seconds while Exchange, Bitcoin or the deposit window is visible. Choose **Stop live balance** to stop automatic requests. **Last known** marks an older result when a check fails. A pending balance can change or disappear. Verify the individual deposit before accepting payment.

![Bitcoin wallet and its balance controls](docs/images/btc-wallet.png)

### Talks and founder moderation

Open [Talks](https://qubiqoin.com/talks/) for one full-screen conversation shared by the website and desktop wallet. Anyone can read earlier messages and search loaded posts with **Find**. Register on the website to post, reply and react. To write from the desktop, choose **Link wallet** on the website and enter the one-time code in **Talks** within three minutes.

Choose **Add reaction** for emoji or **Reply** to quote a post. **Cancel** removes the quote and keeps your draft. Select an author’s name or type `@` followed by a few letters to mention someone. Mentions and replies are public. A mention does not guarantee a notification. [Talks guide](https://qubiqoin.org/docs/visual-guides/talks/)

The [moderation dashboard](https://qubiqoin.com/talks/#moderation) requires the reserved founder account, its password and a single-use code valid for two minutes. The authorized browser session lasts one hour. A linked wallet cannot moderate. See the [operator guide](deploy/talks/README.md#founder-and-moderation) for setup, sign-in and recovery.

[Desktop conversation](docs/images/wallet-talks.png) · [Phone layout](docs/images/site-talks-mobile.png) · [Founder panel](https://qubiqoin.com/talks/#moderation)

![Moderation dashboard with sample accounts on an isolated server](docs/images/site-moderation.png)

### Exchange

![Mainnet Exchange showing separate Bitcoin and QBQ accounts](docs/images/btc-exchange.png)

| [Windows](docs/wallet-guide.md) | [Chrome](integrations/chrome/README.md) | [Public Exchange](https://qubiqoin.com/exchange/) |
| --- | --- | --- |
| Publish, match, cancel and verify signatures | Sign requests locally or browse without a wallet | Inspect the book, plan an amount and share a request |
| [Quick Swap](docs/images/quick-swap.png) | [Full tab](docs/images/chrome.png) | [Public data](https://api.qubiqoin.com/v1/market) |

> [!WARNING]
> **Use test coins only for cross-chain swaps.** The stable wallet starts on QBQ mainnet. Bilateral swaps require QBQ devnet and a separate Bitcoin Core regtest wallet. Mainnet swaps are disabled. The public relay records signed interest only. There is no automatic settlement service or independent audit. The [V3 contract tests](docs/swap-v3.md) move the seller’s seven-week lock before buyer funding.

| Open | What you can do |
|---|---|
| [Exchange](https://qubiqoin.com/exchange/) | Read, compare and share requests on Mainnet. Bilateral test tickets, verified deposits and refunds are available on private test networks only. [Contract walkthrough](docs/spec/echange-protocol.md) |
| [Price model](docs/spec/echange-price.md) | Inspect a settlement-based price in satoshis per QBQ. One listing cannot set a price. In the capture above there is one funded ask and no qualifying trade history, so the reference stays empty. |
| [Chrome](integrations/chrome/README.md) | Create, back up or restore a local QBQ wallet, receive funds and sign ordinary payments from the first address. Public watching and temporary read-only desktop pairing are separate options. |
| [Q-ID](https://qubiqoin.com/q-id/) | Create a PNG with the name, public payment address, network and QR code. Look the name up again before sending. |
| [Network](https://qubiqoin.com/network/) | Explore country totals, Windows-compatible flags and live activity from one observer. The wallet also has its own node view. |
| [Talks](https://qubiqoin.com/talks/) and [News](https://qubiqoin.com/news/) | Join the public conversation, reply to a post, react or link the desktop. The founder can pin or remove posts and mute or ban accounts. [Access and moderation](deploy/talks/README.md#founder-and-moderation). |
| [Wallet handbook](https://qubiqoin.org/docs/wallet-handbook/) | Set up a wallet, review a transaction, adjust sounds and inspect local data through a read-only console. |

### What the seven-week lock means

The seller may collect BTC on the first day. The buyer cannot claim QBQ until **day 49 from the agreed listing time**. On **day 50** the seller can race the buyer to recover unspent QBQ, even after collecting BTC. Conversely, an unconfirmed BTC claim may expose the secret and later disappear, allowing a buyer to claim QBQ and refund BTC. Cancellation leaves both locks in force. The [timing experiment](docs/swap-v2.md) documents why these risks still prevent mainnet swaps.

## Illustrated guides

<p align="center">
  <a href="https://qubiqoin.org/docs/visual-guides/map/"><img src="docs/images/visual-map.svg" width="49%" alt="Read the network map"></a>
  <a href="https://qubiqoin.org/docs/visual-guides/issuance/"><img src="docs/images/visual-issuance.svg" width="49%" alt="Explore eight eras of issuance"></a>
  <a href="https://qubiqoin.org/docs/visual-guides/confirmations/"><img src="docs/images/visual-confirmations.svg" width="49%" alt="Follow competing branches"></a>
  <a href="https://qubiqoin.org/docs/visual-guides/signatures/"><img src="docs/images/visual-signatures.svg" width="49%" alt="Compare signature sizes"></a>
</p>

| Topic | Walkthroughs |
|---|---|
| Wallet | [Recovery](https://qubiqoin.org/docs/visual-guides/backup/) · [Receive](https://qubiqoin.org/docs/visual-guides/receive/) · [Send](https://qubiqoin.org/docs/visual-guides/send/) · [Console](https://qubiqoin.org/docs/visual-guides/console/) |
| Identity and access | [Q-ID cards](https://qubiqoin.org/docs/visual-guides/qid/) · [Talks](https://qubiqoin.org/docs/visual-guides/talks/) · [Chrome](https://qubiqoin.org/docs/visual-guides/chrome/) · [Privacy](https://qubiqoin.org/docs/visual-guides/privacy/) |
| Networks | [Mining credits](https://qubiqoin.org/docs/visual-guides/mining/) · [Use Bitcoin](https://qubiqoin.org/docs/visual-guides/bitcoin/) |
| Swap lab | [Funding](https://qubiqoin.org/docs/visual-guides/swap-funding/) · [Claims](https://qubiqoin.org/docs/visual-guides/swap-claims/) · [Refunds](https://qubiqoin.org/docs/visual-guides/swap-refunds/) · [Recovery](https://qubiqoin.org/docs/visual-guides/swap-recovery/) · [Price example](https://qubiqoin.org/docs/visual-guides/swap-price/) |

## Contents

- [Android 1.2.9](#android-129)
- [Wallet 1.2.10](#wallet-1210)
- [Talks and founder moderation](#talks-and-founder-moderation)
- [Illustrated guides](#illustrated-guides)

- [What is in this repository](#what-is-in-this-repository)
- [Gallery](#gallery) · [Explorer screenshots](#explorer)
- [Specifications](#specifications)
- [Why two signatures, and what they cost](#why-two-signatures-and-what-they-cost)
- [Architecture](#architecture)
- [Run a DNA and mine](#run-a-dna-and-mine)
- [Exchanges and integrators](#exchanges-and-integrators)
- [Security and audits](#security-and-audits)
- [Build from source](#build-from-source)
- [Documentation](#documentation)
- [Derivation and license](#derivation-and-license)
- [Founder](#founder)

## What is in this repository

| | |
|---|---|
| **DNA (full node)** `qubiqoind` | Validates every block and both signatures of every spend, keeps the chain (full, archive or pruned), relays blocks, transactions and shares, and serves a REST API, a Bitcoin-Core-style JSON-RPC and a WebSocket. DNA is what QUBIQOIN Network calls a node. |
| **Miner** `qubiqoin-miner` | KryptoHash on the CPU, on NVIDIA GPUs through CUDA, or on any GPU through OpenCL. It needs a node and a payout address, never a key. |
| **Desktop wallet** | The Windows app keeps keys on the device and includes its own DNA, mining controls, Q-ID names, payment review and verified updates. Linux packages provide the node and miner. Hive OS has a separate miner package. |
| **Wallet daemon and command-line wallet** | `qubiqoin-walletd` for exchanges (deposits, withdrawals, JSON-RPC) and `qubiqoin-wallet-cli` for scripts and servers. |
| **qubiqoin.com** | The landing page with the explorer's search, the live network strip, latest blocks and transactions, the DNA Map, the calculator and the emission chart; the explorer (blocks, transactions with both signature sizes, addresses, names, rich list, distribution, mining and DNA statistics, network security); the network page with the DNA Map in 2D, 3D and as a table; mining and calculator; Q-ID lookup; Exchange timing and pricing, Talks and News. |
| **qubiqoin.org** | Downloads (listed only from a signed release manifest), the guided start, security and more than a hundred pages of documentation, from a ten-minute introduction to the full consensus specification. |
| **Integrations** | [Chrome extension](integrations/chrome/), [Talks service](deploy/talks/), [swap contracts](crates/qubiqoin-swap/) and the [desktop wallet](apps/qubiqoin-wallet/). |
| **Specifications and evidence** | Consensus, API, P2P, releases; design decisions; measured benchmarks and reward simulations; the internal review reports. |

## Gallery

Open any screenshot at full size. The Explorer shows public Mainnet data at the time of capture. Wallet, Q-ID and Talks examples use test accounts or sample data.

### Wallet and Chrome

<table>
  <tr>
    <td width="50%"><a href="docs/images/wallet-overview.png"><img src="docs/images/wallet-overview.png" alt="Desktop overview"></a><br><sub><b>Desktop overview</b> · Balances, verification and activity on a private devnet.</sub></td>
    <td width="50%"><a href="docs/images/wallet-swaps.png"><img src="docs/images/wallet-swaps.png" alt="Your swaps"></a><br><sub><b>Your swaps</b> · Two confirmed deposits, the selected offer and claim times.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/wallet-card.png"><img src="docs/images/wallet-card.png" alt="Q-ID card"></a><br><sub><b>Q-ID card</b> · A real registered devnet name with its payment QR code.</sub></td>
    <td width="50%"><a href="docs/images/wallet-console.png"><img src="docs/images/wallet-console.png" alt="Console"></a><br><sub><b>Console</b> · Local commands and verification status.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/wallet-send-review.png"><img src="docs/images/wallet-send-review.png" alt="Transaction review"></a><br><sub><b>Transaction review</b> · Check recipient, fee and signatures before you send.</sub></td>
    <td width="50%"><a href="docs/images/wallet-q-id.png"><img src="docs/images/wallet-q-id.png" alt="Q-ID management"></a><br><sub><b>Q-ID management</b> · Manage active names and payment targets.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/wallet-mining.png"><img src="docs/images/wallet-mining.png" alt="Mining"></a><br><sub><b>Mining</b> · Device selection and progress on a local chain.</sub></td>
    <td width="50%"><a href="docs/images/wallet-dna.png"><img src="docs/images/wallet-dna.png" alt="DNA"></a><br><sub><b>DNA</b> · The desktop wallet’s own full node.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/wallet-settings.png"><img src="docs/images/wallet-settings.png" alt="Preferences"></a><br><sub><b>Preferences</b> · Theme, sounds and locking controls.</sub></td>
    <td width="50%"><a href="docs/images/chrome.png"><img src="docs/images/chrome.png" alt="Chrome wallet"></a><br><sub><b>Chrome wallet</b> · Plan a Quick Swap or sign a request locally.</sub></td>
  </tr>
</table>

### Websites and guides

<p align="center">
  <a href="docs/images/mainnet/site-home-mobile.png"><img width="21%" src="docs/images/mainnet/site-home-mobile.png" alt="Mobile homepage and explorer search"></a>
  <a href="docs/images/mainnet/site-docs-illustrated.png"><img width="76%" src="docs/images/mainnet/site-docs-illustrated.png" alt="Illustrated guide to reviewing a QBQ payment and its fee"></a>
</p>

<table>
  <tr>
    <td width="50%"><a href="docs/images/mainnet/site-home-dark.png"><img src="docs/images/mainnet/site-home-dark.png" alt="Network home"></a><br><sub><b>Network home</b> · Search, network activity and navigation.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-home-light.png"><img src="docs/images/mainnet/site-home-light.png" alt="Light theme"></a><br><sub><b>Light theme</b> · The same tools in daylight.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/mainnet/site-exchange.png"><img src="docs/images/mainnet/site-exchange.png" alt="Exchange"></a><br><sub><b>Exchange</b> · Compare requests, plan an amount and view public activity.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-chrome.png"><img src="docs/images/mainnet/site-chrome.png" alt="Install Chrome"></a><br><sub><b>Install Chrome</b> · Set up a wallet, verify the ZIP and back up your words.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/site-talks.png"><img src="docs/images/site-talks.png" alt="Talks"></a><br><sub><b>Talks</b> · One full-screen chat with replies and reactions.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-news.png"><img src="docs/images/mainnet/site-news.png" alt="News"></a><br><sub><b>News</b> · Announcements and release notes.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/mainnet/site-developers.png"><img src="docs/images/mainnet/site-developers.png" alt="Developer Center"></a><br><sub><b>Developer Center</b> · Choose an integration path and explore the API.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-docs-light.png"><img src="docs/images/mainnet/site-docs-light.png" alt="Documentation"></a><br><sub><b>Documentation</b> · Search the guides and protocol references.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/mainnet/site-dna-map.png"><img src="docs/images/mainnet/site-dna-map.png" alt="DNA Map"></a><br><sub><b>DNA Map</b> · Country totals from a single observer.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-network.png"><img src="docs/images/mainnet/site-network.png" alt="Network status"></a><br><sub><b>Network status</b> · Network health and thresholds.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/site-q-id.png"><img src="docs/images/site-q-id.png" alt="Example Q-ID card on Devnet"></a><br><sub><b>Q-ID lookup</b> · Check a sample name’s owner, destination and expiry on Devnet.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-mining-calculator.png"><img src="docs/images/mainnet/site-mining-calculator.png" alt="Mining calculator"></a><br><sub><b>Mining calculator</b> · Estimate payouts under different assumptions.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/images/mainnet/site-home-live.png"><img src="docs/images/mainnet/site-home-live.png" alt="Latest activity"></a><br><sub><b>Latest activity</b> · Recent blocks and transactions.</sub></td>
    <td width="50%"><a href="docs/images/mainnet/site-home-emission.png"><img src="docs/images/mainnet/site-home-emission.png" alt="Issuance"></a><br><sub><b>Issuance</b> · Explore the halving schedule.</sub></td>
  </tr>
</table>

### Explorer

[Open the live Explorer](https://qubiqoin.com/explorer/) to search by height, hash, address or Q-ID. These desktop and mobile screenshots show Mainnet on 15 December 2026.

<p align="center">
  <a href="docs/images/mainnet/explorer-home.png"><img width="71%" src="docs/images/mainnet/explorer-home.png" alt="Desktop Explorer with the latest blocks, network hashrate and mempool count"></a>
  <a href="docs/images/mainnet/explorer-mobile.png"><img width="25%" src="docs/images/mainnet/explorer-mobile.png" alt="Mobile Explorer with search, block height, difficulty and issued QBQ"></a>
</p>

Follow one payment from [block 12,793](https://qubiqoin.com/explorer/#/block/12793) to its [transaction](https://qubiqoin.com/explorer/#/tx/234529ee9cb402f6c313f0e5f71e7e0adf8a3245a88d082ecc4d0d1c2e62ba12) and [receiving address](https://qubiqoin.com/explorer/#/address/qbq1qqgymwwr7gvautzg966r2qtvs9f3drju6h7c8zenjzpnpwf0wdcns7ddcy4).

<table>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-block.png"><img src="docs/images/mainnet/explorer-block.png" alt="Block 12,793 with its header hash and previous block"></a><br><sub><b>Block header</b> · Check the hash, confirmations and cumulative work.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-transaction.png"><img src="docs/images/mainnet/explorer-transaction.png" alt="Confirmed payment in block 12,793 with its fee and signature sizes"></a><br><sub><b>Transaction</b> · Compare the input and output totals, fee and signature sizes.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-address.png"><img src="docs/images/mainnet/explorer-address.png" alt="Receiving address showing the payment in its history and unspent outputs"></a><br><sub><b>Address history</b> · Match the output to the payment received.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-mining.png"><img src="docs/images/mainnet/explorer-mining.png" alt="Four charts for hashrate, difficulty, block time and mining credits"></a><br><sub><a href="https://qubiqoin.com/explorer/#/mining"><b>Mining statistics</b></a> · Compare hashrate, difficulty and block times over 24 hours.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-distribution.png"><img src="docs/images/mainnet/explorer-distribution.png" alt="Supply totals, address balance bands and the emission schedule"></a><br><sub><a href="https://qubiqoin.com/explorer/#/distribution"><b>Distribution</b></a> · See how issued QBQ divides between the reward pool, unpaid credits and unspent outputs.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/explorer-security.png"><img src="docs/images/mainnet/explorer-security.png" alt="Network indicators alongside published thresholds and observed node versions"></a><br><sub><a href="https://qubiqoin.com/explorer/#/security"><b>Network security</b></a> · Compare one node’s observations with the published thresholds.</sub></td>
  </tr>
</table>

## Specifications

| | |
|---|---|
| Coin | QBQ. 1 QBQ = 100,000,000 qubit |
| Ledger | Transparent UTXO chain. Amounts and addresses are public |
| Spend authorization | PQ-DUAL-v1: ML-DSA-87 **and** SLH-DSA-SHAKE-256s on every input |
| Supply | 21,000,000 QBQ nominal cap; exact issuance 20,999,999.727 QBQ |
| Block reward | 5 QBQ, halving every 2,100,000 blocks (about 4 years) |
| Block time | 60 seconds, difficulty adjusted every block (relative exponential moving average, N = 60) |
| Premine, founder allocation, developer tax | None |
| Proof of work | KryptoHash, memory-hard, CPU and GPU (CUDA, OpenCL) |
| Rewards | Share-based reward pool kept by consensus; shares are included within 4 blocks; no mining pool needed |
| Contracts | Payment, multisig, timelock, hash timelock, inheritance, escrow. Nothing else |
| Names | Q-ID: `alex.q` names in consensus; 50, 10 or 1 QBQ a year for 3, 4 or 5+ characters, paid to the miners' pool |
| Block size | 4 MiB, every byte counted, no witness discount |
| Tokens, NFTs, smart-contract platform, privacy features | None, by design |

**Rewards are not winner-takes-all.** Each block's subsidy and fees enter a
reward pool, and every share (a hash 32 times easier than a block) credits its
miner a slice of it. Rewards are proportional to hashrate when miners follow
the reference software. The scheme is not strategy-proof: QUBIQOIN shortens
upstream's share inclusion window from 32 blocks to 4, which was measured to
cut the advantage of withholding shares to about 3% and to stop a large miner
from emptying the pool in one block
([decision 0002](docs/decisions/0002-share-window-is-4-blocks.md),
[measurements](docs/research/reward-economics.md)).

## Why two signatures, and what they cost

ML-DSA is built on lattices; SLH-DSA only on hash functions. They fail in
different ways, if they fail at all, so breaking one family alone does not
unlock anyone's coins. Each signature binds the network, the genesis block,
the transaction, the output being spent, the policy branch and the complete
key bundle; an unknown signature profile never verifies.

```
                  +--------------------------+
 32-byte message  |  ML-DSA-87 signature     |--+
 that commits to  |  (lattice-based)         |  |
 the network, the +--------------------------+  +--> both valid --> spend accepted
 transaction, the |  SLH-DSA-SHAKE-256s sig  |  |
 spent output and |  (hash-based)            |--+    anything else --> rejected
 the full key     +--------------------------+
```

| Size or cost | Value |
|---|---:|
| ML-DSA-87 signature / public key | 4,627 / 2,592 bytes |
| SLH-DSA-SHAKE-256s signature / public key | 29,792 / 64 bytes |
| One single-signer authorization (key bundle and both signatures) | 37,078 bytes |
| Such authorizations in one 4 MiB block, at most | 113 |
| Time to produce one authorization | about 2 s |
| Time to verify one authorization | about 2.3 to 4 ms |

Measured, not estimated: [benchmark report](docs/benchmarks/pq-dual-v1/README.md).
Transactions are large and throughput is modest; that is the price of
requiring a hash-based signature on every spend. What this does not claim: it
does not make anything secure forever, it does not protect a compromised
computer or a leaked recovery phrase, and it does not extend to the Bitcoin
side of a BTC/QBQ swap.

## Architecture

```
  desktop wallet ──┐                                  ┌── qubiqoin.com / qubiqoin.org
  wallet-cli ──────┤   REST /v1 · JSON-RPC · WS      │   (static pages, strict CSP,
  walletd (exch.) ─┼──────────────► qubiqoind (DNA) ◄─┘    read the public REST API)
  miner (CPU/GPU) ─┘                     │
                                         │  P2P: hybrid X25519 + ML-KEM-768 transport,
                                         │  peer book, peer exchange, Kademlia-style DHT
                                         ▼
                                other DNA of the QUBIQOIN Network
```

| Path | Contents |
|---|---|
| `crates/qubiqoin-crypto` | Hashes, KDF, AEAD, hybrid KEM, PQ-DUAL-v1 |
| `crates/qubiqoin-pow` | KryptoHash: CPU, CUDA, OpenCL |
| `crates/qubiqoin-core` | Consensus: policies, transactions, sighash, addresses, Q-ID, filters, rewards, block validation |
| `crates/qubiqoin-store` | Chain storage and fork choice |
| `crates/qubiqoin-p2p` | Transport, peer book, DHT, reconnection, local reputation |
| `crates/qubiqoin-light` | Light client verification: headers, compact filters, inclusion proofs, names |
| `crates/qubiqoin-client` | HTTP client for a node, and a verifying chain source for wallets |
| `crates/qubiqoin-wallet-core` | Wallet engine: recovery phrase, key derivation, encrypted wallet file, scanning, sending, contracts, PSQT, Q-ID, signed messages |
| `crates/qubiqoin-owner-only` | Files only their owner can read: created restricted, and checked (Unix mode, Windows access control list) |
| `crates/qubiqoin-update` | Verified automatic updates |
| `apps/qubiqoind` | The DNA (full node) |
| `apps/qubiqoin-miner` | The miner |
| `apps/qubiqoin-wallet` | The desktop wallet: its own DNA by default, an optional Light DNA, the miner |
| `apps/qubiqoin-walletd`, `apps/qubiqoin-wallet-cli` | Wallet daemon for exchanges; command-line wallet |
| `apps/qubiqoin-release`, `apps/qubiqoin-setup` | Release manifest and signing tool; Windows installer |
| `tools/refimpl` | Independent Python reference implementation and vector generator |
| `tools/sim`, `tools/pq-bench` | Reward-economics simulator; signature cost benchmark |
| `website/` | Source of qubiqoin.com and qubiqoin.org, with its static checks, screenshots and live tests |
| `design/` | Brand kit and the shared design tokens |
| `deploy/` | Reviewed, secret-free server scripts |
| `docs/` | Specifications, decisions, research, evidence, review reports |

The network keeps working without the founder's servers: peers are found
through a peer book on disk, peer exchange and a DHT; reputation is local only,
so no message can make other nodes ban a peer; and there is no admin key, no
freeze, no confiscation and no founder checkpoint in consensus. The one lever
that exists, the release signing key for automatic wallet updates, has no role
in consensus, requires both signature components, cannot roll back and can be
turned off ([releases and upgrades](docs/spec/releases-and-upgrades.md)).

## Run a DNA and mine

Mainnet cannot be run yet: until its genesis block is frozen, `qubiqoind
--network mainnet` refuses to start. On a development network, from a build
of this repository:

```sh
# a DNA (full node) on devnet; the API listens on 127.0.0.1 only
qubiqoind --network devnet --data-dir ./devnet-node

# a wallet, and its first address (the recovery phrase is written to the file you name)
qubiqoin-wallet-cli --network devnet --wallet ./alice.qbq new --phrase-out ./alice.phrase

# mine to that address on the CPU, or on every usable GPU with --backend auto
qubiqoin-miner --node http://127.0.0.1:<devnet API port> --address dqbq1... --backend cpu
```

The miner never needs, reads or accepts a private key: it is given a payout
address and nothing else. Desktop users start mining from the wallet with one
click. The guides, with recorded runs, are on the documentation portal:
[run a Full DNA](https://qubiqoin.org/docs/dna/run-a-full-dna/),
[run the miner](https://qubiqoin.org/docs/mining/run-the-miner/),
[the command-line wallet](https://qubiqoin.org/docs/wallets/command-line-wallet/).

## Exchanges and integrators

- [From zero to deposits and withdrawals](https://qubiqoin.org/docs/integration/), recorded step by step on devnet.
- [docs/integration/exchanges.md](docs/integration/exchanges.md) and [docs/integration/walletd.md](docs/integration/walletd.md): the wallet daemon, confirmations, fees, the large-transaction profile.
- [docs/spec/api.md](docs/spec/api.md): the REST API and the Bitcoin-Core-style JSON-RPC; integers that can exceed 2^53 are exact decimal strings.
- [RPC examples](docs/integration/rpc-examples.md) and [wallet daemon RPC examples](docs/integration/walletd-rpc-examples.md).

QBQ is listed on no exchange. The project promises no listing and predicts no price.

## Security and audits

QUBIQOIN is **internally reviewed, not independently audited.** No outside
party has audited the protocol or the software. The internal review reports
are published in full, with every finding and its status:

| Report | Scope |
|---|---|
| [Consensus core and cryptography](docs/audit/2026-12-04-core-and-crypto.md) | Consensus rules, PQ-DUAL-v1, transactions, rewards, Q-ID |
| [Wallet stack](docs/audit/2026-12-04-wallet-stack.md) | Desktop wallet, wallet daemon, command-line wallet, signer |
| [Supply chain](docs/audit/2026-12-04-supply-chain.md) | Dependencies, builds, releases and updates |
| [Fuzzing](docs/audit/2026-12-04-fuzzing.md) | Parsers and validation under fuzzing |
| [All internal findings](docs/audit/2026-12-04-internal-findings.md) | Every finding with its status |
| [Findings inherited from upstream](docs/known-reference-findings.md) | What was found in the upstream project, and what became of it |

How it is checked: an independent Python reference implementation written from
the specification text agrees with the Rust code on every vector file;
negative tests through real blocks (one signature, mismatched components,
another network's signature, double spends); the supply invariant after every
block (issued = reward pool + unpaid credits + unspent outputs); and CI on
Linux and Windows with lints as errors and a secret scan.

Report vulnerabilities privately through
[GitHub security advisories](https://github.com/qubiqoin/qubiqoin/security/advisories/new).
No maintainer will ever ask for a recovery phrase, password or wallet file.
See [SECURITY.md](SECURITY.md).

## Build from source

Requirements: Rust 1.98.0 (pinned by `rust-toolchain.toml`) and a C toolchain.
No CUDA toolkit is needed to build.

```sh
# the DNA, the miner and the command-line wallet
cargo build --release --locked -p qubiqoind -p qubiqoin-miner -p qubiqoin-wallet-cli

# every test (Windows); on Linux add --exclude qubiqoin-setup
cargo test --release --locked --workspace
```

Tests run in release mode because one PQ-DUAL signature takes about two
seconds even when optimised.

```sh
# independent reference implementation (Python 3, standard library only)
python -m unittest discover -s tools/refimpl/tests -t tools/refimpl
python tools/refimpl/gen_vectors.py --check

# the websites: build, static checks, unit tests
python website/build.py
python website/dev/check.py
node --test "website/tests/*.test.mjs"
```

Enable the secret-scanning hooks once per clone with
`git config core.hooksPath .githooks`. This repository uses Git's SHA-256
object format; a recent Git is required to clone it.

## Documentation

- [Wallet and Chrome guide](docs/wallet-guide.md) · [Illustrated guides](https://qubiqoin.org/docs/visual-guides/)
- [Swap contracts, verification and refunds](docs/spec/echange-protocol.md) · [Reference price specification](docs/spec/echange-price.md)
- [Talks installation and moderation](deploy/talks/README.md) · [Chrome build and privacy](integrations/chrome/README.md)

The [Chrome 1.2.9 source](https://github.com/qubiqoin/qubiqoin/tree/v1.2.9/integrations/chrome) remains at the v1.2.9 tag. Use the published SHA-256 to verify the distributed ZIP. A local build can produce different WebAssembly bytes when the source directory or Rust dependencies change.

| Topic | Document |
|---|---|
| Consensus rules | [docs/spec/consensus-v1.md](docs/spec/consensus-v1.md) |
| Node and wallet API, Bitcoin-Core-style RPC | [docs/spec/api.md](docs/spec/api.md) |
| Peer-to-peer protocol | [docs/spec/p2p.md](docs/spec/p2p.md) |
| Peer discovery and reconnection | [docs/spec/peer-discovery-and-reconnection.md](docs/spec/peer-discovery-and-reconnection.md) |
| Node records and the DNA Map | [docs/spec/node-records-and-network-map.md](docs/spec/node-records-and-network-map.md) |
| Releases and updates | [docs/spec/releases-and-upgrades.md](docs/spec/releases-and-upgrades.md) |
| Signature cost measurements | [docs/benchmarks/pq-dual-v1/README.md](docs/benchmarks/pq-dual-v1/README.md) |
| Reward economics | [docs/research/reward-economics.md](docs/research/reward-economics.md) |
| Design decisions | [docs/decisions/](docs/decisions/) |
| What came from upstream and what changed | [docs/derivation.md](docs/derivation.md) |
| Design system and brand | [docs/design.md](docs/design.md) |

The documentation portal is at <https://qubiqoin.org/docs/>.

## Derivation and license

QUBIQOIN is derived from Genoryn Krypton (https://github.com/genoryn/genoryn),
pinned at commit `fe3748300b4f80e9ab0d369c65218b70843aac4c`. It keeps
upstream's proof of work, reward pool, emission schedule, difficulty
algorithm and header MMR, and replaces its shielded transaction system with
public UTXOs and mandatory dual post-quantum signatures. Upstream authorship
and both licenses are retained; see [NOTICE](NOTICE) and
[docs/source-baseline.md](docs/source-baseline.md).

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT), at your option.

## Founder

QUBIQOIN was started by **Zarazi Sokani**, a pseudonym; the person behind it
is not public. The founder holds no premine, no allocation and no key with a
role in consensus.
