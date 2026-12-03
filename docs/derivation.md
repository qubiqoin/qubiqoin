# Derivation map

How each part of Genoryn Krypton at the pinned baseline
(`fe3748300b4f80e9ab0d369c65218b70843aac4c`, see `source-baseline.md`) maps
into QUBIQOIN.

This is a plan of record, not a statement that the work is done. Status of
every row is **NOT STARTED** unless `progress.md` says otherwise. Upstream
paths are relative to the upstream repository root.

Verdicts:

- **KEEP**: taken with renaming and new domain tags only.
- **ADAPT**: structure kept, listed parts changed.
- **REPLACE**: upstream design does not fit a transparent UTXO chain; rewritten.
- **REMOVE**: not part of QUBIQOIN.
- **NEW**: has no upstream counterpart.

## What QUBIQOIN is, in terms of the upstream

Kept from upstream: KryptoHash proof of work, the share-based proportional
reward pool, the emission schedule, LWMA-1 difficulty, cumulative-work fork
choice with exact undo, the header MMR and verifying light client, the
encrypted hybrid P2P transport, the desktop wallet architecture and layout,
the BTC atomic-swap board and the `gnr-price-2` reference-price algorithm.

Replaced: the shielded transaction system (notes, nullifiers, zk-STARK spend
proofs, note encryption) becomes public UTXOs whose every spend is authorized
by PQ-DUAL-v1 (ML-DSA-87 **and** SLH-DSA-SHAKE-256s).

Removed: tokens/assets, the zk crate, translations.

Added: Q-ID names in consensus, DHT and richer peer management, a
Bitcoin-Core-style RPC and wallet daemon for exchanges, a transparent block
explorer.

## Library crates

| Upstream | QUBIQOIN | Verdict | What changes | Acceptance |
|---|---|---|---|---|
| `krypton-crypto` `hash`, `kdf`, `aead` | `qubiqoin-crypto` | KEEP | Project tags move from `Krypton/...` to a versioned `Qubiqoin/...` registry. Standardized primitives' internal strings are untouched. | Known-answer vectors |
| `krypton-crypto` `sign` | `qubiqoin-crypto` | ADAPT | The upstream hybrid key (ML-DSA-87 + SLH-DSA-SHAKE-256s, both must verify) is the starting point for PQ-DUAL-v1. Upstream signs the same message and context with both components; QUBIQOIN adds explicit per-component domain separation and a canonical key-bundle encoding. | FIPS 204/205 vectors; one-valid/one-invalid rejection |
| `krypton-crypto` `kem` | `qubiqoin-crypto` | ADAPT | Note-encryption KEM (X25519 + ML-KEM-1024) is no longer needed for payments. The transport KEM (X25519 + ML-KEM-768) stays. | Handshake vectors |
| `krypton-crypto` `field`, `rescue` | - | REMOVE | Only used by the zk spend circuit and note commitments. | - |
| `krypton-zk` | - | REMOVE | Shielded spend proofs. | Workspace builds without it |
| `krypton-pow` | `qubiqoin-pow` | KEEP | Algorithm, parameters, C core and CPU/CUDA/OpenCL backends unchanged. The chain seed becomes the QUBIQOIN genesis hash, so epoch seeds differ from Genoryn's. | CPU/CUDA/OpenCL agreement vectors; epoch-boundary vectors |
| `krypton-core` `codec`, `emission`, `difficulty`, `mmr` | `qubiqoin-core` | KEEP | Tags renamed. | Differential vectors against upstream on identical inputs |
| `krypton-core` `reward` | `qubiqoin-core` | ADAPT | Pool, share credit, scaling, queue and `mul_div` kept bit-for-bit. Payouts become transparent reward outputs instead of note commitments. Name fees flow into the same pool. | Differential vectors against upstream `reward::apply` |
| `krypton-core` `params` | `qubiqoin-core` | ADAPT | New chain ids, magic, ports, HRPs, genesis, seeds. No inherited checkpoint. Genesis commitment binds the PQ-DUAL-v1 profile and Q-ID constants. | Cross-network rejection tests |
| `krypton-core` `types` | `qubiqoin-core` | ADAPT | Header keeps PoW, share, payout, MMR and miner fields. `note_root`, `nullifier_digest`, `output_digest` are replaced by transaction, witness and filter commitments. Transaction type is rewritten. | Independent vectors for header, txid, wtxid |
| `krypton-core` `consensus` | `qubiqoin-core` | ADAPT | Header, share, PoW, time and reward checks kept. Proof verification, anchors, nullifiers and the note frontier are replaced by UTXO, script and paired-signature validation. | Block-level negative tests |
| `krypton-core` `tree`, `address`, `lock`, `asset` | `qubiqoin-core` | REPLACE / REMOVE | Note tree and shielded addresses are replaced by Bech32m addresses over script commitments. Lock notes are replaced by HTLC scripts. Assets are removed. | Address and script vectors |
| - | `qubiqoin-core` QScript | NEW | Bounded, non-Turing-complete script: payment, k-of-n multisig, timelock, HTLC, data output, inheritance. | Per-template vectors; interpreter fuzzing |
| - | `qubiqoin-core` Q-ID | NEW | Name records as typed UTXOs, commit-reveal registration, update, transfer, expiry, fees into the reward pool. | Consensus tests in `spec/qid.md` |
| `krypton-store` | `qubiqoin-store` | ADAPT | Engine (redb), main-chain index, block store, undo, MMR and fork choice kept. Nullifier, note-tree, root and frontier tables are replaced by UTXO, name and filter tables. Adds a full state digest, pruned and archive modes. | State digest equal after 1000+ block reorg |
| `krypton-light` | `qubiqoin-light` | ADAPT | Header, PoW, difficulty, time and MMR verification kept, including the every-header check added upstream in 1.0.53. Note scanning is replaced by compact filters. | Fake-chain rejection; filter vectors |
| `krypton-p2p` | `qubiqoin-p2p` | ADAPT | Transport and message framing kept. Adds protocol-version check, cheap magic check before reading key material, rekeying, scored peer book, backoff, outbound group diversity, DHT. | Network acceptance scenarios |
| `krypton-wallet-core` | `qubiqoin-wallet-core` | ADAPT | Phrase format (24 `word-NN` tokens, 384-bit entropy, 24-bit checksum) and encrypted file kept with new domains. Keys become PQ-DUAL-v1 bundles. Note scanning, proving and payment proofs are replaced by UTXO tracking, coin selection, PSQT and descriptors. | Restore reproduces both component keys |
| `krypton-swap` `price`, `btc`, `deposit` | `qubiqoin-swap` | KEEP | Reference-price algorithm ported with identical-input golden vectors. | Golden vectors against upstream `price.rs` |
| `krypton-swap` `engine`, `board`, `watch` | `qubiqoin-swap` | ADAPT | Roles, stages, timing and board kept. Lock notes and `SpendHelp` are replaced by HTLC scripts. Reserve proof (a zk proof upstream) is replaced by a public UTXO reference. Coin/token offers are removed. | Bitcoin regtest scenarios |
| `krypton-assets` | - | REMOVE | QUBIQOIN has one native coin and no tokens. | - |
| `krypton-sdk`, `sdk/js` | `qubiqoin-sdk` | ADAPT | Rust, C ABI and JS/WASM signing and address library for third-party wallets. | Cross-language vectors |

## Applications

| Upstream | QUBIQOIN | Verdict | What changes |
|---|---|---|---|
| `kryptond` | `qubiqoind` | ADAPT | Node skeleton, sync, mempool, guard, port mapping, reachability and network map kept. Note-specific routes are replaced. Adds Bitcoin-Core-style JSON-RPC and explorer indexes. |
| `krypton-miner` | `qubiqoin-miner` | KEEP | Flags, backends, work protocol and ordered shutdown kept; names and defaults changed. |
| `krypton-wallet` | `qubiqoin-wallet` | ADAPT | tao/wry window, loopback server and layout kept. English only. Light theme default. Tabs for the shielded and token features are replaced; Q-ID and DNA (node) tabs added. Local server gains an Origin check. |
| `krypton-wallet-cli` | `qubiqoin-wallet-cli` | ADAPT | Follows wallet-core. |
| - | `qubiqoin-walletd` | NEW | Loopback wallet service with Bitcoin-Core-style wallet RPC for exchanges. |
| `krypton-release` | `qubiqoin-release` | ADAPT | Fresh keys. Coin-list signing removed. |
| `krypton-setup` | `qubiqoin-setup` | ADAPT | Rebranded Windows installer; keeps the behaviour of never deleting wallet data on uninstall. |

## Website, design, operations

| Upstream | QUBIQOIN | Verdict | What changes |
|---|---|---|---|
| `website/` build, SEO generator | two sites | ADAPT | Static build kept. Split over qubiqoin.com and qubiqoin.org. English only. Every privacy/shielded claim removed. |
| `website/` explorer | explorer | REPLACE | Upstream explorer hides amounts and parties by design. QUBIQOIN's shows everything, plus rich list, distribution, mining and network statistics. |
| mining calculator | calculator | ADAPT | Live-data approach kept. Speculative price "what-if" models are not carried over. Device figures only from measurements. |
| `design/assets` tokens, effects | shared tokens | ADAPT | Structure kept; palette becomes blue/white/black; light is the default theme. |
| logo, banners, screenshots | brand kit | REPLACE | Original QUBIQOIN artwork. No upstream marks reused. |
| `deploy/` | `deploy/` | REPLACE | Rewritten and reviewed for QUBIQOIN hosts. Upstream scripts are never executed. |
| `integrations/hiveos` | `integrations/hiveos` | ADAPT | Rebranded package. |
| Talks server | - | NEW | Not present upstream; only the wallet-side client is. Written from the client protocol as an isolated service. |
| translations (9 locales) | - | REMOVE | English only. |

## Things the upstream does not have and QUBIQOIN must add

Recorded so they are not assumed to exist:

- Reorg depth limit: none upstream. QUBIQOIN follows most verified work and
  bounds side-branch storage instead.
- Pruned and archive node modes.
- Kademlia-style DHT, peer scoring, exponential reconnect backoff, outbound
  selection by network group.
- P2P rekeying and protocol-version validation.
- A UTXO-set state digest.
- Wallet RPC.

## Licensing

Everything taken from upstream stays under `MIT OR Apache-2.0` with the
upstream copyright retained (`NOTICE`, `LICENSE-MIT`, `LICENSE-APACHE`).
Fonts carried over (Inter, Space Grotesk, JetBrains Mono) are under the SIL
Open Font License and keep their license files. Upstream names and logos are
not reused.
