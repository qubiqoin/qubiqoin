# Progress

Status words used here and everywhere else in this repository:

- **DONE**: implemented and the stated check was actually run and passed.
- **IN PROGRESS**: being worked on now.
- **NOT STARTED**
- **NOT RUN** / **BLOCKED**: a check that has not been run, or cannot be yet,
  with the reason.

Nothing is marked DONE on the strength of "it compiles".

## Current state

**Pre-implementation.** There is no QUBIQOIN node, wallet or network yet.
This repository currently contains project scaffolding and the pinned
description of the upstream source it is derived from.

## Phase 0: environment and access

| Item | Status | Evidence |
|---|---|---|
| Upstream baseline pinned | DONE | `docs/source-baseline.md` |
| Upstream builds on the development host | DONE | `docs/source-baseline.md`, "Baseline build evidence" |
| Repository scaffolding, licenses, attribution | DONE | `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` |
| Secret-scan hooks and CI hygiene job | DONE | `tools/secret-scan.sh`, `.githooks/`, `.github/workflows/ci.yml` |
| Seed host: key-only SSH, default-deny firewall | DONE | `deploy/server/01-harden.sh`; password login verified refused |
| Seed host snapshot before changes | BLOCKED | Provider API connection unavailable at the time. Host was a fresh image with no data. To be taken before any service is deployed. |

## Phase 1: upstream study

| Item | Status | Evidence |
|---|---|---|
| Upstream test suite run | DONE | 310 passed, 0 failed, 6 ignored; `docs/source-baseline.md` |
| Upstream source read: consensus, PoW, store, P2P, light client, wallet, miner, swap, market, site, audits, deploy | DONE | `docs/derivation.md`, `docs/known-reference-findings.md` |
| Derivation map | DONE | `docs/derivation.md` |
| Known upstream findings recorded | DONE | `docs/known-reference-findings.md` |
| R-1 / R-2 reward findings reproduced | NOT RUN | Needs the reward simulation; they stay OPEN until then |
| Upstream ignored tests | NOT RUN | |
| Local multi-node upstream devnet with a miner | DONE | 3 loopback nodes, 51 blocks, 0 hash mismatches, payouts and accounting identity checked, two crash-restart catch-ups; `docs/evidence/reference-devnet.md` |
| Upstream graceful node shutdown, peer-book persistence, multi-miner forks and reorgs | NOT RUN | Listed under "What was NOT tested" in the same report |
| Reference screenshots (wallet and site, both themes) | NOT RUN | |
| Upstream Linux build | NOT RUN | |

## Phase 2: specifications and measurements

| Item | Status | Evidence |
|---|---|---|
| PQ-DUAL-v1 cost measured on the development host | DONE | `docs/benchmarks/pq-dual-v1/README.md`; one run on a non-idle machine |
| PQ-DUAL-v1 cost measured on the 8-vCPU seed host | DONE | Same report, section "Second host"; one run |
| Consensus specification v1 | IN PROGRESS | `docs/spec/consensus-v1.md` is a DRAFT; not frozen |
| Independent reference implementation and vectors | IN PROGRESS | `tools/refimpl/` |
| Design decision records | IN PROGRESS | `docs/decisions/` |

Headline measurement, to be read with the limits in that report: one
single-signer input carries 37,075 bytes of key and signature material, so at
most 113 such inputs fit in a 4 MiB block before any other overhead. Verifying
one pair took about 2.3 ms on a fast core and 4.1 ms on a slow one; producing
one took about 1.7 s.

## Phase 3: core and local network

| Item | Status | Evidence |
|---|---|---|
| `qubiqoin-crypto`: hashes, KDF, AEAD, KEM, PQ-DUAL-v1 | DONE | 38 tests pass in release (`cargo test --release -p qubiqoin-crypto`); negative cases for each single-component and cross-context forgery; vectors in `docs/spec/vectors/pqdual.json` |
| `qubiqoin-pow`: KryptoHash, unchanged from upstream | DONE | 8 tests pass; outputs equal upstream's on vectors spanning an epoch boundary (`docs/spec/vectors/kryptohash.json`) |
| CPU / CUDA / OpenCL agreement | DONE on one machine | RTX 4090, devnet parameters, epochs 0 and 1: 48 hashes per backend equal to CPU, plus 3,072 CUDA batch hashes. STANDARD (mainnet-size) parameters on GPU: NOT RUN |
| `qubiqoin-core` consensus | IN PROGRESS | |
| `qubiqoin-p2p` networking | IN PROGRESS | |
| Store, node, miner, light client | NOT STARTED | |

## Later phases

Specifications, consensus core, wallet, sites, audit and launch are
NOT STARTED. They are listed in `docs/requirements-matrix.md` once that file
exists.

## Independent review

None. No part of QUBIQOIN has been independently audited.
