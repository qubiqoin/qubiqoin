# qubiqoin-walletd: the wallet daemon

Status: **DRAFT**, development network only. Mainnet has not been launched.
Nothing in this document has had an independent security review.

`qubiqoin-walletd` is a wallet service for exchanges, custodians and payment
processors. It follows one or several nodes, keeps one wallet, and serves a
JSON-RPC interface with Bitcoin Core's method names, parameter order, result
field names and error codes. The contract is `docs/spec/api.md` section 4.
Real request and response pairs of a running daemon are in
`docs/integration/walletd-rpc-examples.md`; the general integration guide is
`docs/integration/exchanges.md`.

Everything described here was run: by the tests of `apps/qubiqoin-walletd`
(`cargo test --release -p qubiqoin-walletd`) and by the exchange simulator
(`tools/exchange-sim`), on the development network with a real `qubiqoind`
and the real miner. What was not run is listed in section 14.

## 1. What the daemon is, and is not

- One daemon serves one wallet file. The file is made by
  `qubiqoin-wallet-cli new`; the daemon never creates a wallet and never
  sees a recovery phrase.
- **It is locked by default and holds no key while it is locked.** The
  daemon starts without a passphrase. It works from a watch-only copy of the
  wallet (addresses and public data); the keys are read from the encrypted
  wallet file only by `walletpassphrase` and are dropped at the timeout or
  by `walletlock`.
- The interface can move all funds. It listens on `127.0.0.1` only. A bind
  address that is not this computer is refused unless
  `--i-understand-the-risk-bind` is given.
- It is not a node. It needs a `qubiqoind` to follow; run your own.

## 2. Setup

1. Run a node (`docs/integration/exchanges.md` section 2).
2. Create the wallet file. The password is asked for on the terminal (or
   read from the environment variable `QUBIQOIN_WALLET_PASSWORD`); the
   recovery phrase is shown once on the terminal, or written to a new file
   only you can read:

   ```
   qubiqoin-wallet-cli --network devnet --wallet hot.qbq new --phrase-out hot.phrase --birthday 0
   ```

   Move the phrase file offline. With the phrase and the chain the whole
   wallet can be rebuilt (`qubiqoin-wallet-cli restore`).
3. Start the daemon:

   ```
   qubiqoin-walletd --network devnet --datadir /var/lib/qubiqoin-walletd \
       --wallet hot.qbq --node http://127.0.0.1:42334
   ```

   When it is ready it prints one line, `qubiqoin-walletd ready rpc=... auth=...`.
4. Call `walletpassphrase` once. Until the first unlock the daemon has no
   key list: `getnewaddress` answers `-12`, balances are zero and
   `getwalletinfo` reports `"initialized": false`. After it, the daemon
   scans the chain from the wallet's birthday, and it keeps its key list
   across restarts, so a restarted daemon knows its addresses and history
   without a passphrase.

Stopping: Ctrl-C, the `stop` method, or (for scripts on any platform) start
it with `--stdin-control` and write the line `stop` to its standard input.
It exits with code 0 after saving its state and removing the cookie file.

## 3. Configuration

Command line options (`qubiqoin-walletd --help`), and `walletd.conf` in the
data directory (or the file named by `--conf`) with one `key=value` per
line, `#` for comments. The command line wins over the file. An unknown key
is an error and the daemon does not start; the error names the line, never
the value.

| Option | File key | Default | Meaning |
|---|---|---|---|
| `--network` | `network` | `mainnet` | `mainnet`, `testnet` or `devnet`; a network that is not launched is refused |
| `--datadir` | | required | state, cookie file, `walletd.conf` |
| `--wallet` | `wallet` | required | the encrypted wallet file |
| `--node` (repeatable) | `node` | the network's API port on this computer | node API URLs |
| `--mode` | `mode` | see below | `local` or `light` |
| `--rpcbind` | `rpcbind` | `127.0.0.1` | address to serve on |
| `--rpcport` | `rpcport` | 40335 (testnet 41335, devnet 42335) | port to serve on |
| | `rpcuser`, `rpcpassword` | none (cookie) | fixed credentials; both or neither |
| `--keypool` | `keypool` | 100 | addresses kept ready while locked |
| `--poll-interval-ms` | `pollinterval` | 2000 | milliseconds between two looks at the node |
| `--maxtxfee` | `maxtxfee` | 1 QBQ | the most one transaction may pay in fees |
| `--i-understand-the-risk-bind` | not available | off | allow a bind address that is not this computer |
| `--stdin-control` | | off | stop on the line `stop` on standard input |
| `--log-level` | | `info` | `error`, `warn`, `info`, `debug`, `trace` |

**Mode.** With one node on a loopback address the default is `local`: the
node is treated as your own full node and its answers are used as they are.
With several nodes, or a node elsewhere, the default is `light`: block
headers are verified (proof of work, difficulty, links), filters are checked
against the headers, blocks against their transaction and witness roots,
payout lists against the header's payout digest, and a node that serves
data failing these checks is dropped. `getwalletinfo` shows the mode, every
node and whether it is in use.

Files in the data directory:

| File | Content |
|---|---|
| `wallet-state.qbq` | the watch-only copy of the wallet (no private key), encrypted with `state.key` |
| `state.key` | a random key for that file, readable by its owner only |
| `ledger.json` | what the daemon reported: one entry per output, the blocks of abandoned branches, name registrations in progress, comments |
| `headers.dat` | verified block headers |
| `.cookie` | the credentials of this run (cookie mode), removed at exit |
| `walletd.conf` | optional configuration |

State files are replaced atomically (written to a new file, then renamed).
All of them can be deleted and rebuilt from the wallet file and the chain,
except the labels and comments, which live only in the data directory.

## 4. Authentication and the HTTP surface

- `POST /` (or `POST /wallet/<name>`) with a JSON-RPC body and HTTP Basic
  authentication. Nothing else is served; `GET` is not a way in.
- **Cookie mode (default).** At start the daemon writes
  `<datadir>/.cookie` containing `__cookie__:<64 hexadecimal characters>`,
  readable by its owner only. Use the text before the colon as the user and
  the text after it as the password. The cookie changes at every start.
- **Fixed credentials.** Set `rpcuser` and `rpcpassword` in `walletd.conf`
  (both, not empty, no colon in the user). No cookie file is written then,
  and the cookie user is not accepted. Protect the file as you protect the
  wallet.
- Credentials are compared in constant time. A request with missing or
  wrong credentials is answered `401` with `WWW-Authenticate` and an empty
  body after a pause of 250 ms; when more than 8 failed attempts are
  waiting, further ones get `429` at once.
- A request with an `Origin` header is answered `403` (a browser has no
  business here), as is a `Host` header that does not name this computer.
  No CORS header is ever sent.
- The body is limited to 8 MiB (`413`). A batch (a JSON array of requests)
  holds at most 50 requests and is answered in order.
- **Positional parameters only.** A request with named parameters (an
  object) is answered `-32602`.
- HTTP status as Bitcoin Core: `200` for a result, `404` for an unknown
  method (`-32601`), `400` for a body that is not JSON (`-32700`) or not a
  request (`-32600`), `500` for every other error.

## 5. Amounts

Amounts are decimal QBQ with exactly eight fractional digits, written from
integers (1 QBQ = 100,000,000 qubit); no binary floating point is involved
on the daemon's side. Parse them as decimals.

On input an amount may be a JSON number or a string. The daemon reads the
digits of the request as they were sent. It refuses (`-3`): a negative
amount, zero where a payment is meant, more than eight fractional digits, an
exponent (`1e-8`), an empty string, a boolean, and anything above the total
supply. `0.00000001` is read exactly as one qubit.

Fee rates are QBQ per 1000 bytes.

## 6. Methods

Every method of `docs/spec/api.md` section 4 is implemented. `help` lists
them; `help <method>` describes one. Parameters in parentheses are optional.

### Wallet state

| Method | Result |
|---|---|
| `getwalletinfo` | `walletname`, `walletversion`, `format`, `network`, `txcount`, `keypoolsize`, `keypoolsize_hd_internal`, `unlocked_until` (Unix time, 0 while locked), `paytxfee`, `private_keys_enabled`, `avoid_reuse`, `scanning` (false, or `{duration, scanned_height, target_height}`), `descriptors`, `initialized`, `lastprocessedblock` (`{hash, height}`), and beyond Bitcoin Core: `mode`, `verified_height`, `nodes` (`url`, `state`, `reason`), `nodes_agreeing`, `last_error` |
| `walletpassphrase "passphrase" timeout` | `null`. Opens the wallet file and keeps the keys for `timeout` seconds (at most 100,000,000). Wrong passphrase: `-14` |
| `walletlock` | `null`. The keys are dropped at once |
| `keypoolrefill ( newsize )` | `null`. Needs the wallet unlocked (`-13`) |
| `backupwallet "destination"` | `null`. Section 11 |
| `settxfee amount` | `true`. A rate in QBQ per 1000 bytes until the daemon stops; `0` goes back to the node's estimate. Below the relay minimum or above the maximum fee: `-8` |
| `help ( "command" )`, `stop` | text |

### Addresses

| Method | Result |
|---|---|
| `getnewaddress ( "label" )` | a fresh address. Works while locked as long as the key pool lasts; then `-12` |
| `getaddressinfo "address"` | `address`, `scriptPubKey`, `ismine`, `iswatchonly`, `solvable`, `isscript`, `ischange`, `label`, `labels`, and for an own address `purpose`, `hdkeypath`. A Q-ID name is resolved first and returned as `name` |

The key pool is the set of addresses the watch-only copy knows ahead of
use. It is filled at every unlock, by `keypoolrefill`, and by itself when
half of it is used while the wallet is unlocked. A locked daemon hands out
at most `keypoolsize` further addresses.

### Balances and coins

| Method | Result |
|---|---|
| `getbalance ( "*" minconf )` | spendable QBQ. With `minconf` 0 (the default) it includes the change of the wallet's own unconfirmed transactions; with `minconf` n, outputs with at least n confirmations. A dummy other than `*`: `-32` |
| `getbalances` | `mine.trusted`, `mine.untrusted_pending` (always 0), `mine.immature` (rewards before maturity), `mine.names` (value held by the wallet's Q-ID outputs), `lastprocessedblock` |
| `listunspent ( minconf maxconf ["address",...] )` | per coin: `txid`, `vout`, `address`, `label`, `scriptPubKey`, `amount`, `confirmations`, `spendable`, `solvable`, `safe`, and `generated` for a reward. `spendable` is false while a send that uses the coin is being signed. With `minconf` 0 the change of unconfirmed own transactions is listed too |

An unconfirmed payment that was funded by somebody else is not part of any
balance, also when the daemon itself broadcast it (a cold-storage refill
sent through `finalizepsqt`): its senders can still replace it.

### Transactions

| Method | Result |
|---|---|
| `listtransactions ( "label" count skip )` | the most recent `count` (default 10) entries, oldest first, one per output |
| `listsinceblock ( "blockhash" target_confirmations include_watchonly include_removed )` | `transactions`, `removed`, `lastblock` |
| `gettransaction "txid"` | `amount`, `fee` (negative, sends only), `confirmations`, `generated`, `blockhash`, `blockheight`, `blocktime`, `txid`, `time`, `timereceived`, `comment`, `to`, `details`, and beyond Bitcoin Core `size` and `inputs`; `hex` where a transaction exists |

An entry has `address`, `category`, `amount` (negative for `send`),
`label`, `vout`, `fee` (sends), `confirmations`, `generated` (rewards),
`trusted` (unconfirmed only), `blockhash`, `blockheight`, `blocktime`,
`txid`, `time`, `timereceived`, `comment`, `to`, `abandoned` (sends), and
`output` when the output is not an ordinary payment (a Q-ID output).
Categories: `send`, `receive`, `immature`, `generate`, and `orphan` for a
reward of an abandoned block.

Unknown transaction or block: `-5`. A hash of the wrong length: `-8`.

### Sending

| Method | Result |
|---|---|
| `sendtoaddress "address" amount ( "comment" "comment_to" subtractfeefromamount )` | the txid. If the destination was a Q-ID name: `{txid, name, address}` |
| `sendmany "" {"address":amount,...} ( minconf "comment" ["address",...] )` | the txid. The fifth parameter lists the addresses the fee is taken from |

A send returns when a node has accepted the fully signed transaction, which
the daemon has first validated with the consensus code. See section 8 for
how long that takes. Errors: `-13` locked, `-5` invalid address, address of
another network, or a name that does not resolve, `-6` insufficient funds,
`-3` invalid amount, `-8` duplicated address or an unknown address in the
fee list, `-4` other wallet errors (fee above the maximum), `-26` rejected
by the node's relay policy (the message names the rule, for example `dust`).

### Partially signed transactions (PSQT)

| Method | Result |
|---|---|
| `walletcreatefundedpsqt [inputs] [{"address":amount},...] ( locktime options )` | `psqt`, `fee`, `changepos`. Options: `feeRate`, `changeAddress`, `lockUnspents`; any other key is `-8`. `locktime` must be 0: a QUBIQOIN transaction has none |
| `walletprocesspsqt "psqt" ( sign "sighashtype" )` | `psqt`, `complete`. Signs with ALL only; another flag is `-8` |
| `combinepsqt ["psqt",...]` | the merged PSQT |
| `decodepsqt "psqt"` | `txid`, `network`, `inputs` (with `required`, `keys`, `signers`, `complete`), `outputs`, `total_in`, `total_out`, `fee`, `name_fee`, `size`, `complete` |
| `finalizepsqt "psqt" ( extract broadcast )` | `{hex, complete}`, or `{psqt, complete}` with `extract` false, or `{txid, complete}` with `broadcast` true |
| `lockunspent true` | `true`. Frees the coins kept by `lockUnspents` |

A PSQT that does not decode is `-22`. `finalizepsqt` validates with the
consensus code before it returns a transaction or hands one to the node.

### Q-ID names

| Method | Result |
|---|---|
| `name_register "name" ( "target" )` | the progress: `name`, `stage`, `commit_txid`, `commit_height`, `register_from_height`, `blocks_left`, `register_txid`, `target`, `waiting`, `error` |
| `name_pending` | the progress of every registration |
| `name_update "name" "target"` | the txid |
| `name_transfer "name" "address"` | the txid |
| `name_renew "name"` | the txid |
| `name_list` | per name: `name`, `address`, `target`, `amount`, `txid`, `vout`, `registered`, `expiry`, `state`, `verified` |

Registering a name takes two transactions: a pre-commitment, and the
registration once the pre-commitment is old enough. `name_register`
broadcasts the first and returns; the daemon broadcasts the second by
itself. Stages: `commit_broadcast`, `waiting_for_maturity`,
`register_broadcast`, `registered`, `failed`. **The wallet must be unlocked
at both moments**; if it is locked when the registration is due, `waiting`
says so and the daemon tries again after the next unlock. An invalid name,
a name that is registered, and a name the wallet does not own are `-8`.

### Beyond `docs/spec/api.md` section 4

`keypoolrefill`, `name_pending`, `lockunspent true` and `stop`; the object
result of `sendtoaddress` for a name; the `broadcast` parameter of
`finalizepsqt`; `size` and `inputs` in `gettransaction`; `mine.names` in
`getbalances`; the node fields of `getwalletinfo`.

## 7. Error codes

| Code | Meaning |
|---:|---|
| -1 | a node could not be asked, or another failure outside the wallet |
| -3 | a parameter of the wrong type; an invalid amount |
| -4 | wallet error (fee above the maximum, backup failed) |
| -5 | invalid address, unknown transaction or block, name that does not resolve |
| -6 | insufficient funds |
| -8 | invalid, missing or duplicated parameter |
| -10 | the wallet has not caught up with the chain yet |
| -12 | the key pool ran out |
| -13 | the wallet is locked |
| -14 | wrong passphrase |
| -22 | a PSQT that does not decode |
| -25 | a transaction that does not verify |
| -26 | rejected by the node's relay policy |
| -32 | a deprecated dummy argument |
| -32600, -32601, -32602, -32603, -32700 | invalid request, unknown method, named parameters, internal error, parse error |

## 8. Latency

Producing one authorization (two post-quantum signatures) takes about two
to three seconds of CPU on one core, per input. The daemon signs the inputs
of one transaction in parallel, and a send never blocks reads: balance and
list queries are answered while a send is being signed.

Measured on 2026-12-04 on one machine (13th Gen Intel Core i9-13900K,
Windows, release build, development network, node on the same machine),
from the request to the response of `sendtoaddress` / `sendmany`:

| Inputs | Time | Fee | Source |
|---:|---:|---:|---|
| 1 | 3.45 s | 0.00037244 QBQ | exchange simulator |
| 2 | 3.23 s | 0.00074441 QBQ | exchange simulator |
| 5 | 3.45 s | 0.00185868 QBQ | exchange simulator |
| 1 | 3.40 s, 3.44 s | | walletd test, other processes mining at the same time |

The slowest `getbalance` answered while a send was being signed took
0.013 s in the same test run. These are single measurements on a machine
that was mining on several cores at the same time, not a benchmark. Do not
time out a send after a few seconds, and expect more on a slower machine
or with more inputs than cores.

While a send is being signed its coins are reserved (`listunspent` shows
them with `spendable: false`), so a second send picks other coins. If a
send fails at any step, its coins are free again and nothing was sent.

## 9. Deposits, withdrawals and reorganizations

**Deposits.** Give every customer an address from `getnewaddress`. Poll
`listsinceblock <lastblock> <target_confirmations>` and store the returned
`lastblock` together with what you recorded. Identify a deposit by
`(txid, vout)`: one transaction can pay several of your addresses and is
then several entries. Credit an entry when its `confirmations` reaches your
count (`docs/integration/exchanges.md` section 6). The daemon learns of
incoming transactions from blocks; an unconfirmed incoming payment is not
listed.

**Reorganizations.** `lastblock` is the block `target_confirmations - 1`
below the wallet's tip. If the block you pass next time is no longer on the
chain, the answer lists in `removed` the entries of the abandoned blocks
after the fork point, and in `transactions` everything after the fork point
on the new chain. Undo the credit of every `removed` entry, then process
`transactions` as usual: an entry that is in the new chain as well is
listed there with its new block and is credited again when it reaches your
count. The exchange simulator runs exactly this: two
deposits credited on a branch, the branch abandoned for a longer one in
which one deposit was double-spent, both credits reversed, one re-credited
once after it was mined again (`docs/evidence/exchange-simulation.md`).
The daemon keeps the entries of abandoned blocks (at most 5,000 blocks).

**Withdrawals.** `sendtoaddress` or, for several at once, `sendmany`. The
result is the txid; track it with `gettransaction` until it has your
confirmation count. For a Q-ID name the result carries the address the name
resolved to at that moment; show it to the customer. A name that is not
registered, has expired or is in its grace period is refused (`-5`).

**Mining payouts.** There is no coinbase transaction
(`docs/integration/exchanges.md` section 5). A reward paid to an address of
the wallet appears with `generated: true`, category `immature` until it has
the maturity of the network (100 blocks; testnet 20, devnet 2) and
`generate` after it. Its `txid` is the id of the payout outpoint: stable,
unique per branch, and not a transaction (`gettransaction` returns no
`hex`). It is in `mine.immature` until it matures and in `listunspent`
after. A reward of an abandoned block is `orphan` in `removed` and never
comes back.

## 10. Locking

`walletpassphrase` holds the keys for the given time; `walletlock` drops
them at once; the wallet also locks itself when the time is over. A locked
daemon still answers reads (`getbalance` and the lists) and hands out
addresses from its key pool. It refuses (`-13`) `sendtoaddress`,
`sendmany`, `keypoolrefill`, signing with `walletprocesspsqt`, and the name
methods that send. The PSQT methods that do not sign and `backupwallet` do
not ask for the keys either; that is by construction and was not exercised
while locked. The passphrase is not written to any log.

## 11. Backup and restore

`backupwallet "destination"` writes a copy of the encrypted wallet file to
a new file; it never overwrites (`-4`) and works while locked. The copy
opens with the wallet's passphrase and contains the recovery phrase, so it
is enough, together with the chain, to rebuild the wallet: a daemon started
with a fresh data directory and the backup as `--wallet` finds the same
balance and the same history after one `walletpassphrase` and a scan.
Labels, comments and the record of abandoned blocks are in the data
directory and are not part of the backup; copy the data directory as well
if you need them.

Keys are derived from the phrase, so one backup stays valid for addresses
created later. A restored wallet looks a fixed number of unused addresses
ahead (its gap limit, 20 by default). Restoring a wallet that handed out
more addresses in a row than that without any of them being paid was not
run.

## 12. Hot and cold

Keep in the daemon's wallet only what withdrawals need; keep the rest
behind a multisignature whose keys are in wallets that are never the
daemon's. This was run with a 2-of-3. The daemon's side (steps 3 and 5) is
in the daemon's tests, where the three key holders are three wallets driven
through the wallet library; the key holders' commands of steps 1, 2 and 4
are in the tests of `qubiqoin-wallet-cli`, with three wallet files.

1. Three people each make a contract key in their own wallet file
   (`qubiqoin-wallet-cli descriptor key`) and exchange the key ids.
2. One composes the descriptor (`descriptor multi 2 <id> <id> <id>`); each
   imports it (`descriptor import <descriptor> --label cold --backed-up`)
   and checks that all three wallets show the same address. Back the
   descriptor up with the phrase: without it the coins cannot be found.
3. Sweep to cold: `sendtoaddress <cold address> <amount>` from the daemon.
   The daemon pays a multisignature address like any other.
4. Refill hot: one key holder builds the spend of a cold output to an
   address from the daemon's `getnewaddress`
   (`psqt create --spend <txid:vout> --to <address>`); two holders sign
   copies of it on their own machines (`psqt sign`, about three seconds per
   signature; with `--offline` on a computer that is never online); the
   copies are merged with `combinepsqt` (or `psqt combine`).
5. `decodepsqt` shows two of three signers complete; `finalizepsqt <psqt>
   true true` validates the transaction with the consensus code and hands
   it to the node. The daemon holds no key of the cold policy:
   `walletprocesspsqt` on that PSQT adds nothing. The refill arrives in the
   hot wallet as an ordinary deposit once it is in a block.

A 2-of-3 input is about 74 kB (the refill transaction of the test run was
74,345 bytes with one input and one output, fee 0.00074345 QBQ).

## 13. Operating notes

- Compare `getwalletinfo.lastprocessedblock` with your node's tip; do not
  credit while `scanning` is not `false`.
- With several nodes, watch `nodes`: a node whose `state` is `dropped`
  served data that failed verification (`reason` says which).
- Run the daemon as its own user. The data directory and the wallet file
  must be readable by that user only.
- Never publish the port. If another machine must reach it, use a private
  network and a firewall as well as the credentials; the daemon has no TLS.

## 14. What was not run

- The `--i-understand-the-risk-bind` path that actually serves on a public
  address (only the refusal without the flag was run).
- Testnet and mainnet (mainnet is not launched); every run used the
  development network with its shortened maturity and name periods.
- Remote nodes over HTTPS; every node was on the same machine.
- Reorganizations deeper than a few blocks, and long chains (the longest
  test chain had 74 blocks).
- The owner-only file permissions on Unix (the runs were on Windows, where
  the access list is set with `icacls`).
- A daemon whose nodes have all been dropped or are unreachable for long,
  and a daemon in `light` mode against a node that serves bad data (the
  dropping itself is tested in `crates/qubiqoin-client`, not through the
  daemon).
- A reward of an abandoned block (`orphan`): the reorganization that was
  run involved deposits, not rewards of the daemon's wallet.
- The `429` answer over HTTP (the limit on failed attempts is covered by a
  unit test only).
- Incoming unconfirmed transactions are not tracked, so `untrusted_pending`
  is always 0.
- Named parameters are not supported.
