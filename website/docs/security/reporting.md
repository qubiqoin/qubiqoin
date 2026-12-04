# How to report, and never share your phrase

Two things on this page. How to tell the project about a security problem without telling attackers first. And the one rule that protects users from most theft: nobody legitimate ever asks for a recovery phrase.

## Report privately

Use a private security advisory on GitHub:

[https://github.com/qubiqoin/qubiqoin/security/advisories/new]({{repo}}/security/advisories/new)

It is visible only to you and the maintainers until it is published. Do not open a public issue for a vulnerability, and do not post it in a chat or on social media first.

## What to include

- **What is affected:** the component, the version or commit.
- **What an attacker can do:** in one sentence, then in detail.
- **How to reproduce it:** steps, a test case or a proof of concept. A failing test is the best report.
- **What you think the cause is**, if you know.
- **Whether anyone else knows.**

You do not need to be certain. A suspicion with a reason is worth reporting.

## What counts as critical

Report these at once, even with incomplete information:

- A way to spend an output without both valid signatures.
- A way to create coins outside the schedule, or to break the supply invariant.
- A block or transaction that makes DNA disagree about the chain. DNA is what QUBIQOIN Network calls a node.
- A message that crashes a DNA, or makes it use unbounded memory or processor time.
- A way to make the updater accept a file that was not signed, or to make it go back to an older release.
- A way to get a key or a recovery phrase out of the wallet.
- A way to take a name from its owner.

## What is already known

Before reporting, check that it is not on these lists. If it is, more evidence is still welcome.

- [Measured reward economics]({{doc:mining-economics}}): what timing the release of shares earns.
- [Known findings inherited from the reference]({{doc:sec-findings}}).
- [What PQ-DUAL does not protect]({{doc:pq-limits}}).
- [What peers can still see]({{doc:dna-privacy}}): the unauthenticated transport.

## What to expect

The project is small and pre-launch. It makes no promise of a response time and offers no bug bounty today. Reports are read by the maintainers, and a confirmed problem is recorded in the open once it is fixed or once users need to know.

## Ordinary bugs

A mistake in the documentation, a crash without security impact, a wrong number on a page: open a public issue.

[https://github.com/qubiqoin/qubiqoin/issues]({{repo}}/issues)

## Never share your recovery phrase

**No maintainer, no support person and no website of this project will ever ask for your recovery phrase, your wallet password or your wallet file.** There is no situation in which the project needs them. It cannot restore a wallet for you, so it has no use for them.

Anyone who asks is a thief. That includes:

- a "support agent" who contacts you first;
- a site that asks you to "validate", "synchronise" or "migrate" your wallet by typing the phrase;
- a form that promises an airdrop, a refund or early access;
- a "wallet update" that arrives by message;
- someone who sounds like a maintainer and is in a hurry.

## What the phrase is

It is the wallet. Whoever has the words has the coins, immediately and irreversibly. There is no "forgot my phrase" and no "undo".

- Write it on paper. Keep the paper where fire, water and visitors do not reach.
- Do not photograph it. Do not put it in a cloud note, an e-mail or a password manager that syncs.
- Do not type it anywhere except into the wallet itself when restoring.
- The miner never needs it. A "miner" that asks for a key or a phrase is not the project's miner.

## If you think your phrase was seen

Act before you investigate. Create a new wallet with a new phrase on a device you trust, and move everything to it. Then find out what happened. Coins that have been moved by someone else cannot be recovered by anyone.

## The only official channels

The repository, its issues and its security advisories. See [brand and community]({{doc:proj-brand}}). An account anywhere else that claims to speak for the project should be assumed to be an impersonator.

## Related

- [Verifying a download by hand]({{doc:rel-verify}})
- [Threat model]({{doc:sec-threat}})
