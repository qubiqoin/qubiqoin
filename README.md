<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/assets/icons/readme-banner-dark.png">
    <img src="design/assets/icons/readme-banner-light.png" alt="QUBIQOIN. Open money. Built to endure." width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/qubiqoin/qubiqoin/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <img alt="Status: pre-launch" src="https://img.shields.io/badge/status-pre--launch-b45309?style=flat-square">
  <img alt="Signatures: ML-DSA-87 and SLH-DSA-SHAKE-256s" src="https://img.shields.io/badge/every%20spend-ML--DSA--87%20%2B%20SLH--DSA--SHAKE--256s-2563eb?style=flat-square">
  <img alt="Premine: none" src="https://img.shields.io/badge/premine-none-0b1222?style=flat-square">
  <img alt="Audit: internal only" src="https://img.shields.io/badge/audit-internal%20only-6b7280?style=flat-square">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-0b1222?style=flat-square">
</p>

<p align="center">
  <a href="https://qubiqoin.com">Website</a> ·
  <a href="https://qubiqoin.org/docs/">Documentation</a> ·
  <a href="docs/spec/consensus-v1.md">Consensus specification</a> ·
  <a href="docs/progress.md">What is done</a> ·
  <a href="SECURITY.md">Security</a>
</p>

# QUBIQOIN

**QUBIQOIN (QBQ) is a mineable, transparent, post-quantum cryptocurrency with
its own network, the QUBIQOIN Network.** Every spend must carry two independent
NIST-standardized post-quantum signatures, ML-DSA-87 (FIPS 204) **and**
SLH-DSA-SHAKE-256s (FIPS 205). Consensus requires both. There is no
single-signature mode, no classical fallback and no recovery path that needs
fewer.

> [!IMPORTANT]
> **The network has not launched.** There is no mainnet, no released wallet and
> no coin to buy, sell or mine today. The consensus, networking and update
> code in this repository is implemented and tested; the node, wallet and
> miner are being finished. Nothing here has been independently audited.
> [docs/progress.md](docs/progress.md) lists exactly what exists, what was
> tested and what was not.

<p align="center">
  <a href="https://qubiqoin.com"><img src="docs/images/site-home-light.png" alt="qubiqoin.com, pre-launch" width="49%"></a>
  <a href="https://qubiqoin.org/docs/"><img src="docs/images/site-docs-light.png" alt="qubiqoin.org documentation" width="49%"></a>
</p>
<p align="center"><sub>The live sites today: <a href="https://qubiqoin.com">qubiqoin.com</a> and the <a href="https://qubiqoin.org/docs/">documentation portal</a>. Wallet screenshots are added when the desktop wallet is verified.</sub></p>

## Contents

- [At a glance](#at-a-glance)
- [Why two signatures](#why-two-signatures)
- [What the two signatures cost](#what-the-two-signatures-cost)
- [What you can do with QBQ](#what-you-can-do-with-qbq)
- [Q-ID names](#q-id-names)
- [Mining](#mining)
- [The network: DNA](#the-network-dna)
- [No privileged key](#no-privileged-key)
- [How it is verified](#how-it-is-verified)
- [Repository layout](#repository-layout)
- [Build and test](#build-and-test)
- [Documentation](#documentation)
- [Security](#security)
- [Derivation and license](#derivation-and-license)

## At a glance

| | |
|---|---|
| Coin | QBQ. 1 QBQ = 100,000,000 qubit |
| Ledger | Transparent UTXO chain. Amounts and addresses are public |
| Spend authorization | PQ-DUAL-v1: ML-DSA-87 **and** SLH-DSA-SHAKE-256s on every input |
| Supply | 21,000,000 QBQ nominal cap; exact issuance 20,999,999.727 QBQ |
| Block reward | 5 QBQ, halving every 2,100,000 blocks (about 4 years) |
| Block time | 60 seconds, difficulty adjusted every block (LWMA-1) |
| Premine, founder allocation, developer tax | None |
| Proof of work | KryptoHash, memory-hard, CPU and GPU (CUDA, OpenCL) |
| Rewards | Share-based reward pool kept by consensus, no mining pool needed |
| Contracts | Payment, multisig, timelock, hash timelock, inheritance. Nothing else |
| Names | Q-ID: `alex.q` names in consensus |
| Block size | 4 MiB, every byte counted, no witness discount |
| Tokens, NFTs, smart-contract platform, privacy features | None, by design |
| Founder | Zarazi Sokani (a pseudonym; the person behind it is not public) |

## Why two signatures

A signature scheme rests on a mathematical assumption. ML-DSA is built on
lattices; SLH-DSA is built only on hash functions. They fail in different
ways, if they fail at all. QUBIQOIN requires both on every spend, so breaking
one family alone does not unlock anyone's coins.

```
                  +--------------------------+
 32-byte message  |  ML-DSA-87 signature     |--+
 that commits to  |  (lattice-based)         |  |
 the network, the +--------------------------+  +--> both valid --> spend accepted
 transaction, the |  SLH-DSA-SHAKE-256s sig  |  |
 spent output and |  (hash-based)            |--+    anything else --> rejected
 the full key     +--------------------------+
```

This is a rule of the chain, not a wallet setting:

- The contract language cannot express a spend without a signature threshold.
  Every branch of every policy requires at least one participant, and every
  participant means both signatures from the same committed key bundle.
- Each signature is made under its own context string and binds the network,
  the genesis block, the transaction, the output being spent, the policy
  branch and the complete key bundle.
- An unknown signature profile never verifies. There is no "accept if
  unrecognised" path.

What this does not claim: it does not make anything unbreakable, it does not
protect a compromised computer or a leaked recovery phrase, and it does not
extend to the Bitcoin side of a BTC/QBQ swap. See
[docs/spec/consensus-v1.md](docs/spec/consensus-v1.md), section 3.

## What the two signatures cost

Measured, not estimated ([full report](docs/benchmarks/pq-dual-v1/README.md)):

| | Value |
|---|---:|
| Key and signature material per single-signer input | 37,075 bytes |
| Ordinary payments that fit in one 4 MiB block | 112 |
| Time to produce one authorization | about 1.7 to 2.9 s |
| Time to verify one authorization | about 2.3 to 4.1 ms |
| Time to verify a full block on one core | about 0.3 to 0.5 s |

The honest consequence: throughput is low and transactions are large. The
network carries under two ordinary payments per second. That is the price of
requiring a hash-based signature on every spend, and it was chosen
deliberately.

## What you can do with QBQ

Contracts are a small typed policy, not a programming language. A policy has
one to eight branches; each branch is a k-of-n signature threshold with
optional conditions.

| Template | What it is |
|---|---|
| Single owner | An ordinary payment address |
| Multisig | k of n participants must sign |
| Timelocked savings | Spendable only after a height or time |
| Inheritance | The owner can always spend; an heir can spend after a delay |
| Escrow | 2 of 3: buyer, seller, arbiter |
| Hash timelock (HTLC) | Claim with a secret, or refund after a timeout. Used for BTC/QBQ atomic swaps |

There are no loops, no state and no arbitrary code. Why:
[decision 0001](docs/decisions/0001-qscript-is-a-typed-policy.md).

## Q-ID names

A Q-ID is a name such as `alex.q` that resolves to an address. Names are part
of consensus: they are not tokens, not NFTs and not kept by a server.

- 3 to 32 characters from `a-z`, `0-9` and `-`. No Unicode, so look-alike
  characters from other alphabets cannot exist.
- Registration is commit, wait, then reveal, so nobody watching the network
  can take a name first.
- Fees (50 QBQ for 3 characters, 10 for 4, 1 for 5 or more) go to the miners'
  reward pool. Q-ID creates no coins.
- A name lasts about a year and is renewed by its owner. Nobody else can
  update, transfer, freeze or take it: every change is a spend authorized by
  the owner's two signatures.
- A sale is one transaction in which the payment and the name change hands
  together.

## Mining

KryptoHash is a memory-hard proof of work that runs on ordinary CPUs and on
GPUs through CUDA and OpenCL. It is unchanged from the upstream project;
QUBIQOIN's implementation reproduces upstream's outputs, and CPU, CUDA and
OpenCL agree with each other in tests.

Rewards are not winner-takes-all. Each block's subsidy and fees enter a reward
pool. Hashes 32 times easier than a block are shares, and every share credits
its miner a slice of the pool. Credits become eligible for payout 360 blocks
after an account's first credit and mature 100 blocks after that. This is
eligibility and maturity, not a promise of payment at fixed intervals.

> [!NOTE]
> **One reward rule differs from upstream, and why.** With everyone running
> the reference software, reward is proportional to hashrate. The scheme is
> not strategy-proof: under upstream's rule a miner that delays publishing
> its shares until the pool is full was measured to earn 26% to 28% more than
> its share of hashrate, and a large miner could take the whole pool in one
> block. QUBIQOIN shortens the share inclusion window from 32 blocks to 4,
> which was measured to cut the timing advantage to about 3% and to stop the
> second attack. About 3% remains; the figures are lower bounds from
> simulation. [Decision 0002](docs/decisions/0002-share-window-is-4-blocks.md),
> [measurements](docs/research/reward-economics.md).

## The network: DNA

A node in the QUBIQOIN Network is called a **DNA**. The design goal is that
the network keeps working when every server run by the founder is switched
off.

- **Three ways to find peers:** a peer book kept on disk, peer exchange, and
  a Kademlia-style DHT. A node that has connected once no longer needs a seed.
- **Self-healing:** reconnection with randomized exponential backoff,
  detection of a stalled or partitioned view, and recovery onto the chain
  with the most verified work.
- **Eclipse resistance:** outbound connections are spread across network
  groups and discovery sources; address floods cannot evict peers that were
  actually reached.
- **Local-only reputation:** a DNA scores and bans peers for itself. No
  message lets anyone make other nodes ban a peer, shut down or change rules.
- **Transport:** hybrid X25519 + ML-KEM-768 key exchange. It encrypts; it
  does not prove who a peer is, and consensus never depends on that.

In the test that matters most, 40 nodes that each knew only one bootstrap
address all found eight peers; when the bootstrap node was killed, all 39
kept full connectivity and a new node joined through any survivor. That test
ran on one machine over loopback; real-network conditions are not yet tested.

## No privileged key

There is no admin key, no freeze, no confiscation, no founder checkpoint and
no hidden issuance in the consensus code. The genesis block creates no coins
and commits to every consensus parameter, so anyone can recompute it. Future
rule changes activate by miner signalling in block headers.

One lever does exist and is stated plainly: the **release signing key** used
for automatic wallet updates. It has no role in consensus, but whoever holds
it can ship software to every wallet that leaves automatic updates on.
Updates require both signature components, are checked before anything is
parsed, cannot roll back, and can be turned off; anyone can build from this
source instead. See [docs/spec/releases-and-upgrades.md](docs/spec/releases-and-upgrades.md).

## How it is verified

- **Two implementations.** The Rust consensus code and an independent Python
  reference written from the specification text alone agree on every one of
  16 vector files. Writing the second implementation exposed 35 ambiguities
  in the specification, all now resolved in the text.
- **Negative tests through real blocks.** One signature, mismatched
  components, another network's signature, the wrong branch, mixed
  participant sets, double spends and early spends are each rejected by block
  validation with the chain state unchanged.
- **Supply invariant.** After every block: issued = reward pool + unpaid
  credits + all unspent outputs. Checked across randomized chains, with exact
  undo.
- **Tests that can fail.** Disabling signature verification in a scratch copy
  made 20 tests fail.
- **CI on Linux and Windows** runs formatting, lints with warnings as errors,
  every test, the reference implementation, and a secret scan.

What is not done: an independent audit, fuzzing beyond property tests, tests
on a real multi-host network, and blocks mined with mainnet-size
proof-of-work parameters.

## Repository layout

| Path | Contents |
|---|---|
| `crates/qubiqoin-crypto` | Hashes, KDF, AEAD, hybrid KEM, PQ-DUAL-v1 |
| `crates/qubiqoin-pow` | KryptoHash: CPU, CUDA, OpenCL |
| `crates/qubiqoin-core` | Consensus: policies, transactions, sighash, addresses, Q-ID, filters, rewards, block validation |
| `crates/qubiqoin-p2p` | Transport, peer book, DHT, reconnection, local reputation |
| `crates/qubiqoin-update` | Verified automatic updates |
| `apps/qubiqoin-release` | Release manifest and signing tool |
| `apps/qubiqoin-setup` | Windows installer |
| `tools/refimpl` | Independent Python reference implementation and vector generator |
| `tools/sim` | Reward-economics simulator |
| `tools/pq-bench` | Signature cost benchmark |
| `website/` | Source of qubiqoin.com and qubiqoin.org |
| `design/` | Brand kit and shared design tokens |
| `deploy/` | Reviewed, secret-free server scripts |
| `docs/` | Specifications, decisions, research, evidence |

The store, node (`qubiqoind`), miner, light client and wallet are in
progress and are added here as each is verified.

## Build and test

Requirements: Rust 1.98.0 (pinned by `rust-toolchain.toml`) and a C toolchain.
No CUDA toolkit is needed to build.

```sh
# Windows
cargo test --release --locked --workspace

# Linux (the Windows installer is excluded)
cargo test --release --locked --workspace --exclude qubiqoin-setup
```

Tests run in release mode because one PQ-DUAL signature takes about two
seconds even when optimised.

```sh
# Independent reference implementation (Python 3, standard library only)
python -m unittest discover -s tools/refimpl/tests -t tools/refimpl
python tools/refimpl/gen_vectors.py --check
```

Enable the secret-scanning hooks once per clone:

```sh
git config core.hooksPath .githooks
```

This repository uses Git's SHA-256 object format. A recent Git is required to
clone it.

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
| Findings inherited from upstream | [docs/known-reference-findings.md](docs/known-reference-findings.md) |
| Design system and brand | [docs/design.md](docs/design.md) |
| Progress, with evidence | [docs/progress.md](docs/progress.md) |

The documentation portal is at <https://qubiqoin.org/docs/>.

## Security

Report vulnerabilities privately through
[GitHub security advisories](https://github.com/qubiqoin/qubiqoin/security/advisories/new).
No maintainer will ever ask for a recovery phrase, password or wallet file.
See [SECURITY.md](SECURITY.md).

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
