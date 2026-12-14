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
4. Call `walletpassphrase` once. (The first unlock of a wallet derives the
   keys of `lookahead` plus `keypool` addresses, 1,100 by default, at 0.15
   to 0.35 s of one core each, in parallel: allow about a minute on four
   cores. They are then cached in the wallet file.) Until the first unlock the daemon has no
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
| `--lookahead` | `lookahead` | 1000 | addresses watched beyond the highest one that was ever paid; decides what a restore from the recovery phrase finds (section 16) |
| `--poll-interval-ms` | `pollinterval` | 2000 | milliseconds between two looks at the node |
| `--maxtxfee` | `maxtxfee` | 1 QBQ | the most one transaction may pay in fees |
| `--maxfeerate` | `maxfeerate` | 0.00010000 | Maximum rate in QBQ per 1,000 bytes. The default is ten times the legacy relay minimum. A higher estimate stops the send. |
| `--backupdir` | `backupdir` | none | if set, `backupwallet` takes a file name and writes only into this directory |
| `--require-request-id` | `requirerequestid` (`0` or `1`) | off | refuse `sendtoaddress` and `sendmany` without a request id (`-8`); section 15 |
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
| `ledger.json` | what the daemon reported: one entry per output, the blocks of abandoned branches, name registrations in progress, comments, request ids |
| `ledger-archive/` | entries of `ledger.json` that are buried under at least 1,000 blocks, moved there 10,000 at a time into files that are written once and never changed (`part-NNNNNNNN.json`). `ledger.json` names each part with its hash; a missing or changed part stops the daemon at start, as a damaged `ledger.json` does. The lists read them as if they were in `ledger.json`: nothing is dropped. Back them up with `ledger.json` |
| `headers.dat` | verified block headers |
| `.cookie` | the credentials of this run (cookie mode), removed at exit |
| `.lock` | locked while a daemon runs on this directory |
| `walletd.conf` | optional configuration |

State files are replaced atomically (written to a new file under a random
name, then renamed) and are created for their owner only (mode 0600 on
Unix; on Windows the access control list is reduced to the account the
daemon runs as). So is the wallet file whenever the daemon or the
command-line wallet writes it. At start the daemon warns in its log if the
wallet file or a state file can be read by other accounts.

One daemon runs on a data directory. A second start on the same directory
fails at once ("another qubiqoin-walletd is running on the data
directory") and changes nothing: the directory is locked before anything
is read, the port is bound next, and the cookie is written last.

All state files can be deleted and rebuilt from the wallet file and the
chain, except the labels, comments, request ids (section 15) and the record
of abandoned blocks, which live only in the data directory.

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
- `Origin`, `Host` and the credentials are checked from the head of the
  request, **before a byte of its body is read**: a caller without
  credentials cannot make the daemon buffer anything.
- The body of an authenticated request is limited to 8 MiB (`413`) and must
  arrive within 60 seconds (`408`). A connection that does not send a
  complete request head within 30 seconds (at its start, or after an
  answer) is closed; the time a request takes to be answered does not
  count. At most 128 connections are open at once. A client that keeps a
  connection open between requests must be ready to open a new one.
- A batch (a JSON array of requests) holds at most 50 requests and is
  answered in order.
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
| `getwalletinfo` | `walletname`, `walletversion`, `format`, `network`, `txcount`, `keypoolsize`, `keypoolsize_hd_internal`, `unlocked_until` (Unix time, 0 while locked), `paytxfee`, `private_keys_enabled`, `avoid_reuse`, `scanning` (false, or `{duration, scanned_height, target_height}`), `descriptors`, `initialized`, `lastprocessedblock` (`{hash, height}`), and beyond Bitcoin Core: `mode`, `verified_height`, `nodes` (`url`, `state`, `reason`), `nodes_agreeing`, `last_error`, `lookahead`, `addresses` (`handed_out`, `paid_up_to`, `longest_unpaid_run`; section 16), `first_scan` (`active`, `waiting_for_keys`), `unbroadcast` (unconfirmed transactions of the wallet no node is known to have), `maxfeerate`, `warnings` |
| `walletpassphrase "passphrase" timeout` | `null`. Opens the wallet file and keeps the keys for `timeout` seconds (at most 100,000,000). Wrong passphrase: `-14` |
| `walletlock` | `null`. The keys are dropped at once |
| `keypoolrefill ( newsize )` | `null`. Needs the wallet unlocked (`-13`) |
| `backupwallet "destination"` | `null`. Section 11 |
| `rescanblockchain ( start_height )` | `{start_height, stop_height}`, at once. Scans the chain again from `start_height` (the wallet's birthday by default); section 16. A stop height cannot be given (`-8`) |
| `settxfee amount` | `true`. Sets a rate in QBQ per 1,000 bytes until the daemon stops. Use `0` to resume automatic estimates. A nonzero rate outside 0.00001000 through `maxfeerate` returns `-8`. |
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
| `gettransaction "txid"` | `amount`, `fee` (negative, sends only), `confirmations`, `broadcast` and `broadcast_detail` (while a transaction of the wallet is unconfirmed; section 15), `generated`, `blockhash`, `blockheight`, `blocktime`, `txid`, `time`, `timereceived`, `comment`, `to`, `details`, and beyond Bitcoin Core `size` and `inputs`; `hex` where a transaction exists |
| `abandontransaction "txid"` | `null`. Forgets an unconfirmed transaction and frees its coins, only if every node answers that it does not know it (section 15) |
| `bumpfee "txid" ( {"fee_rate": rate} )` | `{txid, origfee, fee, errors}`. Replaces an unconfirmed transaction of the wallet by one with the same inputs and payments and a higher fee, never above `maxfeerate`. Needs the wallet unlocked |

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
| `sendtoaddress "address" amount ( "comment" "comment_to" subtractfeefromamount "request_id" )` | the txid. If the destination was a Q-ID name: `{txid, name, address}` |
| `sendmany "" {"address":amount,...} ( minconf "comment" ["address",...] "request_id" )` | the txid. The fifth parameter lists the addresses the fee is taken from |
| `getrequest "request_id"` | `{request_id, state, txid, txids, broadcast, confirmations, error, created}`: where the payment of a request id stands, without starting anything (section 15). An id no send was started with, or one that was forgotten: `-5` |

A send validates the fully signed transaction with the consensus code,
records it on disk and hands it to the nodes. **Read section 15 for what
its answer means and how to retry.** See section 8 for how long it takes.
Without `settxfee`, the daemon uses its nodes' legacy estimates, taking
the median with multiple nodes. An estimate above `maxfeerate` fails the
send (`-4`). In 1.2.9 the node may also advertise an
[adaptive quote](../spec/api.md) for ordinary PAY transactions.
The daemon still reads the top-level quote. `settxfee` accepts zero for
automatic pricing or a rate from 0.00001000 QBQ per 1,000 bytes through
the configured maximum. The default 1 QBQ absolute ceiling bounds the
fee on one transaction.

Typical errors include `-13` locked, `-5` invalid address, address of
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
itself. `target` is the address the name will resolve to (by default the
address of the key that owns the name). The pre-commitment binds it,
together with the name, the owner and the output that carries the
pre-commitment (consensus section 9.3): the registration can only be made
for that target, and it is changed afterwards with `name_update`. A
pre-commitment made by an earlier version of this software, under the rule
that did not bind the target, can no longer be registered; its job is
reported as `failed` and the name must be registered again (the coins of
the old pre-commitment become ordinary coins once it is too old). Stages: `commit_broadcast`, `waiting_for_maturity`,
`register_broadcast`, `registered`, `failed`. **The wallet must be unlocked
at both moments**; if it is locked when the registration is due, `waiting`
says so and the daemon tries again after the next unlock. An invalid name,
a name that is registered, and a name the wallet does not own are `-8`.

### Beyond `docs/spec/api.md` section 4

`keypoolrefill`, `name_pending`, `lockunspent true`, `getrequest` and
`stop`; the object result of `sendtoaddress` for a name; the request id of
`sendtoaddress` and `sendmany` (in the place of Bitcoin Core's
`replaceable`, which is accepted as a boolean and ignored: every
transaction can be replaced); the
`broadcast` parameter of `finalizepsqt`; `size`, `inputs` and `broadcast`
in `gettransaction`; `mine.names` in `getbalances`; the node, address and
scan fields of `getwalletinfo`. `abandontransaction`, `bumpfee` and
`rescanblockchain` have Bitcoin Core's names and narrower parameters.

## 7. Error codes

| Code | Meaning |
|---:|---|
| -1 | a node could not be asked, or another failure outside the wallet. For `abandontransaction`: not every node could be asked, nothing was released |
| -3 | a parameter of the wrong type; an invalid amount |
| -4 | wallet error (fee above the maximum, a fee estimate above `maxfeerate`, backup failed); a send with this request id is being worked on (the message says "is being worked on"); a request id whose send failed because the daemon stopped before its transaction was recorded |
| -5 | invalid address, unknown transaction or block, name that does not resolve, a transaction that cannot be abandoned or bumped, an unknown request id (`getrequest`) |
| -6 | insufficient funds |
| -8 | invalid, missing or duplicated parameter; a request id that was used for another payment (the message says "another payment"); a send without a request id under `--require-request-id` |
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
a new file, readable by its owner only. The destination itself is created,
exclusively: if anything is there the call fails (`-4`), and no other file
is created, changed or removed. With `backupdir` configured the destination
is a file name inside that directory and a path is refused (`-8`); without
it, whoever holds the RPC credentials chooses where a copy of the encrypted
wallet file goes, so set it. It works while locked. The copy
opens with the wallet's passphrase and contains the recovery phrase, so it
is enough, together with the chain, to rebuild the wallet: a daemon started
with a fresh data directory and the backup as `--wallet` finds the same
balance and the same history after one `walletpassphrase` and a scan.
Labels, comments and the record of abandoned blocks are in the data
directory and are not part of the backup; copy the data directory as well
if you need them.

Keys are derived from the phrase, so a backup, or the phrase alone, is
enough to find the coins of addresses created later: section 16 says under
which condition and how the daemon does it. The wallet file also records
which addresses were handed out (at every unlock and refill); a backup made
after that knows them, the phrase alone does not.

The wallet file holds 42 bytes per derived key. A wallet with 200,000
addresses is a file of 8 MiB, saved in 0.1 s and opened in 0.3 s (measured;
`docs/audit/2026-12-04-wallet-stack.md`, resolution of QBQ-W-3). This
software reads wallet files up to 256 MiB and writes them only up to
224 MiB (about five million keys): a save that would need more fails with
an error that names both limits, and the file on disk stays as it was, so
no file is ever written that could not be opened again.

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

## 15. Sending: what an answer means, and how to retry

A withdrawal must be paid exactly once. The daemon records a transaction on
disk, with its coins reserved, **before** it hands it to any node, and it
releases coins only when it knows that no node holds the transaction.

**What the answer of `sendtoaddress` / `sendmany` means**

| Answer | Meaning | What to do |
|---|---|---|
| a txid | The payment is made as far as the daemon can tell. The transaction is on disk with its coins reserved. Usually a node has it. If no node said what it did with it (a timeout, a broken connection, an error status), `gettransaction` shows `"broadcast": "unknown"`, and the daemon asks the nodes by its id and hands it to them again until one has it | Record the txid. Never send this payment again |
| an error | Nothing is recorded and no node holds a transaction: none was made (`-3`, `-5`, `-6`, `-8`, `-13`, `-4`), or every node that was asked refused it by a rule (`-26`, with the rule). The coins are free. With a request id, `-4` "is being worked on" is the exception: see below | Fix the cause, send again |
| no answer (your connection broke, your client timed out, your process died, the daemon stopped) | You cannot know | Send the same request again **with the same request id**, or ask `getrequest` |

**Request ids.** Give every withdrawal an id of your own (1 to 64 printable
ASCII characters without spaces, for example your withdrawal number) as the
sixth parameter:

```
sendtoaddress "dqbq1..." 0.25 "" "" false "withdrawal-81733"
```

The id is **reserved on disk**, together with a digest of the destinations
and amounts, before anything is signed: in the same step that chooses the
coins, and written to disk (flushed) before the signer starts. From then
on it is bound to exactly one outcome, whatever happens to your
connection or to the daemon:

| Outcome | `getrequest` `state` | What a send with the same id and the same payment answers |
|---|---|---|
| in progress: being signed, recorded or handed to the nodes | `in_progress` (`txid` is the transaction being made: a transaction id does not cover the signatures, so it is known before signing) | `-4` "is being worked on", naming that transaction. It starts nothing |
| sent: its transaction is recorded on disk | `sent` (in a block, or a node has it) or `unknown` (no node is known to have it yet; the daemon keeps handing it to them) | that txid. It builds nothing |
| failed before its transaction was recorded, so no node was ever handed one | `failed` (`error` holds the code and message) | the same error, with that code, **for good**. Nothing was sent; make the payment under a new id |

- A send runs in a task of its own from its first step: a client that hangs up,
  times out or is restarted stops nothing and frees nothing. Its retry
  gets `-4` until the payment is recorded, then the txid.
- Two connections with one id at the same moment: the daemon looks the id
  up and reserves it in one step on one thread, so exactly one of them
  makes the payment; the other gets `-4`.
- The same id with other destinations or amounts is refused (`-8`, "used
  for another payment"), in every state.
- Errors **before** the reservation record nothing, and a retry with the
  same id is the first attempt: invalid parameters, a locked wallet
  (`-13`), a scan that is not finished (`-10`), insufficient funds (`-6`),
  a fee estimate above `maxfeerate` (`-4`), a destination Transaction
  Guard refuses. Failures **after** the reservation are recorded and
  final: the signer failed (for example the unlock ran out during
  signing, `-13`), the signed transaction could not be validated or
  written to disk, or the daemon stopped (crash, kill, power loss) before
  the transaction was recorded (`-4`, "the daemon stopped before the
  transaction for this request was recorded").
- **The daemon stops during a send.** At its next start it decides every
  request that was in progress from what is on disk, before it answers
  anything: if the transaction is recorded in the wallet state, the
  request is sent (the daemon hands the transaction to the nodes as it does
  for every unconfirmed transaction); otherwise no node can have it,
  because a transaction is handed to a node only after it is recorded, and
  the request is failed and its coins are free. This was run by killing
  the daemon after the reservation, during signing, after signing, between
  writing the wallet state and the ledger, after recording and before the
  broadcast, and after the broadcast before its answer was recorded
  (`apps/qubiqoin-walletd/tests/request_ids.rs`): in every case the
  customer was paid exactly once.
- **`-26`, abandoned, replaced.** If every node refused the transaction
  made for the id, or you abandoned it, the request stays sent, and a send
  with the id builds a new transaction that **spends at least one coin of
  the earlier one**, so the two can never both be confirmed, whatever
  became of the earlier one. If you replaced it with `bumpfee`, the id
  returns the replacement.
- An id is remembered until its transaction has 10,080 confirmations
  (about a week; a failed id as long after it failed), and it lives in the
  data directory, not in the wallet file: after a restore on an empty data
  directory the daemon knows no ids, so check `listtransactions` before
  you repeat a withdrawal whose outcome you did not record.

A retry loop is therefore: send with the id; on a txid, record it; on no
answer, or `-4` with "is being worked on", send again with the same id (or
ask `getrequest`); on any other error, treat the withdrawal as not made
under this id, fix the cause and send it again (under the same id if the
error came before the reservation, as above; under a new id if it is the
recorded failure, whose message says "stays bound to this outcome").

**Without a request id a send is not idempotent**, as in Bitcoin Core: a
repeated send is a second payment, and after a lost answer only
`listtransactions` and your own records can tell whether it was made.
Use a request id for every withdrawal. The daemon still accepts a send
without one by default, because its methods are Bitcoin Core's and a
Bitcoin Core client sends `sendtoaddress "address" amount`; start it with
`--require-request-id` (or `requirerequestid=1`) to refuse such a send
(`-8`), which is recommended for an exchange.

**A refusal is not trusted further than it must be.** A node that answers
`-26` may still hold and relay the transaction (a node in `light` mode is
not trusted). So the daemon remembers the inputs of every transaction it
signed and then released (refused by every node asked, or abandoned), and
the next payments spend one coin of each of them for as long as that coin
is unspent: whatever a node did with the released transaction, it and the
new payment can never both be confirmed. If the released one is confirmed
after all, the new payment is `conflicted` and must be made again (with a
new request id, or the same one: it then returns the transaction that was
confirmed).

**Unconfirmed transactions.** While a transaction of the wallet is
unconfirmed, `gettransaction` and the lists show `broadcast`:

| `broadcast` | Meaning |
|---|---|
| `accepted` | a node has it (it took it, or it answered that it knows it) |
| `unknown` | no node has said so; `broadcast_detail` says what happened last. The daemon keeps trying |
| `rejected` | no node knows it, and a node refused it when it was handed over again (`broadcast_detail` is the rule): it will not confirm as it is. `bumpfee` or `abandontransaction` |

The daemon asks the nodes about its unconfirmed transactions at start,
after every new block, after a reorganisation and every five seconds, and
hands a transaction to them again whenever none of them knows it: a node
keeps its pool in memory only (a restart empties it) and drops a
transaction after 72 hours. `getwalletinfo.unbroadcast` counts the
transactions that are not `accepted`.

**`abandontransaction`** forgets an unconfirmed transaction and frees its
coins. It works only if **every** node the daemon uses answers that it does
not know the transaction; one that a node has in its pool or in a block is
refused (`-5`), and if a node cannot be asked nothing is released (`-1`).
A transaction that was once given to the network can still be confirmed
through nodes the daemon does not use: abandon a withdrawal only together
with its request id, so that the replacement conflicts with it.

**`bumpfee`** replaces a transaction that pays too little. The replacement
must improve the rate of each direct conflict and cover all displaced
fees plus the legacy increment for its size. See the
[replacement rules](../spec/mempool-policy.md).

The command-line wallet follows the same rule: it writes the transaction
into the wallet file before it hands it to the node, reports
`"broadcast": "unknown"` with a warning not to send again when the node did
not answer, and hands its unconfirmed transactions to the node again at
every `sync`.

## 16. Restoring from the recovery phrase

Every key follows from the phrase, so the phrase finds every coin, on one
condition, which is the same for every wallet that derives its addresses:
**it finds a payment only if fewer than `lookahead` addresses in a row
before it were never paid.** The daemon cannot see who was given which
address; it can only look ahead of the last address that was paid.

- The daemon watches `lookahead` addresses (1,000 by default) beyond the
  highest address that was ever paid, and `keypool` beyond the highest that
  was handed out. The watch list is extended whenever the wallet is
  unlocked.
- An exchange hands out addresses that are never paid (customers who never
  deposit). `getwalletinfo.addresses.longest_unpaid_run` is the longest run
  of such addresses in a row so far, and `warnings` says so when it reaches
  `lookahead`. **Keep `lookahead` well above it**, on the running daemon
  (the value is remembered nowhere else) and when you restore. If more than
  1,000 customers in a row may sign up without ever depositing, raise it:
  10,000 costs nothing but 42 bytes and 0.15 to 0.35 s of one core per
  key, once.
- **To restore:** make the wallet file again from the phrase
  (`qubiqoin-wallet-cli restore`), start the daemon on an empty data
  directory with the same or a larger `--lookahead`, and call
  `walletpassphrase` with a timeout long enough for the scan. The first
  scan of a data directory looks for the keys it has, is given more keys
  each time it finds a paid address near the end of its list, and scans
  again from the wallet's birthday until a whole scan ends with a full
  look-ahead of unpaid addresses. `getwalletinfo.first_scan.active` is
  true until then; do not credit or pay out before it is false. If the
  wallet locks meanwhile, `first_scan.waiting_for_keys` and a warning say
  that an unlock is needed.
- After putting back an old copy of the data directory, or after raising
  `lookahead`, call `rescanblockchain`.
- The command-line wallet and the desktop wallet do the same with their
  gap limit in the place of `lookahead` (`--gap-limit` of
  `qubiqoin-wallet-cli new` and `restore`, 20 by default; it is stored in
  the wallet file): the first synchronisation of a new or restored wallet
  file scans again from the birthday whenever it derived keys, until a
  whole pass derives none. Restoring with these programs a phrase whose
  addresses the daemon handed out needs a gap limit above
  `longest_unpaid_run`; use the daemon for such a wallet.
- Deriving a key takes 0.15 to 0.35 s of one core (0.28 and 0.36 s were
  measured on a machine that was busy): a restore of a wallet whose
  highest paid address is the 200,000th derives for two to five hours on
  four cores before it has the last key. That was computed, not run.
- **What the phrase does not bring back:** labels, comments, request ids,
  and which addresses were handed out without ever being paid. A daemon
  restored from the phrase alone hands such addresses out again. Either
  restore from a backup of the wallet file (which records them as of the
  last unlock before the backup), or drop every address `getnewaddress`
  returns that your own database already knows.
- The address that `qubiqoin-wallet-cli new` shows when it creates the
  wallet is recorded in the wallet file, and the daemon does not hand it
  out. In general an address handed out by one program on a wallet file is
  known to the other after the next unlock; do not hand out addresses from
  two programs at the same moment. While the daemon runs, do not use
  `qubiqoin-wallet-cli address` (or any command that writes the file) on
  its wallet file at all: while the daemon is unlocked it holds the wallet
  in memory, and its next save (at a key pool refill) replaces what the
  other program wrote, including the mark of an address it handed out.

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
  daemon; a node that claims a fee is tested through the daemon).
- Reorganisations deeper than six blocks. One of four or more blocks that
  removes a withdrawal, a deposit and an immature reward of the wallet is
  run by `apps/qubiqoin-walletd/tests/reorg.rs`.
- A restore with hundreds of thousands of real keys (the 200,000-address
  measurement uses made-up key ids for all but 24 keys), and a request id
  after a restore.
- A power loss. The crash tests kill the process; the files are flushed
  to disk before they replace the old ones, and on Windows the rename
  itself is not flushed separately.
- A ledger large enough to be archived in a process test: the archive is
  run by unit tests of `ledger.rs` (parts of 500 entries).
- Several nodes that disagree about a transaction (one has it, one refuses
  it).
- The `429` answer over HTTP (the limit on failed attempts is covered by a
  unit test only).
- Incoming unconfirmed transactions are not tracked, so `untrusted_pending`
  is always 0.
- Named parameters are not supported.
