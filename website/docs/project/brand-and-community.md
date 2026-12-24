# Brand and community

The mark, the design system behind these pages, where to get the brand files, and the only places where the project can really be reached.

## The mark

The QUBIQOIN mark combines an open hexagonal ring with a diagonal tail. Both shapes sit on a 64 by 64 grid. A narrow gap keeps the ring and tail distinct even in a single colour.

## Clear space and sizes

{{include:docs/design.md#Clear space and minimum sizes}}

## Colours and themes

Choose the artwork for your background. On dark surfaces, use the scarlet ring and white tail. On light surfaces, use the crimson ring and ink tail.

{{include:docs/design.md#Colours and contrast}}

## Motion and 3D

The home pages show a Bloch sphere with orbital paths. A separate globe displays the DNA Map, and bars illustrate the halving schedule. These effects share a few rules.

- Content comes first. Nothing waits for an effect.
- With reduced motion requested by the system, nothing moves by itself.
- With effects set to low, no canvas is created at all, and the static picture stays.
- Without WebGL, the static picture stays.
- Nothing shifts when an effect starts.

DNA is what QUBIQOIN Network calls a node.

## Brand files

The brand kit, with the mark, the wordmark, the lockups, the tiles and a guide, is on the [brand page]({{com}}/brand/) of qubiqoin.com. The files are SVG with PNG copies.

For a circular GitHub profile, open `logos/png` and choose `qubiqoin-github-dark-1024.png`. The wide version adds even more space around the mark. The kit includes dark, wide, light and red versions at 512 and 1024 pixels.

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

Use [Talks]({{com}}/talks/) for public discussion and [News]({{com}}/news/) for announcements. Only the reserved @zarazi account has the founder badge. Anyone can post in Talks after registering.

## Impersonation

Coins attract impersonators. Expect accounts with the project's logo that offer support, giveaways, "wallet validation" or early access. They are thieves.

- No maintainer contacts users first.
- No maintainer asks for a recovery phrase, a password or a wallet file. Ever.
- No giveaway, airdrop or presale exists. Every QBQ is mined.
- Downloads come only from the download page of qubiqoin.org, and can be verified. See [verifying a download by hand]({{doc:rel-verify}}).

## Taking part

- **Read and check.** Report any differences between the published specification and the software.
- **Run the tests** and report what fails. See [building from source]({{doc:dev-build}}).
- **Write a second wallet, explorer or implementation.** The vectors exist for that. See [test vectors]({{doc:vectors}}).
- **Run a DNA** to verify transactions and blocks.
- **Report problems** through the channels above. See [how to report]({{doc:sec-report}}).

## What the project asks of a community

To repeat only what is true. Not to promise prices. Not to call the coin safe from every attack. To say "internally reviewed, not independently audited" until that changes. A coin's reputation is made by what its supporters say when nobody checks.

## Related

- [About the project and its founder]({{doc:proj-about}})
- [Honest claims]({{doc:pq-claims}})
