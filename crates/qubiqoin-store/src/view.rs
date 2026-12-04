// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! The state a block or transaction is validated against.
//!
//! Every read that can fail returns an error; a failed read is never
//! reported as "not found", "unspent" or zero. Core's [`RewardView`] has no
//! way to report an error, so the reward state a block needs is read *before*
//! validation starts ([`RewardState::load`]) and handed to core from memory.

use crate::error::{Result, StoreError};
use crate::records::{decode_account, decode_header_record, decode_name, decode_utxo};
use crate::tables::{Kv, KvU64, due_key, h32, outpoint_key};
use crate::types::HeaderRecord;
use qubiqoin_core::consensus::{StateView, Utxo};
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::mmr::{self, MmrNode, MmrStore};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::params::MAX_PAYOUTS_PER_BLOCK;
use qubiqoin_core::reward::{Account, RewardView};
use qubiqoin_core::{CoreError, Hash32, OutPoint};
use redb::ReadOnlyTable;
use std::cell::Cell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};

pub(crate) const HISTORY: usize = WINDOW + 1;

pub(crate) type RoBytes = ReadOnlyTable<&'static [u8], &'static [u8]>;
pub(crate) type RoU64 = ReadOnlyTable<u64, &'static [u8]>;

pub(crate) fn storage(e: StoreError) -> CoreError {
    CoreError::Storage(e.to_string())
}

// ---- typed reads -----------------------------------------------------------

pub(crate) fn get_header(headers: &dyn Kv, hash: &Hash32) -> Result<Option<HeaderRecord>> {
    match headers.get_vec(hash)? {
        Some(v) => {
            let rec = decode_header_record(&v).map_err(|e| match e {
                StoreError::Corrupt { what, detail, .. } => {
                    StoreError::corrupt_at(what, None, Some(*hash), detail)
                }
                e => e,
            })?;
            if rec.header.hash() != *hash {
                return Err(StoreError::corrupt_at(
                    "header record",
                    None,
                    Some(*hash),
                    "stored under another block's hash",
                ));
            }
            Ok(Some(rec))
        }
        None => Ok(None),
    }
}

pub(crate) fn get_main(main: &dyn KvU64, height: u64) -> Result<Option<Hash32>> {
    match main.get_at(height)? {
        Some(v) => Ok(Some(h32(&v)?)),
        None => Ok(None),
    }
}

pub(crate) fn get_utxo(utxos: &dyn Kv, o: &OutPoint) -> Result<Option<Utxo>> {
    match utxos.get_vec(&outpoint_key(o))? {
        Some(v) => Ok(Some(decode_utxo(&v)?)),
        None => Ok(None),
    }
}

pub(crate) fn get_name(names: &dyn Kv, name: &[u8]) -> Result<Option<NameRecord>> {
    match names.get_vec(name)? {
        Some(v) => Ok(Some(decode_name(&v)?)),
        None => Ok(None),
    }
}

pub(crate) fn get_account(accounts: &dyn Kv, owner: &Hash32) -> Result<Option<Account>> {
    match accounts.get_vec(owner)? {
        Some(v) => Ok(Some(decode_account(&v)?)),
        None => Ok(None),
    }
}

/// Accounts with `since <= max_since`, ordered by (since, owner), at most
/// `limit`: the payout queue as consensus defines it.
pub(crate) fn load_due(
    due: &dyn Kv,
    accounts: &dyn Kv,
    max_since: u64,
    limit: usize,
) -> Result<Vec<(Hash32, Account)>> {
    let hi = due_key(max_since, &[0xff; 32]);
    let mut out = Vec::new();
    for k in due.keys_upto(&hi, limit)? {
        let owner = h32(k.get(8..).unwrap_or_default())?;
        let Some(a) = get_account(accounts, &owner)? else {
            return Err(StoreError::corrupt(
                "payout queue",
                "an entry has no account",
            ));
        };
        out.push((owner, a));
    }
    Ok(out)
}

/// (timestamp, difficulty) of up to [`HISTORY`] headers ending at `hash`,
/// following parents, oldest first.
pub(crate) fn branch_history(headers: &dyn Kv, hash: &Hash32) -> Result<Vec<(u64, u128)>> {
    let mut out = Vec::with_capacity(HISTORY);
    let mut cur = *hash;
    while out.len() < HISTORY {
        let rec = get_header(headers, &cur)?.ok_or_else(|| {
            StoreError::corrupt_at("header record", None, Some(cur), "ancestor header missing")
        })?;
        out.push((rec.header.timestamp, rec.header.difficulty));
        if rec.header.height == 0 {
            break;
        }
        cur = rec.header.prev;
    }
    out.reverse();
    Ok(out)
}

// ---- MMR -------------------------------------------------------------------

/// The peaks of the MMR, read up front. `mmr::root` and `mmr::append` only
/// ever ask for peaks, so with every peak present they cannot panic.
pub(crate) struct PeakStore(HashMap<u64, MmrNode>);

impl MmrStore for PeakStore {
    fn mmr_get(&self, pos: u64) -> Option<MmrNode> {
        self.0.get(&pos).copied()
    }
}

pub(crate) fn load_peaks(table: &dyn KvU64, leaves: u64) -> Result<PeakStore> {
    let mut m = HashMap::new();
    for (pos, _, _) in mmr::peaks(leaves) {
        let v = table.get_at(pos)?.ok_or_else(|| {
            StoreError::corrupt("MMR", format!("node {pos} of {leaves} leaves is missing"))
        })?;
        let node = MmrNode::from_bytes(&v)
            .ok_or_else(|| StoreError::corrupt("MMR", format!("node {pos} has a wrong length")))?;
        m.insert(pos, node);
    }
    Ok(PeakStore(m))
}

/// An [`MmrStore`] over a table that remembers a failed read instead of
/// reporting the node as absent.
pub(crate) struct MmrReader<'a> {
    pub table: &'a dyn KvU64,
    pub error: Cell<Option<StoreError>>,
}

impl MmrStore for MmrReader<'_> {
    fn mmr_get(&self, pos: u64) -> Option<MmrNode> {
        match self.table.get_at(pos) {
            Ok(Some(v)) => match MmrNode::from_bytes(&v) {
                Some(n) => Some(n),
                None => {
                    self.error.set(Some(StoreError::corrupt(
                        "MMR",
                        format!("node {pos} has a wrong length"),
                    )));
                    None
                }
            },
            Ok(None) => None,
            Err(e) => {
                self.error.set(Some(e));
                None
            }
        }
    }
}

// ---- reward state ----------------------------------------------------------

/// The reward state one block needs, read before validation.
#[derive(Clone, Debug, Default)]
pub(crate) struct RewardState {
    pub pool: u64,
    /// Accounts read in advance (`None`: the owner has no account).
    pub accounts: BTreeMap<Hash32, Option<Account>>,
    /// The payout queue for `due_query`, in payout order.
    pub due: Vec<(Hash32, Account)>,
    /// (max_since, limit) the queue was read for.
    pub due_query: Option<(u64, usize)>,
}

impl RewardState {
    /// Reads the pool, the accounts of `owners` and the accounts due in a
    /// block at `height`. Any read error is returned.
    pub fn load(
        accounts: &dyn Kv,
        due: &dyn Kv,
        pool: u64,
        owners: impl IntoIterator<Item = Hash32>,
        height: u64,
        payout_interval: u64,
    ) -> Result<Self> {
        let mut s = Self {
            pool,
            ..Self::default()
        };
        for o in owners {
            if let Entry::Vacant(e) = s.accounts.entry(o) {
                e.insert(get_account(accounts, &o)?);
            }
        }
        if let Some(max_since) = height.checked_sub(payout_interval) {
            s.due = load_due(due, accounts, max_since, MAX_PAYOUTS_PER_BLOCK)?;
            s.due_query = Some((max_since, MAX_PAYOUTS_PER_BLOCK));
            for (o, a) in &s.due {
                s.accounts.insert(*o, Some(*a));
            }
        }
        Ok(s)
    }
}

// ---- views -----------------------------------------------------------------

/// The tables validation reads.
#[derive(Clone, Copy)]
pub(crate) struct Refs<'a> {
    pub utxos: &'a dyn Kv,
    pub names: &'a dyn Kv,
    pub shares: &'a dyn Kv,
    pub accounts: &'a dyn Kv,
    pub due: &'a dyn Kv,
    pub main: &'a dyn KvU64,
}

/// A state view over borrowed tables (a read snapshot or the write
/// transaction in progress).
pub(crate) struct StateRef<'a> {
    pub refs: Refs<'a>,
    pub tip_height: u64,
    pub reward: &'a RewardState,
    /// Strict: reward state that was not read in advance is a failure.
    /// Otherwise it is read on demand and a failed read sets `failed`.
    pub strict: bool,
    pub failed: &'a Cell<bool>,
    /// Test hook: every unspent-output read fails.
    pub fail_utxo: bool,
}

impl RewardView for StateRef<'_> {
    fn pool(&self) -> u64 {
        self.reward.pool
    }
    fn account(&self, owner: &Hash32) -> Option<Account> {
        if let Some(a) = self.reward.accounts.get(owner) {
            return *a;
        }
        if self.strict {
            self.failed.set(true);
            return None;
        }
        match get_account(self.refs.accounts, owner) {
            Ok(a) => a,
            Err(_) => {
                self.failed.set(true);
                None
            }
        }
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        if self.reward.due_query == Some((max_since, limit)) {
            return self.reward.due.clone();
        }
        if self.strict {
            self.failed.set(true);
            return Vec::new();
        }
        match load_due(self.refs.due, self.refs.accounts, max_since, limit) {
            Ok(v) => v,
            Err(_) => {
                self.failed.set(true);
                Vec::new()
            }
        }
    }
}

impl StateView for StateRef<'_> {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        if self.fail_utxo {
            return Err(CoreError::Storage(
                "injected unspent-output read failure".into(),
            ));
        }
        get_utxo(self.refs.utxos, outpoint).map_err(storage)
    }
    fn name(&self, name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        get_name(self.refs.names, name).map_err(storage)
    }
    fn main_hash(&self, height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        if height > self.tip_height {
            return Ok(None);
        }
        get_main(self.refs.main, height).map_err(storage)
    }
    fn share_seen(&self, hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(self.refs.shares.get_vec(hash).map_err(storage)?.is_some())
    }
}

/// Read-only snapshot of the state used for validation (mempool checks,
/// templates, share checks).
///
/// The [`StateView`] methods return `Err(CoreError::Storage)` when a read
/// fails. The [`RewardView`] methods cannot: the pool and the payout queue of
/// the next block are read when the view is made, anything else is read on
/// demand, and a failed read sets [`View::failed`]. A caller that used the
/// reward methods must check it before trusting a result.
pub struct View {
    pub(crate) utxos: RoBytes,
    pub(crate) names: RoBytes,
    pub(crate) shares: RoBytes,
    pub(crate) accounts: RoBytes,
    pub(crate) due: RoBytes,
    pub(crate) main: RoU64,
    pub(crate) tip_height: u64,
    pub(crate) tip_hash: Hash32,
    pub(crate) reward: RewardState,
    pub(crate) strict: bool,
    pub(crate) failed: Cell<bool>,
    pub(crate) fail_utxo: bool,
}

impl View {
    pub(crate) fn state(&self) -> StateRef<'_> {
        StateRef {
            refs: Refs {
                utxos: &self.utxos,
                names: &self.names,
                shares: &self.shares,
                accounts: &self.accounts,
                due: &self.due,
                main: &self.main,
            },
            tip_height: self.tip_height,
            reward: &self.reward,
            strict: self.strict,
            failed: &self.failed,
            fail_utxo: self.fail_utxo,
        }
    }
    /// Height of the tip this view was taken at.
    pub fn tip_height(&self) -> u64 {
        self.tip_height
    }
    /// Hash of the tip this view was taken at.
    pub fn tip_hash(&self) -> Hash32 {
        self.tip_hash
    }
    /// True when a reward-state read failed (or reward state was asked for
    /// that had not been read in advance): results computed from the reward
    /// methods of this view are then not to be trusted.
    pub fn failed(&self) -> bool {
        self.failed.get()
    }
}

impl RewardView for View {
    fn pool(&self) -> u64 {
        self.reward.pool
    }
    fn account(&self, owner: &Hash32) -> Option<Account> {
        self.state().account(owner)
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        self.state().due_accounts(max_since, limit)
    }
}

impl StateView for View {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        self.state().utxo(outpoint)
    }
    fn name(&self, name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        self.state().name(name)
    }
    fn main_hash(&self, height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        self.state().main_hash(height)
    }
    fn share_seen(&self, hash: &Hash32) -> qubiqoin_core::Result<bool> {
        self.state().share_seen(hash)
    }
}
