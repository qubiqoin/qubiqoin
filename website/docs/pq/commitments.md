# Address commitments and 32-byte hashes

An address in QUBIQOIN does not contain a public key. It contains a 32-byte hash of the policy that guards the coins. This page explains why, and what a 32-byte hash is worth against a quantum attacker.

## What an address commits to

An output stores a **commitment**: the tagged SHA3-256 hash of the canonical bytes of a policy. An address is that commitment in Bech32m, with a prefix for the network. The policy itself, with the key ids of everyone who may spend, appears on the chain only when the output is spent.

The rule, word for word from the specification:

{{include:docs/spec/consensus-v1.md#7. Addresses}}

## Why hide the keys behind a hash

**Size.** A key bundle is {{spec:key_bundle_bytes}} bytes. An output with a commitment is 41 bytes. Outputs live in every DNA's working set until they are spent, so this difference is paid by everyone. DNA is what QUBIQOIN Network calls a node.

**A second line of defence.** As long as an output has never been spent from, its public keys have never been published. An attacker who could break both signature algorithms would still have to find the keys behind a hash first. This protection ends the moment the first spend from an address reveals its key bundle, which is one more reason not to reuse addresses.

## What 256 bits are worth

| Attack on SHA3-256 | Classical cost | With a quantum computer |
|---|---|---|
| Find an input for a given hash (preimage) | about 2^256 | about 2^128 with Grover's algorithm |
| Find any two inputs with the same hash (collision) | about 2^128 | lower in theory; the known quantum collision algorithms need impractical amounts of memory |

**Preimage resistance** is what protects a commitment: to steal an output through its address, an attacker needs a policy of their own that hashes to the same 32 bytes. That is a second-preimage search, and 2^128 quantum operations is far out of reach.

**Collision resistance** matters where an attacker can choose both inputs, for example to prepare two policies with one address and show a victim the harmless one. The design reduces what a collision can do: every hash is domain-separated by a tag, policies have exactly one canonical encoding, and a wallet refuses to pay into a contract it holds no descriptor for.

## Why not longer hashes

Hashes of 48 or 64 bytes would raise the collision margin and would make every output, every input reference and every Merkle node larger. The project chose 32 bytes and states the trade-off rather than claiming that a 256-bit hash has a 256-bit margin against every attacker.

## Where else 32-byte hashes appear

- Transaction and block identifiers.
- The Merkle root of a block's transactions and the header's commitments.
- The key_id, which is the hash of a complete key bundle.
- Name pre-commitments in Q-ID.
- The hash lock of a hash time-locked contract, which is SHA-256 so that it can be shared with Bitcoin in a swap.

Every use has its own tag. The full list is the [domain tag registry]({{doc:tags}}).
