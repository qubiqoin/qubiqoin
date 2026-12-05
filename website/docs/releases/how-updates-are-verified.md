# How updates are verified

An updater is the most dangerous part of any wallet: it downloads a program from the internet and runs it. QUBIQOIN's updater believes nothing a server says until two post-quantum signatures have verified against a key that was compiled into the software it is replacing.

## The idea

A release is described by a **manifest**: a small binary file that names the network, the version, a sequence number, and every file of the release with its length and two checksums. The manifest is signed with the release key, using both ML-DSA-87 and SLH-DSA-SHAKE-256s.

Servers are untrusted. A mirror, a content delivery network or an attacker on the path can serve anything. What they cannot do is produce a manifest that verifies.

## The seven steps

{{include:docs/spec/releases-and-upgrades.md#7. Verification order}}

## Why this order

**Signature before parsing.** Parsers have bugs. An attacker who can make a wallet parse bytes of their choosing can attack the parser. Here, not one byte of a manifest is interpreted until both signatures over the exact bytes have verified. An unsigned manifest never reaches the parser.

**Both components.** The manifest is signed twice, like a spend. Breaking one algorithm is not enough to forge a release.

**Network.** A testnet release cannot be installed on a mainnet wallet.

**Strictly newer.** A wallet never installs a version older than or equal to its own.

**Sequence.** See below.

**Platform.** A manifest with no file for this platform is not an update for it.

## Rollback and freeze

{{include:docs/spec/releases-and-upgrades.md#8. Rollback, withdrawal and the sequence number}}

In short: every manifest has a sequence number that only rises. A wallet remembers the highest one it accepted and refuses anything lower, so an attacker who holds an old, validly signed manifest with a known flaw cannot make a wallet go back to it.

## After the manifest: the file

A verified manifest says what the file must be. The download is then checked against it.

{{include:docs/spec/releases-and-upgrades.md#10. Download}}

The file is accepted only if its length, its SHA-256 and its SHA3-256 all equal the values in the manifest. Two different hash functions mean that a weakness in one does not let a wrong file through.

## Where manifests come from

{{include:docs/spec/releases-and-upgrades.md#6. Sources}}

Every source is asked, whatever the earlier ones answered, so one source cannot hide a newer release that another has.

## The user's choice

{{include:docs/spec/releases-and-upgrades.md#11. Mandatory releases and the user's choice}}

## The trust root

{{include:docs/spec/releases-and-upgrades.md#12. The trust root in a build}}

A build without a release key accepts nothing. Today no production key exists, so no build can be updated by anyone: the updater answers that it has no trust root.

## What this does not protect against

- **The release key itself.** Whoever holds it can ship code to every wallet with automatic updates on. See [what the release key can and cannot do]({{doc:rel-key}}).
- **The first download.** The updater protects updates. The first copy of the wallet has to be verified by hand. See [verifying a download by hand]({{doc:rel-verify}}).
- **A flaw in the released software.** A signature says who published a file, not that the file is free of bugs.

## Status

The updater and the release tool pass their unit tests. Real installation, uninstallation and live downloads have not been run. What is not implemented is listed in the specification:

{{include:docs/spec/releases-and-upgrades.md#16. Not implemented, and known limits}}

## Related

- [The release manifest format]({{doc:rel-manifest}})
- [Releases and upgrades specification]({{doc:spec-releases}})
