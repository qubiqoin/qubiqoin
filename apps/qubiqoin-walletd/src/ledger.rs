//! The daemon's own record of the wallet's transactions.
//!
//! The wallet engine keeps what it needs to spend: unspent outputs and a
//! summary per transaction, and it forgets blocks that were reorganised
//! away. An exchange needs more: one line per received or sent output with
//! its address, for ever, and the transactions of abandoned blocks (the
//! `removed` array of `listsinceblock`). This module keeps that, in
//! `ledger.json` in the data directory, written atomically. Entries that
//! are buried too deep to be reorganised away move, a fixed number at a
//! time, into archive parts that are written once and named in
//! `ledger.json` with their hash, so that the file rewritten at every
//! change does not grow with the history. In memory the ledger is whole.
//!
//! After every scan step [`Ledger::absorb`] compares the wallet with what
//! is recorded:
//!
//! * A block the wallet no longer has at its height is **stale**. Its
//!   entries move from the active list to a record of that block, kept
//!   with the hash of its parent so that an abandoned branch can be walked.
//! * Every transaction of the wallet's history that is not recorded yet
//!   becomes entries: one `receive` per output to one of the wallet's
//!   addresses, one `send` per output the wallet paid to someone, one
//!   reward entry per consensus payout.
//!
//! Change is not listed (as in Bitcoin Core), and neither are the wallet's
//! own Q-ID outputs: a pre-commitment or a name record is value the wallet
//! moved to itself.

use qubiqoin_client::NodeSource;
use qubiqoin_core::Hash32;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::{Transaction, TxOut};
use qubiqoin_wallet_core::keys::Purpose;
use qubiqoin_wallet_core::state::{HistoryKind, Owner};
use qubiqoin_wallet_core::wallet::Wallet;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

pub const LEDGER_VERSION: u32 = 1;
/// Records of abandoned blocks kept.
pub const MAX_STALE_BLOCKS: usize = 5_000;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Receive,
    Send,
    /// A consensus reward payout (`immature`, then `generate`).
    Reward,
}

/// One line of the wallet's history: one output of one transaction.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The transaction id; for a reward, the id of the payout outpoint.
    #[serde(with = "hex::serde")]
    pub txid: Hash32,
    pub vout: u32,
    pub kind: Kind,
    /// The address paid. Empty for an output without one.
    pub address: String,
    /// Qubit.
    pub amount: u64,
    /// The fee of the whole transaction, on `send` entries, when the wallet
    /// funded every input.
    #[serde(default)]
    pub fee: Option<u64>,
    pub height: u64,
    #[serde(with = "hex::serde")]
    pub block: Hash32,
    /// Timestamp of the block.
    pub time: u64,
    /// `pay`, `name_commit` or `name`.
    pub output: String,
}

/// A block that left the main chain, with the wallet's entries it held.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StaleBlock {
    #[serde(with = "hex::serde")]
    pub hash: Hash32,
    pub height: u64,
    /// Hash of the block before it, if it was known.
    #[serde(default)]
    pub prev: Option<String>,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainItem {
    pub height: u64,
    #[serde(with = "hex::serde")]
    pub hash: Hash32,
}

/// What the daemon knows about where one of its transactions is: whether a
/// node has it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Broadcast {
    /// A node said it has the transaction (it took it, or it answered
    /// that it knows it).
    Accepted,
    /// No node has said whether it has the transaction: the answer to the
    /// submission was lost or was an error that is not a refusal. A node
    /// may have it. The text says what happened last.
    Unknown(String),
    /// A node the transaction was handed to again refused it by a rule.
    /// The daemon keeps the transaction and its coins until the operator
    /// abandons or replaces it. The text is the rule.
    Rejected(String),
}

impl Broadcast {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Unknown(_) => "unknown",
            Self::Rejected(_) => "rejected",
        }
    }
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Accepted => None,
            Self::Unknown(d) | Self::Rejected(d) => Some(d),
        }
    }
}

/// What the daemon was told about a transaction it sent.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TxMeta {
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    /// Unix time the daemon first knew the transaction.
    #[serde(default)]
    pub first_seen: u64,
    /// Whether a node has the transaction. `None` in a record written
    /// before this was kept: looked up at the next opportunity.
    #[serde(default)]
    pub broadcast: Option<Broadcast>,
}

/// Where the payment of a request id stands.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    /// Reserved, on disk, before the payment was signed: it is being
    /// signed, recorded or handed to the nodes. A daemon that starts finds
    /// none of these: it decides each from what is on disk
    /// ([`Ledger::recover_requests`]).
    InProgress,
    /// A transaction was recorded for it: the newest of `txids`. (A record
    /// written before states were kept is one of these.)
    #[default]
    Sent,
    /// It ended before any transaction for it was recorded, so before any
    /// node could have been handed one; `error` says why. Final.
    Failed,
}

/// The error a failed request ended with.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RequestError {
    pub code: i64,
    pub message: String,
}

/// One payment an exchange asked for under a request id of its own
/// (`sendtoaddress`, `sendmany`): the daemon makes it once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Hash of the destinations and amounts: the same id with another
    /// payment is refused.
    pub digest: String,
    /// The transactions made for it, oldest first. More than one only when
    /// an earlier one was refused by every node, abandoned or replaced:
    /// each later one spends a coin of the one before, so at most one of
    /// them can ever be confirmed.
    pub txids: Vec<String>,
    /// The inputs of the newest of them (`txid:index`). A later attempt
    /// spends at least one of them, so that two attempts can never both be
    /// confirmed.
    pub inputs: Vec<String>,
    /// Height of the block that holds the transaction, once it is in one;
    /// for a failed request, the wallet's height when it failed.
    #[serde(default)]
    pub height: Option<u64>,
    pub created: u64,
    #[serde(default)]
    pub state: RequestState,
    /// While in progress: the id of the transaction being made. Signatures
    /// are not part of a transaction id, so it is known before signing.
    #[serde(default)]
    pub planned: Option<String>,
    #[serde(default)]
    pub error: Option<RequestError>,
}

/// What [`Ledger::recover_requests`] decided for a request that was in
/// progress when the daemon stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovered {
    /// Its transaction is recorded in the wallet: sent.
    Sent(String),
    /// Nothing was recorded for it: failed, nothing was sent.
    Failed,
    /// An attempt at a replacement was interrupted; the transaction made
    /// before stands.
    Earlier,
}

/// Confirmations after which a request id is forgotten (about a week of
/// blocks). A retry with the same id after that would be a new payment.
pub const REQUEST_MEMORY_BLOCKS: u64 = 10_080;

/// Where a `name_register` stands.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The pre-commitment is broadcast; the registration follows when it is
    /// old enough.
    Committed,
    /// The registration is broadcast and not yet in a block.
    RegisterBroadcast,
    Registered,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NameJob {
    pub name: String,
    /// The address the name will resolve to (the owner's when `None`).
    #[serde(default)]
    pub target: Option<String>,
    pub stage: Stage,
    #[serde(default)]
    pub commit_txid: Option<String>,
    #[serde(default)]
    pub register_txid: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// The last reason the registration could not be made yet (the wallet
    /// was locked, the node did not answer).
    #[serde(default)]
    pub waiting: Option<String>,
    pub fee_rate: u64,
    pub started: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    pub version: u32,
    /// The wallet this ledger belongs to (hex).
    pub wallet_id: String,
    /// The blocks the wallet had scanned at the last absorb (ascending).
    pub chain: Vec<ChainItem>,
    /// `txid:blockhash` of every transaction turned into entries, except
    /// those of entries in the archive (`done_archived`).
    pub done: BTreeSet<String>,
    /// Entries of the main chain, in the order they were recorded. The
    /// first `archived` of them are in the archive parts, the rest in
    /// `ledger.json`; in memory they are one list.
    pub entries: Vec<Entry>,
    pub stale: Vec<StaleBlock>,
    pub meta: BTreeMap<String, TxMeta>,
    pub name_jobs: Vec<NameJob>,
    /// Payments by request id.
    #[serde(default)]
    pub requests: BTreeMap<String, Request>,
    /// The wallet has not yet finished a scan from its birthday that found
    /// a full look-ahead of unused addresses at the end: a daemon over a
    /// wallet that was restored (or scanned again on request). Keys that
    /// are added meanwhile may have been paid in blocks already scanned.
    #[serde(default)]
    pub restore_scan: bool,
    /// During such a scan keys were added after blocks had been scanned:
    /// the scan is repeated from the birthday once it reaches the tip.
    #[serde(default)]
    pub late_keys: bool,
    /// Signed transactions of the wallet that every node asked refused, or
    /// that were abandoned: txid to its inputs (`txid:index`). A node that
    /// said it refused one may hold it anyway; the next payments spend one
    /// coin of each, so that it can never be confirmed next to them.
    #[serde(default)]
    pub released: BTreeMap<String, Vec<String>>,
    /// The archive parts that hold the oldest entries, in order.
    #[serde(default)]
    pub archive: Vec<ArchivePart>,
    /// How many of the first entries are in the archive parts.
    #[serde(skip)]
    pub archived: usize,
    /// The `done` keys of the archived entries.
    #[serde(skip)]
    pub done_archived: BTreeSet<String>,
    /// The highest block height of an archived entry.
    #[serde(skip)]
    pub archived_top: u64,
    /// Archive files that no longer belong to the ledger: removed after
    /// the next `ledger.json` that does not name them is on disk.
    #[serde(skip)]
    pub obsolete_parts: Vec<String>,
}

/// One archive part: a file in [`ARCHIVE_DIR`] with a run of entries that
/// are buried too deep to be reorganised away, written once and never
/// changed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ArchivePart {
    /// The file name, inside [`ARCHIVE_DIR`].
    pub file: String,
    pub entries: usize,
    pub done: usize,
    /// The tagged SHA3-256 hash of the file ([`archive_hash`]),
    /// hexadecimal: a part that was changed or exchanged is refused.
    pub hash: String,
}

/// The content of an archive part.
#[derive(Serialize, Deserialize)]
struct ArchiveFile {
    entries: Vec<Entry>,
    done: Vec<String>,
}

/// `ledger.json` as it is written: the entries and `done` keys that are
/// not in the archive.
#[derive(Serialize)]
struct LedgerOut<'a> {
    version: u32,
    wallet_id: &'a str,
    chain: &'a [ChainItem],
    done: &'a BTreeSet<String>,
    entries: &'a [Entry],
    stale: &'a [StaleBlock],
    meta: &'a BTreeMap<String, TxMeta>,
    name_jobs: &'a [NameJob],
    requests: &'a BTreeMap<String, Request>,
    restore_scan: bool,
    late_keys: bool,
    released: &'a BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "<[ArchivePart]>::is_empty")]
    archive: &'a [ArchivePart],
}

/// The directory of the archive parts, beside `ledger.json`.
pub const ARCHIVE_DIR: &str = "ledger-archive";
/// Entries in one archive part.
pub const ARCHIVE_PART_ENTRIES: usize = 10_000;
/// An entry is archived only when its block has at least this many blocks
/// on top of it: far more than the deepest reorganisation the wallet
/// follows ([`qubiqoin_wallet_core::state::REORG_WINDOW`]).
pub const ARCHIVE_DEPTH: u64 = 1_000;
/// The ledger version written while there are archive parts. A daemon
/// that knows only version 1 refuses such a ledger instead of reading it
/// without its archive.
pub const LEDGER_VERSION_ARCHIVED: u32 = 2;

/// The hash an archive part is named by in `ledger.json`.
pub fn archive_hash(bytes: &[u8]) -> String {
    hex::encode(qubiqoin_crypto::hash::tagged(
        "Qubiqoin/walletd/ledger-archive/v1",
        bytes,
    ))
}

/// One output of a transaction as the ledger lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub vout: u32,
    pub kind: Kind,
    pub address: String,
    pub amount: u64,
    pub output: &'static str,
}

fn output_name(o: &TxOut) -> &'static str {
    match o {
        TxOut::Pay { .. } => "pay",
        TxOut::Data { .. } => "data",
        TxOut::NameCommit { .. } => "name_commit",
        TxOut::Name { .. } => "name",
    }
}

/// Whether one of the transaction's inputs is a coin of the wallet's keys
/// (as far as the wallet still remembers its spent outputs).
pub fn spends_own_coin(wallet: &Wallet, tx: &Transaction) -> bool {
    tx.inputs.iter().any(|i| {
        wallet
            .state()
            .outputs
            .get(i)
            .is_some_and(|o| matches!(o.owner, Owner::Key(_)))
    })
}

/// The lines a transaction makes in the wallet's history.
///
/// `from_me`: the wallet funded the transaction. Then every output that is
/// not the wallet's change (a change key, or one of its Q-ID keys) is a
/// `send`. Every output to one of the wallet's keys is a `receive`, except
/// that change of its own transaction.
pub fn drafts(wallet: &Wallet, tx: &Transaction, from_me: bool) -> Vec<Draft> {
    let network = wallet.network();
    let mut out = Vec::new();
    for (i, o) in tx.outputs.iter().enumerate() {
        let (Some(commitment), Ok(vout)) = (o.commitment(), u32::try_from(i)) else {
            continue;
        };
        let address = Address::new(network, *commitment).encode();
        let own_path = match wallet.owner_of(commitment) {
            Some(Owner::Key(path)) => Some(path),
            _ => None,
        };
        let internal = from_me
            && own_path.is_some_and(|p| matches!(p.purpose, Purpose::Change | Purpose::Name));
        if from_me && !internal {
            out.push(Draft {
                vout,
                kind: Kind::Send,
                address: address.clone(),
                amount: o.value(),
                output: output_name(o),
            });
        }
        if own_path.is_some() && !internal {
            out.push(Draft {
                vout,
                kind: Kind::Receive,
                address,
                amount: o.value(),
                output: output_name(o),
            });
        }
    }
    out
}

fn done_key(txid: &Hash32, block: &Hash32) -> String {
    format!("{}:{}", hex::encode(txid), hex::encode(block))
}

fn archive_dir(ledger_path: &Path) -> std::path::PathBuf {
    ledger_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(ARCHIVE_DIR)
}

impl Ledger {
    pub fn new(wallet_id: &Hash32) -> Self {
        Self {
            version: LEDGER_VERSION,
            wallet_id: hex::encode(wallet_id),
            ..Self::default()
        }
    }

    /// Reads the ledger at `path`; `None` if there is no such file.
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("cannot read {}: {}", path.display(), e.kind())),
        };
        let mut ledger: Ledger =
            serde_json::from_slice(&bytes).map_err(|_| format!("{} is damaged", path.display()))?;
        let expected = if ledger.archive.is_empty() {
            LEDGER_VERSION
        } else {
            LEDGER_VERSION_ARCHIVED
        };
        if ledger.version != expected {
            return Err(format!("{} has an unknown version", path.display()));
        }
        ledger.version = LEDGER_VERSION;
        // The archive parts, oldest first, in front of the recent entries.
        let dir = archive_dir(path);
        let mut entries = Vec::new();
        for part in &ledger.archive {
            let file = dir.join(&part.file);
            let damaged = || format!("{} is missing or damaged", file.display());
            let bytes = std::fs::read(&file).map_err(|_| damaged())?;
            if archive_hash(&bytes) != part.hash {
                return Err(damaged());
            }
            let content: ArchiveFile = serde_json::from_slice(&bytes).map_err(|_| damaged())?;
            if content.entries.len() != part.entries || content.done.len() != part.done {
                return Err(damaged());
            }
            for e in &content.entries {
                ledger.archived_top = ledger.archived_top.max(e.height);
            }
            entries.extend(content.entries);
            ledger.done_archived.extend(content.done);
        }
        ledger.archived = entries.len();
        entries.append(&mut ledger.entries);
        ledger.entries = entries;
        Ok(Some(ledger))
    }

    /// Writes the ledger to `path`, atomically. Entries buried deep enough
    /// go into archive parts first, [`ARCHIVE_PART_ENTRIES`] at a time, so
    /// that what is rewritten at every change does not grow with the
    /// history.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.save_with_parts_of(path, ARCHIVE_PART_ENTRIES)
    }

    /// As [`Ledger::save`], with archive parts of `part_entries` entries.
    pub fn save_with_parts_of(&mut self, path: &Path, part_entries: usize) -> Result<(), String> {
        let tip = self.chain.last().map_or(0, |c| c.height);
        while part_entries > 0 && self.entries.len() - self.archived >= part_entries {
            let run = &self.entries[self.archived..self.archived + part_entries];
            if run
                .iter()
                .any(|e| e.height.saturating_add(ARCHIVE_DEPTH) > tip)
            {
                break;
            }
            if let Err(e) = self.write_part(path, part_entries) {
                // The ledger is still written whole below; archiving is
                // tried again at the next save.
                tracing::warn!("ledger archive: {e}");
                break;
            }
        }
        let version = if self.archive.is_empty() {
            LEDGER_VERSION
        } else {
            LEDGER_VERSION_ARCHIVED
        };
        let out = LedgerOut {
            version,
            wallet_id: &self.wallet_id,
            chain: &self.chain,
            done: &self.done,
            entries: &self.entries[self.archived..],
            stale: &self.stale,
            meta: &self.meta,
            name_jobs: &self.name_jobs,
            requests: &self.requests,
            restore_scan: self.restore_scan,
            late_keys: self.late_keys,
            released: &self.released,
            archive: &self.archive,
        };
        let bytes = serde_json::to_vec(&out).map_err(|e| e.to_string())?;
        qubiqoin_wallet_core::file::write_atomic(path, &bytes).map_err(|e| e.to_string())?;
        let dir = archive_dir(path);
        for file in std::mem::take(&mut self.obsolete_parts) {
            if !self.archive.iter().any(|p| p.file == file) {
                let _ = std::fs::remove_file(dir.join(file));
            }
        }
        Ok(())
    }

    /// Writes the next `count` entries after the archived ones into a new
    /// archive part, with their `done` keys.
    fn write_part(&mut self, path: &Path, count: usize) -> Result<(), String> {
        let run = &self.entries[self.archived..self.archived + count];
        let keys: BTreeSet<String> = run
            .iter()
            .map(|e| done_key(&e.txid, &e.block))
            .filter(|k| self.done.contains(k))
            .collect();
        let content = ArchiveFile {
            entries: run.to_vec(),
            done: keys.iter().cloned().collect(),
        };
        let bytes = serde_json::to_vec(&content).map_err(|e| e.to_string())?;
        let dir = archive_dir(path);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {}", dir.display(), e.kind()))?;
        // A name that the ledger on disk may still name is never reused.
        let number = self
            .archive
            .iter()
            .map(|p| p.file.as_str())
            .chain(self.obsolete_parts.iter().map(String::as_str))
            .filter_map(|f| f.strip_prefix("part-")?.strip_suffix(".json")?.parse().ok())
            .max()
            .unwrap_or(0u64)
            + 1;
        let file = format!("part-{number:08}.json");
        qubiqoin_wallet_core::file::write_atomic(&dir.join(&file), &bytes)
            .map_err(|e| e.to_string())?;
        for e in run {
            self.archived_top = self.archived_top.max(e.height);
        }
        for k in &keys {
            self.done.remove(k);
        }
        self.archive.push(ArchivePart {
            file,
            entries: count,
            done: keys.len(),
            hash: archive_hash(&bytes),
        });
        self.done_archived.extend(keys);
        self.archived += count;
        Ok(())
    }

    /// Takes every entry back out of the archive: the next save writes
    /// them into `ledger.json` and removes the parts. For a change that
    /// reaches into archived entries (a scan from the birthday, a
    /// reorganisation deeper than [`ARCHIVE_DEPTH`]).
    fn unarchive(&mut self) {
        if self.archive.is_empty() {
            return;
        }
        self.obsolete_parts
            .extend(self.archive.drain(..).map(|p| p.file));
        self.done.append(&mut self.done_archived);
        self.archived = 0;
        self.archived_top = 0;
    }

    fn is_done(&self, key: &str) -> bool {
        self.done.contains(key) || self.done_archived.contains(key)
    }

    /// The hash the ledger last saw at `height` on the wallet's chain.
    pub fn chain_hash(&self, height: u64) -> Option<Hash32> {
        self.chain
            .iter()
            .find(|c| c.height == height)
            .map(|c| c.hash)
    }

    pub fn stale_block(&self, hash: &Hash32) -> Option<&StaleBlock> {
        self.stale.iter().find(|s| s.hash == *hash)
    }

    /// Every abandoned block of the branch that `hash` was on: its
    /// ancestors down to the main chain and the blocks built on them.
    /// Returns the blocks and the height of the last block the branch
    /// shares with the main chain. `None` if `hash` is not a recorded
    /// abandoned block.
    pub fn stale_branch(&self, hash: &Hash32) -> Option<(Vec<&StaleBlock>, u64)> {
        let start = self.stale_block(hash)?;
        let mut branch: Vec<&StaleBlock> = vec![start];
        let mut on_branch: BTreeSet<String> = BTreeSet::new();
        on_branch.insert(hex::encode(start.hash));
        // Ancestors.
        let mut lowest = start;
        while let Some(parent) = lowest
            .prev
            .as_deref()
            .and_then(|p| self.stale.iter().find(|s| hex::encode(s.hash) == p))
        {
            if !on_branch.insert(hex::encode(parent.hash)) {
                break;
            }
            branch.push(parent);
            lowest = parent;
        }
        let fork_height = lowest.height.saturating_sub(1);
        // Descendants: blocks whose parent is on the branch.
        let mut later: Vec<&StaleBlock> = self.stale.iter().collect();
        later.sort_by_key(|s| s.height);
        for s in later {
            if s.prev.as_deref().is_some_and(|p| on_branch.contains(p))
                && on_branch.insert(hex::encode(s.hash))
            {
                branch.push(s);
            }
        }
        branch.sort_by_key(|s| s.height);
        Some((branch, fork_height))
    }

    /// Brings the ledger up to the wallet's state. Returns whether anything
    /// changed. On an error (the node could not serve a transaction) what
    /// was recorded so far stays, and the next call continues.
    pub fn absorb(&mut self, wallet: &Wallet, source: &NodeSource) -> Result<bool, String> {
        let mut changed = false;
        let recent = &wallet.state().scan.recent;
        let now_at: HashMap<u64, Hash32> = recent.iter().map(|r| (r.height, r.hash)).collect();
        let next_height = wallet.next_height();

        // 1. Blocks that left the wallet's chain.
        let old = std::mem::take(&mut self.chain);
        let old_at: HashMap<u64, Hash32> = old.iter().map(|c| (c.height, c.hash)).collect();
        for item in &old {
            let gone = match now_at.get(&item.height) {
                Some(h) => *h != item.hash,
                // Not in the wallet's window: abandoned if the wallet was
                // rewound below it, merely old otherwise.
                None => item.height >= next_height,
            };
            if !gone || self.stale.iter().any(|s| s.hash == item.hash) {
                continue;
            }
            if item.height <= self.archived_top {
                self.unarchive();
            }
            let mut entries = Vec::new();
            self.entries.retain(|e| {
                if e.block == item.hash {
                    entries.push(e.clone());
                    false
                } else {
                    true
                }
            });
            let suffix = format!(":{}", hex::encode(item.hash));
            self.done.retain(|k| !k.ends_with(&suffix));
            self.stale.push(StaleBlock {
                hash: item.hash,
                height: item.height,
                prev: item
                    .height
                    .checked_sub(1)
                    .and_then(|h| old_at.get(&h))
                    .map(hex::encode),
                entries,
            });
            changed = true;
        }
        if self.stale.len() > MAX_STALE_BLOCKS {
            let excess = self.stale.len() - MAX_STALE_BLOCKS;
            self.stale.drain(..excess);
        }
        // A block that is on the chain (again) is not stale.
        let before = self.stale.len();
        self.stale
            .retain(|s| now_at.get(&s.height) != Some(&s.hash));
        changed |= self.stale.len() != before;
        let new_chain: Vec<ChainItem> = recent
            .iter()
            .map(|r| ChainItem {
                height: r.height,
                hash: r.hash,
            })
            .collect();
        changed |= new_chain != old;
        self.chain = new_chain;

        // 2. Transactions of the wallet's history that are not recorded.
        let mut history: Vec<_> = wallet.state().history.iter().collect();
        history.sort_by_key(|h| h.height);
        for he in history {
            let block = match now_at.get(&he.height) {
                Some(h) => *h,
                None => match source.verified_header(he.height) {
                    Ok(Some(h)) => h.hash(),
                    Ok(None) => continue,
                    Err(e) => return Err(e.to_string()),
                },
            };
            let key = done_key(&he.txid, &block);
            if self.is_done(&key) {
                continue;
            }
            let mut fresh: Vec<Entry> = Vec::new();
            let entry = |d: Draft, fee: Option<u64>| Entry {
                txid: he.txid,
                vout: d.vout,
                kind: d.kind,
                address: d.address,
                amount: d.amount,
                fee,
                height: he.height,
                block,
                time: he.time,
                output: d.output.to_string(),
            };
            if he.kind == HistoryKind::Mined {
                // The payouts of the block, checked against its header.
                let payouts = source
                    .payouts_verified(he.height)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("no payouts for block {}", he.height))?;
                for (outpoint, payout) in payouts {
                    if !matches!(wallet.owner_of(&payout.owner), Some(Owner::Key(_))) {
                        continue;
                    }
                    fresh.push(entry(
                        Draft {
                            vout: outpoint.index,
                            kind: Kind::Reward,
                            address: Address::new(wallet.network(), payout.owner).encode(),
                            amount: payout.value,
                            output: "pay",
                        },
                        None,
                    ));
                }
            } else {
                let tx = match wallet.pending().iter().find(|p| p.txid == he.txid) {
                    Some(p) => p.tx.clone(),
                    None => source
                        .transaction(&he.txid)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| {
                            format!(
                                "the node does not serve transaction {}",
                                hex::encode(he.txid)
                            )
                        })?,
                };
                // The wallet forgets outputs spent long ago; for those the
                // history's own sum says whether the wallet paid.
                let from_me = spends_own_coin(wallet, &tx)
                    || (he.spent > 0
                        && matches!(
                            he.kind,
                            HistoryKind::Sent | HistoryKind::Internal | HistoryKind::Name
                        ));
                for d in drafts(wallet, &tx, from_me) {
                    let fee = if d.kind == Kind::Send { he.fee } else { None };
                    fresh.push(entry(d, fee));
                }
            }
            self.entries.extend(fresh);
            self.done.insert(key);
            changed = true;
            let id = hex::encode(he.txid);
            for r in self.requests.values_mut() {
                if r.txids.last() == Some(&id) {
                    r.height = Some(he.height);
                }
            }
        }
        Ok(changed)
    }

    /// Forgets everything that was derived from blocks, before the wallet
    /// scans the chain again from its birthday. The records of abandoned
    /// blocks, comments, request ids and name registrations stay: a scan
    /// that is repeated is not a reorganisation, and nothing is reported
    /// as removed because of it.
    pub fn reset_for_rescan(&mut self) {
        self.unarchive();
        self.chain.clear();
        self.done.clear();
        self.entries.clear();
    }

    /// Sets what is known about whether a node has `txid`.
    pub fn set_broadcast(&mut self, txid: &Hash32, state: Broadcast) -> bool {
        let meta = self.meta.entry(hex::encode(txid)).or_default();
        if meta.first_seen == 0 {
            meta.first_seen = qubiqoin_core::now();
        }
        if meta.broadcast.as_ref() == Some(&state) {
            return false;
        }
        meta.broadcast = Some(state);
        true
    }

    pub fn broadcast_of(&self, txid: &Hash32) -> Option<&Broadcast> {
        self.meta
            .get(&hex::encode(txid))
            .and_then(|m| m.broadcast.as_ref())
    }

    /// Reserves `id` for a payment whose transaction will be `planned`: a
    /// new record, or a record whose earlier transaction is dead and is
    /// being replaced. The caller writes the ledger to disk before the
    /// payment is signed.
    pub fn reserve_request(&mut self, id: &str, digest: &str, planned: &Hash32, now: u64) {
        let r = self
            .requests
            .entry(id.to_string())
            .or_insert_with(|| Request {
                digest: digest.to_string(),
                txids: Vec::new(),
                inputs: Vec::new(),
                height: None,
                created: now,
                state: RequestState::InProgress,
                planned: None,
                error: None,
            });
        r.state = RequestState::InProgress;
        r.planned = Some(hex::encode(planned));
        r.error = None;
    }

    /// Records that the transaction `txid`, spending `inputs`, was made for
    /// the request `id`.
    pub fn request_sent(&mut self, id: &str, digest: &str, txid: &Hash32, inputs: Vec<String>) {
        let r = self
            .requests
            .entry(id.to_string())
            .or_insert_with(|| Request {
                digest: digest.to_string(),
                txids: Vec::new(),
                inputs: Vec::new(),
                height: None,
                created: qubiqoin_core::now(),
                state: RequestState::Sent,
                planned: None,
                error: None,
            });
        let txid = hex::encode(txid);
        if r.txids.last() != Some(&txid) {
            r.txids.push(txid);
        }
        r.inputs = inputs;
        r.height = None;
        r.state = RequestState::Sent;
        r.planned = None;
        r.error = None;
    }

    /// Records that the attempt in progress for `id` ended before its
    /// transaction was recorded. A request that has no transaction yet is
    /// failed for good; one whose earlier transaction is being replaced
    /// keeps that transaction as its outcome.
    pub fn request_failed(&mut self, id: &str, code: i64, message: &str, tip: u64) {
        let Some(r) = self.requests.get_mut(id) else {
            return;
        };
        if r.state != RequestState::InProgress {
            return;
        }
        r.planned = None;
        if r.txids.is_empty() {
            r.state = RequestState::Failed;
            r.height = Some(tip);
            r.error = Some(RequestError {
                code,
                message: message.to_string(),
            });
        } else {
            r.state = RequestState::Sent;
        }
    }

    /// Decides every request that was in progress when the daemon
    /// stopped, from what is on disk. A transaction is handed to a node
    /// only after it was recorded in the wallet (`recorded` finds it there
    /// and returns its inputs), so a request whose transaction is not
    /// recorded never reached a node. `tip` is the wallet's height.
    pub fn recover_requests(
        &mut self,
        recorded: impl Fn(&Hash32) -> Option<Vec<String>>,
        tip: u64,
    ) -> Vec<(String, Recovered)> {
        let mut out = Vec::new();
        for (id, r) in self.requests.iter_mut() {
            let planned = r
                .planned
                .as_deref()
                .and_then(|t| hex::decode(t).ok())
                .and_then(|v| Hash32::try_from(v).ok());
            let found = planned.and_then(|t| recorded(&t).map(|inputs| (t, inputs)));
            match (r.state, found) {
                // Recorded in the wallet but not in the ledger: the daemon
                // stopped between writing the two files.
                (RequestState::InProgress, Some((txid, inputs))) => {
                    let text = hex::encode(txid);
                    if r.txids.last() != Some(&text) {
                        r.txids.push(text.clone());
                    }
                    r.inputs = inputs;
                    r.height = None;
                    r.state = RequestState::Sent;
                    r.planned = None;
                    r.error = None;
                    out.push((id.clone(), Recovered::Sent(text)));
                }
                (RequestState::InProgress, None) if r.txids.is_empty() => {
                    r.state = RequestState::Failed;
                    r.planned = None;
                    r.height = Some(tip);
                    r.error = Some(RequestError {
                        code: crate::error::RPC_WALLET_ERROR,
                        message: "the daemon stopped before the transaction for this request was recorded; no node was handed it".into(),
                    });
                    out.push((id.clone(), Recovered::Failed));
                }
                (RequestState::InProgress, None) => {
                    r.state = RequestState::Sent;
                    r.planned = None;
                    out.push((id.clone(), Recovered::Earlier));
                }
                _ => {}
            }
        }
        out
    }

    /// Drops the request ids whose transaction is buried deep enough, and
    /// failed ones as long after they failed.
    pub fn forget_old_requests(&mut self, tip: u64) -> bool {
        let before = self.requests.len();
        self.requests.retain(|_, r| {
            !r.height
                .is_some_and(|h| h.saturating_add(REQUEST_MEMORY_BLOCKS) < tip)
        });
        self.requests.len() != before
    }

    /// Notes when the daemon first knew a transaction and what it was told
    /// about it.
    pub fn note_sent(&mut self, txid: &Hash32, comment: Option<String>, to: Option<String>) {
        let meta = self.meta.entry(hex::encode(txid)).or_default();
        if meta.first_seen == 0 {
            meta.first_seen = qubiqoin_core::now();
        }
        if comment.is_some() {
            meta.comment = comment;
        }
        if to.is_some() {
            meta.to = to;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(n: u8) -> Hash32 {
        [n; 32]
    }

    fn stale(n: u8, height: u64, prev: Option<u8>) -> StaleBlock {
        StaleBlock {
            hash: block(n),
            height,
            prev: prev.map(|p| hex::encode(block(p))),
            entries: vec![Entry {
                txid: [n ^ 0xff; 32],
                vout: 0,
                kind: Kind::Receive,
                address: "a".into(),
                amount: u64::from(n),
                fee: None,
                height,
                block: block(n),
                time: 0,
                output: "pay".into(),
            }],
        }
    }

    #[test]
    fn an_abandoned_branch_is_walked_in_both_directions() {
        let mut l = Ledger::new(&[1; 32]);
        // Main chain block 9 at height 10 is the fork point's block; the
        // abandoned branch is 11 -> 12 -> 13 at heights 11..13, and an
        // unrelated abandoned block 20 at height 30.
        l.stale = vec![
            stale(12, 12, Some(11)),
            stale(11, 11, Some(9)),
            stale(13, 13, Some(12)),
            stale(20, 30, Some(19)),
        ];
        let (branch, fork) = l.stale_branch(&block(12)).unwrap();
        assert_eq!(fork, 10);
        assert_eq!(
            branch.iter().map(|s| s.height).collect::<Vec<_>>(),
            vec![11, 12, 13]
        );
        let (branch, fork) = l.stale_branch(&block(20)).unwrap();
        assert_eq!((branch.len(), fork), (1, 29));
        assert!(l.stale_branch(&block(99)).is_none());
    }

    #[test]
    fn the_ledger_round_trips_through_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.json");
        assert_eq!(Ledger::load(&path).unwrap(), None);
        let mut l = Ledger::new(&[7; 32]);
        l.stale.push(stale(3, 5, None));
        l.entries.push(stale(4, 6, None).entries[0].clone());
        l.done.insert(done_key(&[1; 32], &[2; 32]));
        l.note_sent(&[9; 32], Some("c".into()), None);
        l.name_jobs.push(NameJob {
            name: "alice".into(),
            target: None,
            stage: Stage::Committed,
            commit_txid: Some("00".into()),
            register_txid: None,
            error: None,
            waiting: None,
            fee_rate: 1000,
            started: 1,
        });
        l.save(&path).unwrap();
        assert_eq!(Ledger::load(&path).unwrap(), Some(l));
        std::fs::write(&path, b"{").unwrap();
        assert!(Ledger::load(&path).is_err());
    }

    fn entry(n: u32, height: u64) -> Entry {
        let mut txid = [0u8; 32];
        txid[..4].copy_from_slice(&n.to_le_bytes());
        Entry {
            txid,
            vout: 0,
            kind: Kind::Receive,
            address: format!("a{n}"),
            amount: u64::from(n),
            fee: None,
            height,
            block: [(height % 251) as u8; 32],
            time: height,
            output: "pay".into(),
        }
    }

    /// A ledger with `n` entries, one per block from height 1, and its
    /// chain at `tip`.
    fn history(n: u32, tip: u64) -> Ledger {
        let mut l = Ledger::new(&[5; 32]);
        for i in 0..n {
            let e = entry(i, u64::from(i) + 1);
            l.done.insert(done_key(&e.txid, &e.block));
            l.entries.push(e);
        }
        l.chain.push(ChainItem {
            height: tip,
            hash: [9; 32],
        });
        l
    }

    #[test]
    fn deep_entries_go_into_archive_parts_and_come_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.json");
        // 2,500 entries; the chain is 1,000 blocks above the 1,700th.
        let mut l = history(2_500, 1_700 + ARCHIVE_DEPTH);
        l.save_with_parts_of(&path, 500).unwrap();
        assert_eq!(l.archive.len(), 3, "only parts whose every entry is deep");
        assert_eq!(l.archived, 1_500);
        let small = std::fs::metadata(&path).unwrap().len();
        let loaded = Ledger::load(&path).unwrap().unwrap();
        assert_eq!(loaded, l);
        assert_eq!(loaded.entries.len(), 2_500);
        assert_eq!(loaded.done.len() + loaded.done_archived.len(), 2_500);
        // What is rewritten at every change is the recent part only.
        let mut whole = history(2_500, 1_700 + ARCHIVE_DEPTH);
        whole
            .save_with_parts_of(&dir.path().join("whole.json"), 0)
            .unwrap();
        let big = std::fs::metadata(dir.path().join("whole.json"))
            .unwrap()
            .len();
        assert!(small * 2 < big, "{small} / {big}");
        // A part that was changed is refused, not skipped.
        let part = dir.path().join(ARCHIVE_DIR).join(&l.archive[1].file);
        let mut bytes = std::fs::read(&part).unwrap();
        let at = bytes.len() / 2;
        bytes[at] ^= 1;
        std::fs::write(&part, &bytes).unwrap();
        let e = Ledger::load(&path).unwrap_err();
        assert!(e.contains("missing or damaged"), "{e}");
    }

    #[test]
    fn a_scan_from_the_birthday_takes_the_archive_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.json");
        let mut l = history(1_200, 1_200 + ARCHIVE_DEPTH);
        l.save_with_parts_of(&path, 400).unwrap();
        assert_eq!(l.archive.len(), 3);
        let first = dir.path().join(ARCHIVE_DIR).join(&l.archive[0].file);
        assert!(first.is_file());
        l.reset_for_rescan();
        assert!(l.archive.is_empty() && l.entries.is_empty() && l.done_archived.is_empty());
        l.save_with_parts_of(&path, 400).unwrap();
        assert!(
            !first.exists(),
            "the parts are removed once no ledger names them"
        );
        let loaded = Ledger::load(&path).unwrap().unwrap();
        assert_eq!(loaded.version, LEDGER_VERSION);
        assert!(loaded.entries.is_empty() && loaded.archive.is_empty());
        // A ledger that names parts is version 2: a daemon that knows only
        // version 1 refuses it rather than lose the archived entries.
        let mut l = history(800, 800 + ARCHIVE_DEPTH);
        l.save_with_parts_of(&path, 400).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("{\"version\":2,"), "{}", &text[..40]);
    }

    #[test]
    fn a_request_is_bound_to_one_outcome() {
        let mut l = Ledger::new(&[1; 32]);
        let (t1, t2) = ([0x11; 32], [0x22; 32]);
        l.reserve_request("w-1", "d", &t1, 100);
        assert_eq!(l.requests["w-1"].state, RequestState::InProgress);
        assert_eq!(l.requests["w-1"].planned, Some(hex::encode(t1)));
        l.request_sent("w-1", "d", &t1, vec!["aa:0".into()]);
        let r = &l.requests["w-1"];
        assert_eq!(
            (r.state, r.txids.clone()),
            (RequestState::Sent, vec![hex::encode(t1)])
        );
        assert!(r.planned.is_none());
        // A replacement of a dead transaction that fails leaves the
        // earlier transaction as the outcome.
        l.reserve_request("w-1", "d", &t2, 200);
        l.request_failed("w-1", -6, "no funds", 50);
        let r = &l.requests["w-1"];
        assert_eq!(
            (r.state, r.txids.len(), r.created),
            (RequestState::Sent, 1, 100)
        );
        // A request without a transaction fails for good.
        l.reserve_request("w-2", "d", &t2, 300);
        l.request_failed("w-2", -13, "locked", 50);
        let r = &l.requests["w-2"];
        assert_eq!(r.state, RequestState::Failed);
        assert_eq!(r.error.as_ref().map(|e| e.code), Some(-13));
        assert_eq!(r.height, Some(50));
        // A failure does not overwrite an outcome that is not in progress.
        l.request_failed("w-2", -4, "other", 60);
        assert_eq!(l.requests["w-2"].error.as_ref().map(|e| e.code), Some(-13));
        // Failed requests are forgotten as long after as sent ones.
        assert!(!l.forget_old_requests(50 + REQUEST_MEMORY_BLOCKS));
        assert!(l.forget_old_requests(51 + REQUEST_MEMORY_BLOCKS));
        assert!(!l.requests.contains_key("w-2") && l.requests.contains_key("w-1"));
    }

    #[test]
    fn requests_in_progress_are_decided_from_what_is_on_disk() {
        let mut l = Ledger::new(&[1; 32]);
        let (recorded, lost, again) = ([0x31; 32], [0x32; 32], [0x33; 32]);
        l.reserve_request("recorded", "d", &recorded, 1);
        l.reserve_request("lost", "d", &lost, 1);
        l.request_sent("again", "d", &[0x30; 32], vec![]);
        l.reserve_request("again", "d", &again, 1);
        l.request_sent("done", "d", &[0x34; 32], vec![]);
        let decided =
            l.recover_requests(|t| (*t == recorded).then(|| vec!["bb:1".to_string()]), 77);
        assert_eq!(decided.len(), 3);
        let r = &l.requests["recorded"];
        assert_eq!(r.state, RequestState::Sent);
        assert_eq!(r.txids, vec![hex::encode(recorded)]);
        assert_eq!(r.inputs, vec!["bb:1".to_string()]);
        let r = &l.requests["lost"];
        assert_eq!((r.state, r.height), (RequestState::Failed, Some(77)));
        assert!(r.txids.is_empty() && r.planned.is_none());
        let r = &l.requests["again"];
        assert_eq!((r.state, r.txids.len()), (RequestState::Sent, 1));
        // Deciding again changes nothing.
        assert!(l.recover_requests(|_| None, 78).is_empty());
        // A record written before states were kept is a sent one.
        let old: Request = serde_json::from_str(
            r#"{"digest":"d","txids":["00"],"inputs":[],"height":null,"created":1}"#,
        )
        .unwrap();
        assert_eq!(old.state, RequestState::Sent);
    }
}
