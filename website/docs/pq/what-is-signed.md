# What is signed, step by step

A signature is only as good as the message it covers. In QUBIQOIN both signatures of a participant cover one 32-byte value, called A, that is built in three steps. Each step closes a specific attack.

{{diagram:sighash}}

## Step 1: bind to one network

`DOMAIN` is a tagged hash of the chain id and the hash of the genesis block. It goes into everything that follows, so a signature made on testnet is not valid on mainnet, and a signature made on one chain cannot be replayed on a copy of it with another genesis block.

## Step 2: the signature hash M

The wallet builds a preimage P and hashes it. P contains `DOMAIN`, the sighash flag, the transaction version, hashes of the parts of the transaction the flag commits to, the commitment of the output being spent and the number of the policy branch being used.

Two things here are deliberate:

- **The spent outputs are inside the message.** A signer commits to what it spends, not only to where it sends. A wallet that was lied to about an input produces a signature that is simply invalid.
- **The branch is inside the message.** A signature made for one branch of a policy cannot be used to spend through another branch.

The exact layout, word for word from the specification:

{{include:docs/spec/consensus-v1.md#6.2 Message}}

## Step 3: bind to one key bundle

{{include:docs/spec/consensus-v1.md#6.3 Component message}}

The key_id is the hash of the **complete** key bundle: both public keys together. So neither signature can be lifted out and combined with a different partner key. An attacker who breaks one algorithm cannot keep the honest half of a bundle and attach a key of their own to the other half: that would be a different bundle, with a different key_id, and A would change.

## Step 4: two signatures, two context strings

Each component signs the same A, but under its own context string, which both standards support. The contexts name the scheme version and the algorithm. A signature made by ML-DSA-87 for QUBIQOIN is therefore not valid as a signature for any other protocol that uses the same key, and the two components cannot be confused with each other.

## What is not signed

- **The witness itself.** Signatures cannot sign themselves. The transaction identifier covers the base of the transaction, and a separate identifier covers the witness. See [the witness]({{doc:tx-witness}}).
- **Anything outside the transaction.** A signature says nothing about prices, promises or messages that are not in the transaction's bytes.

## Signed messages are a different thing

A wallet can also sign a text, for example to log in to a site. Such a message uses its own domain tag and can never be a valid spend, by construction. That is specified in [wallet keys]({{doc:spec-wallet-keys}}).

## Related

- [Sighash flags and when to use each]({{doc:tx-sighash}})
- [Specification: signature hash]({{doc:spec-sighash}})
- [Domain tag registry]({{doc:tags}})
