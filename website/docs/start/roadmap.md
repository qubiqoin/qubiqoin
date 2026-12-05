# Roadmap

This is not a calendar. The project publishes no dates, because a date would be a guess. It is a list of what stands between today and a launch, and of what each specification itself says is missing. Every list below the first section is taken word for word from the document named above it.

## Before a launch can happen

1. **Finish the applications.** The DNA software, the miner, the wallet daemon and the command-line wallet run together on development networks on one machine. The desktop wallet, the Linux packages and a public test network are not finished.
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

## Planned, with no promise of when

- **macOS and iOS wallets.** Coming soon is all that can be said. Windows and Linux come first; Hive OS is supported for mining rigs.
- **Tor support** for DNA, as an option. Specified as planned, not built.
- **Release key rotation.** Designed, not implemented. See [key rotation]({{doc:rel-rotation}}).

## What is not on the roadmap

Private transactions, tokens, NFTs and a smart-contract platform are not planned. See [what QUBIQOIN is not]({{doc:not}}).
