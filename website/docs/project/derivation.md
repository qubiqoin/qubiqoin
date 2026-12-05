# Derivation from Genoryn Krypton

QUBIQOIN is not written from nothing. It is derived from the open-source project Genoryn Krypton, [github.com/genoryn/genoryn]({{upstream}}), at one pinned commit. This page says, part by part, what was kept, what was changed, what was thrown away and what is new.

## The baseline

The upstream source was taken at commit `fe3748300b4f80e9ab0d369c65218b70843aac4c`. At that commit the upstream project built on the development machine and its own test suite passed: 310 tests passed, none failed, 6 were ignored. The record is `docs/source-baseline.md` in the repository.

## In one paragraph

**Kept:** the KryptoHash proof of work, the share-based reward pool, the emission schedule, fork choice by cumulative work with exact undo, the header MMR and the verifying light client, the encrypted hybrid transport between DNA, and the architecture of the desktop wallet. DNA is what QUBIQOIN Network calls a node.

**Replaced:** the upstream project is a private-payment system. Its whole transaction layer, built on zero-knowledge proofs, was removed and replaced by public unspent outputs, each spend authorized by PQ-DUAL-v1. The upstream LWMA-1 difficulty rule is replaced by a per-block moving average of the parent's solve time, with timestamps never below the parent's (decision 0004, audit finding QBQ-C-2). See [difficulty and block times]({{doc:mining-difficulty}}).

**Removed:** tokens and assets, the zero-knowledge crate, and translations. QUBIQOIN is English only.

**Added:** Q-ID names in consensus, a peer book with lookups and backoff, a Bitcoin-Core-style RPC with a wallet daemon, and a transparent block explorer.

## The five verdicts

| Verdict | Means |
|---|---|
| Keep | Taken with renaming and new domain tags only |
| Adapt | Structure kept, listed parts changed |
| Replace | The upstream design does not fit a transparent chain; rewritten |
| Remove | Not part of QUBIQOIN |
| New | Has no upstream counterpart |

## Libraries

| Part | Verdict | What changed |
|---|---|---|
| Hashes, key derivation, authenticated encryption | Keep | Tags moved to a versioned `Qubiqoin/...` registry |
| Hybrid signature | Adapt | Upstream already required both ML-DSA-87 and SLH-DSA-SHAKE-256s. QUBIQOIN adds a separate context per component and a canonical key bundle |
| Key encapsulation | Adapt | The one used to encrypt private notes is gone. The transport's X25519 with ML-KEM-768 stays |
| Field arithmetic and the proof system | Remove | Used only by private spends |
| Proof of work | Keep | Algorithm, parameters and the CPU, CUDA and OpenCL backends unchanged. The chain seed is QUBIQOIN's genesis hash |
| Encoding, emission, MMR | Keep | Tags renamed |
| Difficulty | Replace | LWMA-1 with its 360-second clamp is replaced by a per-block relative moving average (`N = 60`, `T = 60`) and the timestamp rule "not below the parent's"; decision 0004 |
| Rewards | Adapt | Pool, credits, scaling, queue and rounding kept bit for bit. One constant changed: the share inclusion window is 4 blocks, not 32. Payouts are public reward outputs. Name fees flow into the same pool |
| Network parameters | Adapt | New chain ids, ports, address prefixes and genesis. No inherited checkpoint |
| Header and transaction types | Adapt | The header keeps its proof-of-work, share, payout and MMR fields. Commitments to private notes are replaced by transaction, witness and filter commitments |
| Consensus checks | Adapt | Header, share, proof-of-work, time and reward checks kept. Proof verification is replaced by validation of outputs, policies and paired signatures |
| Private addresses and note tree | Replace | Bech32m addresses over policy commitments |
| Policies (QScript v1) | New | A typed policy: thresholds, time locks, hash locks |
| Q-ID | New | Name records as typed outputs, with commit and reveal |
| Store | Adapt | Engine, block store, undo and fork choice kept. Tables for private notes are replaced by outputs, names and filters. A state digest and the pruned and archive modes are added |
| Light client | Adapt | Verification of every header kept. Note scanning is replaced by compact filters |
| Networking | Adapt | Transport and framing kept. Version check, an early magic check, rekeying, a scored peer book, backoff, group diversity and lookups are added |
| Wallet core | Adapt | Phrase format and encrypted file kept with new domains. Keys are PQ-DUAL bundles. PSQT and descriptors replace private-payment logic |

## Programs

| Part | Verdict | What changed |
|---|---|---|
| Full node | Adapt | Synchronisation, mempool and the network map kept. A Bitcoin-Core-style JSON-RPC and explorer indexes are added |
| Miner | Keep | Flags, backends, work protocol and ordered shutdown kept. Names and defaults changed |
| Desktop wallet | Adapt | Window and layout kept. English only, light theme by default. Tabs for Q-ID and DNA are added. The local server also checks `Origin` |
| Wallet daemon | New | A loopback service with wallet RPC for exchanges |
| Release tool | Adapt | Fresh keys |
| Windows installer | Adapt | Rebranded. It still never deletes wallet data on uninstall |

## Websites and design

| Part | Verdict | What changed |
|---|---|---|
| Static site build | Adapt | Split over qubiqoin.com and qubiqoin.org. Every claim about private payments removed |
| Explorer | Replace | The upstream explorer hides amounts and parties by design. This one shows everything |
| Mining calculator | Adapt | Live data kept. Speculative price models are not carried over. Device figures only from measurements |
| Design tokens | Adapt | Structure kept. New palette of blue, white and black. Light is the default |
| Logo and artwork | Replace | Original work. No upstream mark is reused |
| Deployment scripts | Replace | Rewritten. Upstream scripts are never executed |

## What the upstream project never had

{{include:docs/derivation.md#Things the upstream does not have and QUBIQOIN must add}}

## What else came with the code

Every known weakness of the upstream code at the baseline came too. They are listed with the decision for each on [known findings inherited from the reference]({{doc:sec-findings}}). Two of them, about the reward rule, were measured and led to the one deliberate change of that rule: a share inclusion window of 4 blocks.

## Licensing

{{include:docs/derivation.md#Licensing}}

## Why derive at all

Starting from working, tested code for proof of work, difficulty, storage and networking let the project spend its effort where QUBIQOIN differs: the transparent transaction layer, PQ-DUAL-v1, policies and names. The price is that the upstream project's design choices are inherited until they are deliberately changed, as the share window of the reward rule was.

## A plan of record

The derivation map in the repository, `docs/derivation.md`, is a plan of record with acceptance criteria for each row, not a statement that every row is finished. What is finished is on [project status]({{doc:status}}).

## Related

- [About the project and its founder]({{doc:proj-about}})
- [Licensing and third-party code]({{doc:dev-licence}})
