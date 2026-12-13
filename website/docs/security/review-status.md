# Review status

**Internally reviewed, not independently audited.** That sentence appears on every page of these sites. This page says what the first half contains, so that nobody reads more into it than is there, and what the second half means.

## Not independently audited

No outside party has examined the protocol, the cryptographic construction or the software. No audit report exists. When one does, it will be linked here, with its date, its scope and what it did not cover. Until then, any statement that QUBIQOIN "has been audited" is false, wherever it appears.

## What "internally reviewed" contains

Checks made by the project itself. Each line is a check that was run and passed, not an intention.

| Area | What was done |
|---|---|
| Specification | Written before the code. A second implementation in another language was written from the text alone |
| Two implementations | Both reproduce all 16 consensus vector files with no disagreement |
| Cryptography | Negative cases for every single-component and cross-context forgery of PQ-DUAL-v1 |
| Proof of work | Outputs equal the upstream implementation's on vectors spanning an epoch boundary, on CPU, CUDA and OpenCL |
| Consensus | Invalid authorizations pushed through real mined blocks, with the chain state unchanged afterwards. The supply invariant checked after every block of a randomized chain |
| The tests themselves | Signature verification was disabled in a scratch copy: 20 chain tests failed, so the tests detect that fault |
| Store | Reorganization there and back with an identical state digest. Random single-bit damage in every table is never missed in consensus data |
| Networking | 40 DNA on loopback: bootstrap, loss of the bootstrap DNA, and recovery |
| Release tooling | The updater accepts nothing without a trust root; tampered manifests, wrong keys and wrong networks are refused |
| Reward rules | Rebuilt in a simulator and measured, with findings published |
| Continuous integration | The test suites run on Windows and on Linux on every change |

DNA is what QUBIQOIN Network calls a node.

## Limits of those recorded checks

- **No outside eyes.** The people who wrote the code checked it. That finds many mistakes and misses the ones its authors are blind to.
- **No formal verification.** Nothing is machine-proved.
- **No fuzzing campaign** beyond property tests.
- **Development network parameters.** The recorded validation tests use a smaller proof of work.
- **Loopback only.** The recorded peer-to-peer test used local connections.
- **No crash test with real power loss**: simulated in memory only.
- **No review of the signature libraries themselves.** The implementations of ML-DSA-87 and SLH-DSA-SHAKE-256s are third-party code that the project uses and tests against vectors, not code it has audited.
- **No analysis of KryptoHash by outside cryptographers** that the project knows of.

## What is known to be open

- The reward rule is not strategy-proof. After the change to a share inclusion window of {{spec:share_window}} blocks, the best timing strategy found in simulation earns about {{spec:measured_timing_pct}} percent more than its share. That is a lower bound from heuristic strategies, not measured on a live network. See [measured reward economics]({{doc:mining-economics}}).
- The findings inherited from the upstream project, with the decision for each: [inherited findings]({{doc:sec-findings}}).
- The limits each specification lists for itself: collected on the [roadmap]({{doc:roadmap}}).

## Why say all this

A list of what was checked is only useful next to a list of what was not. A project that publishes the first without the second is asking to be trusted. This one is asking to be checked.

## What you can do with it

- **Read the specification** and compare it with what these pages say. See the [protocol reference]({{doc:protocol}}).
- **Run the tests.** The commands are on [building from source]({{doc:dev-build}}).
- **Write a third implementation** against the vectors. See [test vectors]({{doc:vectors}}).
- **Report what you find.** See [how to report]({{doc:sec-report}}).

## How the words are used in the repository

| Word | Means |
|---|---|
| DONE | Implemented, and the stated check was actually run and passed |
| IN PROGRESS | Being worked on now |
| NOT STARTED | Not begun |
| NOT RUN, BLOCKED | A check that has not been run, or cannot be yet, with the reason |

Nothing is marked done on the strength of "it compiles".

## Related

- [Threat model]({{doc:sec-threat}})
- [Project status]({{doc:status}})
