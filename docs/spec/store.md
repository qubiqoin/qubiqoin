# Chain store

Status: **DRAFT.** This describes `crates/qubiqoin-store` as implemented. It is
not consensus: two nodes with different stores agree on every block as long as
both apply `docs/spec/consensus-v1.md`. Where this text and the code disagree,
that is a bug to be reported.

The store is derived from Genoryn Krypton's `krypton-store` (see
`docs/derivation.md`). Kept: the engine (redb), the main-chain index, the
block store, undo records, the header MMR, fork choice by cumulative work,
side-branch storage, the foreign-genesis handling, the checkpoint rules and
the partition-healing behaviour of upstream 1.0.60/1.0.61. Removed:
everything shielded (nullifiers, note tree, anchor roots, leaf starts,
frontiers, assets). Added: unspent outputs, names, filters, supply
accounting, a state digest, node modes, archive indexes, checksums and
corruption handling.

## 1. Files

One redb database, `chain.redb`, in the data directory the node passes to
`Chain::open`. The store creates, renames (`*.redb.retired`) and writes files
only inside that directory, and it never deletes a database file.

## 2. Tables

Keys and values are bytes unless noted. "Framed" means
`payload || BLAKE3(payload)` (32 bytes), verified on every read.

| Table | Key | Value | Notes |
|---|---|---|---|
| `headers` | block hash | header (300) + work `u128` + status `u8`, framed | every known block: main chain, side branches, invalid |
| `blocks` | block hash | block encoding (consensus 8.5), framed | bodies of main-chain and side-branch blocks |
| `main` | height `u64` | block hash | the main chain |
| `undo` | block hash | undo record (section 4), framed | main-chain blocks only |
| `mmr` | position `u64` | node: hash + work `u128` | header MMR of the main chain |
| `meta` | name | see below | |
| `txindex` | txid | height `u64` + position `u32` | main chain only |
| `shares` | share hash | height `u64` of the crediting block | main chain only |
| `accounts` | owner commitment | amount `u64` + since `u64` | unpaid reward credits |
| `due` | since (big-endian) + owner | empty | the payout queue in consensus order |
| `payouts` | height `u64` | `u32` count + (owner, value)* | payouts made by a main-chain block |
| `utxos` | txid + index (big-endian) | `TxOut` + height `u64` + reward `u8` | the unspent output set |
| `names` | name bytes | name record (52) | every record ever written, also expired ones |
| `filters` | block hash | compact filter (consensus 11) | main chain only; checked against `header.filter_hash` on read |
| `side` | block hash | work, height, bytes, sequence | bodies that are not on the main chain |
| `info` | height `u64` | size, counts, fees, subsidy, credited, pool after, payouts | per main-chain block; never pruned |

Status is 1 valid (on the main chain), 2 invalid, 3 unverified (header and
proof of work checked; not, or no longer, on the main chain).

`meta` entries: `genesis` (hash), `schema` (`u32`, currently 1), `mode`
(framed), `tip` (hash), `pool` (`u64`), `totals` (unspent total, immature
rewards, unpaid credits; `u64` each), `bodies_from` (`u64`, section 7),
`index_build` (`u64`, only during an archive index build).

Archive indexes (archive mode only; section 7):

| Table | Key | Value |
|---|---|---|
| `idx_utxo` | commitment + outpoint key | empty |
| `idx_reward` | commitment + height (BE) + payout index (BE) | value: unspent reward outputs |
| `idx_hist` | commitment + height (BE) + position (BE) | txid, received, sent, reward flag |
| `idx_name` | name length + name + height (BE) + position (BE) | txid, op, owner, target, output index |
| `idx_bal` | commitment | balance, unspent output count, history count |
| `idx_rich` | balance (BE) + commitment | empty |
| `idx_spent` | outpoint key | spending txid, height, input index |

A history position is the transaction's position in its block; a reward
payout number `j` has position `0x8000_0000 + j` and the payout pseudo-id
(the `txid` part of its outpoint) as its id.

## 3. Atomicity

Every change of the main chain is **one** redb write transaction:

- **Extension**: validation of the block and every write it causes: unspent
  outputs, names, pool, accounts, payout queue, payouts, credited shares,
  transaction index, filter, MMR, main-chain index, header status, body,
  block info, undo record, running supply totals, tip pointer, every archive
  index, and pruning.
- **Reorganization**: all disconnects and all connects of the switch, as one
  transaction. Each block of the new branch is validated against the state
  the transaction has reached (validation reads through the write
  transaction). If any step fails, the transaction is aborted and the
  database is exactly what it was. There is no depth limit.
- **Rollback / recovery** (section 8): all disconnects as one transaction.

The in-memory tip is replaced only after the commit. Storing a side-branch
block, marking a block invalid, and the batches of an index build or a
pruning conversion are each their own transaction; none of them changes the
consensus state.

A reorganization as one transaction is stronger than upstream (which
committed block by block and restored the old chain by re-connecting it). Its
cost: the transaction of a very deep reorganization is large. redb writes
dirty pages to the file as its cache fills, so memory stays bounded, but the
file can grow by the size of the changes until the next commit frees pages.

## 4. Undo record

One per main-chain block, keyed by block hash, framed. It is sufficient to
undo the block **without its body**:

```
u8  version (= 1)
u64 height
u64 pool before the block
u64 unspent total, u64 immature rewards, u64 unpaid credits   (before the block)
u32 n; ( outpoint [36] || TxOut || u64 height || u8 reward )   outputs of earlier blocks the block spent
u32 n; outpoint [36]                                           outputs the block added to the unspent set
u32 n; ( u8 len || name || u8 had || record [52] if had )      name records before the block
u32 n; ( owner [32] || u8 had || account [16] if had )         accounts before the block
u32 n; share hash [32]                                         shares the block credited
u32 n; txid [32]                                               the block's transactions
u8  has archive section
  u32 n; ( commitment [32] || u32 position )                   history rows added
  u32 n; ( u8 len || name || u32 position )                    name-history rows added
  u32 n; outpoint [36]                                         spent-by rows added
```

Disconnect removes the created outputs, puts the spent outputs back with the
exact bytes they had, restores the replaced name records and accounts
(rebuilding the payout queue entries), removes the block's shares, payouts,
transaction-index entries, filter, MMR nodes, main-chain entry and block
info, restores pool and totals, and sets the tip to the parent. The block
stays known (status unverified) and its body becomes a side-branch body.

The archive section is written in archive mode and added to existing records
by an index build. A disconnect in archive mode requires it.

## 5. Fork choice and side branches

- A block whose parent is unknown is an orphan (`Outcome::Orphan`); nothing
  is stored.
- Before anything is stored: header checks with proof of work on the block's
  own branch, then the body commitments (`tx_root`, `witness_root`,
  `share_root`). A real header relayed with an altered body is refused
  without remembering the header as invalid.
- A block on the tip is validated and connected (one transaction).
- Any other block is stored as a side-branch block if its difficulty is at
  least 1/16 of the tip's (upstream's rule against cheap branches; not
  applied while the chain has less than the checkpoint's work), or if the
  caller admitted it: `Chain::admit_side_blocks(hashes)`. The 1/16 rule
  judges one block, not a branch: a branch that forked where the difficulty
  was low can carry more work than the main chain although every one of its
  blocks is below 1/16 of the tip's difficulty, and the rule alone would
  keep a node from ever adopting it (finding QBQ-N-1). The node therefore
  verifies the headers of such a branch itself (`Chain::branch_history`
  gives it what `check_header` needs on a branch) and admits the branch
  once the verified headers carry strictly more work than the tip
  (`sync.md` section 4). Admission changes only whether a block that does
  not win yet is stored: an admitted block passes the same header and body
  checks on arrival and the same full validation before it joins the main
  chain. The admitted set is in memory, holds at most `MAX_ADMITTED`
  (1,048,576) hashes, oldest forgotten first, and is empty after a restart.
- **A branch is adopted only if its cumulative work is strictly greater**
  than the tip's. Equal work never replaces the tip.
- A reorganization needs every body of the new branch. If one is missing (or
  its stored bytes do not verify, in which case it is dropped), the outcome
  is `Orphan { missing }`, nothing is touched, and the node downloads it.
- A stored block that is offered again is tried again when it now extends
  the tip or carries more work than the tip. This is what lets a node
  recover from its own earlier, passing refusal. The offered bytes are
  checked against the header's commitments first, so a known header offered
  with another body cannot get the genuine block marked invalid (upstream
  connected the offered body unchecked). An extension stores the bytes it
  validated, replacing any stored copy; a reorganization validates the
  stored bytes.
- **Invalid** is remembered only for a consensus failure. A block refused
  because its timestamp is too far in the future (`CoreError::Future`) or
  because of a local storage error is not marked, and a failed
  reorganization marks only the failing block and its descendants in that
  branch.
- Release checkpoint (when the chain parameters carry one): as upstream.

**Bounds.** Bodies that are not on the main chain are counted in `side`.
`SideLimits { max_blocks, max_bytes }` (defaults 16,384 blocks and 4 GiB) are
enforced in the transaction that adds a side body: the bodies with the
lowest cumulative work are evicted first. The side branch with the most work
(its tip and every ancestor down to the main chain) is never evicted, and
neither is an admitted block (a branch proven heavier by its headers has,
until it is complete, less stored work than other side branches). Those two
may exceed the bounds; any other content cannot. An evicted block
keeps its header record (unverified, not invalid) and is stored again when
offered again. The counters are kept in memory and recounted from the table
at every open.

**Events.** `process_block_with_events` returns, for a reorganization, the
fork height, the disconnected blocks (old tip first), the connected blocks
(lowest first) and the transactions of the disconnected blocks that the new
branch does not contain, oldest block first. That list is bounded (4,096
transactions, 64 MiB): beyond it the oldest are left out and
`returned_truncated` is set. `process_block` queues the same for
`take_reorg_events` (last 16) and `take_disconnected_txs`.

## 6. Validation state and read errors

The store implements core's `StateView` over a read snapshot (`View`) and
over the write transaction in progress. Every read returns a result; a
failed read, or stored bytes that do not decode, surface as
`CoreError::Storage` and from `process_block` as `ChainError::Storage`. They
are never reported as "not found", "unspent", zero or "valid", and the block
is not marked invalid.

Core's `RewardView` cannot return an error. Before a block is handed to
core, the store reads everything its rewards can need (the pool, the account
of the header's miner and of every share's miner, and the accounts due for
payout at that height) and passes any read error on. Core then works on that
in-memory copy. If core ever asked for reward state that was not read in
advance, the result is discarded as a storage error.

## 7. Supply accounting and state digest

Running totals (sum of all unspent output values, sum of immature reward
outputs, sum of unpaid account balances) and the pool are kept in `meta` and
updated in the connect/disconnect transaction. `supply()` returns them with
`issued(height)`.

After applying a block, **connect refuses to commit if
`issued != pool + unpaid + unspent`** (consensus 10.2). This is a defence
against bugs in validation or in the store, not a consensus rule: the block
is not marked invalid, the transaction is aborted, and the error is
`StoreError::SupplyInvariant`. The same check runs after a disconnect.
Connect also refuses effects that do not fit the stored state (an output to
spend that is not stored with exactly those bytes, an output to create that
exists, a name record that differs, a share credited twice).

`verify_supply()` recomputes all three totals from the tables and checks
them against the running totals and the invariant. It reads the whole
unspent set.

"Immature" means: a reward output created at height `c` with
`c + maturity > tip + 1`, i.e. one the next block cannot spend.

`state_digest()` is SHA3-256 over, in this order: every unspent output in
outpoint order with its height and reward flag; every name record; the pool;
every account; every credited share; the hash of every main-chain block; the
MMR root. It is byte for byte the digest of
`qubiqoin_core::testutil::MemChain` (including its tag,
`Qubiqoin/test/state-digest/v1`), so the two implementations can be
compared. It covers all credited shares, not only those inside the share
window, because the reference does. It reads the whole state.

## 8. Node modes

Chosen at open (`StoreOptions::mode`) and recorded. `None` keeps the recorded
mode (full for a new database).

| Mode | Keeps | Serves |
|---|---|---|
| Full | every body, undo record and filter; no address indexes | everything except the archive queries |
| Archive | Full, plus the indexes of section 2 | everything |
| Pruned { keep } | bodies, undo records and filters of the last `keep` blocks (`keep >= 2,880`) | headers, main-chain index, MMR proofs, payouts, block summaries, transaction locations and the whole current state at every height; bodies, filters, transactions and block info only from `bodies_from` |

All modes validate every block identically and hold the same consensus
state (same state digest).

Archive queries (`address_summary`, `address_utxos`, `address_txs`,
`name_history`, `rich_list`, `balances`, `distribution`, `spent_by`) return
`StoreError::NotAvailableInThisMode` in the other modes. A balance counts
every unspent output of a commitment; `confirmed` excludes immature reward
outputs and `immature` is their sum; the rich list is ordered by the total.

Pruning runs inside the connecting transaction (at most 64 heights per
block). `bodies_from` is the lowest main-chain height whose body, undo
record and filter are stored; the genesis body is always kept. Below it,
queries for block data return `StoreError::Pruned { height, available_from }`
rather than "not found". A reorganization or rollback that would have to
undo a pruned block is refused with the same error and changes nothing, so
a pruned node cannot follow a fork deeper than its window.

Mode changes at open:

| Recorded | Requested | Effect |
|---|---|---|
| Full | Archive | indexes built by replaying the stored blocks with their undo records, 256 blocks per transaction, with a progress callback; the mode becomes archive when the last batch commits. An interrupted build is resumed by the next open as archive and discarded by the next open as full. |
| Archive | Full | index tables dropped |
| Full, Archive | Pruned | indexes dropped; block data below the window removed, 1,024 heights per transaction, with progress |
| Pruned | Pruned | window adjusted; removed data does not come back |
| Pruned | Full, Archive | refused (`StoreError::ModeChange`): the bodies are gone |

## 9. Corruption handling

What carries a check:

| Record | Check on read |
|---|---|
| block body | checksum; decodes; header hashes to its key |
| undo record | checksum; decodes; height matches |
| header record | checksum; header hashes to its key |
| node mode | checksum |
| filter | hash equals `header.filter_hash` |
| tip pointer | names the last entry of the main-chain index |
| state tables (`utxos`, `names`, `accounts`, ...) | decoding only; values are covered by `verify_supply` and the state digest, not on every read |

At open the store checks that the tip pointer, the main-chain index, the MMR
size and the supply totals agree:

- A tip pointer that does not verify is restored from the main-chain index
  when everything else is consistent with it. (Connect and disconnect write
  both in one transaction, so in an undamaged database they agree.)
- A genesis marker that does not verify is rewritten when block 0 is this
  chain's genesis. A database whose genesis marker **and** block 0 belong to
  another chain is moved aside (`chain-<id>.redb.retired`) and a new one is
  started, as upstream.
- A pruning marker in a database that is not pruned is reset.
- Anything else (MMR size, supply totals, missing or damaged header of the
  tip, unreadable mode, missing markers) is `StoreError::ResyncRequired`.

`OpenReport` says what was found and done.

`StoreOptions::verify_engine` asks redb to verify the checksums of all its
pages before the store is used. redb then either confirms the file, falls
back to its previous sound commit (one whole earlier state), or reports the
file as corrupt, which is `ResyncRequired`.

After open:

- `verify_integrity(from, to)` scans the main-chain blocks of a height range
  and lists every missing or damaged header record, body, undo record and
  filter.
- Reading a damaged record returns `StoreError::Corrupt` with the height and
  hash where known.
- `recover(height)`: for damage at main-chain height `H` (typically a body),
  rolls the main chain back to `H - 1` using the undo records, removes the
  bodies that do not verify so the node downloads them again, keeps the
  sound bodies above (they reconnect when offered again), and returns a
  `RecoveryReport`. If an undo record needed on the way is itself damaged or
  missing, nothing is changed and the error is `ResyncRequired`.
- `rollback_to(height)` is the same operation without a damaged block.
- A main-chain body that is merely missing is taken back in place when the
  block is offered again and matches the header's commitments (no rollback).
- After `ResyncRequired` the node calls `Chain::set_aside(dir)` (rename,
  never delete) and synchronizes into a new database.

Upstream's one-time reset of invalid marks (a repair for its releases 1.0.0
and 1.0.1) is not automatic here; `reset_invalid_marks()` does it on request.

## 10. Crash behaviour

Guaranteed, given that the file system honours flushes:

- With `Durability::Immediate` (the default) a commit that has returned is
  on disk.
- After a crash at any point (process killed, power lost), reopening gives
  the state of the last completed commit: the old chain if a connect or a
  reorganization had not committed, the new one if it had. Never a mixture.
- A failed write transaction (validation failure, I/O error, injected
  failure) leaves the database and the in-memory state unchanged.

Not guaranteed:

- With `Durability::Eventual`, a commit that has returned may be lost by a
  power failure; the database then reopens at an earlier commit.
- If the storage device loses or reorders flushed data, or corrupts pages,
  redb may refuse the file, or, without `verify_engine`, the store may read
  damaged pages. The store's own checksums (section 9) catch damaged bodies,
  undo records, header records and the mode; damage to state tables is
  caught by `verify_supply`, by the state digest, or not at all. A damaged
  engine page can also make redb itself fail in ways the store cannot turn
  into an error.
- Side-branch blocks stored shortly before a crash, and invalid marks, are
  durable like any commit but are not part of the consensus state; losing
  them only means downloading or validating again.

## 11. Queries

`Chain::snapshot()` returns a `Snapshot`: one read transaction, so all its
answers describe one committed state. The query methods of `Chain` each take
a fresh snapshot. Listings page by offset (`Page { items, next }`), which
costs time proportional to the offset.

## 12. Not tested

- A real power failure or process kill on a real file system. Crashes are
  simulated with an in-memory file that records what was written and what
  was flushed.
- The refusal of a reorganization that forks below a pruned node's window
  through `process_block` (the same refusal is tested through
  `rollback_to`; the mainnet-sized branch needed for the other path was not
  built).
- The truncation bounds of returned transactions (4,096 / 64 MiB).
- Mainnet and testnet parameters (all tests run on devnet), blocks near the
  size limit, blocks with many shares or the maximum of 64 payouts, large
  unspent sets, very deep reorganizations of large blocks, memory use and
  file growth under them.
- Re-registration of a name after its grace period across a reorganization
  (expired records are covered by the digest comparison only).
- More than one writer thread (writers are serialized by a mutex; one
  writer with three reader threads is tested).
- Damage to redb's own pages while the store is running; behaviour of redb
  on a full disk.
- Side-branch eviction with many competing branches and at the default
  bounds.
- The checkpoint rules beyond the ported upstream test.
- `Durability::Eventual` losing commits.
