# Roadmap

This is not a calendar. The project publishes no dates, because a date would be a guess. It is a list of what stands between today and a launch, and of what each specification itself says is missing. Every list below the first section is taken word for word from the document named above it.

## Before a launch can happen

1. **Finish the applications.** The DNA software, the miner, the desktop wallet, the wallet daemon, the command-line wallet and the Linux packages run together on development networks. A public test network has not been run.
2. **Run what has not been run.** Mainnet-size proof-of-work parameters through full validation, networking beyond loopback, real power-loss behaviour of the store.
3. **Freeze the specification and build genesis.** The numbers marked "frozen at genesis" become immutable at that moment, not before.
4. **Create the production release key** and publish its fingerprint, then the first signed release.
5. **Seek independent review.** None has happened. The project will say "internally reviewed, not independently audited" until one has.

One item that stood first on this list is done: the reward rule was decided on 2026-12-04. The share inclusion window is 4 blocks (decision 0002). See [measured reward economics]({{doc:mining-economics}}).

DNA is what QUBIQOIN Network calls a node.

## Implemented and tested

The [project status]({{doc:status}}) page lists each part with the check that was run.

## Not implemented yet: releases and updates

{{include:docs/spec/releases-and-upgrades.md#16. Not implemented, and known limits}}

## Not specified or not implemented yet: light clients

{{include:docs/spec/light-client.md#14. Not specified or not implemented yet}}

## Known limits: peer-to-peer layer

{{include:docs/spec/p2p.md#9. Known limits}}

## Not done: miner

{{include:docs/mining/README.md#Not done}}

## Not available yet: integration

{{include:docs/integration/exchanges.md#10. What is not available yet}}

## Capacity and instant payments

A block holds about 112 ordinary payments today, 161,280 a day, because
99.7 % of a payment (37,120 of 37,244 bytes) is its two post-quantum
signatures. One transaction can pay thousands of recipients at 41 bytes
each. The plan keeps both signatures on every input and keeps a DNA small
enough for an ordinary computer, in this order:

1. **DNA software only, after the launch.** A DNA that checks every
   signature and then keeps the history without them: about 7 GB a year
   with every 4 MiB block full, 29 GB with 16 MiB blocks, instead of 2.2 TB
   and 8.8 TB. Compact block relay. The light client as the ordinary
   wallet's choice; pruned DNAs for miners; a few archive DNAs keep
   everything.
2. **Larger blocks, when they are needed.** Up to 16 MiB (about 648,000
   payments a day) at a height announced in a signed release, only after
   step 1, and one signature for several coins of the same address.
3. **Payment channels for instant payments.** The pieces are in consensus
   already: multi-key policies, hash locks, absolute and relative time
   locks, and a transaction id that does not cover the signatures. A payment
   inside a channel takes a few seconds, because making a post-quantum
   signature takes about 1.7 s. A routed network follows the direct
   channels.
4. **Research.** One hash-based proof for all signatures of a block, and
   state proofs for a fast first synchronization.

Each step is labelled planned until it is released. The numbers and the
design are in `docs/research/scaling.md` in the repository.

## Planned, with no promise of when

- **macOS and iOS wallets.** Coming soon is all that can be said. Windows and Linux come first; Hive OS is supported for mining rigs.
- **Tor support** for DNA, as an option. Specified as planned, not built.
- **Release key rotation.** Designed, not implemented. See [key rotation]({{doc:rel-rotation}}).

## What is not on the roadmap

Private transactions, tokens, NFTs and a smart-contract platform are not planned. See [what QUBIQOIN is not]({{doc:not}}).
