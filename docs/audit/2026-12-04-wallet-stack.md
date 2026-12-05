# Independent audit of the wallet stack, 2026-12-04

Auditor: independent reviewer (did not write the audited code).
Status of the network at the time of the audit: not launched.

## 1. Scope and commit

Commit audited: `c73966163be120beb5bbce14702bb07dcfe53d54ff5ba43f4f4f66e866f38d3a`
(`git rev-parse HEAD` at the end of the audit). The audit started on the
same tree under the hash `3025586c3c7ebcd5e3befab69f34c212399726bd651d195497184a7c32e58266`;
the history was rewritten during the day for the author name only. At both
points `git status` showed no difference between the working tree and
`HEAD` in the five directories in scope other than the new test files of
this audit.

In scope (committed code only):

- `crates/qubiqoin-wallet-core`
- `crates/qubiqoin-client`
- `crates/qubiqoin-light`
- `apps/qubiqoin-walletd`
- `apps/qubiqoin-wallet-cli`

Out of scope: `apps/qubiqoin-wallet` (desktop wallet), the node, the miner,
`qubiqoin-core`, `qubiqoin-crypto`, `qubiqoin-pow` (used, not audited).

Environment: Windows 10.0.26300, Rust 1.98.0, release build, target
directory `.local\audit-target-wallet`. Tests that need a node and a miner
used the prebuilt binaries in `.local\wt-target\release` (the committed node
before its sync fix; its HTTP API is the one the client speaks). Loopback
only, ports 42720 to 42735. Every process the tests started was stopped by
them; this was checked after the last run.

## 2. Method

1. The source was read, not the comments or the test names. For every
   suspicion a test was written that fails while the defect exists and
   passes once it is fixed; nothing in the source was changed.
2. Defect tests are marked `#[ignore = "QBQ-W-n: ..."]`. Tests that confirm
   a property stay enabled.
3. The daemon was tested as a black box: the real `qubiqoin-walletd` binary
   against a real `qubiqoind` and the real miner, with a small proxy written
   for this audit between the daemon and its node. The proxy can (a) pass a
   submission on to the node and lose the answer, (b) answer `GET /v1/fee`
   itself.

New files (nothing else was edited):

| File | Enabled | Ignored (defects) |
|---|---:|---:|
| `crates/qubiqoin-wallet-core/tests/audit_wallet_core.rs` | 6 | 4 |
| `crates/qubiqoin-client/tests/audit_client.rs` | 6 | 0 |
| `crates/qubiqoin-light/tests/audit_light.rs` | 3 | 1 |
| `apps/qubiqoin-walletd/tests/audit_walletd.rs` | 5 | 9 |
| `apps/qubiqoin-wallet-cli/tests/audit_cli.rs` | 1 | 2 (Windows) |

How to run (PowerShell, from the repository root):

```
$env:QUBIQOIN_BIN_DIR = "$env:USERPROFILE\OneDrive\Documents\QUBIQOIN\.local\wt-target\release"
$t = "--test","audit_wallet_core","--test","audit_client","--test","audit_light","--test","audit_walletd","--test","audit_cli"
$p = "-p","qubiqoin-wallet-core","-p","qubiqoin-client","-p","qubiqoin-light","-p","qubiqoin-walletd","-p","qubiqoin-wallet-cli"

# Properties that hold (all pass):
cargo test --release --target-dir .local\audit-target-wallet -j 6 @p @t

# Defects (all fail on the audited commit):
cargo test --release --no-fail-fast --target-dir .local\audit-target-wallet -j 6 @p @t -- --ignored
```

Result lines of the last runs are in section 8.

## 3. What was reviewed and what was not

### Read in full (everything outside `#[cfg(test)]`)

- `qubiqoin-wallet-core/src`: `keys.rs`, `file.rs`, `state.rs`, `wallet.rs`,
  `scan.rs`, `send.rs`, `chain.rs`, `guard.rs`, `qid.rs`, `psqt.rs`,
  `descriptor.rs`, `contracts.rs`, `transfer.rs`, `message.rs`,
  `password.rs`, `error.rs`, `domains.rs`, `lib.rs`.
- `qubiqoin-client/src`: `http.rs`, `source.rs`, `light_source.rs`,
  `private_file.rs`, `error.rs`, `amount.rs`.
- `qubiqoin-light/src`: `client.rs`, `headers.rs`, `names.rs`, `verify.rs`,
  `merkle.rs`, `state.rs`, `source.rs`, `error.rs`, `lib.rs`.
- `qubiqoin-walletd/src`: `server.rs`, `auth.rs`, `config.rs`, `engine.rs`,
  `rpc.rs`, `send.rs`, `signer.rs`, `ledger.rs`, `json.rs`, `error.rs`,
  `main.rs`, `lib.rs`.
- `qubiqoin-wallet-cli/src`: `cli.rs`, `commands.rs`, `main.rs`, `output.rs`.
- Specifications read in full: `docs/spec/wallet-keys.md`,
  `docs/spec/psqt.md`, `docs/integration/walletd.md`, `docs/spec/api.md`
  section 4. `docs/spec/consensus-v1.md`: sections 3 to 7 and 9 to 11.

### Read in part

- `qubiqoin-walletd/src/help.rs`: the first 60 lines (texts of the methods).
- `docs/integration/exchanges.md`: sections 4 (addresses) and 7.3 to 7.4.
- `docs/spec/light-client.md`: sections 3.2, 9 and 10.
- `docs/spec/mempool-policy.md`: the parts on replacement, expiry and
  persistence (it is not in the list of this audit; it was needed for
  QBQ-W-1 and QBQ-W-13).

### NOT reviewed

- `qubiqoin-light/src/flyclient.rs` (sampled proofs). `NodeSource` runs with
  `precheck: false`, so neither the daemon nor the command-line wallet uses
  it; it is still code in scope that nobody looked at in this audit.
- `qubiqoin-light/src/memory.rs` (test utility behind the `testutil`
  feature; only the parts the new tests call were read) and
  `qubiqoin-client/src/lib.rs` beyond its exports.
- The existing tests of the five crates (not read, not relied on, apart from
  the shared fixtures `tests/common/mod.rs` and `tests/devnet/mod.rs` that
  the new tests include).
- `docs/spec/descriptors-and-recovery.md` (not read; `descriptor.rs` and
  `contracts.rs` were read against their own comments only).
- Reorganisations end to end. `scan.rs`, `ledger.rs` and `listsinceblock`
  were read; no test with two nodes and a real reorganisation was written.
  The `removed` array, deep reorganisations (more than 288 blocks) and
  rewards of abandoned blocks are therefore covered by reading only.
- The daemon's Q-ID methods (`name_register` and its background job,
  `name_update`, `name_transfer`, `name_renew`), `walletcreatefundedpsqt`,
  `walletprocesspsqt`, `finalizepsqt`, `sendmany`, `keypoolrefill`: read,
  not exercised by the new tests.
- Contracts, descriptors, the recovery bundle, signed messages, the atomic
  name sale: read, no new tests.
- Zeroisation: by reading only (types and `Debug` implementations). No
  memory inspection. The secret key types and their wiping live in
  `qubiqoin-crypto` and the `fips204`/`fips205` crates, which are out of
  scope.
- TLS: `reqwest` with `rustls` and its default verification is configured;
  no test against a TLS server (wrong certificate, downgrade) was made.
- Unix: nothing was run on Unix. File modes, signals and the `#[cfg(unix)]`
  branches were read only. One Unix test was written and not run
  (`audit_cli.rs`, `the_wallet_file_is_readable_by_its_owner_only`).
- Testnet and mainnet parameters, long chains, performance and memory use
  under load, the `--i-understand-the-risk-bind` path.

## 4. Summary

| Id | Severity | Title |
|---|---|---|
| QBQ-W-1 | high | The daemon answers "the transaction was not sent" for a transaction the node took, forgets it and frees its coins; the retry pays twice |
| QBQ-W-2 | high | A daemon restored from the recovery phrase (or from an older backup) does not find deposits to addresses beyond its first key pool |
| QBQ-W-3 | high | The wallet file grows by 5.5 kB per key; above 256 MiB it is still written and can never be opened again (about 48,000 keys) |
| QBQ-W-4 | medium | In light mode the first node's claimed relay minimum overrides `settxfee`; every send pays what the node names, up to `maxtxfee` |
| QBQ-W-13 | medium | A transaction that left the node's pool (node restart, 72-hour expiry) is never sent again; no method abandons or bumps it |
| QBQ-W-5 | low | A backup to `X` destroys an existing `X.tmp` and can replace a file created meanwhile; `backupwallet` takes any path |
| QBQ-W-6 | low | The expiry of an updated or renewed name record is the node's claim; the daemon and the command-line wallet pay on it |
| QBQ-W-7 | low | An unverified signature pair in a PSQT makes the wallet skip its own key and report success |
| QBQ-W-8 | low | A second daemon started on the same data directory deletes the running daemon's cookie file; nothing locks the directory |
| QBQ-W-9 | low | The daemon reads the whole body (8 MiB) before it checks anything, and never closes a connection that sends no request |
| QBQ-W-10 | low | On Windows the wallet file and the daemon's state files are created with the directory's inherited access list |
| QBQ-W-11 | low | `--out` of the command-line wallet writes over any existing file without asking, the wallet file included |
| QBQ-W-12 | informational | `getbalance` and `listunspent` with a `minconf` above 2^63 count every coin |

Critical: 0. High: 3. Medium: 2. Low: 7. Informational: 1.

## 5. Findings

### QBQ-W-1: a failed-looking submission is declared "not sent"

- **Severity: high.** Direct loss of funds for an exchange (a withdrawal is
  paid and reported as failed); it needs a fault between daemon and node, or
  in light mode a hostile node, which can cause it at will.
- **Where:** `apps/qubiqoin-walletd/src/engine.rs` lines 688 to 716
  (`Core::finish`), with `crates/qubiqoin-client/src/error.rs` lines 81 to 89
  (every error that is not a rejection becomes `Unavailable`) and
  `crates/qubiqoin-client/src/source.rs` line 903 (`submit`).
- **Description.** After signing, `finish` hands the transaction to the
  node. If the answer is anything but success or a rejection (a timeout, a
  closed connection, any 5xx, a malformed answer), the daemon asks
  `GET /v1/tx/{txid}` three times within one second. If no answer says the
  transaction is known, it returns `-1 "the transaction was not sent: ..."`,
  drops the reservation of the coins and records nothing: the transaction is
  not in `pending`, not in `listtransactions`, not known to
  `gettransaction`. Whether the node took the transaction is not known at
  that point. The node may have it (the request arrived, the answer was
  lost), and a hostile node can say anything and relay the transaction
  anyway.
- **How to reproduce.** `audit_walletd.rs`,
  `a_send_that_is_reported_as_failed_was_not_sent`. The proxy forwards
  `POST /v1/tx` to the node, answers the daemon 503 and answers
  `GET /v1/tx/..` 503 while the send runs. Recorded on the audited commit:

  ```
  sendtoaddress answered error -1 "the transaction was not sent: the node answered 503 busy"
  and freed the coins (balance 589925512 before, 589925512 after the error, every coin
  spendable: true), while the node had taken the transaction (1 submission(s) accepted).
  Two blocks later the address had received 20000000 qubit. The retry succeeded: true;
  the address then had 40000000 qubit for one withdrawal of 20000000.
  ```

- **Impact.** The exchange is told a withdrawal failed. If it retries, or
  credits the customer back, the customer has the money twice. The advice of
  `exchanges.md` 7.4 ("do not retry one whose outcome you do not know: look
  it up with `listtransactions` first") does not help: the daemon states the
  outcome as known, and `listtransactions` shows nothing until the
  transaction is in a block. Until then the freed coins are chosen for other
  withdrawals, which then conflict with the forgotten transaction. In light
  mode a node operator who is also a customer can do this on every
  withdrawal.
- **Recommended fix.** Record the transaction as pending and keep its coins
  reserved *before* it is handed to any node (as Bitcoin Core commits to the
  wallet before it relays). After that, a submission failure that is not an
  explicit rejection is not a failure of the send: return the txid, keep the
  transaction pending and hand it to the node again later (see QBQ-W-13).
  Only an explicit rejection by every node asked releases the coins. Never
  word an unknown outcome as "was not sent". The command-line wallet has the
  same order of steps (`commands.rs` line 390, `Wallet::broadcast`): fix it
  in `Wallet::broadcast` so both are covered.

### QBQ-W-2: a restored daemon sees only the first key pool

- **Severity: high.** After the disaster the recovery phrase exists for, the
  shipped software does not find customer deposits or the coins they hold;
  nothing is lost cryptographically, but the daemon cannot see or spend them
  and no method makes it look again.
- **Where:** `apps/qubiqoin-walletd/src/signer.rs` lines 153 to 180
  (`export`), `apps/qubiqoin-walletd/src/engine.rs` lines 376 to 418
  (`apply_keys`), `crates/qubiqoin-wallet-core/src/wallet.rs` lines 525 to 528
  (`ensure_keys` does nothing without the master seed) and 781 to 814
  (`extend_watch_only` adds keys without scanning again),
  `apps/qubiqoin-walletd/src/rpc.rs` line 379 (`getnewaddress`).
- **Description.** The daemon scans with a watch-only wallet that holds an
  explicit list of keys. On the first unlock it receives
  `max(keypool, keys cached in the wallet file)` keys per chain. A
  watch-only wallet cannot derive keys, so the look-ahead that `scan.rs`
  extends during a scan does not exist here: blocks are scanned with the
  keys the list had at that moment. Later unlocks and refills add keys
  (`extend_watch_only`), and the blocks already scanned are never looked at
  again; the daemon has no rescan method. In normal operation this is
  invisible because every address is in the list before it is handed out.
  It breaks on restore: a wallet file made again from the phrase
  (`qubiqoin-wallet-cli restore`) caches the gap limit of 20 keys, a backup
  caches the keys that existed when it was made, and a fresh data directory
  starts from that. Independently, the daemon hands out any number of unused
  addresses in a row (30 in the test, with a gap limit of 3), so a restore
  with the command-line wallet, which does stop at the gap limit, misses
  them as well. `walletd.md` section 11 says "one backup stays valid for
  addresses created later" and `exchanges.md` section 4 says "one backup
  covers addresses created later"; neither holds for the daemon.
- **How to reproduce.** `audit_walletd.rs`,
  `a_daemon_restored_from_the_recovery_phrase_finds_every_deposit`. A daemon
  (key pool 6) hands out 30 addresses; deposits go to addresses 1, 2 and 28.
  A second daemon is started on a fresh data directory over a wallet file
  created from the same entropy with the default gap limit of 20, unlocked
  twice and left to scan. Recorded:

  ```
  the daemon over the restored wallet file reports 299851024 qubit in 2 coin(s); the
  original reports 549851024 qubit in 3 coin(s). The deposit of 250000000 qubit to the
  28th address is missing.
  ```

  With the defaults (key pool 100, gap limit 20) the boundary is the 101st
  address.
- **Impact.** An exchange that loses its wallet file and data directory and
  restores from the phrase sees the deposits to its first 100 addresses
  only. Every later customer deposit, and the balance on those addresses, is
  absent from `getbalance`, `listunspent` and `listsinceblock`, and cannot be
  withdrawn. The operator has no documented way out.
- **Recommended fix.** Give the watch-only scan a look-ahead it can extend:
  when a block pays a key within the last N of the list while the daemon is
  locked, stop the scan at that block and report that an unlock is needed
  (or keep N of at least the key pool beyond the highest used key and scan
  again from the first block that used a key near the end). Scan again from
  the birthday whenever `apply_keys` adds keys to a wallet that has already
  scanned. Add `rescanblockchain`. Bound the unused addresses the daemon
  hands out in a row, or record the highest index handed out in the wallet
  file at every refill and document that a backup older than that does not
  cover later addresses. Correct the two documents.

### QBQ-W-3: a wallet file above 256 MiB is written and never opens again

- **Severity: high.** Certain at a modest size (about 48,000 addresses and
  change keys); when it happens every unlock fails and no withdrawal can be
  made until the software is changed.
- **Where:** `crates/qubiqoin-wallet-core/src/file.rs` line 47
  (`MAX_FILE_BYTES`), lines 245 to 247 and 307 to 314 (the limit on reading),
  line 223 (`seal`) and line 385 (`write_atomic_fault`): no limit on
  writing. `crates/qubiqoin-wallet-core/src/state.rs` lines 157 to 175
  (`KeyEntry` stores the 2,657-byte public bundle as hexadecimal text).
  `apps/qubiqoin-walletd/src/signer.rs` lines 96 and 176 to 178 (every
  unlock opens the file; every refill that derived keys saves it).
- **Description.** Every derived key is cached in the JSON state with its
  public key bundle: 5,563 bytes per key in the file (measured). The file is
  rewritten in full on every save. `Wallet::open` refuses a file above
  256 MiB before any other work; `Wallet::save` has no such check. The first
  save after the limit succeeds, replaces the last file that could be
  opened, and from then on `Wallet::open` answers "wallet file: file too
  large". 268,435,456 / 5,563 = 48,253 keys (receive and change together).
  The daemon derives and saves keys on every unlock and refill, and each
  withdrawal takes a change key.
- **How to reproduce.** `audit_wallet_core.rs`:
  `what_a_cached_key_costs_in_the_wallet_file` (enabled; run it with
  `-- --nocapture`, it prints `5563 bytes per cached key; 48253 keys fill
  the 268435456 bytes Wallet::open accepts`) and
  `a_wallet_file_that_was_saved_can_be_opened_again`
  (ignored; the state is inflated through labels because deriving 48,000
  keys takes two hours):

  ```
  the wallet wrote a file of 270599882 bytes and now refuses to open it: Some(File("file too large"))
  ```

- **Impact.** An exchange with one deposit address per customer reaches
  48,000 keys early. From that moment `walletpassphrase` fails (`-4`), the
  daemon cannot sign, and the hot wallet's funds are out of reach until a
  patched binary exists. Restoring from the phrase does not help: the next
  unlock derives the same keys and writes the same file. Well before the
  limit every refill writes hundreds of megabytes. Not measured, by the same
  reading: the daemon's own `wallet-state.qbq` goes through the same
  container (history is never pruned) and `ledger.json` is rewritten in full
  after every block.
- **Recommended fix.** Do not store public bundles that can be derived
  again; keep the key id and the commitment (73 bytes instead of 5,563), or
  move the cache out of the encrypted file. Make reading and writing agree:
  refuse to save what could not be opened (and keep the old file), and lift
  or remove the reading limit for the wallet's own file. Write only what
  changed.

### QBQ-W-4: a node's claimed relay minimum overrides the operator's fee rate

- **Severity: medium.** In light mode one untrusted node decides the fee of
  every withdrawal, bounded only by `maxtxfee` (1 QBQ by default, about
  2,700 times the usual fee); in local mode the node is the operator's own.
- **Where:** `apps/qubiqoin-walletd/src/engine.rs` lines 513 to 523
  (`fee_rate`: `self.tx_fee.max(floor)` with `floor` from the node),
  `crates/qubiqoin-client/src/source.rs` lines 891 to 899 (`fee_estimate`
  takes the first usable node's answer), `apps/qubiqoin-wallet-cli/src/commands.rs`
  lines 285 to 294.
- **Description.** The fee estimate is correctly labelled a claim
  (`Verification::Claim`), and then used as it is. `settxfee` does not bound
  it: the daemon pays `max(settxfee, min_relay)` and `min_relay` is the
  node's word. With several nodes the first one decides; there is no
  comparison and no median. A high rate also raises the dust threshold the
  wallet computes, so change below it is added to the fee.
- **How to reproduce.** `audit_walletd.rs`,
  `a_node_cannot_raise_the_fee_above_the_rate_the_operator_set`. The daemon
  runs with `--mode light`; the operator calls `settxfee 0.00001000`; the
  proxy answers `GET /v1/fee` with a relay minimum of 0.01 QBQ per 1000
  bytes. Recorded:

  ```
  settxfee was 1000 qubit per 1000 bytes (37203 qubit for this transaction of 37203 bytes);
  the node claimed a relay minimum of 1000000 and the daemon paid a fee of 69962756 qubit
  (1880 times as much)
  ```

  (0.37 QBQ by size plus 0.33 QBQ of change that fell below the inflated
  dust threshold.)
- **Impact.** A hostile or broken node in light mode makes every withdrawal
  cost up to 1 QBQ in fees (they go to the reward pool, so to miners). With
  a claim above the ceiling every send fails instead (`-4`), which stops
  withdrawals.
- **Recommended fix.** Treat `settxfee` as the rate, not as a lower bound:
  if the node's minimum is higher, fail with an error that says so. Add a
  maximum fee *rate* (Bitcoin Core's `maxfeerate`) with a default a few
  times the consensus-default relay minimum, and apply it to the estimate in
  both modes. With several nodes take the median of their answers. Compute
  the dust threshold from the relay minimum the software knows, not from the
  rate of this transaction.

### QBQ-W-13: unconfirmed transactions are never sent again

- **Severity: medium.** Withdrawals stall for ever with their coins locked
  after a routine event (a node restart), without any method to recover; no
  funds are lost.
- **Where:** `apps/qubiqoin-walletd/src/engine.rs` lines 463 to 471 (`tick`
  calls `rebroadcast` only after a reorganisation);
  `apps/qubiqoin-walletd/src/rpc.rs` lines 943 to 960 (no method abandons,
  bumps or resends; `Wallet::abandon_pending` and `Wallet::plan_fee_bump`
  exist in the library and are not reachable).
- **Description.** A node keeps unconfirmed transactions in memory only and
  drops them after 72 hours (`mempool-policy.md`). The daemon keeps its own
  transaction as pending, with its inputs reserved, until it sees it in a
  block. Nothing sends it again, on a timer, on a new block or at start.
  `exchanges.md` 7.3 says a dropped transaction "can simply be sent again"
  and that replacement is the way "to bump a stuck withdrawal"; the daemon
  offers neither.
- **How to reproduce.** `audit_walletd.rs`,
  `a_transaction_the_node_forgot_is_sent_again`. A send is accepted, the
  node is stopped and started, three blocks are mined. Recorded:

  ```
  the node restarted with the daemon's transaction in its pool. Four seconds (thirteen poll
  intervals) later the node had it again: false. Three blocks later the daemon reports 0
  confirmations, the node knows the transaction: false, and 1 output(s) of the wallet are
  listed as not spendable.
  ```

  (The output that is not spendable is the change of the stalled
  transaction.)

- **Impact.** On a network with other nodes a relayed transaction usually
  survives in their pools. It does not survive when it was not relayed yet,
  when the fee was too low for 72 hours, or on a single node. The exchange
  holds a txid that never confirms; the inputs (whole coins, not the amount)
  stay unspendable and any change stays counted in `getbalance`. The only
  way out today is to delete the daemon's state and scan again.
- **Recommended fix.** Hand every pending transaction to the node again
  whenever the node does not know it (at start, after each new block, on a
  timer). Expose `abandontransaction` and a fee bump (`bumpfee`).

### QBQ-W-5: the backup path destroys and overwrites

- **Severity: low.** Needs RPC credentials or the user's own command, and a
  file with a colliding name; what is lost is that other file.
- **Where:** `crates/qubiqoin-wallet-core/src/file.rs` lines 419 to 424
  (`write_new`), 385 to 415 (`write_atomic_fault`), 341 to 358
  (`open_private` truncates); `apps/qubiqoin-walletd/src/rpc.rs` lines 804
  to 823 (`backupwallet`).
- **Description.** `write_new(X)` checks that `X` does not exist, then
  writes `X.tmp` (created or truncated) and renames it over `X`. (a) An
  existing file `X.tmp` is destroyed. (b) A file created at `X` between the
  check and the rename is replaced, so "a backup is never written over an
  existing file" (`wallet-keys.md` section 5) is a race, not a guarantee.
  (c) `backupwallet` passes any path the caller names, absolute or relative
  to the daemon's working directory, and works while the wallet is locked.
- **How to reproduce.** `audit_wallet_core.rs`:
  `a_backup_leaves_every_existing_file_alone` ("export_backup returned
  Ok(()) and the neighbouring file is now None") and
  `a_backup_never_replaces_a_file_that_appeared_meanwhile` ("write_new
  returned Ok(()); the file that appeared at the destination is now 50331648
  bytes"). `audit_walletd.rs`: `backupwallet_leaves_every_existing_file_alone`
  (`backupwallet` answered `null` and `report.qbq.tmp` was gone).
- **Impact.** Whoever holds the RPC credentials, also of a locked daemon,
  can destroy any file named `*.tmp` that the daemon's user may write and
  can place a copy of the encrypted wallet file (it holds the phrase,
  protected by the password alone) in any directory, for example one that
  is shared or backed up elsewhere. A user's own backup can silently replace
  a file.
- **Recommended fix.** Create the destination itself with `create_new`
  (`O_EXCL`), write and flush it, and remove it on failure; no temporary
  name and no rename for a file that must be new. Use a random temporary
  name for atomic replacement elsewhere. Consider restricting `backupwallet`
  to a configured backup directory.

### QBQ-W-6: a node's claim about a name's expiry decides a payment

- **Severity: low.** In light mode a node can make an expired name resolve
  (or an active one not resolve); the payment then goes to the target the
  last owner set, not to an address of the node's choice.
- **Where:** `crates/qubiqoin-light/src/names.rs` lines 404 to 425 (the
  "plausible" check: for an UPDATE only `expiry >= height`), 448 to 461 and
  469 to 480 (`derive_lifetime` gives up when no source serves inclusion
  proofs); `crates/qubiqoin-client/src/light_source.rs` (no `tx_proof`: the
  node API has no such route); `crates/qubiqoin-client/src/source.rs` lines
  859 to 888 (`resolve_name` computes the state from that expiry and drops
  `expiry_derived`); `apps/qubiqoin-walletd/src/rpc.rs` lines 399 to 425 and
  `apps/qubiqoin-wallet-cli/src/commands.rs` lines 258 to 270 (pay if
  `Active`).
- **Description.** For a record whose last operation is an UPDATE or a
  RENEW the registration height and the expiry are taken from the node
  unless the history can be followed back with inclusion proofs. The only
  source a wallet has, the HTTP source, serves none, so in practice the
  expiry of every transferred, updated or renewed name is a claim. The light
  client marks it (`VerifiedRecord::expiry_derived == false`) and still
  reports the level `CurrentSinceRecord`; the client crate drops the mark,
  and the daemon and the command-line wallet decide "active, pay" from it.
  `walletd.md` section 9 ("a name that ... has expired or is in its grace
  period is refused") therefore rests on the node's word in light mode.
- **How to reproduce.** `audit_light.rs`,
  `an_expired_name_does_not_resolve_because_a_server_says_so`:

  ```
  at height 100 the name (expiry 74, grace until 94) resolves to Some("7272...72") with state
  Active at level CurrentSinceRecord; the record's expiry 139 was the server's claim
  ```

  The enabled tests of the same file show that the lie is caught when proofs
  are served, and that a stale or made-up record is caught by the filter
  scan.
- **Impact.** A customer withdrawal to `name.q` is paid although the name
  has expired; the money goes to whoever the former owner pointed it at.
- **Recommended fix.** Derive the lifetime without inclusion proofs: the
  client already fetches whole blocks, and each earlier operation is in the
  block of the output the later one spends (the height is in the node's
  answer for that output and is checked by the block). Until the lifetime is
  derived, do not resolve: report a level below `CurrentSinceRecord` and let
  the daemon refuse to pay. Carry `expiry_derived` through
  `ResolvedName`.

### QBQ-W-7: a forged signature entry silences the honest signer

- **Severity: low.** A participant of a multi-party signing, or whoever
  carries the PSQT, can stop it; no funds move.
- **Where:** `crates/qubiqoin-wallet-core/src/wallet.rs` lines 1326 to 1342
  (`sign_psqt`: entries with both components count as complete) and line
  1190 (`review_psqt`); `psqt.rs` lines 732 to 748 (`add_signature` refuses
  to replace an entry that has both components).
- **Description.** `Psqt::check` and `combine` do not verify signatures
  (only `inspect` and `finalize` do). `sign_psqt` counts every entry with
  two components towards the threshold and skips those keys. A PSQT with 37
  kB of arbitrary bytes in the slot of the wallet's key is "signed":
  `sign_psqt` returns `Ok` with zero signatures, `walletprocesspsqt` returns
  `complete: false` without an error, and `finalize` fails. The wallet has
  no way to replace the entry.
- **How to reproduce.** `audit_wallet_core.rs`,
  `a_forged_signature_entry_does_not_stop_the_wallet_from_signing`:
  "sign_psqt returned Ok with 0 signature(s) added and the PSQT is not
  complete".
- **Impact.** A cold-storage refill (2-of-3) can be blocked by one
  participant or by a tampered file, and the signer gets no message that
  says why.
- **Recommended fix.** In `sign_psqt` and `review_psqt` verify every
  complete pair before counting it; drop or replace a pair that does not
  verify and say so in the report. Let `add_signature` replace an entry that
  does not verify. Let `finalize` skip invalid entries when enough valid
  ones remain.

### QBQ-W-8: a second start deletes the running daemon's cookie

- **Severity: low.** An operator mistake (or a supervisor that starts the
  service twice) cuts every cookie client off until the daemon is restarted.
- **Where:** `apps/qubiqoin-walletd/src/auth.rs` lines 85 to 104
  (`with_cookie` removes the cookie it finds), `apps/qubiqoin-walletd/src/server.rs`
  lines 313 to 329 (the cookie is written before the port is bound and
  removed when binding fails). Nothing locks the data directory.
- **How to reproduce.** `audit_walletd.rs`,
  `a_second_start_does_not_take_the_running_daemons_cookie`: the second
  process exits with code 1 and "the cookie file of the running daemon is
  gone".
- **Impact.** Clients that read the cookie file get no credentials. With
  another `--rpcport` the second daemon would start and two processes would
  write the same state files; that was not run.
- **Recommended fix.** Take an exclusive lock file in the data directory
  first and refuse to start without it; bind the port before the cookie is
  touched.

### QBQ-W-9: body before authentication, and no time limit

- **Severity: low.** A program on the same computer without credentials can
  exhaust the daemon's memory or its connections; the interface is on
  loopback by default.
- **Where:** `apps/qubiqoin-walletd/src/server.rs` line 125 (the handler
  takes `body: Bytes`, so the body is read before the `Origin`, `Host` and
  credential checks of lines 128 to 165), lines 196 to 203 (no timeout and
  no concurrency limit on the router), line 404 (`axum::serve`).
- **How to reproduce.** `audit_walletd.rs`:
  `a_request_without_credentials_is_refused_before_its_body_is_read` (five
  seconds after the head of a request without credentials and with
  `Content-Length: 8000000` there was no answer) and
  `a_connection_that_sends_no_complete_request_is_closed` (a connection that
  sent a request line and one header was still open after 45 seconds).
- **Impact.** Each such connection holds up to 8 MiB and a socket for as
  long as its sender likes. With `--i-understand-the-risk-bind` this is
  reachable from the network.
- **Recommended fix.** Check `Origin`, `Host` and `Authorization` from the
  headers in a layer before the body is read; add a header and a body read
  timeout, a limit on concurrent connections, and a much smaller body limit
  for requests without valid credentials.

### QBQ-W-10: Windows: the wallet file is not restricted to its owner

- **Severity: low.** Other accounts of the same computer can read the
  encrypted wallet file and the daemon's plain `ledger.json` when the
  directory lets them; the wallet file is still protected by its password.
- **Where:** `crates/qubiqoin-wallet-core/src/file.rs` lines 351 to 358
  (`open_private` for platforms other than Unix sets nothing). The phrase
  file, the cookie and `state.key` go through
  `qubiqoin-client/src/private_file.rs` and are restricted.
- **How to reproduce.** `audit_cli.rs` (Windows),
  `the_wallet_file_is_readable_by_its_owner_only`: in a directory that grants
  read access to the group Users, `new` leaves the phrase file restricted
  and the wallet file with `BUILTIN\Users:(I)(RX)` and every other inherited
  entry.
- **Impact.** `walletd.md` section 13 asks for a data directory "readable by
  that user only" and the software neither makes nor checks that on Windows.
  A directory outside the user profile is readable by every local account by
  default: the history, addresses and labels in `ledger.json` are plain
  text, and the wallet file can be copied for offline guessing.
- **Recommended fix.** Create wallet and state files through the same
  owner-only routine as the cookie, and have the daemon refuse (or warn) at
  start when its data directory is readable by others.

### QBQ-W-11: `--out` overwrites any file

- **Severity: low.** A slip of the user destroys a file, in the worst case
  the wallet file (recoverable only from the phrase or a backup).
- **Where:** `apps/qubiqoin-wallet-cli/src/commands.rs` lines 315 to 318
  (`write_text` is `std::fs::write`), used by `psqt create|sign|combine|finalize
  --out`, `name offer --out`, `sign-message --out`.
- **How to reproduce.** `audit_cli.rs`,
  `an_output_file_option_does_not_destroy_the_wallet_file`:
  "`psqt combine --out <the wallet file>` ended with exit code Some(0) and
  the wallet file no longer opens: Some(File("not a file of this kind"))".
- **Recommended fix.** Refuse to write over an existing file unless a
  `--force` is given (as `new`, `restore` and `backup` already refuse), and
  always refuse the wallet file and its `.headers` file. `psqt sign` without
  `--out` replaces its input by design; write that one atomically.

### QBQ-W-12: `minconf` above 2^63

- **Severity: informational.** Wrong answer to a request nobody should send.
- **Where:** `apps/qubiqoin-walletd/src/rpc.rs` lines 475 and 537
  (`minconf as i64`, `maxconf as i64`).
- **How to reproduce.** `audit_walletd.rs`,
  `an_impossible_minconf_counts_no_coin`: `getbalance "*" 18446744073709551615`
  returned the whole balance (6.5 QBQ) and `listunspent 9223372036854775808`
  listed all three coins.
- **Recommended fix.** Compare as `u64`, or refuse a count above `i64::MAX`
  with `-8`.

## 6. Properties checked and found to hold

Each line names the test that is the evidence. All of them pass.

Wallet file and keys (`audit_wallet_core.rs`):

- The header of the wallet file is authenticated. Changing `m_cost`,
  `t_cost` or `p_cost` to other values inside the accepted bounds, or one
  bit of the salt, the nonce or the ciphertext, gives the same error as a
  wrong password; the parameters cannot be lowered by editing the file.
  Truncation at every offset of the header and at every 1009th offset after
  it is an error and never a panic. Six saves gave six different nonces
  under the same salt. The file contains the magic and the parameters and
  not the entropy, an address, a label or a field name.
  (`the_wallet_file_header_is_authenticated_and_nonces_are_fresh`)
- Derivation tags of 1,134 paths (three networks, tricky account and index
  values such as 1/11 and 11/1, six purposes) are pairwise different and
  none continues another; passphrase, network and purpose each change the
  key seed. (`derivation_tags_of_different_paths_differ`)
- The phrase parser returned an error without a panic for about 3,300
  malformed inputs (random token soup, 10 MB of one letter, look-alike
  characters, one changed character at every position of a valid phrase),
  accepted only the valid phrase, and no error contained a word.
  (`the_phrase_parser_does_not_panic_and_does_not_echo`)
- PSQT decoding: 6,000 mutations of a real PSQT never panicked; every
  mutation that still decoded encoded back to the same bytes (one encoding
  per PSQT). A PSQT that states another amount for one of the wallet's coins
  is not signed, and a flag other than ALL is refused by default.
  (`psqt_decoding_is_strict_and_a_lying_psqt_is_not_signed`)
- The fee of a plan is the size times the rate plus at most a dust-sized
  surplus, and never above the ceiling: a rate that would exceed it fails.
  (`the_fee_of_a_plan_is_bounded`)

Node client (`audit_client.rs`):

- A redirect is not followed (the second server saw no request).
  (`a_redirect_is_not_followed`)
- An answer with a declared length of 10 GB is refused at once; an endless
  body is cut at the limit of its kind. (`an_oversized_answer_is_refused_without_being_read_to_its_end`)
- A server that does not answer costs the configured timeout and is not
  counted as a fault. (`a_server_that_does_not_answer_costs_the_timeout_and_no_more`)
- Seventeen malformed bodies (wrong types, negative and overflowing
  numbers, 200,000 nested brackets, invalid UTF-8, truncated JSON) against
  eleven routes: errors, no panic. (`malformed_answers_are_errors_and_never_panics`)
- Node URLs with credentials, a query, a fragment or another scheme are
  refused; `127.0.0.1.example.org` is not loopback; the mode that trusts a
  node's state is refused for a remote node and for two nodes; the remote
  mode reports the fee estimate and node state as a claim.
  (`node_addresses_and_modes_are_checked`)
- Amounts: 20,000 random values and every power of ten format and parse
  back exactly; 22 malformed texts (exponent, sign, separators, a ninth
  digit, non-ASCII digits, above the supply) are refused with the right
  error. (`amounts_are_exact_in_both_directions`)

Light client (`audit_light.rs`):

- A node that answers with the record from before a transfer cannot make
  the client resolve to the old target: the filters after the record show
  the UPDATE. (`a_stale_record_is_superseded_by_the_filter_scan`)
- A record that is not in the block named, is not a NAME output for the
  name, or is a registration with a wrong expiry drops the node.
  (`a_made_up_record_drops_the_server`)
- With inclusion proofs a false expiry is caught and the node is dropped.
  (`a_claimed_expiry_is_checked_when_inclusion_proofs_are_served`)

By reading (no new test): every header from genesis is checked with the
consensus code, proof of work included, before anything is stored; a chain
replaces the stored one only with strictly more verified work; filters,
blocks and payout lists are checked against verified headers and a missing
one stops the scan instead of being skipped; the inclusion proof fixes its
shape from the leaf count the root commits to.

Daemon (`audit_walletd.rs`, one run against a real node and miner):

- No credentials and wrong credentials: 401. A `Host` that is not this
  computer: 403. Any `Origin`: 403. `GET`: refused. A send while locked:
  `-13`. A wrong passphrase: `-14`. (`the_http_surface_refuses_what_it_should`)
- Thirteen malformed amounts (`"1e-8"`, `"-0.1"`, nine fractional digits,
  above the supply, `"0x10"`, a leading space, a comma, empty, `true`,
  `null`, an array, `-1`, `1e-9`) each give `-3`; a mainnet address and an
  address with a wrong checksum give `-5`; the balance did not change.
  (`malformed_amounts_and_foreign_addresses_send_nothing`)
- Two `sendtoaddress` calls at the same moment both succeeded, with
  different transactions and disjoint inputs.
  (`two_sends_at_the_same_moment_spend_different_coins`)
- `backupwallet` to an existing file gives `-4` and leaves it untouched.
  (`backupwallet_does_not_write_over_an_existing_file`)
- A send 2.5 seconds after `walletpassphrase ... 1` gives `-13` and
  `unlocked_until` is 0; no log of any daemon of the run contains the wallet
  password. (`the_wallet_locks_itself_and_the_password_is_not_logged`)

Command-line wallet (`audit_cli.rs`):

- `new` without a terminal and without `--phrase-out`, or without a
  password source, creates nothing and exits with 1. There is no password or
  phrase option (exit 2). The phrase file is owner-only. No output of `new`,
  `address`, `info`, `mining-address`, `descriptor key`, `backup`, `restore`
  or of a failed open contains a token of the phrase, its entropy or the
  password. Neither `new` nor `backup` writes over a file. A phrase file
  with one wrong number is refused without echo; the right one restores the
  same wallet id. (`secrets_stay_out_of_output_arguments_and_errors`)

## 7. Unproven suspicions

These come from reading only. None was demonstrated.

1. **Transaction Guard as a way to block withdrawals.** `guard.rs` lines 189
   to 211 report `AddressPoisoning` (severity danger) when a destination
   shares four leading and four trailing characters of the variable part
   with an address the wallet paid before; `send.rs` line 178 makes every
   danger a refusal, and the daemon has no override and no method to edit
   `paid_addresses`. A commitment is the hash of a policy, and a policy can
   hold arbitrary 32-byte key ids, so a look-alike of a chosen address costs
   about 2^40 hashes. Someone who withdraws a small amount to such a
   look-alike first would make the daemon refuse the real address from then
   on. Not demonstrated: the search was not run.
2. **The stored header chain is trusted on load.** `state::load` is called
   with `verify_at: None` (`client.rs` line 177): links and a checksum, no
   proof of work, and the total work is recomputed from the stored
   difficulty fields. Whoever can write `headers.dat` (or `<wallet>.headers`
   next to a wallet file that is carried around) can give the client a chain
   without work that no honest chain will ever outweigh. Together with a
   node under the same control this is a forged chain; alone it stops
   synchronisation. Not demonstrated.
3. **Windows: the owner-only files are restricted after they are created.**
   `private_file.rs` lines 58 to 91 create the file with the inherited
   access list and then run `icacls`. A handle opened by another account in
   between stays valid and can read what is written afterwards. Needs a
   directory other accounts can read and a process that watches it.
4. **A partial header download looks like a reorganisation.** If the header
   file is deleted and the first download stops part of the way
   (`client.rs`, `download`: what was verified so far is kept), the wallet's
   last blocks are above the verified tip, `follow_reorganisation`
   (`scan.rs` lines 103 to 133) rewinds, and `ledger.rs` line 329 records
   those blocks as abandoned: `listsinceblock` would list their deposits in
   `removed` although nothing was reorganised. They come back when the
   download completes. Not run.
5. **A foreign transaction broadcast through the wallet can stay pending for
   ever.** `scan.rs` lines 526 to 534 mark a pending transaction as
   conflicted only when the conflicting transaction touches the wallet. A
   cold-storage refill sent with `finalizepsqt ... true` and then
   double-spent by its senders stays `Broadcast`; the command-line wallet's
   `unconfirmed` balance would count it for ever (the daemon's balance does
   not).
6. **The command-line wallet has the order of QBQ-W-1.** `commands.rs` line
   390: an error from `broadcast` leaves nothing recorded although the node
   may have the transaction. Not run for the command-line wallet.
7. **Importing a recovery bundle replaces secrets.** `contracts.rs` lines
   530 to 534 insert the bundle's secrets over existing ones with the same
   identifier. A bundle from someone else with its own password could
   replace the salt of an open name pre-commitment.
8. **Guessing `rpcpassword`.** Eight failed attempts in flight, each
   answered after 250 ms: about 32 guesses per second for ever, no lock-out
   and no log line for a failed attempt. Irrelevant for the cookie (256
   bits), relevant for a weak configured password on a published port.
9. **Plain HTTP to a remote node.** `http://` is accepted for any host. In
   light mode what cannot be verified (fee, "unspent", the submission) can
   then be altered on the network, without a warning.
10. **No checkpoint.** A light client whose only node is hostile accepts,
    on its first synchronisation, any chain with valid proof of work from
    genesis. The specification says so; it is listed because exchanges are
    told that light mode verifies the node.

## 8. Test results

Last runs on the audited commit (Windows, release), after `rustfmt` on the
five new files. `cargo fmt --check` and
`cargo clippy --release --all-targets -- -D warnings` pass for the five
crates with the new files (the `#[cfg(unix)]` test was not compiled).
Enabled tests:

```
audit_client:      test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
audit_light:       test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out
audit_cli:         test result: ok. 1 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out
audit_wallet_core: test result: ok. 6 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out
audit_walletd:     test result: ok. 5 passed; 0 failed; 9 ignored; 0 measured; 0 filtered out
```

Defect tests (`-- --ignored`):

```
audit_light:       test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out
audit_cli:         test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 1 filtered out
audit_wallet_core: test result: FAILED. 0 passed; 4 failed; 0 ignored; 0 measured; 6 filtered out
audit_walletd:     test result: FAILED. 0 passed; 9 failed; 0 ignored; 0 measured; 5 filtered out
```

| Finding | Test |
|---|---|
| QBQ-W-1 | `audit_walletd::a_send_that_is_reported_as_failed_was_not_sent` |
| QBQ-W-2 | `audit_walletd::a_daemon_restored_from_the_recovery_phrase_finds_every_deposit` |
| QBQ-W-3 | `audit_wallet_core::a_wallet_file_that_was_saved_can_be_opened_again` |
| QBQ-W-4 | `audit_walletd::a_node_cannot_raise_the_fee_above_the_rate_the_operator_set` |
| QBQ-W-5 | `audit_wallet_core::a_backup_leaves_every_existing_file_alone`, `audit_wallet_core::a_backup_never_replaces_a_file_that_appeared_meanwhile`, `audit_walletd::backupwallet_leaves_every_existing_file_alone` |
| QBQ-W-6 | `audit_light::an_expired_name_does_not_resolve_because_a_server_says_so` |
| QBQ-W-7 | `audit_wallet_core::a_forged_signature_entry_does_not_stop_the_wallet_from_signing` |
| QBQ-W-8 | `audit_walletd::a_second_start_does_not_take_the_running_daemons_cookie` |
| QBQ-W-9 | `audit_walletd::a_request_without_credentials_is_refused_before_its_body_is_read`, `audit_walletd::a_connection_that_sends_no_complete_request_is_closed` |
| QBQ-W-10 | `audit_cli::the_wallet_file_is_readable_by_its_owner_only` (Windows) |
| QBQ-W-11 | `audit_cli::an_output_file_option_does_not_destroy_the_wallet_file` |
| QBQ-W-12 | `audit_walletd::an_impossible_minconf_counts_no_coin` |
| QBQ-W-13 | `audit_walletd::a_transaction_the_node_forgot_is_sent_again` |

Notes on the tests:

- `audit_wallet_core::a_wallet_file_that_was_saved_can_be_opened_again`
  needs about 1.5 GB of memory and writes a 258 MiB file to the temporary
  directory.
- `audit_walletd` runs one story of about 70 seconds whatever subset of its
  tests is selected.
- `audit_cli::the_wallet_file_is_readable_by_its_owner_only` has a Unix
  variant that is enabled (it is expected to pass: the file is created with
  mode 0600). It was neither compiled nor run by this audit: if it fails on
  a Unix CI, that is a result, not a known one.
- The defect tests accept every fix this report recommends (for example a
  send that is refused instead of overpaying passes QBQ-W-4). The enabled
  tests assert nothing that a fix would change.
- Where section 6 says "1,134 paths" or "about 3,300 inputs" the number is
  what the test iterates over, not a measured coverage figure.

## 9. Resolution

Written on 2026-12-04, after the audit, by the wallet engineers in two
rounds. The first round made the fixes and was stopped before it was
verified; the second round checked every fix against the code and the
tests, completed three of them (QBQ-W-1, QBQ-W-2, QBQ-W-3: marked
"second round" in the table) and ran everything again. The numbers in
9.1 and 9.5 are those of the second round. Sections 1 to 8 above are the
auditor's and are unchanged. Every finding was reproduced with the
auditor's test before it was touched. The `#[ignore]` attribute was removed
from each of the auditor's defect tests; no assertion of the auditor's
tests was edited, and all of them pass. The only edit to the auditor's test
files is that their loopback ports can be moved (9.5).

Decision: **all 13 findings are fixed.** None is accepted as a risk.

| Id | Status | Change (commit-ready description) | Files | Tests |
|---|---|---|---|---|
| QBQ-W-1 | fixed | A transaction is recorded as pending, on disk, with its coins reserved, before any node sees it (`Wallet::commit`, `Core::commit`). The answer to the submission is then one of three: a node has it (also `already_known` / `already_confirmed`): accepted; every node asked refused it by a rule: the record is taken back (`Wallet::uncommit`) and the error is `-26`; anything else: the outcome is unknown, the send still answers with the txid, `gettransaction` shows `broadcast: unknown`, and the daemon asks the nodes by txid and hands the transaction to them again (QBQ-W-13). Nothing but an explicit refusal by every node, or `abandontransaction` after every node said it does not know the transaction, releases coins. `sendtoaddress` / `sendmany` take a request id: a repeated id returns the transaction made for it; if that one no longer exists, the new one spends one of its coins, so the two can never both be confirmed. The command-line wallet follows the same order (`send_recorded`). Second round: a refusal is not taken on trust (a node, in light mode an untrusted one, can answer "refused" and relay the transaction anyway): the daemon records the inputs of every signed transaction it released, refused or abandoned (`ledger.json` `released`), and every later payment spends one coin of each such transaction while that coin is unspent, so a retry without a request id can never be confirmed next to it either (`Core::released_coins`). The contract is documented in `walletd.md` section 15 and `exchanges.md` section 7.4 | `wallet-core/src/wallet.rs`, `client/src/source.rs`, `walletd/src/engine.rs`, `send.rs`, `rpc.rs`, `ledger.rs`, `help.rs`, `wallet-cli/src/commands.rs` | `audit_walletd::a_send_that_is_reported_as_failed_was_not_sent`; `walletd/tests/resilience.rs` (lost answer, refusal, the next payment without an id spends a coin of the refused transaction, abandon and retry, bumpfee, three callers with one id); `wallet-core/tests/fixes.rs::a_transaction_is_recorded_before_it_is_broadcast_and_only_a_refusal_takes_it_back`; exchange simulator |
| QBQ-W-2 | fixed | The daemon's key list reaches `lookahead` addresses (new option, default 1000) beyond the highest address ever paid and `keypool` beyond the highest handed out; a background task asks the signer for more keys whenever the list runs low while the wallet is unlocked. The first scan of a data directory (a restore) scans again from the wallet's birthday whenever keys were added after blocks had been scanned, until a whole scan ends with a full look-ahead of unpaid addresses (`first_scan` in `getwalletinfo`; a warning when it waits for an unlock). `rescanblockchain` added. `getwalletinfo.addresses.longest_unpaid_run` and a warning tell the operator when a restore from the phrase would not reach an address. `Wallet::sync_restore` does the same for a wallet that holds its phrase. Second round: the desktop wallet (`apps/qubiqoin-wallet`, `Wallet::sync` after `/api/wallets/restore`) and `qubiqoin-wallet-cli sync` never called `sync_restore` and had the same defect for addresses paid out of order or handed out by another program. Now `Wallet::sync` itself does it: until the first scan of a new or restored wallet file is done (`ScanState::first_scan_done`, stored in the file), every pass that derived keys is followed by another from the birthday, until a whole pass derives none; after that a sync is one pass again, and a watch-only wallet (the daemon's) is never repeated. No line of the desktop wallet was changed. The gap is the wallet's `gap_limit` (`--gap-limit`, default 20) there and `lookahead` (default 1,000) in the daemon. The two documents are corrected (`walletd.md` section 16, `exchanges.md` section 3) | `walletd/src/engine.rs`, `config.rs`, `ledger.rs`, `rpc.rs`, `server.rs`, `signer.rs`, `wallet-core/src/scan.rs`, `state.rs`, `wallet.rs` | `audit_walletd::a_daemon_restored_from_the_recovery_phrase_finds_every_deposit`; `walletd/tests/restore.rs` (deposits paid in reverse order of their addresses, a scan that waits for an unlock, `rescanblockchain`, the warning); `fixes.rs::a_restore_finds_addresses_that_were_paid_out_of_order` (now with the plain `sync` the desktop wallet calls, and a file saved before its first scan finished); exchange simulator |
| QBQ-W-3 | fixed | The wallet file no longer stores public key bundles. Plaintext layout 2 carries a binary key table of 42 bytes per key (path, key id, two flags) after the JSON; the address follows from the key id and the bundle is derived from the phrase on demand (`Wallet::public_bundle`, `Wallet::key`). Layout 1 files (5,563 bytes per key) still open and are written as layout 2 at the next save. `FileKey::seal` refuses to produce a container larger than `MAX_WRITE_BYTES` (224 MiB; second round: the first round refused only above the 256 MiB read limit itself), with an error that names both limits, so no file is written that could not be read, and the file on disk stays. Key lookups are binary searches and the filter elements are cached, so 200,000 keys are fast. Measured (section 9.1) | `wallet-core/src/state.rs`, `file.rs`, `wallet.rs`, `scan.rs`, `contracts.rs` | `audit_wallet_core::a_wallet_file_that_was_saved_can_be_opened_again`, `what_a_cached_key_costs_in_the_wallet_file` (now 42 bytes; 6,391,320 keys within the read limit, about 5.59 million within the write limit); `wallet-core/src/scale.rs` (200,000 addresses; a layout 1 file opens and is converted; a damaged key table is refused); `file::tests::a_container_that_could_not_be_read_is_not_written` (one byte above the write limit is refused, the largest container written opens again, a refused save leaves the file on disk) |
| QBQ-W-4 | fixed | `settxfee` is the rate paid, not a lower bound; a node that wants more refuses the transaction (`-26`). Without it the daemon pays the nodes' estimate, which is the median of their answers (`NodeSource::fee_estimate`), and fails the send (`-4`) when it is above the new `maxfeerate` (default 0.0001 QBQ per 1000 bytes, ten times the relay minimum). `settxfee`, `bumpfee` and `feeRate` are bounded by `maxfeerate` and by the relay minimum this software knows, not by a node's word. The command-line wallet has `--max-fee-rate` with the same default for a node's estimate | `walletd/src/engine.rs`, `config.rs`, `rpc.rs`, `send.rs`, `client/src/source.rs`, `wallet-cli/src/commands.rs`, `cli.rs` | `audit_walletd::a_node_cannot_raise_the_fee_above_the_rate_the_operator_set`; `resilience.rs::a_node_does_not_name_the_fee`; `config::tests` |
| QBQ-W-13 | fixed | The daemon asks its nodes about every unconfirmed transaction of the wallet at start, after every new block, after a reorganisation and every five seconds (`Core::resubmit`, `NodeSource::tx_seen`), and submits it again when none knows it. `abandontransaction` (only when every node says it does not know the transaction) and `bumpfee` added. The command-line wallet resubmits at every `sync` | `walletd/src/engine.rs`, `send.rs`, `rpc.rs`, `help.rs`, `client/src/source.rs`, `wallet-cli/src/commands.rs` | `audit_walletd::a_transaction_the_node_forgot_is_sent_again`; `resilience.rs` (abandon, bumpfee); `reorg.rs` (a withdrawal of an abandoned branch is with the node again and confirms once) |
| QBQ-W-5 | fixed | `file::write_new` creates the destination itself exclusively (`create_new`), writes and syncs it, and removes it on failure: no temporary name, no rename, nothing else touched. `write_atomic` uses a random temporary name (`<name>.<16 hex>.tmp`), created exclusively, and removes only its own leftovers. `backupwallet` can be confined to a directory (`--backupdir`; a path is then `-8`) | `wallet-core/src/file.rs`, `walletd/src/rpc.rs`, `config.rs` | `audit_wallet_core::a_backup_leaves_every_existing_file_alone`, `a_backup_never_replaces_a_file_that_appeared_meanwhile`, `audit_walletd::backupwallet_leaves_every_existing_file_alone`; `file::tests::a_write_touches_no_file_of_another_name`, `a_backup_never_overwrites`; `resilience.rs::backups_stay_in_the_backup_directory` |
| QBQ-W-6 | fixed | In the mode a payment uses (`ResolveMode::Current`) the light client no longer answers from an expiry a source claimed: when the lifetime of an updated or renewed record cannot be derived from the chain, the state is derived from the blocks alone (as `Full`) and the served record is not used. `HttpSource::tx_proof` now builds inclusion proofs from the block the node names, so the lifetime is normally derived without the full scan. `ResolvedName::expiry_derived` carries the mark; the daemon and the command-line wallet refuse to pay a name whose expiry is not derived | `light/src/names.rs`, `client/src/light_source.rs`, `source.rs`, `walletd/src/rpc.rs`, `wallet-cli/src/commands.rs` | `audit_light::an_expired_name_does_not_resolve_because_a_server_says_so`; `light/tests/light.rs::a_served_name_record_is_proven_by_inclusion_and_kept_current_by_filters` (adapted: the answer without proofs is now derived) |
| QBQ-W-7 | fixed | `sign_psqt` and `review_psqt` count a signature pair only if it verifies; an entry in the place of one of the wallet's keys that does not verify is signed over and replaced (`SignReport::invalid_replaced`). `Psqt::add_signature` replaces an entry that does not verify; `Psqt::finalize` leaves invalid entries out and fails only when fewer than `k` valid ones remain | `wallet-core/src/wallet.rs`, `psqt.rs`, `wallet-cli/src/commands.rs` | `audit_wallet_core::a_forged_signature_entry_does_not_stop_the_wallet_from_signing`; `fixes.rs::a_forged_entry_of_one_signer_does_not_stop_the_others` |
| QBQ-W-8 | fixed | The daemon takes an exclusive lock on `<datadir>/.lock` before it reads or writes anything, binds its port next and writes the cookie last. A second start fails with exit code 1 and changes nothing | `walletd/src/server.rs` | `audit_walletd::a_second_start_does_not_take_the_running_daemons_cookie` |
| QBQ-W-9 | fixed | `Origin`, `Host` and the credentials are checked in a layer before the body is read; the body of an authenticated request is read with a size limit and within 60 s. A connection that does not send a complete request head within 30 s (at its start or between requests) is closed; the time an answer takes does not count. At most 128 connections are open | `walletd/src/server.rs` | `audit_walletd::a_request_without_credentials_is_refused_before_its_body_is_read`, `a_connection_that_sends_no_complete_request_is_closed` |
| QBQ-W-10 | fixed | Every file the wallet engine writes (wallet file, backups, the daemon's `wallet-state.qbq` and `ledger.json`) is created for its owner only: mode 0600 on Unix, and on Windows the access control list is reduced to the current user while the file is empty (best effort where the file system has none). `file::is_owner_only` added; the daemon warns at start about a wallet or state file other accounts can read | `wallet-core/src/file.rs`, `walletd/src/server.rs` | `audit_cli::the_wallet_file_is_readable_by_its_owner_only` (Windows variant, and the Unix variant in a Linux container); `file::tests::files_are_created_for_their_owner_only`; `resilience.rs::files_are_private_and_the_daemon_stops_in_order` |
| QBQ-W-11 | fixed | `--out` never writes the wallet file or its header cache, replaces an existing file only with the new `--overwrite`, creates new files exclusively and replaces atomically. `psqt sign` without `--out` still replaces its input, atomically | `wallet-cli/src/commands.rs`, `cli.rs` | `audit_cli::an_output_file_option_does_not_destroy_the_wallet_file` |
| QBQ-W-12 | fixed | `minconf` and `maxconf` are compared as unsigned numbers | `walletd/src/rpc.rs` | `audit_walletd::an_impossible_minconf_counts_no_coin` |

Paths in the table are short for `crates/qubiqoin-wallet-core`,
`crates/qubiqoin-client`, `crates/qubiqoin-light`, `apps/qubiqoin-walletd`
and `apps/qubiqoin-wallet-cli`.

### 9.1 QBQ-W-3: measured

`crates/qubiqoin-wallet-core/src/scale.rs`, release build, Windows, second
round (`cargo test --release -p qubiqoin-wallet-core --lib scale --
--nocapture`), while no other test of this round was running (other
engineers' work may have used the machine). The wallet has
200,000 receiving addresses; 24 of them are real keys of the TEST phrase
(the lowest twenty and the highest four) and the rest are entries with
made-up key ids, because deriving 200,000 keys takes 11.8 hours of one core
(0.21 s per key, measured in the same run). Size and time depend on the
number of keys, not on how they were made; the coins the test receives and
spends are at real keys at the top and bottom of the range.

| What | Result |
|---|---|
| Wallet file, 200,046 keys | 8,431,309 bytes (8.0 MiB), 42.1 bytes per key (before: 5,563 bytes per key, 1.1 GB, not openable) |
| Save | 0.05 s (every save rewrites the whole file) |
| Open | 0.18 s |
| First scan of 258 blocks from the first, 200,046 commitments watched | 0.98 s, 262 blocks per second, 38 blocks fetched (18 false positives). This is two passes: the payment near the top of the range derived keys, so the first scan was repeated from the birthday (QBQ-W-2, second round); the first round measured 0.75 s for one pass |
| Scan of 20 new blocks | 0.025 s |
| A new address, with the save | 0.06 s |
| Spend of the coin at the 199,999th address | planning 0.006 s, signing 2.24 s, consensus check and broadcast 0.009 s |
| Key list for the daemon's watch-only copy | 8.2 MB, made in 0.27 s, applied again in 0.020 s; its file 8,402,753 bytes, its scan from the first block 0.23 s |
| Keys that fit | 6,391,320 below the 256 MiB read limit (`what_a_cached_key_costs_in_the_wallet_file`: "42 bytes per cached key; 6391320 keys fill the 268435456 bytes Wallet::open accepts"); about 5,592,000 below the 224 MiB write limit (before: 48,253) |

The first round reported that the same test passed in a Linux container;
that was not repeated in the second round (9.5).

### 9.2 Two defects found while fixing

- **An address could be handed out twice.** `qubiqoin-wallet-cli new`
  shows the first address of a new wallet and records it as handed out in
  the wallet file; the daemon's watch-only copy did not learn that and
  returned the same address from its first `getnewaddress` (reported by
  the website engineer, confirmed by reading and by a test). The marks now
  travel both ways at every unlock and refill: the daemon skips addresses
  the wallet file records as handed out, and the wallet file records the
  addresses the daemon handed out (`Wallet::note_issued`). Tests:
  `resilience.rs::an_address_is_handed_out_once`; exchange simulator.
  Residual: a wallet restored from the phrase alone does not know which
  addresses were handed out and never paid (`walletd.md` section 16).
  Second round, also residual (documented in `walletd.md` section 16, not
  enforced): while the daemon is unlocked it holds the wallet file in
  memory, and its next save replaces what another program wrote to the
  file meanwhile; an address handed out by `qubiqoin-wallet-cli address`
  on the daemon's wallet file while the daemon runs can therefore be
  handed out again by the daemon. Nothing locks the wallet file itself.
- **Name pre-commitments.** Consensus now binds the target and the
  committing output into the pre-commitment (decision 0003). The wallet
  commits for a target (`plan_name_commit_for`, `name commit --target`,
  `name_register "name" "target"`), refuses a registration for another
  target, and refuses a pre-commitment recorded under the earlier rule
  with an error that says to commit again. Tests:
  `scale.rs::a_pre_commitment_made_under_the_old_rule_is_refused`,
  `wallet_parts/qid.rs`, `wallet-cli/tests/cli.rs` (`name commit
  --target`).

### 9.3 From the "not reviewed" list

- **Reorganisations end to end**: `apps/qubiqoin-walletd/tests/reorg.rs`.
  Two real nodes; node A's branch of 5 blocks (a withdrawal of the wallet,
  a deposit, and a mining reward the wallet holds as immature) is abandoned
  for node B's branch of 6 blocks with more work. `listsinceblock` with the
  cursor of the abandoned branch lists all three in `removed` (the reward
  as `orphan`); the withdrawal is the same transaction, unconfirmed again,
  handed to the node again and confirmed once in the new chain; the
  deposit is listed again once; the reward stays an orphan and its
  outpoint does not exist on the new chain. Reorganisations deeper than 6
  blocks, and deeper than the wallet's 288-block window, are still covered
  by reading only.
- **Unix**: the first round reports that the five crates were built and
  all their tests run in a Linux container (section 9.5), the
  `#[cfg(unix)]` test of `audit_cli.rs` included. The second round ran on
  Windows only.

### 9.4 Not changed (from section 7, unproven suspicions)

Item 6 (the command-line wallet has the order of QBQ-W-1) is fixed with
QBQ-W-1. The others were not addressed in this round and remain as the
auditor described them: 1 (Transaction Guard as a way to block
withdrawals), 2 (the stored header chain is trusted on load), 3 (Windows:
a file is restricted after it is created; the window is now the time
between creating the empty file and `icacls`), 4 (a partial header download
looks like a reorganisation), 5 (a foreign transaction broadcast through
the wallet can stay pending; `abandontransaction` now removes it once no
node knows it), 7 (importing a recovery bundle replaces secrets), 8
(guessing `rpcpassword`), 9 (plain HTTP to a remote node), 10 (no
checkpoint).

Also not done: `NodeSource::fee_estimate` with several nodes (the median)
and `submit` with several nodes that disagree have no test with more than
one node; request ids do not survive a restore on an empty data directory
(documented).

Residual risks the second round accepts for launch:

- QBQ-W-1, command-line and desktop wallets: `Wallet::broadcast` takes a
  transaction back when every node asked refused it, as the daemon does,
  but these wallets do not keep the released inputs for the next payment.
  A node that answers "refused" and relays the transaction anyway can make
  a person who sends the same payment again pay twice. The person sees the
  refusal and decides; the daemon, which retries by program, has the
  protection.
- QBQ-W-2: a restore finds every payment only within the gap (`lookahead`
  in the daemon, `gap_limit` in the other wallets) beyond the last paid
  address. That is the nature of a recovery phrase, not a defect; the
  daemon reports `longest_unpaid_run` so that an operator can keep the gap
  above it.
- QBQ-W-3: the layout keeps one record per key in one file that is
  rewritten in full at every save (0.05 s at 200,000 keys); the write limit
  is reached at about 5.59 million keys, with a clear error and the file
  kept. The daemon's `ledger.json` (plain JSON, one line per output of its
  history) is still rewritten in full when it changes and has no size
  limit; it was not measured at that scale.

### 9.5 Test results after the fixes

Second round, Windows 10.0.26300, Rust 1.98.0, release build, target
directory `.local\wfix-target`, node and miner built from the working tree
at `428f6b2` (which carried other engineers' uncommitted changes in
`apps/qubiqoind`, `crates/qubiqoin-core`, `crates/qubiqoin-p2p`), final run
of 2026-12-05 00:35 to 00:50 (UTC+4), after the last change:

```
$env:QUBIQOIN_BIN_DIR = "<repository>\.local\wfix-target\release"
$env:QUBIQOIN_TEST_PORT_BASE = "42760"
cargo test --release --no-fail-fast --target-dir .local\wfix-target -j 6 -p qubiqoin-wallet-core -p qubiqoin-client -p qubiqoin-light -p qubiqoin-walletd -p qubiqoin-wallet-cli
```

`QUBIQOIN_TEST_PORT_BASE` (added in the second round, in
`crates/qubiqoin-client/tests/devnet/mod.rs` `port`, and in
`audit_client.rs`) moves the loopback ports of `node.rs`, `audit_client.rs`,
`audit_walletd.rs`, `daemon.rs` and `cli.rs` to start at the given port, so
that the whole suite runs within 42760 to 42799 (the test binaries run one
after another). Without it the ports are those named in each file. In the
auditor's files only the port constants are mapped and the two request
headers that carry the daemon's port are formatted from it; no assertion
changed. The exchange simulator has `--port-base` for the same purpose.

| Crate | Test binary | Result line |
|---|---|---|
| qubiqoin-wallet-core | unit tests | `test result: ok. 59 passed; 0 failed; 0 ignored` |
| | `audit_wallet_core` | `test result: ok. 10 passed; 0 failed; 0 ignored` |
| | `fixes` | `test result: ok. 3 passed; 0 failed; 0 ignored` |
| | `wallet` | `test result: ok. 17 passed; 0 failed; 0 ignored` |
| | `fuzz_regress_psqt`, `fuzz_regress_transfer` (another engineer's) | `2 passed; 0 failed; 1 ignored` and `2 passed; 0 failed; 0 ignored` |
| qubiqoin-client | unit tests | `test result: ok. 17 passed; 0 failed; 0 ignored` |
| | `audit_client` | `test result: ok. 6 passed; 0 failed; 0 ignored` |
| | `node` | `test result: ok. 12 passed; 0 failed; 0 ignored` |
| | doc tests | `test result: ok. 1 passed; 0 failed; 0 ignored` |
| qubiqoin-light | unit tests | `test result: ok. 17 passed; 0 failed; 0 ignored` |
| | `audit_light` | `test result: ok. 4 passed; 0 failed; 0 ignored` |
| | `light` | `test result: ok. 29 passed; 0 failed; 0 ignored` |
| qubiqoin-walletd | unit tests | `test result: ok. 15 passed; 0 failed; 0 ignored` |
| | `audit_walletd` | `test result: ok. 14 passed; 0 failed; 0 ignored` |
| | `daemon` | `test result: ok. 18 passed; 0 failed; 0 ignored` |
| | `reorg` | `test result: ok. 5 passed; 0 failed; 0 ignored` |
| | `resilience` | `test result: ok. 9 passed; 0 failed; 0 ignored` |
| | `restore` | `test result: ok. 4 passed; 0 failed; 0 ignored` |
| qubiqoin-wallet-cli | unit tests | `test result: ok. 2 passed; 0 failed; 0 ignored` |
| | `audit_cli` | `test result: ok. 3 passed; 0 failed; 0 ignored` |
| | `cli` | `test result: ok. 12 passed; 0 failed; 0 ignored` |

(The counts are the same as in the first round; the second round's new
checks are inside existing tests: `fixes.rs`, `file::tests`,
`resilience.rs`.)

`cargo fmt --check` and `cargo clippy --release --all-targets -- -D
warnings` pass for the five crates. `cargo check -p qubiqoin-wallet` (the
desktop wallet, which uses the two library crates) passes.

Exchange simulator, `python tools\exchange-sim\exchange_sim.py --bin
.local\wfix-target\release --port-base 42760`, final line:
`64 passed, 0 failed in 1565 s`. Sends took 2.98 s (1 input), 3.09 s
(2 inputs) and 3.59 s (5 inputs); the restore from the phrase repeated its
scan twice and had everything after 3.2 s.

The paragraph that follows is the first round's report; the second round
did not repeat it.

Linux: container `qbq-wfix-linux` from the image `qbq-builder:0.1.0`
(Linux 5.15, x86_64, Rust 1.98.0), 6 CPUs, a copy of the same source, the
node, the miner and the five crates built inside it. The same command gave
the same counts for every test binary (the `#[cfg(unix)]` test
`audit_cli::the_wallet_file_is_readable_by_its_owner_only` is one of the
3 of `audit_cli`), with one exception in the first run: `restore` failed
before it began, `qubiqoind: cannot listen on 127.0.0.1:42780: Address
already in use`. The test ports (42600 to 42799) lie inside Linux's range
for outgoing connections (32768 to 60999), and a connection of the test
before had taken that port. Run again on its own in the same container,
`restore` gave `test result: ok. 4 passed; 0 failed; 0 ignored`. This is a
weakness of the tests' fixed ports on Linux, not of the daemon; it is not
fixed.

### 9.6 Changes to the public interfaces of the two library crates

The desktop wallet (`apps/qubiqoin-wallet`) uses `qubiqoin-wallet-core`
and `qubiqoin-client`; it compiles unchanged against all of this.

`qubiqoin-wallet-core`:

- Changed signature: `Wallet::public_bundle` returns `Option<Vec<u8>>`
  (was `Option<&[u8]>`); the bundle is derived on demand. `KeyEntry::bundle`
  is empty for cached keys; `Wallet::key` fills it.
- Changed behaviour, same signature: `Wallet::broadcast` records the
  transaction before it hands it over and returns its txid also when the
  outcome is unknown; only a refusal by the source is an error (and takes
  the record back). `Wallet::sync` repeats the first scan of a new or
  restored wallet from its birthday until a pass derives no key.
  `FileKey::seal` (and so every save) refuses a container above
  `MAX_WRITE_BYTES`.
- New public fields (break code that builds these structs literally):
  `SignReport::invalid_replaced`, `NameCommit::target`,
  `ScanState::first_scan_done`, `ScanState::first_scan_keys`.
- New items: `Wallet::commit`, `Wallet::uncommit`,
  `Wallet::broadcast_tracked`, the types `Committed`, `Broadcast`,
  `Submission` (the last two re-exported at the crate root),
  `Wallet::note_issued`, `Wallet::sync_restore`,
  `Wallet::plan_name_commit_for`, `file::is_owner_only`,
  `file::MAX_WRITE_BYTES`, `state::KEY_RECORD_BYTES`.
- New wallet file layout 2 (a binary key table after the JSON); layout 1
  files open and are written as layout 2 at the next save.

`qubiqoin-client`:

- New items: `node_has_it`, `NodeSource::tx_seen`,
  `ResolvedName::expiry_derived` (a new public field).
- Changed behaviour: `NodeSource::fee_estimate` is the median of the
  usable nodes' answers; `submit` reports `Rejected` only when every node
  asked refused and none left the outcome open.
- `src/http.rs` carries uncommitted node-API changes; the second round did
  not edit it.
