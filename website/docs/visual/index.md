# QBQ in pictures

Start with a task. Each picture uses a worked example, and the controls on the charts let you change one number at a time. The amounts and network snapshots here are examples. Check your own wallet for a live result.

{{visual:index}}

## Install or move a wallet

- [Update an installed wallet]({{doc:visual-updates}}) explains which files are checked, when the wallet restarts and which editions require a manual update.
- [What a wallet backup restores]({{doc:visual-backup}}) separates access to coins from local labels, credentials and swap evidence.

## Follow a payment

1. [Receive QBQ]({{doc:visual-receive}}) and check that the right wallet sees it.
2. [Review a payment]({{doc:visual-send}}) and account for the change and fee.
3. [Create a Q-ID card]({{doc:visual-qid}}) and check a name again before paying.
4. [Read confirmations]({{doc:visual-confirmations}}) across competing branches of the chain.
5. [Use the console]({{doc:visual-console}}) to investigate a payment you cannot find.

## Connect a second screen

- [Chrome]({{doc:visual-chrome}}) can create an encrypted QBQ wallet, sign a payment or display a read-only desktop session.
- [Talks]({{doc:visual-talks}}) is a single public conversation on the website. Sign in with a separate Talks account to reply or react.
- [Data sharing]({{doc:visual-privacy}}) compares what a public API, a peer and a local wallet can see.

## Explore the network

- [Read the map]({{doc:visual-map}}) to understand which nodes a single observer sees.
- [Top miners]({{com}}/explorer/#/miners) compares the blocks found by each payout address over a recent window.
- [Compare signature sizes]({{doc:visual-signatures}}) and measure the space used by multiple authorizations.
- [Explore the supply curve]({{doc:visual-issuance}}) through the last nonzero subsidy.
- [Track a mining credit]({{doc:visual-mining}}) from its first block through payout and maturity.

## Inspect a Mainnet quote

The [QBQ/BTC book]({{com}}/exchange/) displays owner-controlled time locks checked by the relay. [Chrome]({{doc:visual-chrome}}) and the web let you inspect quotes. **Quick Swap** searches for an exact whole quote. Reservations move no coins. Mainnet swap execution remains unavailable.

In Windows, **Review lock** calculates the cost of funding a new deposit from the selected balance. One password approval with **Lock** authorizes a real deposit. The wallet verifies an encrypted return backup before submission. Only the original owner can spend it after maturity, even when a quote fails to list. Read the [Windows handbook]({{doc:wallet-handbook}}) before funding and [keep a separate return backup]({{doc:visual-backup}}).

## Try a two-chain contract with test coins

Exchanger contract tests use QBQ Devnet and Bitcoin regtest. Keep both environments separate from any real funds. The deadlines below can lead to a loss if a participant misses a claim.

1. [Connect Bitcoin Core]({{doc:visual-bitcoin}}).
2. [Inspect and fund both deposits]({{doc:visual-swap-funding}}).
3. [Follow the two claims]({{doc:visual-swap-claims}}).
4. [Check a cancellation or refund]({{doc:visual-swap-refunds}}).
5. [Recover a missing ticket]({{doc:visual-swap-recovery}}).
6. [Calculate a reference price]({{doc:visual-swap-price}}) from verified settlements and funded quotes.
