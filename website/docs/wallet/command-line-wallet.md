# The command-line wallet: qubiqoin-wallet-cli

`qubiqoin-wallet-cli` is a complete QUBIQOIN wallet without a window: it creates and restores wallets, hands out addresses, pays, registers Q-ID names, makes backups, and builds and signs partially signed transactions for contracts and offline signing. It is also the program that creates the wallet file the [wallet daemon]({{doc:walletd}}) serves.

**Status.** No release has been published and the QUBIQOIN Network has not launched. The program refuses to create a mainnet wallet for a chain that has no genesis block. Every command on this page was run on a development network on one machine, with test coins that have no value. The program exists as source code; see [building from source]({{doc:dev-build}}).

The wallet talks to a DNA through its API. DNA is what QUBIQOIN Network calls a node; the program's options and outputs say "node", and this page keeps the word where it quotes them.

## Every command and global option

The output of `qubiqoin-wallet-cli --help`, unchanged:

{{help:qubiqoin-wallet-cli}}

Three things in that text decide how the wallet is used in practice:

- **The password** is asked for on the terminal. A script can pass it in the environment variable `QUBIQOIN_WALLET_PASSWORD`, which the help text itself calls less safe.
- **The recovery phrase** is shown once, by `new`, on a terminal or in a new file only you can read. It is never accepted as an argument or from the environment, and no other command prints it.
- **Amounts** are decimal QBQ with up to eight fractional digits. The wallet refuses an amount with a comma, an exponent or a ninth digit instead of guessing.

## Create a wallet

{{help:qubiqoin-wallet-cli new}}

Recorded, with `--json` and `--phrase-out` because the recording had no terminal:

{{recorded:cli-new}}

The answer names the phrase file and does not contain the phrase. Write the 24 numbered words on paper, check them, and delete the file: whoever has the phrase has the money, and without the phrase and the wallet file the money is gone. In the recording the file was deleted at once and never read; the wallet was a throwaway.

`--birthday` is the first height the wallet scans. A new wallet has nothing before the current height, which is the default.

`restore` rebuilds a wallet from its phrase, typed on the terminal or read from `--phrase-file`:

{{help:qubiqoin-wallet-cli restore}}

## Addresses and balance

{{recorded:cli-address-balance}}

`address` hands out a fresh receiving address each time; `--label` attaches a label to it. `mining-address` prints the address the wallet keeps for mining rewards, the one to give to [the miner]({{doc:mining-run}}).

The balance has separate lines because they mean different things: `available` can be spent now, `immature` is mining rewards that have not reached maturity, `unconfirmed` is not in a block yet, `names` is the small value held by Q-ID records, and `locked_in_contracts` and `watched` belong to contracts imported by descriptor.

## Send

{{help:qubiqoin-wallet-cli send}}

Recorded: a payment of 1.25 QBQ, one input.

{{recorded:cli-send}}

- The wallet prints the complete address, the amount, the fee and the size before it signs, and asks for confirmation. `--yes` answers for a script.
- `size: 37244` is the transaction in bytes. Nearly all of it is the two post-quantum signatures and the public keys of the one input; see [sizes and measured costs]({{doc:pq-costs}}).
- `signed 1 of 1` is the progress line: one authorization per input, about two to three seconds each on one core.
- `warnings` come from the wallet's own check of the payment. `NeverSeenBefore` is an informational note, as its name says: this wallet has not paid that address before.

Right after a payment the wallet's change is not in a block yet, and the wallet does not spend unconfirmed change:

{{recorded:cli-balance-after-send}}

After the next block the change is available again. The history shows both sides:

{{recorded:cli-history}}

`send-many` pays several addresses in one transaction (`address=amount`, repeated), and `bump-fee` replaces an unconfirmed payment of this wallet by one that pays a higher fee.

## A Q-ID name

Registering a name takes two transactions, so that nobody who watches the network can take the name first: a pre-commitment that hides the name, and the registration that reveals it. On mainnet the pre-commitment has to be 6 blocks old; on this development network, 2. The pre-commitment also fixes the address the name will resolve to (by default the owner's own), so the registration must use that same address; point the name elsewhere afterwards with an update. See [commit and reveal]({{doc:qid-commit}}).

{{recorded:cli-name}}

The registration paid the name fee of 1 QBQ on top of the ordinary fee: this name has five characters or more. The last command is a payment to the name from another wallet. The wallet resolves the name against the chain it verified and prints the address it resolved to, so that the payer sees where the coins go. The warning `NameExpiringSoon` is the wallet's own: on this development network a name lasts 60 blocks, so every name is close to its expiry.

`name update` points the name at another address, `name transfer` hands it to the owner of an address, `name renew` extends it by one period, and `name offer` and `name accept` sell it in one transaction. Their options are in each command's own help.

## Coins, backup, and what the node is trusted with

{{recorded:cli-utxos}}

{{recorded:cli-backup}}

A backup is a copy of the encrypted wallet file. It opens with the wallet's password and holds the same keys, so protect it as you protect the wallet.

`info` shows the wallet and, more important, how far the answers of its DNA are verified:

{{recorded:cli-info}}

With one DNA on the same computer the wallet treats it as its own full node. With several, or with one elsewhere, it verifies headers, filters, blocks and payout lists as a light client does and drops a DNA whose data fails the checks. `--light` forces that behaviour for a single local DNA. See [verification levels]({{doc:light-levels}}).

## Contracts, partially signed transactions, signed messages

These commands were not recorded for this page. They are covered by the wallet's own test suite, which drives the real program: 2-of-3 multisignature across three wallet files, an offline signer, a payment made as a PSQT, and signed messages that verify only for their domain and nonce.

- `descriptor key`, `descriptor multi`, `descriptor import`, `descriptor export`, `descriptor list`: contracts by descriptor. A recovery phrase does not restore a contract; its descriptor does. See [contracts]({{doc:contracts}}) and [descriptors and the recovery bundle]({{doc:spec-descriptors}}).
- `psqt create`, `psqt inspect`, `psqt sign`, `psqt combine`, `psqt finalize`, `psqt broadcast`: partially signed transactions, for several signers or a signing computer that is never online (`--offline`). See [PSQT]({{doc:spec-psqt}}).
- `sign-message` and `verify-message`: a login or ownership proof with an address of the wallet. A signed message can never be a spend.

Each of them prints its own options with `--help`.

## What was not run for this page

- A terminal. The recording passed the password in the environment and let `new` write the phrase to a file, which was deleted unread.
- Testnet and mainnet; a DNA on another machine.
- `restore`, `send-many`, `bump-fee`, the name commands other than `commit`, `register`, `list` and `resolve`, and the contract and PSQT commands. They are exercised by the wallet's tests, not here.

## Related

- [The wallet daemon]({{doc:walletd}})
- [Sending to a name safely]({{doc:qid-send}})
- [Wallet keys]({{doc:spec-wallet-keys}})
- [Run a Full DNA]({{doc:run-dna}})
