# Key rotation: replacing and revoking the release key

A signing key should not live forever. Releases are signed by a **release key**; a second, offline **root key** signs nothing but key records, which replace or revoke the release key. This page says what that covers and what it does not.

## Status

**Specified and implemented in the release library; never used.** No release has been published, so no key record exists yet. A threshold of several key holders and hardware-held keys are not implemented.

## The design

{{include:docs/spec/releases-and-upgrades.md#13. Key records: replacing and revoking the release key}}

## In plain words

1. The holder of the root key signs a **key record**: either "from this epoch on, manifests are signed by this release key" (replace) or "from this epoch on, no release key is trusted" (revoke).
2. The record is signed with both components of the root key, ML-DSA-87 and SLH-DSA-SHAKE-256s, over exactly its bytes.
3. A wallet that verifies the record with the root key compiled into it follows it from then on. A manifest signed by the root key itself is refused.
4. Records carry an epoch number, and a wallet never goes back to a lower one.

## What it covers

- **A healthy key on a schedule**: replace the release key before a key that might have leaked without anyone noticing is used against anybody.
- **A stolen release key**: revoke or replace it. Every wallet that receives the record stops trusting the stolen key at its next check.
- **A lost release key**: replace it; nothing else is lost.

## What it cannot do

**It cannot help a wallet that never sees the record.** A thief who holds the release key and controls every path of a wallet to the sources can still ship code to that wallet.

**It cannot recover the root key.** If the root key is lost, the release key can never be replaced or revoked for existing installations; updates keep working with the release key. If the root key is stolen, its holder can replace the release key, and only a new version installed by hand, with new keys, ends that.

## If a key is lost or stolen

The operator's procedure, from the key ceremony document:

{{include:docs/operations/key-ceremony.md#10. If a key is lost, or the root key is stolen}}

## What that means for a user

**If the release key is stolen:** your wallet stops trusting it as soon as it receives the owner's key record. Until then, and if you have reason to doubt the sources, turn automatic updates off. Your coins are not directly at risk from the theft: neither key can move coins. The risk is a malicious update, and it reaches only wallets that install it.

**If the root key is stolen:** turn automatic updates off, and install nothing until several independent channels agree on what to do. See [verifying a download by hand]({{doc:rel-verify}}).

**In every case the chain is unaffected.** Blocks, balances and the rules do not depend on either key.

## How to be ready

- Know where the project's channels are before you need them: the repository, its issues and its security advisories. See [brand and community]({{doc:proj-brand}}).
- If you hold a significant amount, set the wallet to notify only.
- Keep the recovery phrase on paper. With it, coins can be restored into any correct implementation, whatever happens to a key or a server.

## Rules the operator follows

{{include:docs/operations/release-signing.md#9. Never}}

## Related

- [What the release key can and cannot do]({{doc:rel-key}})
- [Releases and upgrades specification]({{doc:spec-releases}})
