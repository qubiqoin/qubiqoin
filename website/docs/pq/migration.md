# Algorithm migration and upgrades

No signature algorithm should be assumed to last forever. This page describes what QUBIQOIN can do if one of its two algorithms weakens, what the specification fixes about upgrades today, and what is not designed yet.

## What the specification fixes

{{include:docs/spec/consensus-v1.md#12. Upgrades}}

## The parts that carry a version

- **The key bundle** starts with a version byte. Version 1 means: one ML-DSA-87 key and one SLH-DSA-SHAKE-256s key. A later version can define another pair of algorithms without ambiguity about how to read the bytes.
- **The scheme name is in the signed message.** The domain tags and the two context strings contain `pqdual-v1`. A signature made under version 1 cannot be reinterpreted as a signature under a later scheme.
- **The policy language** is typed and versioned in the same way. See [policies]({{doc:contracts}}).

## What a migration would look like

If one algorithm showed signs of weakness, the other would still protect every spend, which is the point of requiring both. That buys time. A migration would then be an ordinary, announced network upgrade:

1. A new key bundle version and scheme are specified, with test vectors and an independent implementation.
2. An upgrade height is chosen and released in software. DNA that do not upgrade stop following the chain at that height.
3. From that height, outputs can be created for the new scheme. Owners move their coins to new addresses in their own time.

DNA is what QUBIQOIN Network calls a node.

## What cannot be promised

- **Nobody can move your coins for you.** There is no key that could re-sign old outputs, and there must not be one. Coins that are never moved stay under the old scheme.
- **A deadline for old outputs is a consensus decision that has not been made.** Whether outputs under a retired scheme should ever stop being spendable is a hard question with losers on both sides. The specification does not answer it today.
- **If both algorithms broke at once**, no migration would be fast enough. The design makes that less likely by choosing two unrelated families. It does not make it impossible.

## Who decides

Consensus rules change only when the people who run DNA choose to run software with the new rules. The project can publish a release. Wallets with automatic updates turned on install it; everyone else decides for themselves, and whoever runs a DNA can always run other software. The release key has no role in deciding which chain is valid. See [what the release key can and cannot do]({{doc:rel-key}}).

## How an upgrade reaches users

The signed release manifest can mark a release as mandatory. A wallet with automatic updates, the default, installs a verified release without asking. A wallet set to notify only installs nothing by itself and shows a persistent notice for a mandatory release. The exact rules are in section 10 of the [releases and upgrades specification]({{doc:spec-releases}}). See [how updates are verified]({{doc:rel}}).

## Related

- [What PQ-DUAL does not protect]({{doc:pq-limits}})
- [Specification: upgrades]({{doc:spec-upgrades}})
