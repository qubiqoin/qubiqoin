# Project status

{{#prelaunch}}This is a pre-launch build of the website.{{/prelaunch}}{{#launched}}The network is running. Use the [network page]({{com}}/network/) to check current data and the [downloads page]({{org}}/download/) to find files from the signed release manifest.{{/launched}}

[QBQ 1.3.10]({{com}}/news/#release-1310) checks request limits before signing and again before submission in Windows. New matches require a current maker check-in. Mainnet requests cannot lock coins or settle trades. The signed release covers Windows, Linux and Hive OS. [Chrome 1.3.10]({{org}}/chrome/) installs separately. Android remains on 1.3.5. Read the [internal review]({{repo}}/blob/v1.3.10/docs/security/market-review-1.3.10.md).

[QBQ 1.3.9]({{com}}/news/#release-139) introduced the Windows Activity side panel and a balance strip separating confirmed BTC, active requests and capacity for new requests.

[QBQ 1.3.8]({{com}}/news/#release-138) checks outstanding request amounts and resumes Windows maker status automatically. Chrome 1.3.8 checks QBQ and directs BTC-paying requests to Windows. Android remains on 1.3.5. Mainnet requests remain unfunded.

[QBQ 1.3.6]({{com}}/news/#release-136) updates the Exchanger order book and adds USD total entry, inline Max and a percentage slider. Android remains on 1.3.5.

[QBQ 1.3.5]({{com}}/news/#release-135) adds independent sell lots on Windows, BTC and USD prices, optional maker availability and the online list in Talks.

[QBQ 1.3.4]({{com}}/news/#release-134) fixed a Windows startup problem in 1.3.3 and included the earlier [two ML-DSA security fixes]({{org}}/security/#release-131). If the wallet stays on the loading screen, [follow the manual update steps]({{doc:visual-updates}}). Check [Downloads]({{org}}/download/) and the [Chrome page]({{org}}/chrome/) for current versions.

QBQ is the ticker on the QUBIQOIN Network. [QBQ Explorer]({{com}}/explorer/) shows recent blocks and the top miner addresses. Compare [25, 100 or 200 blocks]({{com}}/explorer/#/miners) and open an address to inspect its mining account.

The [30-day requests and market chart]({{com}}/news/#release-133) introduced in 1.3.3 are still available. [Prices]({{com}}/#prices) shows BTC amounts and USD estimates when a recent conversion is available. [Read the chart guide]({{doc:visual-swap-price}}).

Use [Talks]({{com}}/talks/) in a browser for replies, reactions and mentions. The current wallet opens the [News page]({{com}}/news/) in your browser. [Windows 1.2.10]({{repo}}/blob/main/docs/releases/1.2.10.md) included an older chat interface. [See how to use Talks]({{doc:visual-talks}}).

Starting with [version 1.2.9]({{repo}}/blob/main/docs/releases/1.2.9.md), Windows, Android and [Chrome]({{org}}/chrome/) offer **Economy**, **Standard** and **Compatible** for ordinary QBQ payments. A payment with one input and change costs 38, 373 or 37,244 qubits respectively. The two lower rates need upgraded relays and miners. [Compare fees]({{doc:visual-send}}).

The [Windows wallet]({{org}}/wallet/) uses Full DNA by default and offers Light DNA. Windows offers **Priority** only when a full queue and reliable data indicate a higher fee could improve the estimated block position. Choose **Exchanger → Add Bitcoin** to display your Bitcoin address and QR code. The built-in account offers manual checks or optional [live balance updates]({{doc:visual-bitcoin}}) through Blockstream.

The [Android wallet]({{org}}/download/#android) is a standalone QBQ-only app. It includes a wallet selector, a searchable address book and the option to pay from one address. Only the selected wallet syncs. The app signs on the phone. See the [Android 1.3.5 source]({{repo}}/tree/v1.3.5/integrations/android).

Windows and Android support Q-Split batches of up to 1,000 recipients. Eligible change from your own pending QBQ payments can fund another send. Incoming transfers stay separate from the available balance until confirmation. See the [wallet handbook]({{doc:wallet-handbook}}) for the checks and limits.

The public [QBQ/BTC market]({{com}}/exchange/) shows signed requests separately from funded orders and settled fills. Use the desktop or [Chrome wallet]({{org}}/chrome/) for requests. A match moves no funds. Swap settlement is restricted to QBQ devnet and Bitcoin regtest. The project has no independent audit.

## Recorded development checks

These results describe the test environments used by the project. They do not establish mainnet performance or safety.

| Part | State | The check that was run |
|---|---|---|
| PQ-DUAL-v1 cryptography | Done | Negative cases for every single-component and cross-context forgery; published test vectors |
| KryptoHash proof of work | Done | Outputs equal the upstream project's on vectors that span an epoch boundary |
| CPU, CUDA and OpenCL agreement | Done on one machine | The three backends produce the same hashes on one graphics card |
| Consensus rules | Done on devnet parameters | An independent implementation reproduces all 16 vector files; invalid authorizations are rejected through real mined blocks; the supply invariant holds after every block of a randomized chain |
| Chain store | Done on devnet parameters | Reorganization there and back with an identical state digest; random single-bit damage is never missed in consensus data |
| Peer-to-peer networking | Done on loopback | 40 DNA that knew one bootstrap address all found peers, and refilled their connections after that DNA was stopped |
| Release tooling and updater | Done at unit level | Without a production key the updater accepts nothing |
| DNA software (`qubiqoind`) | Run on development networks, on one machine | Several DNA and the real miner on loopback: identical tips, the supply invariant on every DNA, catch-up after a restart, and a new DNA that syncs from a survivor when the first one is gone |
| Miner (`qubiqoin-miner`) | Run against the real DNA software, on devnet parameters | Blocks and shares it found were accepted by a development network; every submission is validated by the consensus code |
| Wallet daemon and command-line wallet | Run against the real DNA software, on devnet parameters | Deposits, withdrawals, reorganizations of up to 3 blocks, names and multisignature spends through the real programs; see [exchange integration]({{doc:exchanges}}) |
| Repeated batch payments | Mined in-memory devnet | The [wallet test]({{repo}}/blob/main/crates/qubiqoin-wallet-core/tests/wallet_parts/unconfirmed.rs) signed eight batches of 1,000 payments from one starting coin. It rejected a ninth link, confirmed all eight and recovered after a rollback. |
| Reward economics | Measured by simulation, then decided | The share inclusion window is {{spec:share_window}} blocks. See [measured reward economics]({{doc:mining-economics}}) |
| Websites | Local testing | Both sites, including the explorer and map, have browser checks against development fixtures. |

DNA is what QUBIQOIN Network calls a node. Read the [review status]({{doc:sec-review}}) for the scope and limits of these checks.

## Decisions

- **The reward rule: decided.** The share inclusion window is {{spec:share_window}} blocks, where the upstream project has {{spec:share_window_upstream}}. The best share-timing strategy found in simulation then earns about {{spec:measured_timing_pct}} percent more than its share; that is a lower bound, not measured on a live network. See [measured reward economics]({{doc:mining-economics}}).

## How to verify this page

The repository keeps a progress file with the evidence for each line, and every specification ends with its own list of what is not implemented or not tested. Those lists are rendered in the [protocol reference]({{doc:protocol}}), and the [roadmap]({{doc:roadmap}}) collects them.
