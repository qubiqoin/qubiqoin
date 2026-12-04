# Test vectors and the independent reference implementation

A specification is only as good as the ability of two people to implement it and get the same bytes. QUBIQOIN has two implementations of its consensus rules, written separately, and a set of test vectors both must reproduce.

## Two implementations

| | Main implementation | Reference implementation |
|---|---|---|
| Language | Rust | Python |
| Where | The `crates/` of the repository | `tools/refimpl/` |
| Written from | The specification and the upstream code | **The text of the specification alone** |
| Purpose | The software people run | To find out where the text is ambiguous or wrong |

The second implementation exists to test the specification, not the code. A disagreement between the two means that the text is unclear or that one of them has a bug, and either is worth finding before launch.

## What they agree on

All 16 `ref-*.json` vector files are reproduced by both with no disagreement.

| File | Covers |
|---|---|
| `ref-hashes.json` | The tagged hash functions `H` and `HP` |
| `ref-keybundle.json` | Key bundle encoding and key ids |
| `ref-policy.json` | Policy encoding, canonical order, commitments, invalid policies |
| `ref-address.json` | Bech32m addresses on all three networks, valid and invalid |
| `ref-tx.json` | Transaction encoding, identifiers, valid and invalid cases |
| `ref-sighash.json` | The signature hash for every flag |
| `ref-header.json` | Header encoding and the proof-of-work input |
| `ref-merkle.json` | Transaction and witness Merkle roots |
| `ref-mmr.json` | The header Merkle mountain range |
| `ref-difficulty.json` | The difficulty adjustment over many histories |
| `ref-block.json` | Whole blocks |
| `ref-chain.json` | A sequence of blocks with its state |
| `ref-names.json` | Q-ID operations: register, update, renew, expiry, grace |
| `ref-rewards.json` | Credits, scaling, payouts and the supply invariant |
| `ref-filter.json` | Compact block filters |
| `ref-genesis.json` | Genesis blocks of the test networks |

Three more files cover the parts that are not re-implemented:

| File | Covers |
|---|---|
| `pqdual.json` | PQ-DUAL-v1 authorizations, including negative cases for each single-component and cross-context forgery |
| `kryptohash.json` | KryptoHash outputs, produced by the upstream implementation, spanning an epoch boundary |
| `core-tx.json` | Transactions as the main implementation builds them |

All of them are in `docs/spec/vectors/` in the repository.

## What is not independently re-implemented

- **The two signature algorithms.** Both implementations use existing libraries for ML-DSA-87 and SLH-DSA-SHAKE-256s. What is tested independently is everything QUBIQOIN builds around them.
- **KryptoHash.** It is the upstream code unchanged, checked against the upstream implementation's own outputs.

## Negative tests matter more

A vector that says "this is valid" proves little. Most vector files therefore contain invalid cases with the reason they must be rejected: a policy whose keys are not in order, a transaction with two inputs spending the same output, a signature made for the wrong branch.

In the main implementation, invalid authorizations are also pushed through real mined blocks, and the tests check that the chain state is unchanged afterwards. As a check of the tests themselves, signature verification was disabled in a scratch copy: 20 chain tests failed, so the tests do detect that fault.

## What this does not show

- **Agreement is not correctness.** Two implementations can share a misunderstanding of the specification. It is much less likely than one implementation being wrong, and it is not impossible.
- **Devnet parameters.** The block-level vectors use development-network parameters. Blocks mined under mainnet-size proof-of-work parameters through the full validation path have not been run.
- **No mainnet genesis.** It does not exist yet, so nothing can be said about it.
- **Not an audit.** Both implementations were written inside the project.

## Running them

The commands are on [building from source and running the tests]({{doc:dev-build}}). Continuous integration runs the Rust tests, the Python reference implementation and the comparison of the two on every change.

## For someone writing a third implementation

Start with `ref-hashes.json`, then key bundles, policies and addresses, then transactions and the signature hash. Each file depends only on the ones before it. If your output differs from a vector, the specification says which of you is right, and if the specification is unclear, that is a bug worth [reporting]({{repo}}/issues).

## Related

- [Protocol reference]({{doc:protocol}})
- [Domain tag registry]({{doc:tags}})
- [Review status]({{doc:sec-review}})
