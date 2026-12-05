# Domain tag registry

Every hash and every signature in QUBIQOIN is made under a tag: a text that names what the value is for. A tag separates one use from every other, so that a value computed for one purpose can never be accepted for another.

## Why tags

Without separation, a hash is just a hash. An attacker could look for bytes that are a valid transaction under one reading and a valid policy under another, or take a signature made for one protocol and present it to a different one that uses the same key.

With a tag, the function itself differs per use. `H("Qubiqoin/txid/v1", x)` and `H("Qubiqoin/policy/v1", x)` are unrelated values for the same `x`.

## The two functions

{{include:docs/spec/consensus-v1.md#1.1 Hash functions}}

## Consensus tags

Collected from the consensus specification when this site was built. Each tag appears in exactly one rule.

{{tags_consensus}}

## Signature contexts

The two signature algorithms take a context string, which FIPS 204 and FIPS 205 both provide. QUBIQOIN uses a different context for each component and each purpose:

| Purpose | Contexts |
|---|---|
| Spending: PQ-DUAL-v1 | One for ML-DSA-87 and one for SLH-DSA-SHAKE-256s, both containing `pqdual-v1` |
| Release manifests | Their own pair, so that a release signature can never be a spend |
| Node records | Their own pair, so that a DNA's identity key can never sign a spend or a release |
| Signed messages of a wallet | Their own, so that a signed text can never be a spend |

DNA is what QUBIQOIN Network calls a node.

## Tags of the peer-to-peer layer

{{include:docs/spec/p2p.md#8. Domain tags of this layer}}

## Tags of the wallet

{{include:docs/spec/wallet-keys.md#8. Domain tags of the wallet}}

## Tags of releases

The release key, its fingerprint and its signature contexts:

{{include:docs/spec/releases-and-upgrades.md#2. Keys, fingerprints, signatures and domain separation}}

## Other tags

- **Descriptors:** `Qubiqoin/descriptor/v1/checksum` for the checksum of a contract descriptor, and `Qubiqoin/recovery/v1/key` for the key of a recovery bundle. See [descriptors and recovery bundle]({{doc:spec-descriptors}}).
- **KryptoHash:** `KryptoHash/v1/epoch-seed`. The proof of work keeps the upstream project's tags, because the function is unchanged.

## What the registry shows

- Every tag is plain ASCII text and is used for exactly one purpose.
- Tags of values that a later scheme could redefine carry a version, such as `v1`.
- The consensus list above is generated from the specification, so a tag that is added there appears here with the next build of this site.

## What a version in a tag means

`v1` is part of the bytes that are hashed. A later scheme with other rules uses `v2` and produces unrelated values, so nothing made under one version can be mistaken for the other. This is how a signature made under PQ-DUAL-v1 stays bound to version 1. See [algorithm migration and upgrades]({{doc:pq-migration}}).

## Related

- [Specification: conventions]({{doc:spec-conventions}})
- [What is signed, step by step]({{doc:pq-signed}})
