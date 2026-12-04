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
| Miner | Tested against a mock DNA | Every submission validated by the consensus code. Not yet run against the real DNA software |
| Reward economics | Measured by simulation | See [measured reward economics]({{doc:mining-economics}}) |
| Websites | Deployed pre-launch | Static checks and screenshots; live widgets show "Network data unavailable" |

DNA is what QUBIQOIN Network calls a node.

## What has not been run

- Blocks mined under mainnet-size proof-of-work parameters through the full validation path.
- Networking beyond loopback: NAT, real DNS seeds, IPv6 sockets, Tor.
- A real process kill or power loss against the store (simulated in memory only).
- Real installation, uninstallation and live downloads of a release.
- The explorer and calculator of these sites against a real DNA.
- Any independent audit.

## Decisions that are still open

- **The reward rule.** Timing and hoarding of shares are measurably rewarded. A rule change is being evaluated and is not decided. See [measured reward economics]({{doc:mining-economics}}).
- **Genesis.** The mainnet genesis block is not built, so every consensus number is still a draft.
- **The production release key.** It does not exist yet. Until it does, no update can be accepted by any build.

## How to verify this page

The repository keeps a progress file with the evidence for each line, and every specification ends with its own list of what is not implemented or not tested. Those lists are rendered in the [protocol reference]({{doc:protocol}}), and the [roadmap]({{doc:roadmap}}) collects them.
