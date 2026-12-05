# Progress

Status words used here and everywhere else in this repository:

- **DONE**: implemented and the stated check was actually run and passed.
- **IN PROGRESS**: being worked on now.
- **NOT STARTED**
- **NOT RUN** / **BLOCKED**: a check that has not been run, or cannot be yet,
  with the reason.

Nothing is marked DONE on the strength of "it compiles".

## Current state

**Pre-launch, as of 2026-12-05.** The node, the miner, the wallet library,
the wallet daemon and the command-line wallet are implemented and run on a
development network (devnet, genesis
`3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d`), and so
do the desktop wallet, the node's automatic update and the Linux packages.
Mainnet has not launched: its genesis block is not frozen and the software
refuses to start it. Nothing has been independently audited.

Checks of the committed state on 2026-12-05 (Windows, release profile; the
whole index exported to a clean directory before the commits, as CI runs
them): `cargo fmt --all --check` and `cargo clippy --release --locked
--workspace --all-targets -- -D warnings` clean; `cargo test --release
--locked --no-fail-fast --workspace`: 1,234 passed, 0 failed, 8 ignored, in
81 test binaries; the updater with the TEST trust root: 137 passed, 0
failed, 1 ignored; the Python reference: 439 tests OK, `gen_vectors.py
--check` 16 of 16 files equal; the third-party crate list matches
Cargo.lock; the secret scanner: clean; `tools/devnet/smoke.py --blocks 30
--threads 2`: 20 of 20. `cargo deny` and `cargo audit` were not run
locally (first run in CI).

Later on 2026-12-05, after files only their owner can read got the crate
`qubiqoin-owner-only` (on Windows they are created with an access control
list that names the account of the process alone; before, entries of the
creator's default access list could stay, which the Windows CI runner showed)
and CI moved the temporary files of its Windows runner to the local disk
`D:`: clippy clean; `cargo test --release --locked --no-fail-fast
--workspace` on the working tree (Windows): 1,238 passed, 0 failed, 15
ignored, in 86 test binaries (counting audit tests of other engineers that
were not committed); the five long partition cases with `--ignored`: 5
passed; the Python reference: 445 tests OK, `gen_vectors.py --check` equal.

## Phase 0: environment and access

| Item | Status | Evidence |
|---|---|---|
| Upstream baseline pinned | DONE | `docs/source-baseline.md` |
| Upstream builds on the development host | DONE | `docs/source-baseline.md`, "Baseline build evidence" |
| Repository scaffolding, licenses, attribution | DONE | `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` |
| Secret-scan hooks and CI hygiene job | DONE | `tools/secret-scan.sh`, `.githooks/`, `.github/workflows/ci.yml` |
| Seed host: key-only SSH, default-deny firewall | DONE | `deploy/server/01-harden.sh`; password login verified refused |
| Seed host snapshot before changes | WAIVED by the owner (2026-12-05) | The provider's API did not answer when it was attempted. The host holds no data that cannot be recreated: its setup is `deploy/server/*.sh` and `deploy/caddy/Caddyfile` in this repository, and its chain is rebuilt from the network. |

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
| Consensus specification v1 | IN PROGRESS | `docs/spec/consensus-v1.md` is a DRAFT; not frozen. Since 2026-12-05 the difficulty rule is a relative EMA with timestamps not below the parent's (decision 0004) and the Q-ID pre-commitment binds target and committer (decision 0003) |
| Independent reference implementation and vectors | IN PROGRESS | `tools/refimpl/`: 439 tests pass; all vector files regenerated for decisions 0003 and 0004 and equal to the generator's output |
| Design decision records | IN PROGRESS | `docs/decisions/` 0001 to 0004 |
| Difficulty rule research | DONE (simulation) | `docs/research/difficulty-adjustment.md`, `tools/sim/difficulty`; a model, not a live network. The reward research (`docs/research/reward-economics.md`) used the old LWMA-1 rule; its results under the real difficulty rule were not repeated |

Headline measurement, to be read with the limits in that report: one
single-signer input carries 37,075 bytes of key and signature material, so at
most 113 such inputs fit in a 4 MiB block before any other overhead. Verifying
one pair took about 2.3 ms on a fast core and 4.1 ms on a slow one; producing
one took about 1.7 s.

## Phase 3: core and local network

| Item | Status | Evidence |
|---|---|---|
| `qubiqoin-crypto`: hashes, KDF, AEAD, KEM, PQ-DUAL-v1 | DONE | 44 tests pass in release (2026-12-05), among them the audit's PQ-DUAL tests and the KEM key-wiping fix (QBQ-C-7); negative cases for each single-component and cross-context forgery; vectors in `docs/spec/vectors/pqdual.json` |
| `qubiqoin-pow`: KryptoHash, unchanged from upstream | DONE | 19 tests pass (2026-12-05), among them one cache build per epoch for concurrent callers (QBQ-C-3); outputs equal upstream's on vectors spanning an epoch boundary (`docs/spec/vectors/kryptohash.json`) |
| CPU / CUDA / OpenCL agreement | DONE on one machine | RTX 4090, devnet parameters, epochs 0 and 1: 48 hashes per backend equal to CPU, plus 3,072 CUDA batch hashes. STANDARD (mainnet-size) parameters on GPU: NOT RUN |
| `qubiqoin-core` consensus: policies, transactions, sighash, addresses, Q-ID, filters, rewards as outputs, block validation | DONE (devnet parameters) | 204 tests pass in release (2026-12-05; 1 ignored: fuzz finding QBQ-F-4, open), with the difficulty rule of decision 0004, the Q-ID rule of decision 0003 and the audit's tests enabled (QBQ-C-1, C-2, C-6 fixed). All independent `ref-*.json` vector files reproduced with no disagreement. Negative authorization cases rejected through real mined blocks with the state digest unchanged; supply invariant after every block of a 300+ block randomized chain; exact undo. Disabling signature verification in a scratch copy made 20 chain tests fail, so the tests do detect that fault |
| `qubiqoin-core` not yet covered | NOT RUN | Blocks mined under STANDARD (mainnet-size) proof-of-work parameters; 3- and 4-byte name registration through mined blocks; mainnet genesis is not frozen and `is_launched()` is false |
| Fuzzing of every untrusted-input parser | DONE once; the campaign NOT repeated on the current code | `fuzz/`, `docs/audit/2026-12-04-fuzzing.md`: 42 targets, 7.27 hours of libFuzzer on commit `c739661`. On 2026-12-05 the stable harness, brought up to the current crates: 38 targets, 4 skipped (loopback listeners), 1,077,093 inputs, 0 failures. Findings QBQ-F-1 to F-5 (four low, one informational) are OPEN; their regression tests are ignored until fixed |
| `qubiqoin-p2p` networking: hardened transport, peer book, DHT, reconnection, local-only reputation | DONE (loopback) | 118 tests pass (2026-12-05). 40 nodes that knew only one bootstrap address all filled 8 outbound slots; after the bootstrap node was killed all 39 refilled within about 2 s and a new 41st node given one survivor's address reached 9 peers |
| `qubiqoin-p2p` not yet covered | NOT RUN | Anything beyond loopback (NAT, real DNS seeds, IPv6 sockets), Tor, Unix-only code paths, learning the external address from peers |
| `qubiqoin-update`, `qubiqoin-release`, `qubiqoin-setup` | DONE (unit level) | 2026-12-05: update 128 tests (and 137 with the TEST trust root), release 45, setup 85 pass. Supply-chain audit fixes: encrypted release key (QBQ-S-2), manifest lifetime and format 3 (S-3), root key rotation and revocation (S-5), installer DLL search, staged upgrade and link checks (S-6, S-8, S-13), dependency checks in CI (S-16; `cargo deny` and `cargo audit` not run locally, first run in CI). No production key exists; without it the updater accepts nothing. OPEN: QBQ-S-4 (origin certificate and Cloudflare "Full (strict)"), HSTS preload (S-1), reproducible builds and Authenticode (S-26). Real install/uninstall and live downloads NOT RUN |
| Automatic update of the node | DONE (unit level) | `apps/qubiqoind/src/selfupdate`, `qubiqoin-update.timer`; its tests are part of the 1,234. A real update from a signed release over the network NOT RUN (no production key and no release exist) |
| `qubiqoin-store`: UTXO, names, filters, exact undo, fork choice, Full / Archive / Pruned modes, corruption recovery | DONE (devnet parameters) | 52 tests pass in release (2026-12-05; 2 ignored: fuzz finding QBQ-F-5, open). A 1,100-block chain is replaced by a 1,150-block branch and back, with the state digest equal to a fresh store's each time (switch: about 0.6 s). Supply invariant verified from the tables after every block. Random single-bit damage across every table never panics and is never missed in consensus data. See `docs/spec/store.md` |
| `qubiqoin-store` not yet covered | NOT RUN | A real process kill or power loss (simulated in memory only); mainnet parameters and large blocks; a fork below a pruned node's window through normal block processing |
| `qubiqoind` node: sync, relay, mempool with replace-by-fee, mining endpoints, REST API, Bitcoin-Core-style JSON-RPC, name-market relay | DONE (loopback, devnet) | 116 tests pass (2026-12-05). The API is exact (big integers as decimal strings), has a public mode for a node behind a reverse proxy and a proof-of-work budget for header proofs (QBQ-C-3). Every documented route and method is called against a running node in a test, and `docs/integration/rpc-examples.md` is generated from real responses (regenerated 2026-12-05) |
| `qubiqoin-miner`: CPU, CUDA, OpenCL | DONE (devnet) | 47 tests pass (2026-12-05, 4 measurements ignored), including CUDA and OpenCL on an RTX 4090. Measured with the real 2 GiB dataset, one run each on a loaded machine: CUDA 33.8 MH/s, OpenCL 21.5 MH/s, CPU (32 threads) 1.7 MH/s. See `docs/mining/README.md` |
| `qubiqoin-light`: header, proof-of-work, filter and inclusion verification | DONE (in-memory source) | 50 tests pass (2026-12-05), with a regression test for each upstream light-client audit finding (L-1, L-3 to L-7). No HTTP source yet |
| **Real node and real miner together** | DONE (one machine, loopback) | `docs/evidence/devnet-smoke.md`: 20 checks pass (repeated 2026-12-05 under the new difficulty rule and devnet genesis, 20 of 20): agreement, supply invariant on every node, payouts, restart catch-up, loss of the first node, a new node syncing from a survivor, clean shutdown |
| Node, miner, light: not yet covered | NOT RUN | Real multi-host network; forks between competing miners on real nodes; pruned mode in node tests; port mapping on a real router; the `/v1/swap/*` routes (501). The Linux runs are in `docs/evidence/linux-devnet.md` |
| Linux build, images and multi-container devnet | DONE (one machine, Docker on WSL 2) | `docs/evidence/linux-devnet.md`. 2026-12-05, image built before the automatic update was committed: normal run (partition, heal, hard kills, loss of the first node) 47 of 47 and long partition 27 of 27 (section 8a); the image was not rebuilt with the final tree. Package tests and the seed-host rehearsal: `docs/operations/linux-packages.md`, `docs/evidence/seed-rehearsal.md` |
| `qubiqoin-wallet-core`: recovery phrase, encrypted file, scanning, sending, Transaction Guard, descriptors, PSQT, Q-ID operations and atomic sale, signed messages | DONE (in-memory chain) | 93 tests pass (2026-12-05; 1 ignored: fuzz finding QBQ-F-1, open). A wallet restored from the phrase alone derives byte-identical key bundles, finds its payments, change, mining payouts and name, and spends one coin of each kind with both signature components. Predicted size equals actual size. No secret appears in any Debug or Display output |
| `qubiqoin-wallet-core` not yet covered | NOT RUN / NOT DONE | Against the real node over HTTP; lock/unlock; incoming unconfirmed payments; reorgs deeper than 288 blocks; name grace and expiry flows; sweep executed on chain; no constant-time analysis |
| `qubiqoin-client`: typed node client, verifying chain source (full and light mode), HTTP light source | DONE (devnet, loopback) | 36 tests pass (2026-12-05) against real `qubiqoind` and `qubiqoin-miner` processes |
| Wallet-stack audit: 13 findings (3 high, 2 medium, 7 low, 1 informational) | FIXED, each with a test | `docs/audit/2026-12-04-wallet-stack.md` section 9; QBQ-W-1 to W-13 |
| `qubiqoin-walletd`: wallet daemon with Bitcoin Core method names | DONE (devnet, loopback) | 65 tests pass (2026-12-05): authentication, exact decimal amounts, fees, sending, locking and key pool, PSQT, hot wallet with a 2-of-3 cold policy, mining rewards as immature then generate, backup and restore, Q-ID names. `docs/integration/walletd.md`, `docs/integration/walletd-rpc-examples.md` |
| `qubiqoin-wallet-cli`: command-line wallet | DONE (devnet, loopback) | 17 tests pass (2026-12-05). `docs/evidence/wallet-node-e2e.md` |
| **Devnet soaks in Linux containers** | DONE (one host, devnet) | `docs/evidence/devnet-soak.md`: 7 h 18 min, six nodes, wallet daemon and public API; supply invariant in 2,618 of 2,618 readings, no ban, no WARN or ERROR line. `docs/evidence/devnet-soak-2026-12-05.md`: 4 h 15 min, six nodes, 23 chaos events and a 1,201 s partition healed in 22.2 s, 114 of 114. Found QBQ-SOAK-1 (wallet dust below the relay rule) and QBQ-SOAK-2 (walletd balance after a reorganization), both FIXED with tests (`574f6549`, `672c5b89`), and D-1 (Microsoft Defender flagged one unsigned devnet build), handled by a scan in the launch's verify step. The two fixes passed the short checks, not a soak |
| **Exchange simulation** (launch gate) | DONE on HEAD `caba4d7d` (2026-12-05): 67 of 67; earlier, on code before the API, Q-ID and difficulty changes | `docs/evidence/exchange-simulation.md`: 51 checks pass: deposits credited once, withdrawals, a reorganization with a double spend, a Q-ID name's expiry, and the ledger equal to the daemon's balance and to a recomputation from block data. The run used a node binary built from a working tree with uncommitted sync changes |
| Wallet daemon and CLI: not yet covered | NOT RUN / NOT DONE | Testnet and mainnet parameters; remote nodes and HTTPS; the public-bind path; Unix file permissions; reorganizations deeper than 3 blocks; unconfirmed incoming payments are not listed (`untrusted_pending` is always 0); publishing name-market offers from the CLI; named RPC parameters |
| **Defect QBQ-N-1 fixed: a node on a lighter branch now proves a heavier branch by its headers and adopts it** | FIXED; in-process tests and Linux containers pass | Root cause: a side-branch block was not stored when its difficulty was below 1/16 of the tip's, so a heavier branch that forked where difficulty was low was never fetched, and its honest peers were penalised. `docs/spec/sync.md`, `docs/audit/2026-12-04-internal-findings.md`. In-process regression tests, rebuilt on 2026-12-05 for the difficulty rule of decision 0004 (from the base chain it would take 160 fast blocks, not 13, to reach the 16-fold condition, so the tests fork at the difficulty floor of 1, where 32 suffice): 32 fast blocks against 529 heal by a proof in 4.1 s, 32 against 600 and 40 against 1,200 in 6 to 9 s, a reorganization 1,001 blocks deep and one that connects 1,061, no honest peer banned; the ten tests take 37 s. Since 2026-12-05 the minimal case, its control and the attack cases run in every test run on both platforms; the five long cases are `#[ignore]`d there and run by the partition step of CI on Linux (locally on Windows: 5 passed in 59.5 s). Linux containers on the commit of the fix (`c739661`): long partition 5 and 150 blocks ahead, 27 of 27 each. On 2026-12-05, image built from the commits of that day: long partition with the lighter tip 23.5 times the first block after the fork, 27 of 27, all four on the heavier tip 4.8 s after the reconnection, nobody banned (`docs/evidence/linux-devnet.md` section 8a) |
| How QBQ-N-1 was found | RECORD | Found on 2026-12-04 by a Docker run that was left running: two nodes stayed at height 37 for eight hours while their peers were at 577, and banned those peers locally. Reproduced on Linux with the heavier side only 5 blocks ahead when the lighter tip's difficulty is more than 16 times that of the first block after the fork |
| Long-partition test, 600 blocks ahead | NOT FINISHED | A run of the code before 2026-12-05 (`qbq-l600`) was still running; its result is not counted |
| Desktop wallet | DONE (devnet, one machine) | `apps/qubiqoin-wallet`: 84 unit tests and 10 server tests pass (2026-12-05); end-to-end devnet run and screenshots in `docs/evidence/wallet/`. Signed release, installer with a production key and mainnet NOT RUN |

## Phase 5: design, websites, brand

| Item | Status | Evidence |
|---|---|---|
| Brand kit and shared design tokens | DONE | `design/`, `docs/design.md`; contrast checker: 182 pairings, 0 failures |
| Both websites built | DONE | `website/`; 142 pages (13 on .com, 129 on .org); `website/dev/check.py`: 0 problems, including 81 numbers in the docs compared with the consensus specification; 36 calculator tests pass |
| Documentation portal | DONE (117 pages, 14 collections) | Sidebar, search, breadcrumbs. Written from the specifications; protocol pages quote the spec verbatim. Hand-written explanatory pages have not had a second reader. Three guides remain stubs until the software exists: install, wallet handbook, run a Full DNA |
| Header menus with icons, 3D coin, 3D DNA Map, 3D emission chart | DONE | Own WebGL code, no library. With low effects or reduced motion no WebGL context is created (measured). Verified live under the strict CSP in Edge only |
| Pre-launch sites deployed | DONE | https://qubiqoin.com and https://qubiqoin.org answer 200 through Cloudflare with the CSP header; unknown paths answer 404. Origin: Caddy on the seed host, `deploy/server/03-web.sh` |
| Origin certificate and Cloudflare "Full (strict)" | DONE | Both zones in "Full (strict)" with a Cloudflare Origin CA certificate whose key was generated on the host; Authenticated Origin Pulls on, the origin refuses clients without Cloudflare's certificate; port 80 closed; 443 open to Cloudflare's ranges only (`deploy/caddy/Caddyfile`, `deploy/server/03-web.sh`). The origin-pull certificate is Cloudflare's shared one (audit finding QBQ-A2-4, accepted for launch) |
| `api.qubiqoin.com` | NOT DEPLOYED | The node's public API mode and a Caddy snippet (`deploy/caddy/api.Caddyfile.snippet`) are ready; until a mainnet node serves it, every live widget shows "Network data unavailable" |
| Explorer and calculator against a real node | DONE locally (devnet) | `docs/evidence/website-live-node.md`: both sites built against a real `qubiqoind`, driven in Edge; not against a public node |
| Operational guides (install, wallet handbook, miner reference, run a DNA) | NOT STARTED | Honest stubs, excluded from the sitemap, until the software they describe exists |
| Screenshot review | PARTIAL | Edge only, light and dark, 360 to 1920 px, pre-launch and fixture scenarios. Firefox and Safari NOT RUN |

## Later phases

Specifications, consensus core, wallet, sites, audit and launch are
NOT STARTED. They are listed in `docs/requirements-matrix.md` once that file
exists.

## Independent review

None. No part of QUBIQOIN has been independently audited.
