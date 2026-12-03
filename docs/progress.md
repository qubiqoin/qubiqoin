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

| Item | Status |
|---|---|
| Upstream test suite run | NOT RUN |
| Local multi-node upstream devnet with a miner | NOT RUN |
| Derivation map (`docs/derivation.md`) | NOT STARTED |
| Known upstream findings (`docs/known-reference-findings.md`) | NOT STARTED |
| Reference screenshots | NOT RUN |

## Later phases

Specifications, consensus core, wallet, sites, audit and launch are
NOT STARTED. They are listed in `docs/requirements-matrix.md` once that file
exists.

## Independent review

None. No part of QUBIQOIN has been independently audited.
