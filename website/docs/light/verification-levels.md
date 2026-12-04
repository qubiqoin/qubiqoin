# Verification levels compared

"Verified" means different things for different kinds of DNA, and a wallet should say which it means. This page puts the levels side by side. DNA is what QUBIQOIN Network calls a node.

## The levels of the light-client protocol

{{include:docs/spec/light-client.md#9. Verification levels}}

## Kinds of DNA side by side

| | Full DNA | Pruned DNA | Light DNA |
|---|---|---|---|
| Proof of work of every header | Yes | Yes | Yes |
| Difficulty and timestamps | Yes | Yes | Yes |
| Every transaction's signatures | Yes | Yes | No. Only those it chooses to check |
| No double spend anywhere | Yes | Yes | No |
| Supply invariant after every block | Yes | Yes | No |
| Name records | Yes | Yes | By proof against verified headers |
| Keeps old blocks | Yes | Recent ones | No |
| Trusts | Nothing but the rules | Nothing but the rules | That the most-work chain follows the rules |

Archive is a Full DNA with extra indexes. It verifies the same things.

## What each level is good for

- **Headers only.** Knowing the tip and the total work. Enough to see whether the network is alive, not enough to accept a payment.
- **Headers and an inclusion proof.** Knowing that a transaction is in a block of the most-work chain. This is what a light wallet shows as "confirmed".
- **Inclusion proof and the transaction's own signatures.** Additionally knowing that the transaction was authorized by the keys it claims.
- **Full validation.** Knowing that the whole chain follows every rule.

## What "confirmed" should mean in a wallet

A light wallet should not show the same word for different things. The specification requires that the level is stated, so that:

- a payment proved only by one source is not presented like one proved against several;
- a balance learned from a server without proofs is marked as unverified;
- a tip reached through a sampled proof is not presented as a fully checked header chain.

## Sampled proofs of a tip

Checking every header from genesis is the strong way. A faster way to learn about a tip is a sampled proof over the header MMR. The specification is explicit about how far that goes:

{{include:docs/spec/light-client.md#5.3 Why this is not enough for headers}}

## How many confirmations

Depth protects against a reorganization. It does not turn a light verification into a full one. An attacker who can out-mine the network for six blocks deceives a Full DNA and a Light DNA alike. An attacker who mines blocks containing invalid transactions deceives only a Light DNA, and loses the reward of every such block.

Guidance on depth is on [amounts and confirmations]({{doc:int-amounts}}).

## Honest summary

- A Full DNA is the only way to verify everything. It needs disk space and time to synchronise.
- A Light DNA is much weaker than a Full DNA and much stronger than asking a website for your balance.
- The level a wallet is running at is something the user should be able to see at any time.

## Not finished

Parts of the light-client protocol are not specified or not implemented yet. They are listed at the end of [what a Light DNA verifies]({{doc:light}}) and in the [protocol itself]({{doc:spec-light}}).

## Related

- [Compact block filters]({{doc:light-filters}})
- [DNA (full node) types]({{doc:dna}})
