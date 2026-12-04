# Exchanges and integrators: from zero to a deposit and withdrawal loop

This page takes an engineer from an empty machine to a loop that credits deposits and pays withdrawals in QBQ. Every command, request and response on it was recorded on 2026-12-04 from the real programs on a development network. The reference documents behind it are [exchange integration]({{doc:exchanges}}) and [the wallet daemon]({{doc:walletd}}).

**What exists and what does not.** The QUBIQOIN Network has not launched, there is no public test network, and no release has been published: the programs are built from source ([building from source]({{doc:dev-build}})). The API contract is a draft. You can build and test an integration today on a development network of your own; you cannot yet point it at a real one. The development network uses short waiting periods, which this page names wherever they matter.

DNA is what QUBIQOIN Network calls a node. The programs, their options and their RPC methods say "node", and this page keeps the word where it quotes them.

## What you run

| Program | What it is for | How often |
|---|---|---|
| `qubiqoind` | Your own DNA (full node): validates the chain, serves the API | Always |
| `qubiqoin-wallet-cli` | Creates the wallet file; restores it from the recovery phrase | Once, and in an emergency |
| `qubiqoin-walletd` | The wallet daemon: one wallet, JSON-RPC with Bitcoin Core's method names, on this computer only | Always |

Your own software talks to the wallet daemon. If you already integrate a UTXO coin through Bitcoin Core's wallet RPC, the calls below will look familiar. Three things will not:

1. **Transactions are large.** A single-signer input is about 37 kB, because it carries two post-quantum signatures. Fees are per byte, so they are per input.
2. **Mining rewards are not transactions.** They are outputs created by consensus. Step 9 shows what that looks like.
3. **Signing takes seconds.** One authorization is about two to three seconds of processor time. Step 8 has the measured figures.

They are explained in [three differences from Bitcoin]({{doc:int-differences}}).

## Step 1: a DNA of your own

Start a DNA and wait until it has the chain: [Run a Full DNA]({{doc:run-dna}}). Run your own. The daemon believes its DNA about the state of the chain when that DNA is on the same computer; with a DNA elsewhere, or several, it verifies what it is given as a light client does.

## Step 2: a wallet file, and the daemon

The daemon never creates a wallet and never sees a recovery phrase. The wallet file is made once with the command-line wallet, and the daemon is started with it:

{{recorded:walletd-start}}

- The phrase file named in the first answer is the only copy of the recovery phrase. Move it offline. In this recording it was deleted unread, because the wallet was a throwaway.
- The second command starts the daemon. `qubiqoin-walletd ready rpc=... auth=cookie` is printed once, when it serves.
- **Authentication.** At every start the daemon writes `<datadir>/.cookie`, readable by its owner only, with the line `__cookie__:<64 hexadecimal characters>`. The text before the colon is the user and the text after it the password of HTTP Basic authentication. Fixed credentials can be set in `walletd.conf` instead.
- **The port can move every coin in the wallet.** The daemon listens on the loopback address and refuses another bind address unless it is told that the risk is understood. Do not publish it. It has no TLS.

Every option of the daemon, from the program itself:

{{help:qubiqoin-walletd}}

## Step 3: unlock once

A daemon that was never unlocked has no key list: it cannot hand out an address. Requests are JSON-RPC over `POST /` with positional parameters. In the recordings, `-->` is the request body and `<--` the answer.

{{recorded:walletd-unlock}}

Before the unlock, `initialized` is false and the key pool is empty. `walletpassphrase` reads the keys for the given number of seconds and fills the key pool; after that the daemon keeps its address list across restarts and hands out addresses while it is locked. It holds private keys only while it is unlocked.

## Step 4: one deposit address per customer

{{recorded:walletd-address}}

The label is yours: use it to find the customer again. One observation from this run: the first address the daemon handed out is the address `qubiqoin-wallet-cli new` had printed when the wallet was created. Treat the address printed by `new` as used.

## Step 5: detect a deposit, and wait

A customer pays the address. The exchange polls `listsinceblock` with the `lastblock` it stored and the number of confirmations it wants, here 2:

{{recorded:walletd-deposit}}

The rules this shows:

- **An unconfirmed payment is not listed.** The daemon learns of incoming payments from blocks.
- **A deposit is `(txid, vout)`.** One transaction can pay several of your addresses and is then several entries.
- **Credit when `confirmations` reaches your count**, not when the entry first appears.
- **Store `lastblock` with what you recorded**, in the same database transaction, and pass it next time. It is the block `target_confirmations - 1` below the tip, so that entries which have not reached your count are listed again.

How many confirmations is your decision. The reference gives guidance with reasons, and says that it is guidance:

{{include:docs/integration/exchanges.md#6. Reorganizations and confirmations|table:1}}

These counts are higher than on Bitcoin because a young proof-of-work chain is cheap to out-mine. The network page shows the indicators that should move your number: hashrate, and the share of work credited to the largest payout addresses.

## Step 6: reorganizations

Blocks can be replaced by a branch with more work. There is no maximum depth. For the loop above it means one more rule:

- If the block you pass as `lastblock` is no longer on the chain, the answer lists in **`removed`** the entries of the abandoned blocks, and in `transactions` everything after the fork point on the new chain. **Undo the credit of every `removed` entry**, then process `transactions` as usual. An entry that is in the new chain as well is listed there again and is credited again when it reaches your count.

The run recorded for this page had no reorganization. The project's exchange simulator produces one on purpose, with a double spend, against the same programs. Its record:

{{include:docs/evidence/exchange-simulation.md#Results that matter}}

The complete output of that run is on [the exchange simulation page]({{doc:exchange-sim}}). What it did not test is listed there too: nothing deeper than 3 blocks, and no reorganization that removes a withdrawal or a mining reward of the exchange's own wallet.

## Step 7: balances

{{recorded:walletd-balance}}

`trusted` is confirmed and spendable. `immature` is mining rewards that have not reached maturity. `untrusted_pending` is always zero, because incoming unconfirmed payments are not tracked. Amounts are decimal QBQ with exactly eight fractional digits: parse them as decimals, never as binary floating point. See [amounts and confirmations]({{doc:int-amounts}}).

## Step 8: a withdrawal, and the time it takes

{{recorded:walletd-withdrawal}}

`sendtoaddress` answers when every input is signed and the transaction is with the DNA. On this machine that took the time shown in the recording, for one input, while a miner was using six cores. The daemon's reference has a table of single measurements:

{{include:docs/integration/walletd.md#8. Latency|table:1}}

What follows for an integration:

- **Do not time out a send after a few seconds.** Plan for seconds per input on one core; the daemon signs the inputs of one transaction in parallel.
- **A send does not block reads.** Balance and list queries are answered while a send is being signed.
- **Coins are reserved while a send is signed**, so a second send picks other coins. If a send fails, its coins are free again and nothing was sent.
- **Fees are per input.** About 0.00037 QBQ per single-signer input at the minimum relay rate. Many outputs in one transaction (`sendmany`) cost almost nothing extra; many small inputs cost a lot. Consolidate when fees are low.
- **Track a withdrawal with `gettransaction`** until it has your confirmation count. A withdrawal is as reversible as a deposit until then.
- **A Q-ID name is accepted wherever an address is.** The answer then carries the address the name resolved to at that moment. Show it to the customer. A name that is not registered, has expired or is in its grace period is refused.

## Step 9: mining payouts are not transactions

There is no coinbase transaction. A miner's credits are paid by consensus in one output per address, and that output is not part of any transaction. If a customer points a miner at a deposit address, this is what arrives. In the recording the miner of the development network was pointed at an address of the daemon's wallet:

{{recorded:walletd-mining-payout}}

- The entry has `generated: true`. Its category is `immature` until the reward has the maturity of the network, and `generate` after it. Maturity is 100 blocks on mainnet, 20 on testnet and 2 on the development network of this recording.
- Its `txid` is the identifier of the payout outpoint. It is stable and unique per branch, and **it is not a transaction**: `gettransaction` answers without `hex`, and the DNA's `getrawtransaction` does not find it.
- The value is in `immature` until it matures and is an ordinary coin after.
- A reward of an abandoned block never comes back: its identifier includes the parent block's hash, so it differs on every branch.

Decide whether you support deposits by mining payout. If you do, credit such an entry only when it is mature **and** has your confirmation count. If you do not, say so to your customers: the chain cannot stop anyone from mining to an address.

## Step 10: lock, back up, stop

{{recorded:walletd-lock}}

A locked daemon still answers reads and hands out addresses from its key pool. It refuses to send with the error code `-13`.

`backupwallet "destination"` writes a copy of the encrypted wallet file to a new file and never overwrites one. Labels and the record of abandoned blocks live in the data directory, not in the wallet file: copy the data directory too if you need them.

{{recorded:walletd-stop}}

## The loop in one place

A sketch of the logic in words, not a recorded output:

1. For a new customer: `getnewaddress <label>`; store the address with the customer.
2. Every few seconds: `listsinceblock <stored lastblock> <your confirmations>`.
3. For every entry of `removed`: reverse its credit if it was credited.
4. For every entry of `transactions` with category `receive`, or with `generated: true` and category `generate`: if `confirmations` is at least your count and `(txid, vout)` was not credited, credit it.
5. Store the returned `lastblock` in the same database transaction as steps 3 and 4.
6. For a withdrawal: `sendtoaddress` or `sendmany`; store the returned transaction id; follow it with `gettransaction`.
7. Compare your ledger with `getbalance` after every step, as the simulator does. A difference is a defect to find, on one side or the other.

## What was not run for this page

- A reorganization. It is in the simulator's record, not in this page's run.
- Testnet and mainnet, a DNA on another machine, more than one DNA.
- `sendmany`, fixed credentials, `backupwallet`, the PSQT methods and cold storage. They are covered by the daemon's own tests and its [recorded examples]({{doc:walletd-examples}}).
- Load: concurrent withdrawals, a full mempool, fee pressure.

## Related

- [Exchange integration reference]({{doc:exchanges}})
- [The wallet daemon]({{doc:walletd}})
- [Wallet daemon examples]({{doc:walletd-examples}})
- [JSON-RPC reference]({{doc:api-rpc}})
- [The command-line wallet]({{doc:cli-wallet}})
