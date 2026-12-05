<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/assets/icons/readme-banner-dark.png">
    <img src="design/assets/icons/readme-banner-light.png" alt="QUBIQOIN. Open money. Built to endure." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <img alt="Status: mainnet launched" src="https://img.shields.io/badge/status-mainnet%20launched-15803d?style=flat-square">
  <img alt="Signatures: ML-DSA-87 and SLH-DSA-SHAKE-256s" src="https://img.shields.io/badge/every%20spend-ML--DSA--87%20%2B%20SLH--DSA--SHAKE--256s-2563eb?style=flat-square">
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

**QUBIQOIN (QBQ) is a mineable, transparent, post-quantum cryptocurrency with
its own network, the QUBIQOIN Network.** Every spend must carry two
NIST-standardised post-quantum signatures, ML-DSA-87 (FIPS 204) **and**
SLH-DSA-SHAKE-256s (FIPS 205), and consensus refuses a spend that lacks
either. There is no single-signature mode and no elliptic curve. QBQ is mined
on CPUs and GPUs with KryptoHash, rewards are kept by consensus in a share-based
pool so no mining pool is needed, the supply is capped at 21,000,000 QBQ with
no premine, and readable Q-ID names such as `alex.q` stand for addresses. The
ledger is public: amounts and addresses are visible to everyone.

> [!IMPORTANT]
> **Status: mainnet launched on 2026-12-05 16:42 UTC.** Genesis block `35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d`, anchored to Bitcoin block 978903 (`00000000000000000000f64a8cb7cd7e138008a84e5fcaa2dfbbe04d28d3526c`). Release [v1.0.0](https://github.com/qubiqoin/qubiqoin/releases/tag/v1.0.0). Release key fingerprint `1de4acaa6d0d2c0021239f66c3c65b699470834459faf6b05b3ed4a7e5040009`, root key fingerprint `ac231b944eeeb45f7aa67b7f74c8b4c94fa7fd97b5f4dde700950d025fc06f94`.
> QUBIQOIN is **internally reviewed, not independently audited**.

## Contents

- [What is in this repository](#what-is-in-this-repository)
- [Gallery](#gallery)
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
| **Desktop wallet** | Keys made and kept on the device, its own DNA, one-click mining, Q-ID names, a transaction guard that shows fee, size and both signatures before sending, and verified automatic updates. Windows and Linux; Hive OS for mining rigs. |
| **Wallet daemon and command-line wallet** | `qubiqoin-walletd` for exchanges (deposits, withdrawals, JSON-RPC) and `qubiqoin-wallet-cli` for scripts and servers. |
| **qubiqoin.com** | The landing page with the explorer's search, the live network strip, latest blocks and transactions, the DNA Map, the calculator and the emission chart; the explorer (blocks, transactions with both signature sizes, addresses, names, rich list, distribution, mining and DNA statistics, network security); the network page with the DNA Map in 2D, 3D and as a table; mining and calculator; Q-ID lookup; the BTC/QBQ reference market. |
| **qubiqoin.org** | Downloads (listed only from a signed release manifest), the guided start, security and more than a hundred pages of documentation, from a ten-minute introduction to the full consensus specification. |
| **Specifications and evidence** | Consensus, API, P2P, releases; design decisions; measured benchmarks and reward simulations; the internal review reports. |

## Gallery

Screenshots taken from the current tree. The website and explorer images are
filled from a local **development network (devnet)** with test coins that
have no value; the sites label such data as devnet themselves. The wallet
images are from the wallet's own end-to-end run, also on devnet.

### Websites

<table>
  <tr>
    <td width="50%"><a href="docs/images/site-home-light.png"><img src="docs/images/site-home-light.png" alt="qubiqoin.com landing page, light theme"></a><br><sub><b>qubiqoin.com, light.</b> The hero, the explorer's search box and the live network strip.</sub></td>
    <td width="50%"><a href="docs/images/site-home-dark.png"><img src="docs/images/site-home-dark.png" alt="qubiqoin.com landing page, dark theme"></a><br><sub><b>qubiqoin.com, dark.</b> The same page in the dark theme.</sub></td>
  </tr>
  <tr>
    <td><a href="docs/images/site-home-live.png"><img src="docs/images/site-home-live.png" alt="Latest blocks and transactions on the landing page"></a><br><sub><b>Latest blocks and transactions</b> on the landing page, each linking to the explorer.</sub></td>
    <td><a href="docs/images/site-home-emission.png"><img src="docs/images/site-home-emission.png" alt="Emission chart on the landing page"></a><br><sub><b>Emission.</b> The halving schedule in 3D, drawn from the consensus formula, with the current height.</sub></td>
  </tr>
  <tr>
    <td><a href="docs/images/explorer-home.png"><img src="docs/images/explorer-home.png" alt="Explorer home"></a><br><sub><b>Explorer home.</b> Search, chain figures, the latest blocks and the mempool.</sub></td>
    <td><a href="docs/images/explorer-block.png"><img src="docs/images/explorer-block.png" alt="Explorer block page"></a><br><sub><b>A block.</b> Header with the exact nonce and chain work, reward pool, payouts and transactions.</sub></td>
  </tr>
  <tr>
    <td><a href="docs/images/explorer-transaction.png"><img src="docs/images/explorer-transaction.png" alt="Explorer transaction page"></a><br><sub><b>A transaction.</b> Summary, inputs, and the size of both signatures: ML-DSA-87 and SLH-DSA-SHAKE-256s.</sub></td>
    <td><a href="docs/images/site-dna-map.png"><img src="docs/images/site-dna-map.png" alt="DNA Map globe"></a><br><sub><b>DNA Map.</b> DNA counted per country by one observer, never an address.</sub></td>
  </tr>
  <tr>
    <td><a href="docs/images/site-network.png"><img src="docs/images/site-network.png" alt="Network status page"></a><br><sub><b>Network status.</b> Health indicators from one observer, each next to its threshold, no score.</sub></td>
    <td><a href="docs/images/explorer-security.png"><img src="docs/images/explorer-security.png" alt="Network security in the explorer"></a><br><sub><b>Network security in the explorer.</b> Published thresholds, software versions, seeds as counts.</sub></td>
  </tr>
  <tr>
    <td><a href="docs/images/site-q-id.png"><img src="docs/images/site-q-id.png" alt="Q-ID lookup"></a><br><sub><b>Q-ID.</b> A registered name looked up: owner, target, expiry.</sub></td>
    <td><a href="docs/images/site-mining-calculator.png"><img src="docs/images/site-mining-calculator.png" alt="Mining calculator"></a><br><sub><b>Mining calculator.</b> Fed by the node's difficulty, hashrate, subsidy and fees, with a stated range.</sub></td>
  </tr>
</table>

### Desktop wallet

<table>
  <tr>
    <td width="50%"><img src="docs/images/wallet-overview.png" alt="Wallet overview"><br><sub><b>Overview.</b> Balance, recent activity and what its own DNA has verified.</sub></td>
    <td width="50%"><img src="docs/images/wallet-send-review.png" alt="Wallet send review"><br><sub><b>Send review.</b> Fee, size, signatures to make and the expected signing time.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/wallet-mining.png" alt="Wallet mining"><br><sub><b>Mining.</b> One click on the CPU or GPU; hashrate, shares and reward stages.</sub></td>
    <td><img src="docs/images/wallet-q-id.png" alt="Wallet Q-ID names"><br><sub><b>Q-ID.</b> Look a name up; renew, re-point or transfer your own.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/images/wallet-dna.png" alt="Wallet DNA"><br><sub><b>DNA.</b> The wallet's own full node, its peers and what it has verified.</sub></td>
    <td><img src="docs/images/wallet-settings.png" alt="Wallet settings"><br><sub><b>Settings.</b> Theme and effects, locking, the DNA, mining and updates.</sub></td>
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
