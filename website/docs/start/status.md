# Project status

{{#prelaunch}}This is a pre-launch build of the website.{{/prelaunch}}{{#launched}}The network is running. Use the [network page]({{com}}/network/) to check current data and the [downloads page]({{org}}/download/) to find files from the signed release manifest.{{/launched}}

The [wallet handbook]({{doc:wallet-handbook}}) covers version 1.1.2, including the full-screen [Talks chat]({{com}}/talks/), console, desktop pairing and downloadable payment cards. [Exchange]({{com}}/echange/) uses QBQ devnet and Bitcoin regtest only. The separate [Chrome wallet]({{org}}/chrome/) remains at version 1.1.1 and signs ordinary payments locally from the first QBQ address. The desktop also provides a separate Bitcoin mainnet account. The consensus specification is labelled **{{spec:status}}** in the repository. The project has no independent audit.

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
| Reward economics | Measured by simulation, then decided | The share inclusion window is {{spec:share_window}} blocks. See [measured reward economics]({{doc:mining-economics}}) |
| Websites | Local testing | Both sites, including the explorer and map, have browser checks against development fixtures. |

DNA is what QUBIQOIN Network calls a node. Read the [review status]({{doc:sec-review}}) for the scope and limits of these checks.

## Decisions

- **The reward rule: decided.** The share inclusion window is {{spec:share_window}} blocks, where the upstream project has {{spec:share_window_upstream}}. The best share-timing strategy found in simulation then earns about {{spec:measured_timing_pct}} percent more than its share; that is a lower bound, not measured on a live network. See [measured reward economics]({{doc:mining-economics}}).

## How to verify this page

The repository keeps a progress file with the evidence for each line, and every specification ends with its own list of what is not implemented or not tested. Those lists are rendered in the [protocol reference]({{doc:protocol}}), and the [roadmap]({{doc:roadmap}}) collects them.
