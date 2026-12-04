# Project status

This page separates what has been built and checked from what has not. The words follow the repository's own rule: nothing is called done because it compiles; a part is done when the stated check was run and passed.

## In one paragraph

{{#prelaunch}}**Pre-launch.** The QUBIQOIN Network has not launched. No mainnet genesis block exists, no QBQ exists, and no software release has been published.{{/prelaunch}}{{#launched}}The network is running.{{/launched}} The consensus specification is **{{spec:status}}**. The libraries for cryptography, proof of work, consensus, storage and networking pass their tests on development-network parameters. The DNA software, the miner, the light client and the wallet are being built. Nothing has been independently audited.

## What has been checked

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
| Reward economics | Measured by simulation, then decided | The share inclusion window is {{spec:share_window}} blocks. See [measured reward economics]({{doc:mining-economics}}) |
| Websites | Deployed pre-launch | Static checks and screenshots. The explorer, the DNA Map and the calculator were run in one browser against a development-network DNA; on the public sites the live widgets show "Network data unavailable" |

DNA is what QUBIQOIN Network calls a node.

## What has not been run

- Blocks mined under mainnet-size proof-of-work parameters through the full validation path.
- Networking beyond loopback: NAT, real DNS seeds, IPv6 sockets, Tor.
- A real process kill or power loss against the store (simulated in memory only).
- Real installation, uninstallation and live downloads of a release.
- A public test network. Everything above ran on development networks on one machine, with chains of at most a few hundred blocks.
- The explorer of these sites against a long chain, through a public API host, or in a browser other than Microsoft Edge. No public API host exists yet.
- Any independent audit.

## Decisions

- **The reward rule: decided.** The share inclusion window is {{spec:share_window}} blocks, where the upstream project has {{spec:share_window_upstream}}. The best share-timing strategy found in simulation then earns about {{spec:measured_timing_pct}} percent more than its share; that is a lower bound, not measured on a live network. See [measured reward economics]({{doc:mining-economics}}).

## Decisions that are still open

- **Genesis.** The mainnet genesis block is not built, so every consensus number is still a draft.
- **The production release key.** It does not exist yet. Until it does, no update can be accepted by any build.

## How to verify this page

The repository keeps a progress file with the evidence for each line, and every specification ends with its own list of what is not implemented or not tested. Those lists are rendered in the [protocol reference]({{doc:protocol}}), and the [roadmap]({{doc:roadmap}}) collects them.
