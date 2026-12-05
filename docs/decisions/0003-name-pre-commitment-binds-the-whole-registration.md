# 0003: A name pre-commitment binds the whole registration

Status: accepted for the v1 draft specification, 2026-12-04. Takes effect at
genesis. It resolves finding QBQ-C-1 of the security audit of that date
(`docs/audit/2026-12-04-core-and-crypto.md`).

## Context

A Q-ID name is registered in two steps. A NAME_COMMIT output publishes a
32-byte `commit_hash`; at least `COMMIT_MIN` blocks later a NAME output
reveals the name and a salt, and the registration is valid if it spends a
NAME_COMMIT output whose `commit_hash` matches. The draft defined

    commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, owner)

and said in so many words that the target, the address the name resolves to,
was not bound and was chosen at registration.

The audit showed what that allows. The 32 bytes are public as soon as the
commitment is broadcast, and nothing ties a NAME_COMMIT output to whoever
computed the hash. Anyone can write the same bytes into an output of their
own without knowing what they commit to. When the registrant reveals name
and salt, the holder of such a copy registers the name first, with the
registrant as owner (the hash demands it) and a target of its own. The
registrant's transaction is then invalid, the registrant owns the name, and
payments to the name go to the copier until the registrant notices and
sends an UPDATE. The attacker needs no hashrate and pays one name fee. The
auditor's tests show it on real blocks with real signatures and in the
Python reference implementation: the defect was in the rule, not in one
implementation.

## Decision

    commit_hash = HP("Qubiqoin/qid/commit/v1", name, salt, owner, target, committer)

- `owner` and `target` are the `commitment` and the `target` of the NAME
  output that registers the name.
- `committer` is the `commitment` of the NAME_COMMIT output that carries the
  hash: the policy that controls that output.

A registration is valid if it spends a NAME_COMMIT output `C`, of the
required age, with `C.commit_hash` equal to this hash computed from the NAME
output's own fields and `C.commitment`. Specification section 9.3.

The tag stays `Qubiqoin/qid/commit/v1`. No genesis commitment changes.

## Why these five parts

1. **`target`** is the auditor's recommendation and closes the finding: the
   pre-commitment now binds everything the registrant chooses about the
   registration. Whoever completes it can only produce the registration the
   registrant committed to.
2. **`committer`** was the auditor's optional addition. With `owner` and
   `target` bound, a copier can no longer redirect a name, but a copy is
   still usable: the copier could have the registrant's exact registration
   mined at its own expense. That harms nobody directly. It does three
   things nobody asked for: it invalidates the registrant's own transaction
   together with anything else that transaction does; it lets a
   registration that was revealed and then given up be forced through; and
   it lets the revealed parts of an old registration be used again after
   the name has lapsed, or on another network. Each is harmless or close to
   it, and each is a case every wallet would have to recognise and explain
   ("your registration failed, and the name is yours"). Binding `committer`
   removes all of them at once: a copy matches only if it sits under the
   registrant's own commitment, and then only the registrant can spend it.
   The cost is nothing. The value is read from the spent output, so a wallet
   remembers nothing more, and the rule stays one hash per NAME_COMMIT
   input.
3. The rule that results is short to state and to check: *a pre-commitment
   can be used only by the policy that made it, and only for the
   registration it names.*

What was examined and how it comes out is written into section 9.3 of the
specification: copying, front-running, fees and timing, reorganizations,
re-registration after expiry, other networks. The one thing no
commit-and-reveal scheme prevents is unchanged: a majority of the hashrate
that keeps a revealed registration out of blocks for `COMMIT_MIN` blocks can
register the name itself.

## Why the tag and the genesis stay

- A version in a tag separates rules that exist side by side: on a launched
  network, or in stored data that must stay verifiable. Neither exists. No
  mainnet genesis is frozen, and the draft is the only version 1 there will
  be.
- Old and new hashes cannot be confused under the one tag. `HP` prefixes
  every part with its length, so the hashed bytes parse in one way only, and
  a hash over three parts is never a hash over five. A commitment made with
  the old formula simply registers nothing (tested in both implementations).
- The genesis commitment of section 13 covers numeric parameters and the
  algorithm names. No number changed, and `QID-v1` names the Q-ID rules of
  this specification, which are still being written. This decision
  therefore left the devnet genesis what it was:
  `fabd4908f16cc2b3d5c8003eab493f0db74f630f09eadb3539448a9a01609a37`.
  (Decision 0004 later changed the difficulty rule, which the genesis
  commits to; the devnet genesis is now
  `3f34fdb367b81939eaf93d81cfa5ca9c186974ba1f605e09bc24863f85f4d29d`.)

## Consequences

- A wallet must know the target when it commits, must store it with the
  salt, and must register with exactly that target. A request to register
  with another target is refused before anything is signed; changing the
  target after the registration is an UPDATE, which costs an ordinary fee.
- A pre-commitment made with software from before this change cannot be
  registered. On the development networks that have existed so far: commit
  again. A devnet data directory that holds a registration made under the
  old rule does not validate under the new one and must be recreated.
- The reference implementations: `qubiqoin_core::names::registration_commit_hash`
  and `qbqref.names.commit_hash` take the five parts. The Rust core kept a
  three-argument `commit_hash` for one transition (one commitment as owner,
  target and committer) so that crates not yet moved still compiled; it was
  removed once they had moved.
- The vector files `ref-names.json`, `ref-hashes.json`, `ref-tx.json`,
  `ref-filter.json` and `ref-merkle.json` were regenerated. The name
  scenario gained the cases of a copied commitment and of another target.

## What this does not claim

It does not claim that names are safe from a majority of the hashrate, from
look-alike names (specification section 9.1), or from a wallet that shows a
name without the address it resolves to. It claims that a third party who
only observes the chain and the mempool can no longer influence somebody
else's registration.
