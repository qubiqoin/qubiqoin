# What the release key can and cannot do

QUBIQOIN has no admin key in consensus. Nobody can create coins, freeze an address or change a rule with a key. But there is one privileged key in the project, outside consensus: the key that signs software releases. This page describes it without softening.

## The specification's own words

{{include:docs/spec/releases-and-upgrades.md#1. The two keys: what each can and cannot do}}

## Read that again

**Whoever holds the release key can run a program on every machine whose wallet updates automatically.** That includes a program that copies wallet files or asks for a password. This is true of every piece of software with an automatic updater, and most projects do not say it. It is the largest trust a user of the reference wallet places in the project.

## What limits it

- **It is outside consensus.** The key has no role in deciding which blocks are valid. A malicious release could make wallets that install it follow other rules; it could not make anyone else's DNA accept those blocks. DNA is what QUBIQOIN Network calls a node.
- **It cannot reach a wallet that does not ask.** A wallet set to notify only installs nothing by itself.
- **It cannot reach software built from source**, or any other implementation.
- **It cannot go backwards.** Sequence numbers only rise, so an old release cannot be forced on a wallet that has seen a newer one.
- **Everything it signs is public.** A signed manifest names exact files by checksum. A malicious release would be a public, permanent, attributable object that anyone could examine.

## Your choices as a user

| Setting | What happens | Trust placed in the key holder |
|---|---|---|
| Automatic updates, the default | Verified releases are installed without asking | Full: code runs on your machine when they sign it |
| Notify only | The wallet tells you about a release and installs nothing | You decide each time, and can wait for others to examine it |
| Build from source | You compile what you have read, or what others have reviewed | None in the key. Trust moves to the source and your toolchain |

For large holdings, notify only and a delay before installing is a reasonable habit. So is keeping most coins in a wallet that is rarely online.

## Who holds it

The release key is one PQ-DUAL key bundle, the same two algorithms as a spend, held by the project owner. {{#prelaunch}}**The production key does not exist yet.** No build contains one, so no update can be accepted by anything today. A fingerprint can be published only once the key exists; until then any "release key fingerprint" you are shown is not the project's.{{/prelaunch}}

How the operator generates, backs up and uses the key is written down as a procedure in the repository, `docs/operations/release-signing.md`. Its first section is a list of rules that do not bend:

{{include:docs/operations/release-signing.md#0. Rules that do not bend}}

## What it is not

- **Not a consensus key.** It cannot create coins, move coins or pick a chain.
- **Not a master key to wallets.** It cannot decrypt a wallet file or derive anyone's keys.
- **Not a server.** Taking the project's servers offline does not disable any wallet; it only stops updates from that source.
- **Not shared with the websites.** These sites hold no key. The download page is built from a manifest that was signed elsewhere.

## If it is lost or stolen

Nothing technical recovers a lost or stolen release key. Rotation, which introduces a new key signed by the current one, is designed and not implemented, and it protects only a key that is still under control. See [key rotation]({{doc:rel-rotation}}).

## Why have it at all

Without signed updates, users would install files from wherever a search engine sends them, and fixes for security problems would reach few. A signed updater is the lesser risk. The honest position is to say exactly what the risk is.

## Related

- [How updates are verified]({{doc:rel}})
- [Threat model]({{doc:sec-threat}})
