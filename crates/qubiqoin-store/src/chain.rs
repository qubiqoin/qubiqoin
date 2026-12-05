// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! The chain: opening the database, fork choice, connect, disconnect and
//! reorganization.
//!
//! Every change of the main chain is one database write transaction. A plain
//! extension is one transaction that connects one block. A reorganization is
//! one transaction that disconnects the old blocks and connects the new
//! ones: it commits as a whole or not at all, so neither a failing block in
//! the new branch nor a crash in the middle can leave a mixture of the two
//! chains.

use crate::error::{ChainError, Result, StoreError};
use crate::hooks::Hooks;
use crate::index::{self, Idx};
use crate::records::{
    SideCounters, SideEntry, Totals, UndoRecord, decode_mode, decode_payouts, encode_block,
    encode_header_record, encode_info, encode_mode, encode_payouts, encode_tx_location,
    encode_utxo,
};
use crate::snapshot::Snapshot;
use crate::tables::*;
use crate::types::*;
use crate::view::{
    PeakStore, Refs, RewardState, StateRef, branch_history, get_account, get_header, get_main,
    get_name, get_utxo, load_peaks,
};
use parking_lot::{Mutex, RwLock};
use qubiqoin_core::consensus::{self, BlockEffects, ParentContext};
use qubiqoin_core::emission::issued_through;
use qubiqoin_core::mmr::{self, MmrNode};
use qubiqoin_core::{Block, ChainParams, CoreError, Hash32, Network, Transaction};
use qubiqoin_pow::Verifier;
use redb::{Database, Table, WriteTransaction};
use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A side-branch block is stored when its difficulty is at least this fraction of the
/// tip's: a branch of real work, however long or far behind, is kept until it wins or
/// loses, while blocks of a cheap low-difficulty branch are not (they cannot fill the disk).
const SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR: u128 = 16;

/// Bounds on the transactions a reorganization hands back.
pub(crate) const MAX_DISCONNECTED_TXS: usize = 4096;
pub(crate) const MAX_DISCONNECTED_BYTES: usize = 64 << 20;
const MAX_QUEUED_EVENTS: usize = 16;
/// Heights pruned at most by one connecting transaction.
const MAX_PRUNE_PER_CONNECT: u64 = 64;

pub(crate) const DB_FILE: &str = "chain.redb";

type Bt<'t> = Table<'t, &'static [u8], &'static [u8]>;
type Ut<'t> = Table<'t, u64, &'static [u8]>;

/// Every table of the write transaction in progress.
pub(crate) struct Tables<'t> {
    pub headers: Bt<'t>,
    pub blocks: Bt<'t>,
    pub undo: Bt<'t>,
    pub meta: Bt<'t>,
    pub txindex: Bt<'t>,
    pub shares: Bt<'t>,
    pub accounts: Bt<'t>,
    pub due: Bt<'t>,
    pub utxos: Bt<'t>,
    pub names: Bt<'t>,
    pub filters: Bt<'t>,
    pub side: Bt<'t>,
    pub main: Ut<'t>,
    pub mmr: Ut<'t>,
    pub payouts: Ut<'t>,
    pub info: Ut<'t>,
    pub idx: Option<Idx<'t>>,
}

impl<'t> Tables<'t> {
    pub fn open(w: &'t WriteTransaction, with_indexes: bool) -> Result<Self> {
        Ok(Self {
            headers: w.open_table(HEADERS)?,
            blocks: w.open_table(BLOCKS)?,
            undo: w.open_table(UNDO)?,
            meta: w.open_table(META)?,
            txindex: w.open_table(TXINDEX)?,
            shares: w.open_table(SHARES)?,
            accounts: w.open_table(ACCOUNTS)?,
            due: w.open_table(DUE)?,
            utxos: w.open_table(UTXOS)?,
            names: w.open_table(NAMES)?,
            filters: w.open_table(FILTERS)?,
            side: w.open_table(SIDE)?,
            main: w.open_table(MAIN)?,
            mmr: w.open_table(MMR)?,
            payouts: w.open_table(PAYOUTS)?,
            info: w.open_table(INFO)?,
            idx: if with_indexes {
                Some(Idx::open(w)?)
            } else {
                None
            },
        })
    }
    pub fn refs(&self) -> Refs<'_> {
        Refs {
            utxos: &self.utxos,
            names: &self.names,
            shares: &self.shares,
            accounts: &self.accounts,
            due: &self.due,
            main: &self.main,
        }
    }
}

/// What the store keeps in memory about the committed chain. It is replaced
/// only after a transaction has committed.
#[derive(Clone, Debug)]
pub(crate) struct State {
    pub tip: Tip,
    pub pool: u64,
    pub totals: Totals,
    /// Lowest main-chain height whose body, undo record and filter are kept.
    pub bodies_from: u64,
    pub side: SideCounters,
}

impl State {
    pub fn supply(&self) -> Supply {
        Supply {
            height: self.tip.height(),
            issued: issued_through(self.tip.height()),
            pool: self.pool,
            unpaid_credits: self.totals.unpaid,
            utxo_total: self.totals.utxo,
            immature_rewards: self.totals.immature,
        }
    }
    /// The supply invariant (specification section 10.2) on the running
    /// totals.
    pub fn check_supply(&self) -> Result<()> {
        let s = self.supply();
        if s.is_balanced() {
            Ok(())
        } else {
            Err(StoreError::SupplyInvariant {
                height: s.height,
                issued: s.issued,
                pool: s.pool,
                unpaid: s.unpaid_credits,
                utxo_total: s.utxo_total,
            })
        }
    }
}

pub(crate) fn write_state(meta: &mut Bt<'_>, st: &State) -> Result<()> {
    meta.insert(META_TIP, st.tip.hash.as_slice())?;
    meta.insert(META_POOL, st.pool.to_le_bytes().as_slice())?;
    meta.insert(META_TOTALS, st.totals.to_bytes().as_slice())?;
    meta.insert(META_BODIES_FROM, st.bodies_from.to_le_bytes().as_slice())?;
    Ok(())
}

/// A write transaction in progress: its tables and the state it has reached.
pub(crate) struct Cx<'t> {
    pub t: Tables<'t>,
    pub st: State,
}

pub(crate) struct Connected {
    pub txids: Vec<Hash32>,
}

pub(crate) struct Disconnected {
    pub block: BlockRef,
    /// The body, when it was asked for and verifies.
    pub body: Option<Block>,
    /// The stored body was absent or did not verify (it was then removed).
    pub body_missing: bool,
}

/// The most block hashes [`Chain::admit_side_blocks`] remembers.
pub const MAX_ADMITTED: usize = 1 << 20;

/// Hashes admitted by proof of header work, oldest first.
#[derive(Default)]
pub(crate) struct Admitted {
    pub(crate) set: HashSet<Hash32>,
    pub(crate) order: VecDeque<Hash32>,
}

impl Admitted {
    fn contains(&self, hash: &Hash32) -> bool {
        self.set.contains(hash)
    }
}

pub struct Chain {
    pub params: ChainParams,
    pub pow: Arc<Verifier>,
    pub genesis: Block,
    pub(crate) genesis_hash: Hash32,
    /// `DOMAIN` of the network.
    pub(crate) domain: Hash32,
    pub(crate) db: Database,
    /// Serializes everything that changes the chain.
    pub(crate) write: Mutex<()>,
    pub(crate) state: RwLock<State>,
    pub(crate) mode: NodeMode,
    pub(crate) options: StoreOptions,
    disconnected: Mutex<VecDeque<Transaction>>,
    events: Mutex<VecDeque<ReorgEvent>>,
    /// Side-branch blocks admitted by proof of header work (see
    /// [`Chain::admit_side_blocks`]). In memory only.
    pub(crate) admitted: Mutex<Admitted>,
    pub(crate) report: OpenReport,
    pub(crate) hooks: Hooks,
}

/// A chain database from another genesis (an earlier launch of the same network) holds
/// nothing this chain can use; it is moved aside, never deleted, and sync starts fresh.
pub(crate) fn retire_foreign_chain(dir: &Path, genesis: &Hash32) -> Result<Option<PathBuf>> {
    let path = dir.join(DB_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let (stored, block_zero) = {
        let db = Database::create(&path).map_err(engine_error)?;
        let r = db.begin_read()?;
        let stored = match r.open_table(META) {
            Ok(t) => t.get(META_GENESIS)?.map(|g| g.value().to_vec()),
            Err(redb::TableError::TableDoesNotExist(_)) => None,
            Err(e) => return Err(e.into()),
        };
        let block_zero = match r.open_table(MAIN) {
            Ok(t) => t.get(0)?.map(|g| g.value().to_vec()),
            Err(redb::TableError::TableDoesNotExist(_)) => None,
            Err(e) => return Err(e.into()),
        };
        (stored, block_zero)
    };
    let Some(stored) = stored else {
        return Ok(None);
    };
    // A database whose block 0 is this chain's genesis is this chain's, even
    // if its genesis marker does not say so (a damaged marker is repaired at
    // open; it must not send a node back to block 0).
    if stored.as_slice() == genesis.as_slice() || block_zero.as_deref() == Some(genesis.as_slice())
    {
        return Ok(None);
    }
    let id: String = stored.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let aside = move_aside(dir, &id)?;
    tracing::warn!(
        "chain database belonged to genesis {id}...; moved to {} and starting fresh",
        aside.display()
    );
    Ok(Some(aside))
}

/// Renames the database file to a name that is not taken. Nothing is deleted.
fn move_aside(dir: &Path, id: &str) -> Result<PathBuf> {
    let path = dir.join(DB_FILE);
    let mut n = 0u32;
    loop {
        let name = if n == 0 {
            format!("chain-{id}.redb.retired")
        } else {
            format!("chain-{id}-{n}.redb.retired")
        };
        let aside = dir.join(name);
        if !aside.exists() {
            std::fs::rename(&path, &aside)?;
            return Ok(aside);
        }
        n += 1;
    }
}

/// A database file the engine itself reports as corrupt cannot be used:
/// that is a resync, not a transient I/O error.
fn engine_error(e: redb::DatabaseError) -> StoreError {
    match e {
        redb::DatabaseError::Storage(redb::StorageError::Corrupted(detail)) => {
            StoreError::ResyncRequired(format!(
                "the database engine reports a corrupt file: {detail}"
            ))
        }
        e => e.into(),
    }
}

fn validate_options(options: &StoreOptions) -> Result<()> {
    if let Some(NodeMode::Pruned { keep }) = options.mode
        && keep < MIN_PRUNE_KEEP
    {
        return Err(StoreError::Config(format!(
            "a pruned node keeps at least {MIN_PRUNE_KEEP} blocks (asked for {keep})"
        )));
    }
    Ok(())
}

impl Chain {
    /// Opens (or creates) the database in `dir` in the mode it was last used
    /// in ([`NodeMode::Full`] for a new one).
    pub fn open(dir: &Path, network: Network) -> Result<Self> {
        Self::open_with(dir, network, StoreOptions::default())
    }

    /// Opens (or creates) the database in `dir` with the given options. See
    /// [`StoreOptions::mode`] for what a mode change does.
    pub fn open_with(dir: &Path, network: Network, options: StoreOptions) -> Result<Self> {
        Self::open_params(dir, network.params(), options)
    }

    /// [`Chain::open_with`] for explicit chain parameters.
    pub fn open_params(dir: &Path, params: ChainParams, options: StoreOptions) -> Result<Self> {
        if !params.is_launched() {
            return Err(StoreError::Config(format!(
                "{} has not launched yet: its genesis is set by the launch release",
                params.name
            )));
        }
        validate_options(&options)?;
        // Parameters that are not a QUBIQOIN network (specification section
        // 2) open no store: every header would be refused under them anyway.
        params.validate().map_err(|e| {
            StoreError::Config(format!(
                "the chain parameters of {} are not a valid network: {e}",
                params.name
            ))
        })?;
        std::fs::create_dir_all(dir)?;
        // The database engine reads lengths and offsets from the file and
        // can panic on a file damaged below its own checksums (seen with a
        // damaged header page: a slice range of gigabytes). A damaged file
        // must end as an error the node can act on (set the file aside and
        // synchronize again), never as a crash, so the whole open runs
        // behind a panic boundary. Nothing of a half-opened database is
        // kept: the closure owns it and it is dropped with the panic.
        let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Self::open_unguarded(dir, params, options)
        }));
        match opened {
            Ok(result) => result,
            Err(_) => Err(StoreError::ResyncRequired(
                "the database engine could not read the file: it is damaged below the level this \
                 software can repair"
                    .into(),
            )),
        }
    }

    fn open_unguarded(dir: &Path, params: ChainParams, options: StoreOptions) -> Result<Self> {
        let genesis = consensus::genesis_block(&params);
        let retired = retire_foreign_chain(dir, &genesis.hash())?;
        let mut builder = Database::builder();
        if let Some(bytes) = options.cache_bytes {
            builder.set_cache_size(bytes);
        }
        let mut db = builder.create(dir.join(DB_FILE)).map_err(engine_error)?;
        let engine_note = if options.verify_engine {
            // Before anything else holds the database: the engine verifies
            // the checksums of all its pages.
            Some(if db.check_integrity().map_err(engine_error)? {
                "the database engine verified all its pages"
            } else {
                "the database engine found damage and repaired the file from its last sound commit"
            })
        } else {
            None
        };
        let mut chain = Self::from_database(db, params, options)?;
        if let Some(note) = engine_note {
            chain.report.notes.push(note.into());
        }
        if let Some(path) = retired {
            chain.report.notes.push(format!(
                "a database of another genesis was moved to {}",
                path.display()
            ));
        }
        Ok(chain)
    }

    /// Moves the database file in `dir` aside under a new name and returns
    /// that name (`None` when there is no database). Nothing is deleted: this
    /// is what a node does after [`StoreError::ResyncRequired`], before it
    /// opens a fresh database and synchronizes again.
    pub fn set_aside(dir: &Path) -> Result<Option<PathBuf>> {
        if !dir.join(DB_FILE).exists() {
            return Ok(None);
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(Some(move_aside(dir, &format!("aside-{stamp}"))?))
    }

    pub(crate) fn from_database(
        db: Database,
        params: ChainParams,
        options: StoreOptions,
    ) -> Result<Self> {
        validate_options(&options)?;
        let genesis = consensus::genesis_block(&params);
        let genesis_hash = genesis.hash();
        let pow = Arc::new(Verifier::new(params.pow, genesis_hash));
        let mut report = OpenReport::default();

        // Create the tables and, in a new database, the genesis state.
        let w = db.begin_write()?;
        let recorded_mode = {
            let mut t = Tables::open(&w, false)?;
            let stored_genesis = t.meta.get_vec(META_GENESIS)?;
            match stored_genesis {
                Some(g) if g.as_slice() != genesis_hash.as_slice() => {
                    // The marker disagrees. If block 0 is this chain's
                    // genesis the marker is damaged and is written again;
                    // otherwise the database belongs to another chain.
                    if get_main(&t.main, 0).ok().flatten() != Some(genesis_hash) {
                        return Err(StoreError::ForeignGenesis);
                    }
                    t.meta.insert(META_GENESIS, genesis_hash.as_slice())?;
                    report
                        .notes
                        .push("the genesis marker did not verify and was written again".into());
                }
                Some(_) => {}
                None => {
                    if t.meta.count()? != 0 || t.main.last_key()?.is_some() {
                        return Err(StoreError::ResyncRequired(
                            "the database has content but no genesis marker".into(),
                        ));
                    }
                    init_genesis(&mut t, &genesis, options.mode.unwrap_or(NodeMode::Full))?;
                    report.created = true;
                }
            }
            match t.meta.get_vec(META_SCHEMA)? {
                Some(v) if v.as_slice() == SCHEMA_VERSION.to_le_bytes().as_slice() => {}
                Some(v) => {
                    return Err(StoreError::Config(format!(
                        "unsupported database schema {v:?} (this software reads version {SCHEMA_VERSION})"
                    )));
                }
                None => {
                    return Err(StoreError::ResyncRequired(
                        "the database has no schema marker".into(),
                    ));
                }
            }
            let mode = t.meta.get_vec(META_MODE)?.ok_or_else(|| {
                StoreError::ResyncRequired("the database has no node mode recorded".into())
            })?;
            decode_mode(&mode)
                .map_err(|e| StoreError::ResyncRequired(format!("node mode unreadable: {e}")))?
        };
        w.commit()?;

        // Consistency of tip, main-chain index, MMR and supply totals.
        let w = db.begin_write()?;
        let state = {
            let mut t = Tables::open(&w, false)?;
            let (mut state, repaired) = crate::recover::check_consistency(&t)?;
            if let Some(tip) = repaired {
                report.tip_repaired = Some(tip);
                report.notes.push(format!(
                    "the tip pointer did not verify; restored to block {} from the main-chain index",
                    tip.height
                ));
                tracing::warn!(height = tip.height, "repaired the tip pointer");
            }
            // Only a pruned node ever removes block data.
            if !recorded_mode.is_pruned() && state.bodies_from != 0 {
                state.bodies_from = 0;
                report
                    .notes
                    .push("the pruning marker of a database that is not pruned was reset".into());
            }
            // The side-branch counters are recomputed at every open, and a
            // repaired tip pointer or marker is written back.
            write_state(&mut t.meta, &state)?;
            state
        };
        w.commit()?;

        let domain = params.domain();
        let mut chain = Self {
            params,
            pow,
            genesis,
            genesis_hash,
            domain,
            db,
            write: Mutex::new(()),
            state: RwLock::new(state),
            mode: recorded_mode,
            options,
            disconnected: Mutex::new(VecDeque::new()),
            events: Mutex::new(VecDeque::new()),
            admitted: Mutex::new(Admitted::default()),
            report,
            hooks: Hooks::for_open(),
        };
        chain.switch_mode()?;
        if let Some(cp) = chain.params.checkpoint
            && chain.tip().height() >= cp.height
            && !chain.main_has_checkpoint()?
        {
            tracing::warn!(
                "this node's chain does not contain the release checkpoint (block {}); it follows the checkpoint's chain as soon as peers deliver it",
                cp.height
            );
        }
        Ok(chain)
    }

    /// The mode this store runs in.
    pub fn mode(&self) -> NodeMode {
        self.mode
    }

    /// What opening the database found and did.
    pub fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// What this store can serve.
    pub fn service_info(&self) -> ServiceInfo {
        let st = self.state.read();
        ServiceInfo {
            mode: self.mode,
            tip_height: st.tip.height(),
            headers_from: 0,
            bodies_from: st.bodies_from,
            address_index: self.mode.is_archive(),
        }
    }

    pub fn genesis_hash(&self) -> Hash32 {
        self.genesis_hash
    }

    pub fn tip(&self) -> Tip {
        self.state.read().tip.clone()
    }

    /// The running supply totals at the tip (specification section 10.2).
    pub fn supply(&self) -> Result<Supply> {
        Ok(self.state.read().supply())
    }

    /// A read-only, snapshot-consistent view of the database for queries.
    pub fn snapshot(&self) -> Result<Snapshot> {
        Snapshot::new(self)
    }

    pub(crate) fn begin_write(&self) -> Result<WriteTransaction> {
        let mut w = self.db.begin_write()?;
        w.set_durability(match self.options.durability {
            Durability::Immediate => redb::Durability::Immediate,
            Durability::Eventual => redb::Durability::Eventual,
        });
        Ok(w)
    }

    /// Runs `f` in one write transaction. When `f` succeeds the transaction
    /// is committed and the in-memory state replaced; otherwise the
    /// transaction is aborted and nothing has changed.
    pub(crate) fn write<R, E: From<StoreError>>(
        &self,
        f: impl for<'t> FnOnce(&mut Cx<'t>) -> std::result::Result<R, E>,
    ) -> std::result::Result<R, E> {
        self.write_with(self.mode.is_archive(), f)
    }

    pub(crate) fn write_with<R, E: From<StoreError>>(
        &self,
        with_indexes: bool,
        f: impl for<'t> FnOnce(&mut Cx<'t>) -> std::result::Result<R, E>,
    ) -> std::result::Result<R, E> {
        let w = self.begin_write().map_err(E::from)?;
        let st = self.state.read().clone();
        let out = (|| {
            let mut cx = Cx {
                t: Tables::open(&w, with_indexes).map_err(E::from)?,
                st,
            };
            let r = f(&mut cx)?;
            write_state(&mut cx.t.meta, &cx.st).map_err(E::from)?;
            self.hooks.point("commit").map_err(E::from)?;
            Ok((r, cx.st))
        })();
        match out {
            Ok((r, st)) => {
                w.commit().map_err(|e| E::from(StoreError::from(e)))?;
                *self.state.write() = st;
                Ok(r)
            }
            Err(e) => {
                // Dropping the transaction would abort it too; an error here
                // changes nothing about the outcome.
                let _ = w.abort();
                Err(e)
            }
        }
    }

    // ---- fork choice -------------------------------------------------------

    /// Main entry point: validates and stores a block, performing fork choice.
    ///
    /// What a reorganization did is queued for [`Chain::take_reorg_events`]
    /// and its returned transactions for [`Chain::take_disconnected_txs`].
    pub fn process_block(
        &self,
        block: &Block,
        now: u64,
    ) -> std::result::Result<Outcome, ChainError> {
        let (outcome, event) = self.process_block_with_events(block, now)?;
        if let Some(ev) = event {
            {
                let mut d = self.disconnected.lock();
                d.extend(ev.returned_txs.iter().cloned());
                let mut bytes: usize = d.iter().map(Transaction::encoded_len).sum();
                while d.len() > MAX_DISCONNECTED_TXS || bytes > MAX_DISCONNECTED_BYTES {
                    match d.pop_front() {
                        Some(tx) => bytes = bytes.saturating_sub(tx.encoded_len()),
                        None => break,
                    }
                }
            }
            let mut q = self.events.lock();
            while q.len() >= MAX_QUEUED_EVENTS {
                q.pop_front();
            }
            q.push_back(ev);
        }
        Ok(outcome)
    }

    /// Like [`Chain::process_block`], and returns what a reorganization did
    /// instead of queueing it.
    pub fn process_block_with_events(
        &self,
        block: &Block,
        now: u64,
    ) -> std::result::Result<(Outcome, Option<ReorgEvent>), ChainError> {
        let _g = self.write.lock();
        self.process_locked(block, now)
    }

    fn process_locked(
        &self,
        block: &Block,
        now: u64,
    ) -> std::result::Result<(Outcome, Option<ReorgEvent>), ChainError> {
        let hash = block.hash();
        let height = block.header.height;
        let tip = self.tip();
        let snap = self.snapshot()?;
        if let Some(rec) = snap.header_record(&hash)? {
            if rec.status == STATUS_INVALID {
                return Err(ChainError::Invalid(CoreError::Invalid(
                    "block previously found invalid",
                )));
            }
            let has_body = snap.has_block(&hash)?;
            if snap.main_hash(rec.header.height)? == Some(hash) {
                // A main-chain body that was lost or removed as corrupt is
                // accepted again when it is the body the header commits to.
                if !has_body && height >= self.state.read().bodies_from {
                    consensus::check_body_commitments(block)?;
                    self.write(|cx| -> Result<()> {
                        cx.t.blocks
                            .insert(hash.as_slice(), encode_block(block).as_slice())?;
                        Ok(())
                    })?;
                }
                return Ok((Outcome::AlreadyKnown, None));
            }
            if has_body {
                // Stored but not connected: a side-branch block, or one that
                // could not be connected because of a passing error. Try it
                // again, or a node could be held behind by its own earlier
                // refusal.
                drop(snap);
                if block.header.prev == tip.hash {
                    // The offered bytes are connected, so they must be the
                    // body the header commits to: a known header relayed
                    // with another body is refused here, before a failed
                    // validation could mark the genuine block invalid.
                    // (Upstream connected the offered body unchecked.)
                    consensus::check_body_commitments(block)?;
                    return self.extend_tip(block, hash, rec.work, now);
                }
                if rec.work > tip.work {
                    return self.reorganize(hash, now);
                }
                return Ok((Outcome::AlreadyKnown, None));
            }
            // The header is known but its body is not stored (evicted, or
            // never kept): go on and store it again.
        }
        let Some(parent) = snap.header_record(&block.header.prev)? else {
            return Ok((
                Outcome::Orphan {
                    missing: block.header.prev,
                },
                None,
            ));
        };
        if parent.status == STATUS_INVALID {
            return Err(ChainError::Invalid(CoreError::Invalid("parent is invalid")));
        }
        // The release checkpoint: only chains through it are followed (before any proof of
        // work is checked, which costs more).
        if !self.keeps_checkpoint(&snap, height, &hash, &block.header.prev, &parent)? {
            return Err(ChainError::Invalid(CoreError::Invalid(
                "block is not on the chain of this release's checkpoint",
            )));
        }
        if self.forks_below_checkpoint(&snap, height)? {
            return Ok((Outcome::SideChain, None));
        }
        // Cheap checks first: header context and proof of work on its own branch.
        let history = snap.branch_history(&block.header.prev)?;
        let ctx = ParentContext {
            parent: &parent.header,
            history: &history,
            mmr_root: block.header.mmr_root,
        };
        consensus::check_header(&self.params, &self.pow, &ctx, &block.header, now)?;
        // Anyone can relay a real header with an altered body. Such a block is refused
        // before anything is stored, so the header is never remembered as invalid and the
        // genuine block is still accepted when it arrives.
        consensus::check_body_commitments(block)?;
        let work = parent.work.saturating_add(block.header.difficulty);
        drop(snap);
        if block.header.prev == tip.hash {
            return self.extend_tip(block, hash, work, now);
        }
        // A side-branch block of far less difficulty than the tip is not stored: cheap
        // low-difficulty branches could otherwise fill the disk. Judged by the block's own
        // work, never by how far behind its branch started, so a real branch (a network
        // partition, a node offline for days) is kept whatever its length. Nothing is
        // dropped while this chain carries less than the checkpoint's work: it may be the
        // cheap one.
        //
        // A block's own difficulty is the price of storing it unasked. It is not a
        // judgement of its branch: a branch that left the main chain where the
        // difficulty was low can carry more work than this chain although its first
        // blocks are far below this tip's difficulty (finding QBQ-N-1). Such a block
        // is stored when the node has verified from the headers alone that its
        // branch carries more work than this chain and has admitted it
        // ([`Chain::admit_side_blocks`]).
        let min_work = self.params.checkpoint.map_or(0, |c| c.work);
        if tip.work >= min_work
            && !self.admitted.lock().contains(&hash)
            && block.header.difficulty
                < (tip.header.difficulty / SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR).max(1)
        {
            return Ok((Outcome::SideChain, None));
        }
        self.write(|cx| self.cx_store_side(cx, block, &hash, work))?;
        // A branch is adopted only if its work is strictly greater.
        if work > tip.work {
            self.reorganize(hash, now)
        } else {
            Ok((Outcome::SideChain, None))
        }
    }

    /// Connects `block` on top of the tip in one transaction.
    fn extend_tip(
        &self,
        block: &Block,
        hash: Hash32,
        work: u128,
        now: u64,
    ) -> std::result::Result<(Outcome, Option<ReorgEvent>), ChainError> {
        let result = self.write(|cx| -> std::result::Result<(), ChainError> {
            self.cx_connect(cx, block, &hash, now)?;
            // The validated bytes are the stored body from here on (also
            // when a body was stored before: it is replaced, so a stored
            // copy that no longer verified cannot survive).
            cx.t.blocks
                .insert(hash.as_slice(), encode_block(block).as_slice())
                .map_err(StoreError::from)?;
            self.cx_after_change(cx)?;
            Ok(())
        });
        match result {
            Ok(()) => {
                tracing::debug!(height = block.header.height, "connected block");
                Ok((Outcome::Connected { reorg_depth: 0 }, None))
            }
            Err(e) => {
                // Only a consensus failure is remembered. A block that is
                // too early or that met a storage error was not judged.
                if e.is_permanent() {
                    self.mark_invalid(&[(hash, Some((block.header.clone(), work)))])?;
                }
                Err(e)
            }
        }
    }

    fn reorganize(
        &self,
        new_tip: Hash32,
        now: u64,
    ) -> std::result::Result<(Outcome, Option<ReorgEvent>), ChainError> {
        // Branch from the new tip back to the main chain.
        let snap = self.snapshot()?;
        let mut branch: Vec<BlockRef> = Vec::new();
        let mut cur = new_tip;
        let fork_height = loop {
            let rec = snap.header_record(&cur)?.ok_or_else(|| {
                StoreError::corrupt_at("header record", None, Some(cur), "branch header missing")
            })?;
            if snap.main_hash(rec.header.height)? == Some(cur) {
                break rec.header.height;
            }
            if rec.status == STATUS_INVALID {
                return Err(ChainError::Invalid(CoreError::Invalid(
                    "branch contains an invalid block",
                )));
            }
            if rec.header.height == 0 {
                return Err(StoreError::Inconsistent(
                    "a branch does not lead back to the main chain".into(),
                )
                .into());
            }
            branch.push(BlockRef {
                height: rec.header.height,
                hash: cur,
            });
            cur = rec.header.prev;
        };
        branch.reverse();
        // Every body must be at hand before the current chain is touched.
        for b in &branch {
            if !snap.has_block(&b.hash)? {
                return Ok((Outcome::Orphan { missing: b.hash }, None));
            }
        }
        drop(snap);
        // A pruned node cannot undo blocks whose undo records are gone.
        let bodies_from = self.state.read().bodies_from;
        if fork_height.saturating_add(1) < bodies_from {
            return Err(StoreError::Pruned {
                height: fork_height.saturating_add(1),
                available_from: bodies_from,
            }
            .into());
        }

        let mut failed_at: Option<usize> = None;
        let mut bad_body: Option<Hash32> = None;
        let result = self.write(|cx| -> std::result::Result<ReorgEvent, ChainError> {
            let mut disconnected = Vec::new();
            // Transactions of the old blocks, newest block first, bounded.
            let mut returned: Vec<Vec<Transaction>> = Vec::new();
            let (mut n_txs, mut n_bytes, mut truncated) = (0usize, 0usize, false);
            while cx.st.tip.height() > fork_height {
                let d = self.cx_disconnect(cx, !truncated)?;
                disconnected.push(d.block);
                if let Some(body) = d.body {
                    let bytes: usize = body.txs.iter().map(Transaction::encoded_len).sum();
                    if n_txs + body.txs.len() > MAX_DISCONNECTED_TXS
                        || n_bytes + bytes > MAX_DISCONNECTED_BYTES
                    {
                        truncated = true;
                    } else {
                        n_txs += body.txs.len();
                        n_bytes += bytes;
                        returned.push(body.txs);
                    }
                }
            }
            self.hooks.point("reorg/disconnected")?;
            let mut in_new: HashSet<Hash32> = HashSet::new();
            for (i, b) in branch.iter().enumerate() {
                let block = match crate::snapshot::load_block(&cx.t.blocks, &b.hash) {
                    Ok(Some((block, _))) => block,
                    Ok(None) => {
                        return Err(StoreError::corrupt_at(
                            "block body",
                            Some(b.height),
                            Some(b.hash),
                            "branch block missing",
                        )
                        .into());
                    }
                    Err(e) => {
                        if matches!(e, StoreError::Corrupt { .. }) {
                            bad_body = Some(b.hash);
                        }
                        return Err(e.into());
                    }
                };
                match self.cx_connect(cx, &block, &b.hash, now) {
                    Ok(c) => in_new.extend(c.txids),
                    Err(e) => {
                        failed_at = Some(i);
                        return Err(e);
                    }
                }
                self.hooks.point("reorg/connected")?;
            }
            self.cx_after_change(cx)?;
            let returned_txs: Vec<Transaction> = returned
                .into_iter()
                .rev()
                .flatten()
                .filter(|tx| !in_new.contains(&tx.txid()))
                .collect();
            Ok(ReorgEvent {
                fork_height,
                disconnected,
                connected: branch.clone(),
                returned_txs,
                returned_truncated: truncated,
            })
        });
        match result {
            Ok(event) => {
                let reorg_depth = event.disconnected.len() as u64;
                tracing::info!(depth = reorg_depth, "reorganized chain");
                Ok((Outcome::Connected { reorg_depth }, Some(event)))
            }
            Err(e) => {
                // The transaction was aborted: the old chain is untouched.
                if let Some(hash) = bad_body {
                    // A stored body of the branch does not verify. It is
                    // dropped and asked for again; nothing is marked invalid.
                    tracing::warn!("a stored side-branch body is corrupt; dropping it");
                    self.write(|cx| -> Result<()> {
                        cx.t.blocks.remove(hash.as_slice())?;
                        cx_drop_side_entry(cx, &hash)
                    })?;
                    return Ok((Outcome::Orphan { missing: hash }, None));
                }
                if let Some(i) = failed_at {
                    tracing::warn!("reorg failed at branch block {i}: {e}");
                    if e.is_permanent() {
                        let bad: Vec<_> = branch
                            .get(i..)
                            .unwrap_or_default()
                            .iter()
                            .map(|b| (b.hash, None))
                            .collect();
                        self.mark_invalid(&bad)?;
                    }
                }
                Err(e)
            }
        }
    }

    /// Admits blocks of a side branch for storage whatever their own
    /// difficulty.
    ///
    /// A side-branch block is normally stored only if its own difficulty is
    /// at least 1/16 of the tip's, which makes filling the disk with cheap
    /// branches cost real work. That rule alone would also refuse a branch
    /// that carries more work than this chain but whose first blocks after
    /// the fork have a low difficulty. The caller admits such a branch after
    /// it has verified **from the headers alone** (proof of work and required
    /// difficulty of every header from a block this store knows) that the
    /// branch carries strictly more cumulative work than the tip; see
    /// [`Chain::branch_history`] for what verifying a header needs.
    ///
    /// Admission changes only whether a block that does not win yet is
    /// stored. Every admitted block is still checked like any other (header,
    /// proof of work, body commitments) when it arrives, and fully validated
    /// before it joins the main chain. Admitted blocks are not evicted by the
    /// side-branch bound. The set is kept in memory, holds at most
    /// [`MAX_ADMITTED`] hashes (the oldest leave first) and is empty after a
    /// restart.
    pub fn admit_side_blocks(&self, hashes: &[Hash32]) {
        let mut a = self.admitted.lock();
        for h in hashes {
            if a.set.insert(*h) {
                a.order.push_back(*h);
            }
        }
        while a.order.len() > MAX_ADMITTED {
            if let Some(old) = a.order.pop_front() {
                a.set.remove(&old);
            }
        }
    }

    /// Whether a block was admitted by [`Chain::admit_side_blocks`].
    pub fn is_admitted(&self, hash: &Hash32) -> bool {
        self.admitted.lock().contains(hash)
    }

    /// (timestamp, difficulty) of up to 91 blocks ending with the block
    /// `hash`, oldest first, following parents along that block's own
    /// branch: the history `qubiqoin_core::consensus::check_header` needs to
    /// verify a header on top of it. `None` when the store has no header
    /// record for `hash`.
    pub fn branch_history(&self, hash: &Hash32) -> Result<Option<Vec<(u64, u128)>>> {
        let snap = self.snapshot()?;
        if snap.header_record(hash)?.is_none() {
            return Ok(None);
        }
        Ok(Some(snap.branch_history(hash)?))
    }

    /// Transactions of blocks dropped by reorganizations since the last call,
    /// oldest first, without those the new branch contains; the node offers
    /// them to its mempool again. Bounded.
    pub fn take_disconnected_txs(&self) -> Vec<Transaction> {
        std::mem::take(&mut *self.disconnected.lock()).into()
    }

    /// The reorganizations since the last call, oldest first (the last few
    /// only: use [`Chain::process_block_with_events`] to miss none).
    pub fn take_reorg_events(&self) -> Vec<ReorgEvent> {
        std::mem::take(&mut *self.events.lock()).into()
    }

    /// Remembers blocks as invalid and drops their bodies. For a block that
    /// has no header record yet, the header and work are given.
    pub(crate) fn mark_invalid(
        &self,
        blocks: &[(Hash32, Option<(qubiqoin_core::BlockHeader, u128)>)],
    ) -> Result<()> {
        self.write(|cx| -> Result<()> {
            for (hash, given) in blocks {
                let rec = match get_header(&cx.t.headers, hash)? {
                    Some(mut rec) => {
                        rec.status = STATUS_INVALID;
                        rec
                    }
                    None => match given {
                        Some((header, work)) => HeaderRecord {
                            header: header.clone(),
                            work: *work,
                            status: STATUS_INVALID,
                        },
                        None => continue,
                    },
                };
                cx.t.headers
                    .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
                cx.t.blocks.remove(hash.as_slice())?;
                cx_drop_side_entry(cx, hash)?;
            }
            Ok(())
        })
    }

    // ---- checkpoint --------------------------------------------------------

    /// The release checkpoint as a hash, if this network has one.
    fn checkpoint(&self) -> Option<(u64, Hash32)> {
        let c = self.params.checkpoint?;
        let h: Hash32 = hex::decode(c.hash).ok()?.try_into().ok()?;
        Some((c.height, h))
    }

    /// Whether the main chain has the checkpoint's block at its height.
    pub fn main_has_checkpoint(&self) -> Result<bool> {
        let snap = self.snapshot()?;
        self.snap_has_checkpoint(&snap)
    }

    fn snap_has_checkpoint(&self, snap: &Snapshot) -> Result<bool> {
        Ok(match self.checkpoint() {
            Some((h, x)) => snap.main_hash(h)? == Some(x),
            None => true,
        })
    }

    /// Whether a block at `height` (hash `hash`, parent `prev`) is on a chain through the
    /// checkpoint, or below it: at the checkpoint's height it must be the checkpoint's
    /// block, above it its branch must pass through that block.
    fn keeps_checkpoint(
        &self,
        snap: &Snapshot,
        height: u64,
        hash: &Hash32,
        prev: &Hash32,
        parent: &HeaderRecord,
    ) -> Result<bool> {
        let Some((cp_height, cp)) = self.checkpoint() else {
            return Ok(true);
        };
        if height < cp_height {
            return Ok(true);
        }
        if height == cp_height {
            return Ok(*hash == cp);
        }
        let main_ok = self.snap_has_checkpoint(snap)?;
        // Back along the branch until the checkpoint's height, or a main-chain block above
        // it when the main chain passes through the checkpoint.
        let (mut cur, mut rec) = (*prev, parent.clone());
        loop {
            if rec.header.height == cp_height {
                return Ok(cur == cp);
            }
            if main_ok && snap.main_hash(rec.header.height)? == Some(cur) {
                return Ok(true);
            }
            if rec.header.height < cp_height {
                return Ok(false);
            }
            cur = rec.header.prev;
            rec = snap.header_record(&cur)?.ok_or_else(|| {
                StoreError::corrupt_at("header record", None, Some(cur), "ancestor header missing")
            })?;
        }
    }

    /// Whether a new block at `height` belongs to a branch that leaves the main chain at
    /// or below the checkpoint while the main chain passes through it: such a branch can
    /// never be followed, so it is not stored. (Every main-chain block up to the
    /// checkpoint is stored already, so a new block there is on another branch.)
    fn forks_below_checkpoint(&self, snap: &Snapshot, height: u64) -> Result<bool> {
        let Some((cp_height, _)) = self.checkpoint() else {
            return Ok(false);
        };
        Ok(height <= cp_height && self.snap_has_checkpoint(snap)?)
    }

    // ---- connect -----------------------------------------------------------

    /// Fully validates `block` on top of the transaction's tip and applies it.
    pub(crate) fn cx_connect(
        &self,
        cx: &mut Cx<'_>,
        block: &Block,
        hash: &Hash32,
        now: u64,
    ) -> std::result::Result<Connected, ChainError> {
        let tip = cx.st.tip.clone();
        // The validation context is read from the transaction in progress,
        // so a block of a reorganization sees the blocks connected before it.
        let history = branch_history(&cx.t.headers, &tip.hash)?;
        let peaks = load_peaks(&cx.t.mmr, tip.mmr_leaves())?;
        let mmr_root = mmr::root(&peaks, tip.mmr_leaves());
        // Core's reward view cannot report a read error, so everything the
        // block's rewards need is read now: the pool, the accounts of the
        // credited owners and the accounts due for payout.
        let owners =
            std::iter::once(block.header.miner).chain(block.shares.iter().map(|s| s.miner));
        let reward = RewardState::load(
            &cx.t.accounts,
            &cx.t.due,
            cx.st.pool,
            owners,
            tip.height().saturating_add(1),
            self.params.payout_interval,
        )?;
        let failed = Cell::new(false);
        let fx = {
            let view = StateRef {
                refs: cx.t.refs(),
                tip_height: tip.height(),
                reward: &reward,
                strict: true,
                failed: &failed,
                fail_utxo: self.hooks.utxo_reads_fail(),
            };
            let ctx = ParentContext {
                parent: &tip.header,
                history: &history,
                mmr_root,
            };
            consensus::check_block(&self.params, &self.pow, &view, &ctx, block, now)
        };
        if failed.get() {
            return Err(StoreError::Read(
                "validation asked for reward state that was not read in advance".into(),
            )
            .into());
        }
        // A `CoreError::Storage` becomes `ChainError::Storage` here.
        let mut fx = fx?;
        self.hooks.tamper(&mut fx);
        Ok(self.cx_apply(cx, block, hash, &fx, &reward, &peaks)?)
    }

    /// Applies the effects of a validated block to every table.
    fn cx_apply(
        &self,
        cx: &mut Cx<'_>,
        block: &Block,
        hash: &Hash32,
        fx: &BlockEffects,
        reward: &RewardState,
        peaks: &PeakStore,
    ) -> Result<Connected> {
        let tip = cx.st.tip.clone();
        let height = block.header.height;
        let work = tip.work.saturating_add(block.header.difficulty);
        let prev_pool = cx.st.pool;
        let prev_totals = cx.st.totals;
        let mut totals = prev_totals;
        let misfit = |m: &str| StoreError::Inconsistent(format!("block {height}: {m}"));
        let t = &mut cx.t;

        // Unspent outputs: remove exactly what the block spends, add what it
        // creates. The stored bytes must be the ones validation saw.
        for (o, u) in &fx.spent {
            let old = t
                .utxos
                .remove(outpoint_key(o).as_slice())?
                .map(|g| g.value().to_vec());
            if old.as_deref() != Some(encode_utxo(u).as_slice()) {
                return Err(misfit("effects spend an output the state does not hold"));
            }
            totals.utxo = totals
                .utxo
                .checked_sub(u.output.value())
                .ok_or_else(|| misfit("unspent total underflow"))?;
        }
        self.hooks.point("connect/mid")?;
        for (o, u) in &fx.created {
            if t.utxos
                .insert(outpoint_key(o).as_slice(), encode_utxo(u).as_slice())?
                .is_some()
            {
                return Err(misfit("effects create an output the state already holds"));
            }
            totals.utxo = totals
                .utxo
                .checked_add(u.output.value())
                .ok_or_else(|| misfit("unspent total overflow"))?;
        }

        // Names.
        let mut undo_names = Vec::with_capacity(fx.name_changes.len());
        for ch in &fx.name_changes {
            if get_name(&t.names, &ch.name)? != ch.old {
                return Err(misfit(
                    "effects change a name record the state does not hold",
                ));
            }
            t.names
                .insert(ch.name.as_slice(), ch.new.to_bytes().as_slice())?;
            undo_names.push((ch.name.clone(), ch.old));
        }

        // Reward pool, accounts and the payout queue.
        let mut undo_accounts = Vec::with_capacity(fx.reward.accounts.len());
        for (owner, new) in &fx.reward.accounts {
            let Some(old) = reward.accounts.get(owner).copied() else {
                return Err(misfit(
                    "effects touch an account that was not read in advance",
                ));
            };
            if let Some(a) = old {
                t.due.remove(due_key(a.since, owner).as_slice())?;
                totals.unpaid = totals
                    .unpaid
                    .checked_sub(a.amount)
                    .ok_or_else(|| misfit("unpaid total underflow"))?;
            }
            match new {
                Some(a) => {
                    t.accounts
                        .insert(owner.as_slice(), a.to_bytes().as_slice())?;
                    t.due
                        .insert(due_key(a.since, owner).as_slice(), [].as_slice())?;
                    totals.unpaid = totals
                        .unpaid
                        .checked_add(a.amount)
                        .ok_or_else(|| misfit("unpaid total overflow"))?;
                }
                None => {
                    t.accounts.remove(owner.as_slice())?;
                }
            }
            undo_accounts.push((*owner, old));
        }
        let mut payout_total = 0u64;
        for p in &fx.reward.payouts {
            payout_total = payout_total
                .checked_add(p.value)
                .ok_or_else(|| misfit("payout total overflow"))?;
        }
        if !fx.reward.payouts.is_empty() {
            t.payouts
                .insert(height, encode_payouts(&fx.reward.payouts).as_slice())?;
        }

        // Immature rewards: this block's payouts enter; the payouts of the
        // block that the next block may spend from leave.
        let maturity = self.params.reward_maturity;
        if maturity >= 2 {
            totals.immature = totals
                .immature
                .checked_add(payout_total)
                .ok_or_else(|| misfit("immature total overflow"))?;
            if let Some(matured) = height.saturating_add(1).checked_sub(maturity)
                && matured >= 1
            {
                let sum = payouts_sum(&t.payouts, matured)?;
                totals.immature = totals
                    .immature
                    .checked_sub(sum)
                    .ok_or_else(|| misfit("immature total underflow"))?;
            }
        }

        // Credited shares.
        for s in &fx.shares {
            if t.shares
                .insert(s.as_slice(), height.to_le_bytes().as_slice())?
                .is_some()
            {
                return Err(misfit("effects credit a share twice"));
            }
        }

        // Transaction index.
        let txids: Vec<Hash32> = block.txs.iter().map(Transaction::txid).collect();
        for (i, id) in txids.iter().enumerate() {
            if t.txindex
                .insert(
                    id.as_slice(),
                    encode_tx_location(height, i as u32).as_slice(),
                )?
                .is_some()
            {
                return Err(misfit("a transaction id is already on the main chain"));
            }
        }

        // Filter, MMR, main-chain index, header.
        t.filters.insert(hash.as_slice(), fx.filter.as_slice())?;
        let leaf = MmrNode::leaf(hash, block.header.difficulty);
        for (pos, node) in mmr::append(peaks, tip.mmr_leaves(), leaf) {
            t.mmr.insert(pos, node.to_bytes().as_slice())?;
        }
        t.main.insert(height, hash.as_slice())?;
        let rec = HeaderRecord {
            header: block.header.clone(),
            work,
            status: STATUS_VALID,
        };
        t.headers
            .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;

        // (The body is written by the caller: an extension stores the bytes
        // it validated, a reorganization validated the stored bytes.)
        let info = BlockInfo {
            size: block.encoded_len(),
            n_txs: block.txs.len() as u32,
            n_shares: block.shares.len() as u32,
            fees: fx.fees,
            subsidy: fx.subsidy,
            credited: fx.reward.credited,
            pool_after: fx.reward.pool,
            n_payouts: fx.reward.payouts.len() as u32,
            payout_total,
            spent: Vec::new(),
        };
        t.info.insert(height, encode_info(&info).as_slice())?;

        // Archive indexes.
        let archive = match t.idx.as_mut() {
            Some(idx) => {
                let rows = index::block_rows(block, &txids, &fx.spent, &fx.reward.payouts)?;
                index::apply_block(idx, height, &rows, &fx.spent, &fx.created)?;
                Some(rows.undo())
            }
            None => None,
        };

        // Undo record.
        let undo = UndoRecord {
            height,
            prev_pool,
            prev_totals,
            spent: fx.spent.clone(),
            created: fx.created.iter().map(|(o, _)| *o).collect(),
            names: undo_names,
            accounts: undo_accounts,
            shares: fx.shares.clone(),
            txids: txids.clone(),
            archive,
        };
        t.undo.insert(hash.as_slice(), undo.encode().as_slice())?;

        cx_drop_side_entry(cx, hash)?;
        cx.st.pool = fx.reward.pool;
        cx.st.totals = totals;
        cx.st.tip = Tip {
            header: block.header.clone(),
            hash: *hash,
            work,
        };
        // Defence against bugs, NOT a consensus rule: consensus validation
        // has already accepted this block. If the running totals no longer
        // satisfy `issued == pool + unpaid + unspent` (specification section
        // 10.2), something in validation or in this function is wrong, and
        // committing would persist a state that created or destroyed coins.
        // The transaction is aborted instead and the block is not marked
        // invalid.
        cx.st.check_supply()?;
        self.hooks.point("connect/end")?;
        Ok(Connected { txids })
    }

    // ---- disconnect --------------------------------------------------------

    /// Undoes the tip block of the transaction exactly, from its undo record
    /// alone. The body is read only to hand it back (`want_body`) and to
    /// notice that it no longer verifies.
    pub(crate) fn cx_disconnect(&self, cx: &mut Cx<'_>, want_body: bool) -> Result<Disconnected> {
        let tip = cx.st.tip.clone();
        let height = tip.height();
        let hash = tip.hash;
        if height == 0 {
            return Err(StoreError::Config(
                "cannot disconnect the genesis block".into(),
            ));
        }
        let at = |e: StoreError| match e {
            StoreError::Corrupt { what, detail, .. } => {
                StoreError::corrupt_at(what, Some(height), Some(hash), detail)
            }
            e => e,
        };
        let t = &mut cx.t;
        let parent = get_header(&t.headers, &tip.header.prev)?.ok_or_else(|| {
            StoreError::corrupt_at(
                "header record",
                Some(height - 1),
                Some(tip.header.prev),
                "parent header missing",
            )
        })?;
        let Some(raw) = t.undo.get_vec(&hash)? else {
            if height < cx.st.bodies_from {
                return Err(StoreError::Pruned {
                    height,
                    available_from: cx.st.bodies_from,
                });
            }
            return Err(StoreError::corrupt_at(
                "undo record",
                Some(height),
                Some(hash),
                "missing",
            ));
        };
        let undo = UndoRecord::decode(&raw).map_err(at)?;
        if undo.height != height {
            return Err(StoreError::corrupt_at(
                "undo record",
                Some(height),
                Some(hash),
                "belongs to another height",
            ));
        }

        // The body: handed back when asked for; removed when it does not verify.
        let mut body = None;
        let mut body_bytes = None;
        if let Some(v) = t.blocks.get_vec(&hash)? {
            if let Some(payload) = unframe(&v) {
                body_bytes = Some(payload.len() as u64);
                if want_body {
                    match crate::records::decode_block(&v, &hash) {
                        Ok((b, _)) => body = Some(b),
                        Err(_) => body_bytes = None,
                    }
                }
            }
            if body_bytes.is_none() {
                t.blocks.remove(hash.as_slice())?;
            }
        }

        // Archive indexes first: they need the created outputs as they are.
        if let Some(idx) = t.idx.as_mut() {
            let Some(a) = undo.archive.as_ref() else {
                return Err(StoreError::corrupt_at(
                    "undo record",
                    Some(height),
                    Some(hash),
                    "has no archive section",
                ));
            };
            let mut created = Vec::with_capacity(undo.created.len());
            for o in &undo.created {
                let u = get_utxo(&t.utxos, o)?.ok_or_else(|| {
                    StoreError::Inconsistent(format!(
                        "block {height}: an output it created is not in the unspent set"
                    ))
                })?;
                created.push((*o, u));
            }
            index::undo_block(idx, height, a, &undo.spent, &created)?;
        }

        // Unspent outputs: remove what the block created, put back exactly
        // what it spent.
        for o in &undo.created {
            if t.utxos.remove(outpoint_key(o).as_slice())?.is_none() {
                return Err(StoreError::Inconsistent(format!(
                    "block {height}: an output it created is not in the unspent set"
                )));
            }
        }
        for (o, u) in &undo.spent {
            if t.utxos
                .insert(outpoint_key(o).as_slice(), encode_utxo(u).as_slice())?
                .is_some()
            {
                return Err(StoreError::Inconsistent(format!(
                    "block {height}: an output it spent is in the unspent set"
                )));
            }
        }
        // Names: the records the block replaced.
        for (name, old) in undo.names.iter().rev() {
            match old {
                Some(r) => {
                    t.names.insert(name.as_slice(), r.to_bytes().as_slice())?;
                }
                None => {
                    t.names.remove(name.as_slice())?;
                }
            }
        }
        for s in &undo.shares {
            t.shares.remove(s.as_slice())?;
        }
        // Accounts and the payout queue.
        for (owner, old) in &undo.accounts {
            if let Some(cur) = get_account(&t.accounts, owner)? {
                t.due.remove(due_key(cur.since, owner).as_slice())?;
            }
            match old {
                Some(a) => {
                    t.accounts
                        .insert(owner.as_slice(), a.to_bytes().as_slice())?;
                    t.due
                        .insert(due_key(a.since, owner).as_slice(), [].as_slice())?;
                }
                None => {
                    t.accounts.remove(owner.as_slice())?;
                }
            }
        }
        t.payouts.remove(height)?;
        for id in &undo.txids {
            t.txindex.remove(id.as_slice())?;
        }
        t.filters.remove(hash.as_slice())?;
        for pos in mmr::node_count(height)..mmr::node_count(height.saturating_add(1)) {
            t.mmr.remove(pos)?;
        }
        t.main.remove(height)?;
        t.info.remove(height)?;
        t.undo.remove(hash.as_slice())?;
        // The block is no longer on the main chain. It stays known, and its
        // body stays stored as a side-branch body.
        let rec = HeaderRecord {
            header: tip.header.clone(),
            work: tip.work,
            status: STATUS_UNVERIFIED,
        };
        t.headers
            .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
        if let Some(bytes) = body_bytes {
            let entry = SideEntry {
                work: tip.work,
                height,
                bytes,
                seq: cx.st.side.seq,
            };
            t.side
                .insert(hash.as_slice(), entry.to_bytes().as_slice())?;
            cx.st.side.count += 1;
            cx.st.side.bytes = cx.st.side.bytes.saturating_add(bytes);
            cx.st.side.seq += 1;
        }
        cx.st.pool = undo.prev_pool;
        cx.st.totals = undo.prev_totals;
        cx.st.tip = Tip {
            header: parent.header,
            hash: tip.header.prev,
            work: parent.work,
        };
        // The same defence as in connect.
        cx.st.check_supply()?;
        Ok(Disconnected {
            block: BlockRef { height, hash },
            body,
            body_missing: body_bytes.is_none(),
        })
    }

    // ---- side branches and pruning -----------------------------------------

    /// Stores a block that does not extend the tip.
    fn cx_store_side(
        &self,
        cx: &mut Cx<'_>,
        block: &Block,
        hash: &Hash32,
        work: u128,
    ) -> Result<()> {
        let rec = HeaderRecord {
            header: block.header.clone(),
            work,
            status: STATUS_UNVERIFIED,
        };
        cx.t.headers
            .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
        let framed = encode_block(block);
        let bytes = (framed.len() - CHECKSUM_LEN) as u64;
        cx.t.blocks.insert(hash.as_slice(), framed.as_slice())?;
        cx_drop_side_entry(cx, hash)?;
        let entry = SideEntry {
            work,
            height: block.header.height,
            bytes,
            seq: cx.st.side.seq,
        };
        cx.t.side
            .insert(hash.as_slice(), entry.to_bytes().as_slice())?;
        cx.st.side.count += 1;
        cx.st.side.bytes = cx.st.side.bytes.saturating_add(bytes);
        cx.st.side.seq += 1;
        self.cx_enforce_side(cx)
    }

    /// Evicts side-branch bodies until the bounds hold: lowest cumulative
    /// work first, never a block of the side branch with the most work.
    fn cx_enforce_side(&self, cx: &mut Cx<'_>) -> Result<()> {
        let lim = self.options.side;
        let over = |c: &SideCounters| c.count > lim.max_blocks || c.bytes > lim.max_bytes;
        if !over(&cx.st.side) {
            return Ok(());
        }
        let mut entries: Vec<(Hash32, SideEntry)> = Vec::new();
        cx.t.side.for_each(&mut |k, v| {
            entries.push((h32(k)?, SideEntry::from_bytes(v)?));
            Ok(())
        })?;
        // A branch admitted by proof of header work is being fetched to be
        // adopted: its blocks are never evicted by this bound.
        let mut protected: HashSet<Hash32> = self.admitted.lock().set.clone();
        let best = entries
            .iter()
            .max_by(|a, b| a.1.work.cmp(&b.1.work).then(b.1.seq.cmp(&a.1.seq)))
            .map(|(h, _)| *h);
        if let Some(mut cur) = best {
            while let Some(rec) = get_header(&cx.t.headers, &cur)? {
                if get_main(&cx.t.main, rec.header.height)? == Some(cur) {
                    break;
                }
                protected.insert(cur);
                if rec.header.height == 0 {
                    break;
                }
                cur = rec.header.prev;
            }
        }
        entries.sort_by(|a, b| a.1.work.cmp(&b.1.work).then(a.1.seq.cmp(&b.1.seq)));
        let mut evicted = 0u64;
        for (hash, _) in entries {
            if !over(&cx.st.side) {
                break;
            }
            if protected.contains(&hash) {
                continue;
            }
            cx.t.blocks.remove(hash.as_slice())?;
            cx_drop_side_entry(cx, &hash)?;
            evicted += 1;
        }
        if evicted > 0 {
            tracing::debug!(evicted, "evicted side-branch blocks");
        }
        Ok(())
    }

    /// Housekeeping at the end of a transaction that changed the main chain:
    /// the side-branch bounds and, on a pruned node, the pruning window.
    pub(crate) fn cx_after_change(&self, cx: &mut Cx<'_>) -> Result<()> {
        self.cx_enforce_side(cx)?;
        self.cx_prune(cx, MAX_PRUNE_PER_CONNECT)?;
        Ok(())
    }

    /// On a pruned node: removes bodies, undo records and filters of
    /// main-chain blocks below the window, at most `max` heights. Returns
    /// whether the window is reached.
    pub(crate) fn cx_prune(&self, cx: &mut Cx<'_>, max: u64) -> Result<bool> {
        let NodeMode::Pruned { keep } = self.mode else {
            return Ok(true);
        };
        let target = cx.st.tip.height().saturating_add(1).saturating_sub(keep);
        let mut h = cx.st.bodies_from;
        let mut n = 0;
        while h < target && n < max {
            // The genesis body is never removed.
            if h > 0
                && let Some(hash) = get_main(&cx.t.main, h)?
            {
                cx.t.blocks.remove(hash.as_slice())?;
                cx.t.undo.remove(hash.as_slice())?;
                cx.t.filters.remove(hash.as_slice())?;
            }
            h += 1;
            n += 1;
        }
        cx.st.bodies_from = h;
        Ok(h >= target)
    }

    // ---- mode --------------------------------------------------------------

    pub(crate) fn record_mode(&self, cx: &mut Cx<'_>, mode: NodeMode) -> Result<()> {
        cx.t.meta.insert(META_MODE, encode_mode(mode).as_slice())?;
        Ok(())
    }
}

/// Removes the side-branch entry of `hash`, if there is one, and adjusts the
/// counters.
pub(crate) fn cx_drop_side_entry(cx: &mut Cx<'_>, hash: &Hash32) -> Result<()> {
    let old =
        cx.t.side
            .remove(hash.as_slice())?
            .map(|g| g.value().to_vec());
    if let Some(v) = old {
        let e = SideEntry::from_bytes(&v)?;
        cx.st.side.count = cx.st.side.count.saturating_sub(1);
        cx.st.side.bytes = cx.st.side.bytes.saturating_sub(e.bytes);
    }
    Ok(())
}

/// Sum of the payouts the main-chain block at `height` made.
pub(crate) fn payouts_sum(payouts: &dyn KvU64, height: u64) -> Result<u64> {
    let Some(v) = payouts.get_at(height)? else {
        return Ok(0);
    };
    let mut sum = 0u64;
    for p in decode_payouts(&v)? {
        sum = sum
            .checked_add(p.value)
            .ok_or_else(|| StoreError::corrupt("payouts", "sum overflows"))?;
    }
    Ok(sum)
}

/// Writes the state of a chain that holds only the genesis block.
fn init_genesis(t: &mut Tables<'_>, genesis: &Block, mode: NodeMode) -> Result<()> {
    let hash = genesis.hash();
    let rec = HeaderRecord {
        header: genesis.header.clone(),
        work: genesis.header.difficulty,
        status: STATUS_VALID,
    };
    t.headers
        .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
    t.blocks
        .insert(hash.as_slice(), encode_block(genesis).as_slice())?;
    t.main.insert(0, hash.as_slice())?;
    let leaf = MmrNode::leaf(&hash, genesis.header.difficulty);
    t.mmr.insert(0, leaf.to_bytes().as_slice())?;
    // The genesis filter has no elements.
    t.filters
        .insert(hash.as_slice(), 0u32.to_le_bytes().as_slice())?;
    let info = BlockInfo {
        size: genesis.encoded_len(),
        n_txs: 0,
        n_shares: 0,
        fees: 0,
        subsidy: 0,
        credited: 0,
        pool_after: 0,
        n_payouts: 0,
        payout_total: 0,
        spent: Vec::new(),
    };
    t.info.insert(0, encode_info(&info).as_slice())?;
    let st = State {
        tip: Tip {
            header: genesis.header.clone(),
            hash,
            work: genesis.header.difficulty,
        },
        pool: 0,
        totals: Totals::default(),
        bodies_from: 0,
        side: SideCounters::default(),
    };
    write_state(&mut t.meta, &st)?;
    t.meta.insert(META_GENESIS, hash.as_slice())?;
    t.meta
        .insert(META_SCHEMA, SCHEMA_VERSION.to_le_bytes().as_slice())?;
    t.meta.insert(META_MODE, encode_mode(mode).as_slice())?;
    Ok(())
}
