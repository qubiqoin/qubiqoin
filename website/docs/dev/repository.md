# Repository layout

The whole project is one repository: [github.com/qubiqoin/qubiqoin]({{repo}}). This page is a map of it, with what each part contains and how far it has come.

## Top level

| Path | Contents |
|---|---|
| `crates/` | The Rust libraries: cryptography, proof of work, consensus, storage, networking, light client, updater, wallet core |
| `apps/` | The programs built from them |
| `docs/` | Specifications, benchmarks, research, decisions, evidence, operations |
| `tools/` | The independent reference implementation, the reward simulator, the benchmark tool, development helpers |
| `website/` | These two sites: a static build in standard-library Python and plain JavaScript modules |
| `design/` | The brand kit and the shared design tokens |
| `deploy/` | Server set-up for the web hosts |
| `.github/`, `.githooks/` | Continuous integration and local hooks, including the secret scan |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | The workspace, its locked dependencies and the pinned toolchain |
| `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `SECURITY.md` | Licences, attribution and the security policy |

## Libraries

| Crate | Contains | State |
|---|---|---|
| `qubiqoin-crypto` | Tagged hashes, key derivation, authenticated encryption, key encapsulation, PQ-DUAL-v1 | Tests pass, with negative cases and vectors |
| `qubiqoin-pow` | KryptoHash, unchanged from the upstream project | Equal to upstream on vectors; CPU, CUDA and OpenCL agree on one machine |
| `qubiqoin-core` | Consensus: policies, transactions, sighash, addresses, Q-ID, filters, rewards, block validation | Tests pass on devnet parameters; reproduces all 16 reference vector files |
| `qubiqoin-store` | The chain store: unspent outputs, names, filters, undo, fork choice, node modes | Tests pass on devnet parameters |
| `qubiqoin-p2p` | Transport, peer book, lookups, reconnection, local-only reputation | Tests pass on loopback |
| `qubiqoin-light` | The light client | In progress |
| `qubiqoin-update` | The updater: manifest verification, rollback protection | Tests pass at unit level |
| `qubiqoin-wallet-core` | Keys, recovery phrase, descriptors, contracts, PSQT | In progress |

## Programs

| App | What it is | State |
|---|---|---|
| `qubiqoind` | The DNA software: a full node with REST and JSON-RPC | In progress. The recorded API examples come from its tests on a development network |
| `qubiqoin-miner` | The miner for CPU, CUDA and OpenCL | Tested against a mock DNA; not yet run against `qubiqoind` |
| `qubiqoin-release` | The tool that signs and verifies release manifests | Tests pass at unit level |
| `qubiqoin-setup` | The Windows installer | Unit level; real installation not run |

DNA is what QUBIQOIN Network calls a node. Nothing has been released. See [project status]({{doc:status}}).

## Documents

| Path | Contents |
|---|---|
| `docs/spec/` | The consensus specification and the specifications of the API, networking, storage, light client, mempool policy, wallet keys, PSQT, descriptors and releases |
| `docs/spec/vectors/` | Test vectors as JSON |
| `docs/benchmarks/` | Measurements, with method and raw results |
| `docs/research/` | The reward-economics note and its data |
| `docs/decisions/` | Design decision records |
| `docs/evidence/` | Records of test runs, such as the reference development network |
| `docs/integration/` | The exchange guide and the recorded API examples |
| `docs/mining/` | The miner's documentation |
| `docs/operations/` | Procedures, such as release signing |
| `docs/derivation.md`, `docs/known-reference-findings.md`, `docs/source-baseline.md` | What came from the upstream project, what was found in it, and the exact commit it was taken at |
| `docs/progress.md` | What is done, with the evidence for each line |

Most of these are rendered on this site. See the [protocol reference]({{doc:protocol}}).

## Tools

| Path | Contents |
|---|---|
| `tools/refimpl/` | The independent reference implementation, in Python with the standard library only, and its vector generator |
| `tools/sim/` | The reward simulator behind [measured reward economics]({{doc:mining-economics}}) |
| `tools/pq-bench/` | The benchmark of PQ-DUAL-v1 |
| `tools/devnet/`, `tools/dev/` | Helpers for local development networks |
| `tools/secret-scan.sh` | The scan that keeps keys and credentials out of the repository |

## The websites

`website/` builds both sites from one source tree with `python website/build.py`. There are no npm dependencies and no external hosts. The documentation you are reading is in `website/docs/` as Markdown, and the specification pages are rendered from `docs/spec/` at build time, so they cannot drift from the source.

## What is not in the repository

- **No secret.** No key, no credential, no recovery phrase. A hook and a CI job scan for them.
- **No production release key.** It does not exist yet, and its secret half will never be in the repository.
- **No mainnet genesis block.** It is not built.
- **No binaries.** Releases are built from tagged source and published separately.

## Related

- [Building from source and running the tests]({{doc:dev-build}})
- [Derivation from Genoryn Krypton]({{doc:proj-derivation}})
