# Brand and community

The mark, the design system behind these pages, where to get the brand files, and the only places where the project can really be reached.

## The mark

The QUBIQOIN mark is a letter Q built from two shapes on a 64-unit grid: a rounded-square ring and a diagonal tail that leaves it at the lower right. It is original work for this project; nothing of the upstream project's logo is used.

{{include:docs/design.md#Construction}}

## Clear space and sizes

{{include:docs/design.md#Clear space and minimum sizes}}

## Colours and themes

The palette is blue, white and black. Light is the default theme and dark is offered on every page; both are built from the same named tokens, so a component never carries a colour of its own.

{{include:docs/design.md#Principles}}

Every pairing of text and background in the token set is checked against the contrast thresholds by a script: 182 pairings, no failures.

## Motion and 3D

These sites use a small amount of 3D: a coin in the hero of both landing pages, a globe for the DNA Map and bars for the halving schedule. The rules are the same for all of them:

- Content comes first. Nothing waits for an effect.
- With reduced motion requested by the system, nothing moves by itself.
- With effects set to low, no canvas is created at all, and the static picture stays.
- Without WebGL, the static picture stays.
- Nothing shifts when an effect starts.

DNA is what QUBIQOIN Network calls a node.

## Brand files

The brand kit, with the mark, the wordmark, the lockups, the tiles and a guide, is on the [brand page]({{com}}/brand/) of qubiqoin.com. The files are SVG with PNG copies.

## Using the brand

You may use the mark and the name to refer to QUBIQOIN accurately: in an article, a list of supported coins, an explorer, a wallet that supports QBQ.

Please do not:

- use them in a way that suggests the project endorses you, your product or your offer;
- put them on a modified wallet, a fork or another network;
- change the mark's shape, proportions or colours beyond the versions in the kit;
- use them next to claims the project does not make: about price, returns, listings, audits or partnerships.

The software licences do not cover the name and the logo. See [licensing]({{doc:dev-licence}}).

## The only official channels

| Channel | For |
|---|---|
| [The repository]({{repo}}) | Source code, specifications, releases |
| [Issues]({{repo}}/issues) | Bugs, mistakes in the documentation, questions about the code |
| [Security advisories]({{repo}}/security/advisories/new) | Vulnerabilities, privately |
| qubiqoin.com and qubiqoin.org | These two sites |

That is the complete list today. The project runs no chat server, no forum and no social media account. If it opens one, this list is where it appears first, and an account that is not on this list does not speak for the project.

## Impersonation

Coins attract impersonators. Expect accounts with the project's logo that offer support, giveaways, "wallet validation" or early access. They are thieves.

- No maintainer contacts users first.
- No maintainer asks for a recovery phrase, a password or a wallet file. Ever.
- No giveaway, airdrop or presale exists. Every QBQ is mined.
- Downloads come only from the download page of qubiqoin.org, and can be verified. See [verifying a download by hand]({{doc:rel-verify}}).

## Taking part

- **Read and check.** The specification is public, and a mistake found before launch is worth more than one found after.
- **Run the tests** and report what fails. See [building from source]({{doc:dev-build}}).
- **Write a second wallet, explorer or implementation.** The vectors exist for that. See [test vectors]({{doc:vectors}}).
- **Run a DNA** once the software is released.
- **Report problems** through the channels above. See [how to report]({{doc:sec-report}}).

## What the project asks of a community

To repeat only what is true. Not to promise prices. Not to call the coin safe from every attack. To say "internally reviewed, not independently audited" until that changes. A coin's reputation is made by what its supporters say when nobody checks.

## Related

- [About the project and its founder]({{doc:proj-about}})
- [Honest claims]({{doc:pq-claims}})
