# Addresses and Bech32m

A QUBIQOIN address is the 32-byte commitment of a policy, written in Bech32m with a prefix that names the network. One format covers every kind of spending condition: an ordinary wallet address and a multisig contract look the same.

## Three prefixes

{{network_table}}

An address that starts with `qbq1` is a mainnet address. Software must refuse an address whose prefix does not match the network it is running on, instead of converting it.

## What is inside

The payload is the commitment, `H("Qubiqoin/policy/v1", Policy)`. The exact rule, from the specification:

{{include:docs/spec/consensus-v1.md#7. Addresses}}

## Why Bech32m

- **A checksum that catches typing mistakes.** A mistyped address is rejected, not paid.
- **Lower-case letters and digits only**, without the characters that are easily confused. It can be read aloud and typed on a phone.
- **A visible network prefix**, so that a testnet address is never mistaken for money.
- **A format wallets and exchanges already handle**, because Bitcoin uses it for its newest address types. Only the prefix and the payload differ.

## Length

A commitment is 32 bytes, so every address has the same length for its network. There are no short addresses. A string that is shorter, or that has a valid checksum for another prefix, is not an address.

## One address, one policy

Because the address is the hash of the whole policy, it commits to everything: every branch, every key id, every lock. Two contracts with the same participants and different time locks have different addresses. Nobody can swap one condition for another under the same address.

It also means an address alone does not tell you what kind of policy is behind it. A sender cannot see whether they pay a single owner or a 3-of-5 multisig, and does not need to.

## What to check before sending

1. The prefix is the one of the network you mean.
2. The address was copied whole. Compare the first and the last characters with the source.
3. If the address was resolved from a Q-ID name, the wallet shows the address it resolved to. Read it. See [sending to a name safely]({{doc:qid-send}}).

A payment to a valid address of a policy nobody can satisfy cannot be recovered. No DNA and no maintainer can reverse it. DNA is what QUBIQOIN Network calls a node.

## Address reuse

An address can receive any number of payments. Reusing it has two costs:

- **Privacy.** Every payment to it, and its balance, are linked for everyone to see.
- **Exposure of keys.** The first spend from an address publishes the key bundles of its signers. Later payments to the same address are guarded by keys that are already public. Both signature algorithms would still have to be broken, but the extra protection of the hash is gone.

A wallet derives a fresh address for each payment from the same recovery phrase, at no cost.

## Validation in software

The reference implementation and the independent implementation agree on a file of address test vectors, with valid and invalid cases. An integrator should run its own decoder against it. See [test vectors]({{doc:vectors}}).

## Related

- [Address commitments and 32-byte hashes]({{doc:pq-commitments}})
- [Specification: addresses]({{doc:spec-addresses}})
