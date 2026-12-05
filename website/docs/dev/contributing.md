# Contribution rules

The rules the repository is kept by. They are few, and each exists because breaking it has cost some project real money.

## 1. The specification comes first

Consensus behaviour is written down in `docs/spec/` before it is implemented, and the text is normative. Where the text and the code disagree, that is a bug to be reported, not something to settle by convenience.

- A change of consensus behaviour changes the specification, the main implementation, the independent reference implementation and the test vectors in the same change.
- A second implementation, written from the text alone, has to reproduce the vectors. If the text is not enough to do that, the text is incomplete.

## 2. Tests must be able to fail

A test that cannot fail proves nothing.

- Every rule that rejects something has a negative test: the forged signature, the policy out of order, the manifest with one byte changed.
- Consensus rejections are tested through real mined blocks, with the chain state compared before and after.
- New tests are shown to fail without the change they belong to. Disabling signature verification in a scratch copy made 20 chain tests fail; that is the standard.

## 3. Status words mean something

| Word | Means |
|---|---|
| DONE | Implemented, and the stated check was actually run and passed |
| IN PROGRESS | Being worked on now |
| NOT STARTED | Not begun |
| NOT RUN, BLOCKED | A check that has not been run, or cannot be yet, with the reason |

Nothing is marked done because it compiles. A measurement states the machine, the date, the method and how many runs it is.

## 4. No secrets in the repository

No key, no credential, no recovery phrase, no token, not even a test one that looks real. A local hook and a continuous-integration job scan for them. Test keys are generated from seeds that are obviously test seeds, and never used for anything users receive.

## 5. Say only what is true

This applies to code comments, commit messages, documents and these sites.

- No claim of security that cannot be backed. Never "cannot be broken", never "safe forever".
- "Internally reviewed, not independently audited", until an independent audit has happened.
- No forecast of a price, no promise of a listing, no claim that mining pays.
- Measured numbers are called measured, and estimates are called estimates.
- What is not built is called planned.

The build of these sites fails if a page contains one of a list of forbidden phrases, or quotes a limit that differs from the specification.

## 6. Keep the arithmetic exact

Consensus uses integers only. No floating point, no platform-dependent behaviour, no arithmetic that can overflow without a defined result. Rounding rules inherited from the upstream project are kept bit for bit; changing one is a consensus change.

## 7. Bound everything that comes from outside

Every length is checked before memory is allocated. Every message has a size limit and every peer a rate limit. Text that came from a peer or a transaction is treated as untrusted wherever it is displayed.

## 8. Dependencies are locked

`Cargo.lock` is committed and builds use `--locked`. A new dependency needs a reason and a licence that fits. Material in the repository that was not written for QUBIQOIN is listed with its licence in `docs/third-party-licenses.md`, in the same change that adds it. The websites have no npm dependencies and load nothing from other hosts.

## 9. How consensus changes are decided

A consensus change is a decision of the project owner before genesis, recorded in `docs/decisions/` with its context, the decision, the reasons and the consequences. After genesis, a rule changes only if the people who run DNA choose to run software with the new rule. DNA is what QUBIQOIN Network calls a node.

The reward rule was handled this way: measured first, options written down, then decided. The share inclusion window is {{spec:share_window}} blocks (decision 0002). See [measured reward economics]({{doc:mining-economics}}). The difficulty rule is going the same way: the audit finding, the measurements and a proposed decision (0004) are written down, and the owner decides.

## 10. Before opening a pull request

```
cargo fmt --all --check
cargo clippy --release --locked --workspace --all-targets -- -D warnings
cargo test --release --locked --workspace
```

On Linux add `--exclude qubiqoin-setup` to the last two. If you changed anything under `website/`, also run the build and its checker. See [building from source]({{doc:dev-build}}).

## Licence of contributions

Contributions are accepted under the project's licence, MIT OR Apache-2.0, at the user's option. See [licensing]({{doc:dev-licence}}).

## Security problems

Not in a pull request and not in a public issue. See [how to report]({{doc:sec-report}}).

## Related

- [Repository layout]({{doc:dev-repo}})
- [Review status]({{doc:sec-review}})
