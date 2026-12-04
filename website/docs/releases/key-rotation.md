# Key rotation: the design, and a lost or stolen key

A signing key should not live forever. This page describes how the release key is meant to be replaced, says clearly that the mechanism is not built yet, and explains what happens in the two cases rotation cannot help with.

## Status

**Designed. Not implemented.** The byte pattern reserved for a rotation statement is recognised and refused by today's manifest parser. No wallet can rotate its trust root yet.

## The design

{{include:docs/spec/releases-and-upgrades.md#12. Key rotation}}

## In plain words

1. The holder of the current key signs a **rotation statement**: "from this sequence number on, releases are signed by this next key."
2. The statement is signed with both components of the **current** key, like a manifest.
3. A wallet that verifies the statement with its current key adopts the next key as its trust root.
4. Rotations are numbered, one after another. A wallet follows the chain of statements from the key it was built with to the newest one, each link verified by the key before it.

A wallet that has been offline for years can therefore still catch up, as long as it can obtain every statement in between.

## What rotation is for

- **Replacing a healthy key on a schedule**, so that a key that might have leaked without anyone noticing stops being useful.
- **Changing how the key is stored**, for example moving to different hardware.
- **Handing over** to another holder, in the open, with a statement anyone can verify.

## What rotation cannot do

**It cannot recover a lost key.** A rotation statement must be signed by the current key. If every copy of it is gone, nobody can sign one.

**It cannot revoke a stolen key.** Whoever holds the key can sign a rotation too, to a key of their own. There is no way for a wallet to tell the owner's rotation from the thief's: both are validly signed.

## Why there is no emergency path

One might want a second "recovery" key that could override the first in an emergency. That key would itself be a release key: whoever stole it could take over every wallet. It would add a second thing to steal without removing the first.

A threshold of several holders would be a real improvement, and it is not part of the current design. The specification says what exists, and this page does not promise more.

## If the key is lost or stolen

The operator's procedure states it without comfort:

{{include:docs/operations/release-signing.md#8. If the key is lost or stolen}}

## What that means for a user

**If the key is lost:** your wallet keeps working. It stops receiving automatic updates, permanently. A new version has to be installed by hand and verified against a fingerprint published through several independent channels. See [verifying a download by hand]({{doc:rel-verify}}).

**If the key is stolen:** turn automatic updates off, and install nothing until several independent channels agree on what to do. Your coins are not directly at risk from the theft: the release key cannot move coins. The risk is a malicious update, and it reaches only wallets that install it.

**In both cases the chain is unaffected.** Blocks, balances and the rules do not depend on the release key.

## How to be ready

- Know where the project's channels are before you need them: the repository, its issues and its security advisories. See [brand and community]({{doc:proj-brand}}).
- If you hold a significant amount, set the wallet to notify only.
- Keep the recovery phrase on paper. With it, coins can be restored into any correct implementation, whatever happens to a key or a server.

## Rules the operator follows

{{include:docs/operations/release-signing.md#9. Never}}

## Related

- [What the release key can and cannot do]({{doc:rel-key}})
- [Releases and upgrades specification]({{doc:spec-releases}})
