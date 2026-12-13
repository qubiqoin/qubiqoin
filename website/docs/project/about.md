# About the project and its founder

QUBIQOIN was founded by **Zarazi Sokani**. This page says what that means in a protocol that is built so that nobody, the founder included, holds a key over it.

Zarazi Sokani is a pseudonym, and the person behind it is not public. Nothing in the protocol depends on who that is: the rules are in the specification, the code is open, and every claim on these sites can be checked without trusting the founder.

## What the project is

An open-source project that specifies and builds a mineable post-quantum coin, QBQ, and its network: the consensus rules, the DNA software, a wallet, a miner, and these two websites. DNA is what QUBIQOIN Network calls a node.

The code is licensed under MIT OR Apache-2.0. It is derived from the open-source project Genoryn Krypton. See [derivation]({{doc:proj-derivation}}).

## What the founder does

- Decides what goes into the specification **before** the genesis block is built. Until then every number is a draft.
- Holds the release key, once it exists: the key that signs software releases.
- Maintains the repository, the two domains and the servers behind these sites.
- Records decisions in the open, in `docs/decisions/`, with their reasons and consequences.

## What the founder does not have

| Not there | What it means |
|---|---|
| An admin key in consensus | Nobody can freeze an address, reverse a payment or change a rule with a key |
| A premine | The genesis block creates no coins |
| A founder allocation | The founder holds only coins mined or bought like anyone else |
| A developer tax | No part of any block reward goes to the project |
| A registrar role for names | Q-ID names are first come, first served, by consensus |
| Control over which chain is valid | Every DNA decides that by the rules and the work |

A founder is not an owner. After the genesis block, the rules belong to whoever runs the software that enforces them.

## The one privileged key

There is one, and it is outside consensus: the release key. Its holder can ship code to every wallet that updates automatically. That is a large trust, and it is described without softening on [what the release key can and cannot do]({{doc:rel-key}}). {{#prelaunch}}The production key does not exist yet.{{/prelaunch}}

A user who does not want to extend that trust can set the wallet to notify only, or build from source.

## What a founder can still influence after launch

- **Releases.** Most people will run the reference software, and most of them with automatic updates. That is real influence, even without any power in consensus.
- **The websites and the documentation.** What people read first.
- **The direction of development.** Who works on what.

None of this is a rule of the protocol, and all of it can be replaced by anyone: the code can be forked, the specification can be implemented by others, and a DNA can be run without anything the project hosts. See [bootstrap without the founder's servers]({{doc:dna-bootstrap}}).

## How decisions are recorded

- **Design decisions** are records in `docs/decisions/`: context, decision, reasons, consequences, and what the decision is not.
- **Findings** are published before they are fixed, with a status. The reward rule is the example so far: measured, disclosed, and then decided. The share inclusion window is {{spec:share_window}} blocks instead of the upstream {{spec:share_window_upstream}}, recorded as decision 0002 in the repository. See [measured reward economics]({{doc:mining-economics}}).
- **Progress** is recorded with the evidence for each line, and nothing is called done because it compiles.

## What the project is not

- **Not a company selling a product.** There is no token sale, no investment offer and no promise of a return.
- **Not audited.** Internally reviewed, not independently audited.
- **Network status.** {{#prelaunch}}The network does not exist yet, and no QBQ exists.{{/prelaunch}}{{#launched}}See the network page of qubiqoin.com for its state.{{/launched}}
- **Not partnered with anyone.** No exchange, company or institution is a partner of the project. If that changes, it will be stated here with evidence.

## Funding

The protocol funds nothing: there is no treasury and no tax on blocks. Development is paid for by the people doing it. That is a consequence of the fair launch, and it is a real limit on what a small project can do and how fast.

## Contact

The project has no support desk and no private chat. Use [Talks]({{com}}/talks/) for public discussion and the repository’s security advisories for private reports. See [brand and community]({{doc:proj-brand}}).

**No maintainer will ever ask for your recovery phrase, your password or your wallet file.** See [how to report, and never share your phrase]({{doc:sec-report}}).

## Related

- [What QUBIQOIN is not]({{doc:not}})
- [Fair launch and the flow of fees]({{doc:money-fair}})
