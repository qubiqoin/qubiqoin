<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/assets/icons/readme-banner-dark.png">
    <img src="design/assets/icons/readme-banner-light.png" alt="QBQ · Built for today. Aiming for 1,000 years." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="docs/releases/1.3.5.md"><img alt="Android 1.3.5" src="https://img.shields.io/badge/Android-1.3.5-bb0628?style=flat-square"></a>
  <a href="docs/releases/1.3.15.md"><img alt="Windows wallet 1.3.15" src="https://img.shields.io/badge/Windows-1.3.15-bb0628?style=flat-square"></a>
  <img alt="Signatures: ML-DSA-87 and SLH-DSA-SHAKE-256s" src="https://img.shields.io/badge/every%20spend-ML--DSA--87%20%2B%20SLH--DSA--SHAKE--256s-bb0628?style=flat-square">
  <img alt="Premine: none" src="https://img.shields.io/badge/premine-none-18181b?style=flat-square">
  <img alt="Review: internal only, not independently audited" src="https://img.shields.io/badge/review-internal%20only-6b7280?style=flat-square">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-18181b?style=flat-square">
</p>

# QBQ · QUBIQOIN

**Built for today. Aiming for 1,000 years.** Our long-term goal is to keep payments independently verifiable across generations. Public rules, test vectors and signed updates give future maintainers a way to check compatibility. A thousand years is a design goal. It carries no guarantee of uptime or future security.

Each QBQ payment requires two different post-quantum signatures per signer. Verify both on your own node. QBQ stands for Qubit Coin. One QBQ divides into 100 million qubits, the smallest units of account on the QUBIQOIN network.

[Whitepaper](docs/whitepaper.md) · [PDF](docs/QCoin-Whitepaper.pdf) · [Wallet downloads](https://qubiqoin.org/download/) · [Explorer](https://qubiqoin.com/explorer/) · [Exchanger](https://qubiqoin.com/exchange/) · [Documentation](https://qubiqoin.org/docs/) · [Developer Center](https://qubiqoin.org/developers/)

![QBQ on Windows in dark mode with an isolated Devnet balance and recent activity](docs/images/wallet-overview.png)

**New in 1.3.15** · In the Windows [Exchanger](docs/public-market.md), one password approval funds the lock you reviewed. The wallet saves and verifies an encrypted return before sending the deposit. On the website, [Top traders](https://qubiqoin.com/exchange/#top-traders) ranks public keys by amounts locked in active quotes. **Mainnet trade settlement remains unavailable.** [Read the return rules](https://qubiqoin.org/security/#release-1315).

> **[QBQ 1.3.15 includes the Windows startup fix](docs/releases/1.3.15.md).** If 1.3.3 stays on the loading screen, close the wallet, [download and verify the Windows installer](https://qubiqoin.org/download/), then run it over your existing installation. Keep your wallet data in place. You do not need to enter recovery words or move funds. Android and Chrome use separate downloads.
>
> Wallet examples use disposable accounts and test balances. Never pay an address or QR code from these images.

## What a QBQ payment verifies

**Each signer authorizes the same payment twice.** Full nodes require both ML-DSA-87 and SLH-DSA-SHAKE-256s. Either check can reject a spend. The public ledger exposes amounts and addresses. Protect your recovery words and verify the destination on the signing device.

**Supply is capped at 21 million QBQ.** QUBIQOIN uses KryptoHash on CPUs and GPUs and distributes rewards through share accounting in consensus. There was no premine. A readable Q-ID such as alex.q can point to an address.

**Upgrades have boundaries.** Wallet navigation, batching, fee estimation and compatible implementations can improve under existing rules. Changing the required signatures or the rules for valid blocks needs a coordinated protocol change. Read the [security model](docs/whitepaper.md), [specification](docs/spec/consensus-v1.md) and [security policy](SECURITY.md).

> [!IMPORTANT]
> **Status: mainnet launched on 2026-12-05 16:42 UTC.** Genesis block `35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d`, anchored to Bitcoin block 978903 (`00000000000000000000f64a8cb7cd7e138008a84e5fcaa2dfbbe04d28d3526c`). Release [v1.0.0](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.0.0). Release key fingerprint `1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009`, root key fingerprint `ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94`.
> QUBIQOIN is **internally reviewed, not independently audited**.

## Wallets

| Platform | Start here | What runs locally |
| --- | --- | --- |
| Windows | [Download and verify 1.3.15](https://qubiqoin.org/download/) · [Install and back up](docs/wallet-guide.md) | Full or light verification, local signing, mining, Q-ID and a separate Bitcoin account |
| Android | [Install and verify](integrations/android/README.md) · [APK](https://github.com/qubiqoin/qubiqoin/releases/download/v1.3.5/QUBIQOIN-1.3.5-android.apk) | QBQ light wallet, multiple wallets, biometric approval and payment requests |
| Chrome | [Installation and permissions](integrations/chrome/README.md) · [Verify the separate 1.3.15 ZIP](https://qubiqoin.org/chrome/) | Encrypted QBQ wallet, watch-only addresses, desktop pairing, read-only quotes and legacy cancellations |

The header shows network hash rate and spendable QBQ across pages. Use the visibility control to hide balances. Choose light or dark from the top bar.

The installed Windows wallet checks signed updates at startup and periodically while running. Open **Settings → Updates → Check now** to check again. Installation waits for a safe moment to restart. Portable builds require manual installation. An update never needs recovery words.

| Android · test wallet | Choose an address | Network observations | Chrome · test wallet |
| --- | --- | --- | --- |
| ![Test QBQ balance on Android](integrations/android/screenshots/android-home.png) | ![Choose a payment source](integrations/android/screenshots/android-source.png) | ![Public network globe and country list](integrations/android/screenshots/android-network.png) | ![Chrome wallet on a local test service](docs/images/chrome.png) |

[Light theme](integrations/android/screenshots/android-home-alt.png) · [Switch wallets](integrations/android/screenshots/android-wallets.png) · [Android invoices](integrations/android/screenshots/android-invoice.png) · [Chrome network](docs/images/chrome-live-network.png) · [Chrome payment card](docs/images/chrome-card.png)

### Sending a small payment

Sending **0.0004 QBQ** with one ordinary input and change uses 37,244 signed bytes. The fee depends on size and the rate you approve.

| Rate | Fee in QBQ | Total in QBQ | Fee as a share of this payment |
| --- | ---: | ---: | ---: |
| Economy | 0.00000038 | 0.00040038 | 0.095% |
| Standard | 0.00000373 | 0.00040373 | 0.9325% |
| Compatible | 0.00037244 | 0.00077244 | 93.11% |

Economy and Standard depend on participating relays and miners. A higher fee can improve queue priority. The first confirmation still requires a block. Wait for confirmations before treating a payment as settled.

[Check the calculation](docs/q-express.md) · [Rate selector](docs/images/chrome-fees.png) · [Exact fee](docs/images/chrome-economy.png) · [Live node policy](https://api.qubiqoin.com/v1/fee)

## Exchanger

![Exchanger on Windows with labelled sample quotes](docs/images/wallet-exchanger-activity.png)

*The Windows and Chrome screenshots show sample quotes for illustration.*

**Exchanger in 1.3.15** brings together a price chart, the order book and a quote calculator on Windows, the web and the expanded Chrome tab. The chart groups open offers by placement time. Depth sums the amounts at each price. A current conversion rate enables USD display. Quick Swap searches for an exact whole quote for inspection only. Mainnet cross-chain settlement remains unavailable.

The [public QBQ/BTC book](https://qubiqoin.com/exchange/) shows the terms of **V2 locked quotes**. Each ask refers to an existing QBQ time lock. Each bid refers to an existing Bitcoin time lock. The contents of an ordinary wallet balance cannot qualify a quote.

| Step | What happens |
| --- | --- |
| Review lock in Windows | Choose the built-in Bitcoin balance for a bid or confirmed QBQ with Full DNA for an ask. Check the debit, fees, earliest return and addresses. Enter the wallet password once and choose **Lock** only when ready to send real funds. |
| List in Windows | Keep this wallet selected and unlocked for automatic listing after confirmation. You can also list an existing eligible output. The relay checks ownership, amount, spending conditions, unspent status and at least six confirmations on that chain. |
| Inspect in Windows, Chrome or on the web | Each row identifies the output and its lock threshold. A unit price describes the proposed terms. It gives no evidence of a completed trade. |
| Reserve in Windows | Choose another wallet’s opposite quote for the exact same QBQ and BTC totals. The relay checks both outputs again and closes both quotes together. Neither party gains a right to spend the other’s coins. |
| Cancel or let a quote expire | The listing closes. Its original time lock still applies. Recovery depends on the original keys and contract. |

**A deposit costs real fees even if nobody responds.** A new QBQ lock lasts 50 days. A new Bitcoin lock lasts the quote lifetime plus 24 hours. Cancellation cannot shorten the lock. At maturity the selected, unlocked wallet tries to send the signed return to its own address. The network clock, transaction fees and connectivity affect when it confirms. The wallet saves the encrypted `.qbqlock` file in `quote-backups` under the network data directory. Use **Locks and returns → Save another copy** to store it off the computer, separately from your recovery words. [See the Max and return review examples](docs/public-market.md#example-screens) or [restore a signed return](docs/public-market.md#follow-the-deposit-and-restore-a-return).

**Reservations never transfer either asset to a counterparty.** Do not send Bitcoin separately. The public relay checks its local QBQ node and compares Bitcoin observations from Blockstream and mempool.space. The hosted checks depend on both services. Stale checks, conflicting data or an outage can hide quotes. An empty book alone proves nothing about a particular output.

### Earlier requests

The separate **V1 archive** accepts participant cancellations only. Earlier requests and matches never locked QBQ or BTC. The relay rejects new V1 requests and matches, including those sent by older clients.

To withdraw an earlier request, open **Exchanger** in the original Windows or Chrome wallet. Check the ID, amounts and expiry, then review and sign the cancellation. Either participant can cancel before expiry. Cancellation changes the public record without moving coins. Expired records require no action.

![Chrome full tab with sample quotes](docs/images/chrome-exchange-tab.png)

![Public QBQ/BTC quotes and separate request archive](docs/images/mainnet/site-exchange.png)

[![Active wallets ranked by open collateral](docs/images/mainnet/site-top-traders.png)](https://qubiqoin.com/exchange/#top-traders)

[Exchanger protocol](docs/public-market.md) · [Security and limits](https://qubiqoin.org/security/#release-1315) · [Chrome guide](integrations/chrome/README.md#exchanger)

### Why swap settlement remains on test networks

In the isolated test protocol the seller may collect BTC on the first day. The buyer cannot claim QBQ until **day 49 from the agreed listing time**. On **day 50** the seller can race the buyer to recover unspent QBQ, even after collecting BTC. Conversely, an unconfirmed BTC claim may expose the secret and later disappear, allowing a buyer to claim QBQ and refund BTC. Cancellation leaves both locks in force. The [timing experiment](docs/swap-v2.md) documents why these risks still prevent mainnet swaps.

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

- [Wallets](#wallets) · [Fees](#sending-a-small-payment)
- [Exchanger](#exchanger) · [Community](#community)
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
| **Integrations** | [Android wallet](integrations/android/), [Chrome extension](integrations/chrome/), [Talks service](deploy/talks/), [swap contracts](crates/qubiqoin-swap/) and the [desktop wallet](apps/qubiqoin-wallet/). |
| **Specifications and evidence** | Consensus, API, P2P, releases; design decisions; measured benchmarks and reward simulations; the internal review reports. |


## Gallery

### Windows wallet

These captures use test coins on an isolated development network. Select a screenshot to inspect the full view.

<table>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/wallet-overview-light.png"><img src="docs/images/wallet-overview-light.png" alt="Check spendable funds and recent activity in light mode."></a><br><sub><b>Overview</b> · Check spendable funds and recent activity in light mode.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/wallet-send-review.png"><img src="docs/images/wallet-send-review.png" alt="Read the destination, network fee and change before signing."></a><br><sub><b>Payment review</b> · Read the destination, network fee and change before signing.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/wallet-split.png"><img src="docs/images/wallet-split.png" alt="Review recipients and one shared transaction fee."></a><br><sub><b>Split payment</b> · Review recipients and one shared transaction fee.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/wallet-card.png"><img src="docs/images/wallet-card.png" alt="Share a public address and QR code."></a><br><sub><b>Payment card</b> · Share a public address and QR code.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/wallet-developers.png"><img src="docs/images/wallet-developers.png" alt="Find guides and local integration references."></a><br><sub><b>Developer Center</b> · Find guides and local integration references.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/wallet-console.png"><img src="docs/images/wallet-console.png" alt="Search available commands and review their usage."></a><br><sub><b>Console</b> · Search available commands and review their usage.</sub></td>
  </tr>
</table>

[Send](docs/images/wallet-send.png) · [Receive](docs/images/wallet-receive.png) · [History](docs/images/wallet-history.png) · [Q-ID](docs/images/wallet-q-id.png) · [Invoices](docs/images/wallet-qpay.png) · [Vaults](docs/images/wallet-vault.png) · [Mining](docs/images/wallet-mining.png) · [Security](docs/images/wallet-security.png)

### Websites and guides

![QBQ homepage with the network map and public block search](docs/images/mainnet/site-home-dark.png)

<table>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-home-light.png"><img src="docs/images/mainnet/site-home-light.png" alt="Explore the site in light mode."></a><br><sub><b>Daylight</b> · Explore the site in light mode.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-dna-map.png"><img src="docs/images/mainnet/site-dna-map.png" alt="View observations grouped by country."></a><br><sub><b>DNA Map</b> · View observations grouped by country.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-whitepaper.png"><img src="docs/images/mainnet/site-whitepaper.png" alt="Follow a payment and both signature checks."></a><br><sub><b>Whitepaper</b> · Follow a payment and both signature checks.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-docs-illustrated.png"><img src="docs/images/mainnet/site-docs-illustrated.png" alt="Move through the eight reward eras."></a><br><sub><b>Issuance</b> · Move through the eight reward eras.</sub></td>
  </tr>
  <tr>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-developers.png"><img src="docs/images/mainnet/site-developers.png" alt="Inspect a public API response."></a><br><sub><b>Developer Center</b> · Inspect a public API response.</sub></td>
    <td width="50%" valign="top"><a href="docs/images/mainnet/site-mining-calculator.png"><img src="docs/images/mainnet/site-mining-calculator.png" alt="Try changing the miner speed and power inputs."></a><br><sub><b>Calculator</b> · Try changing the miner speed and power inputs.</sub></td>
  </tr>
</table>

[Mobile homepage](docs/images/mainnet/site-home-mobile.png) · [Latest blocks](docs/images/mainnet/site-home-live.png) · [Supply](docs/images/mainnet/site-home-emission.png) · [Network health](docs/images/mainnet/site-network.png) · [Documentation](docs/images/mainnet/site-docs-light.png) · [Q-ID](docs/images/site-q-id.png) · [Brand kit](https://qubiqoin.com/brand/)

### Community

Use [Talks](https://qubiqoin.com/talks/) in the browser for public conversations. The wallet’s **News** shortcut opens the [journal](https://qubiqoin.com/news/). Website accounts are separate from wallet keys. Moderation requires an authorized account and second factor.

[Sample conversation](docs/images/site-talks.png) · [Mentions](docs/images/site-talks-mention.png) · [Mobile replies](docs/images/site-talks-mobile.png) · [Founder dashboard with sample accounts](docs/images/site-talks-admin.png) · [Moderation guide](deploy/talks/README.md)

### Explorer

[Top miners by payout address](https://qubiqoin.com/explorer/#/miners) · Choose the latest 25, 100 or 200 blocks. Addresses can represent pooled miners. The counts measure blocks, not individual machines.

[![Top miner addresses over the last 100 blocks at capture time](docs/images/mainnet/explorer-miners.png)](https://qubiqoin.com/explorer/#/miners)

[Open the live Explorer](https://qubiqoin.com/explorer/) to search by height, hash, address or Q-ID. These desktop and mobile screenshots show public Mainnet observations at capture time.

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

[QBQ whitepaper](docs/whitepaper.md) · [Illustrated PDF](docs/QCoin-Whitepaper.pdf) · [Wallet guide](docs/wallet-guide.md) · [Brand and GitHub profile images](docs/design.md)

- [Wallet and Chrome guide](docs/wallet-guide.md) · [Illustrated guides](https://qubiqoin.org/docs/visual-guides/)
- [Swap contracts, verification and refunds](docs/spec/echange-protocol.md) · [Reference price specification](docs/spec/echange-price.md)
- [Talks installation and moderation](deploy/talks/README.md) · [Chrome build and privacy](integrations/chrome/README.md)

The [Chrome 1.3.15 source](https://github.com/qubiqoin/qubiqoin/tree/v1.3.15/integrations/chrome) is available at the release tag. Use the published SHA-256 to verify the distributed ZIP. A local build can produce different WebAssembly bytes when the source directory or Rust dependencies change.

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
