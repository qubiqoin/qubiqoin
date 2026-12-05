//! The daemon's own record of the wallet's transactions.
//!
//! The wallet engine keeps what it needs to spend: unspent outputs and a
//! summary per transaction, and it forgets blocks that were reorganised
//! away. An exchange needs more: one line per received or sent output with
//! its address, for ever, and the transactions of abandoned blocks (the
//! `removed` array of `listsinceblock`). This module keeps that, in
//! `ledger.json` in the data directory, written atomically.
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

/// One payment an exchange asked for under a request id of its own
/// (`sendtoaddress`, `sendmany`): the daemon makes it once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Hash of the destinations and amounts: the same id with another
    /// payment is refused.
    pub digest: String,
    /// The transactions made for it, oldest first. More than one only when
    /// an earlier one was refused by every node, abandoned or replaced.
    pub txids: Vec<String>,
    /// The inputs of the newest of them (`txid:index`). A later attempt
    /// spends at least one of them, so that two attempts can never both be
    /// confirmed.
    pub inputs: Vec<String>,
    /// Height of the block that holds the transaction, once it is in one.
    #[serde(default)]
    pub height: Option<u64>,
    pub created: u64,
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
    /// `txid:blockhash` of every transaction turned into entries.
    pub done: BTreeSet<String>,
    /// Entries of the main chain, in the order they were recorded.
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
        let ledger: Ledger =
            serde_json::from_slice(&bytes).map_err(|_| format!("{} is damaged", path.display()))?;
        if ledger.version != LEDGER_VERSION {
            return Err(format!("{} has an unknown version", path.display()));
        }
        Ok(Some(ledger))
    }

    /// Writes the ledger to `path`, atomically.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        qubiqoin_wallet_core::file::write_atomic(path, &bytes).map_err(|e| e.to_string())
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
            if self.done.contains(&key) {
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

    /// Drops the request ids whose transaction is buried deep enough.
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
}
