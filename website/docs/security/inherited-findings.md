# Known findings inherited from the reference

QUBIQOIN is derived from Genoryn Krypton. With the code came everything that was already known to be wrong with it, and some things that were found by reading it. This page lists them with the decision taken for each, so that nothing is inherited by accident.

## How to read it

- "Read" means the cited upstream code was read at the pinned commit.
- "Upstream report" means the finding comes from the upstream project's own internal audit documents.
- Nothing here is an independent audit of either project.

The source file in the repository is `docs/known-reference-findings.md`. Its sections are quoted below, apart from one table that names upstream source files and is summarised instead.

## Economic findings: reproduced, reduced by one rule change

{{include:docs/known-reference-findings.md#Economic findings disclosed by upstream}}

In plain words:

- When every miner follows the reference software, rewards are proportional to hashrate.
- Under the inherited rule, with the upstream {{spec:share_window_upstream}}-block window, a miner running modified software could earn about {{spec:measured_timing_upstream_pct}} percent more than its share, and a miner with about a quarter of the hashrate could empty the pool by filling one block with saved-up shares.
- QUBIQOIN's share inclusion window is {{spec:share_window}} blocks. The best strategy found earns about {{spec:measured_timing_pct}} percent more: a lower bound from simulation, not measured on a live network. Filling a block with saved-up shares no longer pays.
- The price: a miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} percent.

**Status: decided, not eliminated.** The table above keeps the wording it had when the findings were first recorded; the decision is the last paragraph of the quoted section. See [measured reward economics]({{doc:mining-economics}}).

## Arithmetic that is kept exactly

{{include:docs/known-reference-findings.md#Arithmetic that must be preserved exactly}}

These are kept on purpose. Changing a rounding rule would change who is credited what, and so would be a consensus change. They are covered by test vectors at the boundaries.

## Protocol weaknesses that were fixed

Found by reading the upstream networking and wallet code. Each was changed in QUBIQOIN:

| Observation in the upstream project | QUBIQOIN |
|---|---|
| The handshake carried a protocol version that neither side compared | The version is validated; unknown versions are refused |
| The network magic was checked only after reading key material | The magic is read and checked first, before any larger read or cryptographic work |
| Session keys were never replaced during a connection | Keys are replaced after a byte and time budget |
| A fixed retry interval, and failed peers dropped from the list | A scored peer book with randomized exponential backoff |
| The peer list was a plain list of addresses with no history | An atomic peer book with provenance and history |
| Both components of the hybrid signature signed under the same context string | Each component has its own domain-separated context, bound to the full key bundle |
| The wallet's local server checked `Host` and a session token, not `Origin` | `Origin` is checked as well |

## Protocol properties that are kept, and stated

| Property | Decision |
|---|---|
| The transport is not authenticated: it protects against a passive observer and does not prove who the peer is | Documented as opportunistic encryption. Consensus never depends on peer identity |
| Fork choice is strictly more cumulative work, with no maximum reorganization depth | Kept as the rule. The storage of side branches is bounded instead |

See [what peers can still see]({{doc:dna-privacy}}).

## Light client

{{include:docs/known-reference-findings.md#Light client}}

The upstream project once accepted a sampled proof that a fake chain could satisfy. It fixed that by verifying every header. QUBIQOIN keeps the fix, and a regression test builds a fake chain and requires its rejection. See [verification levels]({{doc:light-levels}}).

## Recovery phrase

{{include:docs/known-reference-findings.md#Recovery phrase}}

The consequence for users: a QUBIQOIN recovery phrase is not a BIP-39 phrase and must not be typed into a BIP-39 tool, and a phrase from the upstream project does not open a QUBIQOIN wallet.

## Reward timing wording

{{include:docs/known-reference-findings.md#Reward timing wording}}

## What this list is not

- **Not complete.** It contains what was found by reading and by the upstream project's own reports. Things nobody has found are not on it.
- **Not an audit.** Internally reviewed, not independently audited.
- **Not final.** The two reward findings were reduced, not removed, and the list is updated when something changes.

## Related

- [Derivation from Genoryn Krypton]({{doc:proj-derivation}})
- [Review status]({{doc:sec-review}})
- [Threat model]({{doc:sec-threat}})
