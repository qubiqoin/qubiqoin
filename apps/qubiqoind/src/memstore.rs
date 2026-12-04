// Derived from Genoryn Krypton (krypton-store/src/lib.rs: process_block,
// connect, disconnect_tip, reorganize, locator, hashes_after); see NOTICE.

//! An in-memory chain state with fork choice by cumulative work and exact
//! undo.
//!
//! This is the backend of a node started without a data directory (tests and
//! experiments): it implements every query of [`ChainStore`], archive
//! indexes included, with the same fork-choice logic as upstream's store, but
//! it keeps everything in memory and nothing survives the process. A node
//! with a data directory uses `qubiqoin-store` through the same trait
//! ([`crate::store::StoreChain`]). Running the same tests on both is a check
//! of each against the other.
//!
//! Every block is fully validated by `qubiqoin_core::consensus::check_block`
//! before it joins the main chain. Side-branch blocks are stored after a
//! header, proof-of-work and body-commitment check and adopted only when
//! their branch carries more work.

use crate::chain::{
    AddressSummary, AddressTx, ArchiveResult, BlockInfo, BlockStatus, ChainError, ChainStore,
    HeaderRecord, NameEntry, NameEvent, NameSale, NotArchive, Outcome, Page, RichEntry, StoreMode,
    Supply, TipInfo, TxLocation, UtxoEntry,
};
use anyhow::{Context, anyhow};
use parking_lot::{Mutex, RwLock};
use qubiqoin_core::codec::Writer;
use qubiqoin_core::consensus::{
    self, BlockEffects, ParentContext, PendingTx, ShareContext, StateView, TxContext, TxOverlay,
    Utxo,
};
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::emission;
use qubiqoin_core::mmr::{self, MemMmr, MmrNode, MmrProof};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::{Account, Payout, RewardView};
use qubiqoin_core::tx::{NameOp, TxOut};
use qubiqoin_core::types::genesis_block;
use qubiqoin_core::{Block, BlockHeader, ChainParams, CoreError, Hash32, OutPoint, Transaction};
use qubiqoin_pow::Verifier;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// A side-branch block is stored when its difficulty is at least this
/// fraction of the tip's (as upstream): a branch of real work is kept until
/// it wins or loses, a cheap one cannot fill the memory.
const SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR: u128 = 16;
const HISTORY: usize = WINDOW + 1;
const MAX_DISCONNECTED_TXS: usize = 4096;

struct Undo {
    fx: BlockEffects,
    prev_pool: u64,
    prev_accounts: Vec<(Hash32, Option<Account>)>,
}

/// The validated state of the main chain.
#[derive(Default)]
struct State {
    utxos: HashMap<OutPoint, Utxo>,
    utxo_total: u64,
    names: HashMap<Vec<u8>, NameRecord>,
    pool: u64,
    accounts: BTreeMap<Hash32, Account>,
    /// (since, owner): accounts in payout order.
    due: BTreeSet<(u64, Hash32)>,
    /// Share hash -> height of the block that credited it.
    shares: HashMap<Hash32, u64>,
    /// Height -> hash.
    main: Vec<Hash32>,
    mmr: MemMmr,
}

impl RewardView for State {
    fn pool(&self) -> u64 {
        self.pool
    }
    fn account(&self, owner: &Hash32) -> Option<Account> {
        self.accounts.get(owner).copied()
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        self.due
            .iter()
            .take_while(|(since, _)| *since <= max_since)
            .filter_map(|(_, owner)| Some((*owner, *self.accounts.get(owner)?)))
            .take(limit)
            .collect()
    }
}

impl StateView for State {
    fn utxo(&self, outpoint: &OutPoint) -> qubiqoin_core::Result<Option<Utxo>> {
        Ok(self.utxos.get(outpoint).cloned())
    }
    fn name(&self, name: &[u8]) -> qubiqoin_core::Result<Option<NameRecord>> {
        Ok(self.names.get(name).copied())
    }
    fn main_hash(&self, height: u64) -> qubiqoin_core::Result<Option<Hash32>> {
        Ok(usize::try_from(height)
            .ok()
            .and_then(|h| self.main.get(h))
            .copied())
    }
    fn share_seen(&self, hash: &Hash32) -> qubiqoin_core::Result<bool> {
        Ok(self.shares.contains_key(hash))
    }
}

/// The archive indexes, maintained only in archive mode.
#[derive(Default)]
struct Archive {
    spenders: HashMap<OutPoint, Hash32>,
    /// Per commitment, oldest first.
    history: HashMap<Hash32, Vec<AddressTx>>,
    /// Per name, oldest first.
    names: HashMap<Vec<u8>, Vec<NameEvent>>,
    /// Oldest first.
    sales: Vec<NameSale>,
}

struct Inner {
    headers: HashMap<Hash32, HeaderRecord>,
    /// Block bodies with their encoded size.
    blocks: HashMap<Hash32, (Arc<Block>, usize)>,
    undo: HashMap<Hash32, Undo>,
    info: HashMap<Hash32, BlockInfo>,
    filters: HashMap<Hash32, Vec<u8>>,
    /// Payouts by main-chain height.
    payouts: HashMap<u64, Vec<Payout>>,
    txindex: HashMap<Hash32, (u64, u32)>,
    state: State,
    archive: Archive,
    tip: TipInfo,
}

pub struct MemStore {
    params: ChainParams,
    pow: Arc<Verifier>,
    genesis: Hash32,
    domain: Hash32,
    mode: StoreMode,
    /// Held by one writer for the whole of `process_block`.
    writer: Mutex<()>,
    inner: RwLock<Inner>,
    tip: RwLock<TipInfo>,
    disconnected: Mutex<Vec<Transaction>>,
    /// Side-branch blocks admitted by proof of header work.
    admitted: Mutex<std::collections::HashSet<Hash32>>,
}

fn storage(m: &'static str) -> ChainError {
    ChainError::Storage(anyhow!(m))
}

impl Inner {
    fn is_main(&self, hash: &Hash32) -> bool {
        self.headers.get(hash).is_some_and(|rec| {
            usize::try_from(rec.header.height)
                .ok()
                .and_then(|h| self.state.main.get(h))
                == Some(hash)
        })
    }

    /// (timestamp, difficulty) of up to HISTORY headers ending at `hash`.
    fn branch_history(&self, hash: &Hash32) -> anyhow::Result<Vec<(u64, u128)>> {
        let mut out = Vec::with_capacity(HISTORY);
        let mut cur = *hash;
        while out.len() < HISTORY {
            let rec = self.headers.get(&cur).context("missing ancestor header")?;
            out.push((rec.header.timestamp, rec.header.difficulty));
            if rec.header.height == 0 {
                break;
            }
            cur = rec.header.prev;
        }
        out.reverse();
        Ok(out)
    }

    fn apply(&mut self, mode: StoreMode, block: &Block, size: usize, fx: BlockEffects) {
        let hash = block.hash();
        let height = block.header.height;
        let st = &mut self.state;
        let undo = Undo {
            prev_pool: st.pool,
            prev_accounts: fx
                .reward
                .accounts
                .iter()
                .map(|(o, _)| (*o, st.accounts.get(o).copied()))
                .collect(),
            fx,
        };
        let fx = &undo.fx;
        if mode.is_archive() {
            self.archive.index(block, fx);
        }
        for (o, u) in &fx.spent {
            if st.utxos.remove(o).is_some() {
                st.utxo_total = st.utxo_total.saturating_sub(u.output.value());
            }
        }
        for (o, u) in &fx.created {
            st.utxo_total = st.utxo_total.saturating_add(u.output.value());
            st.utxos.insert(*o, u.clone());
        }
        for ch in &fx.name_changes {
            st.names.insert(ch.name.clone(), ch.new);
        }
        st.pool = fx.reward.pool;
        for (owner, new) in &fx.reward.accounts {
            if let Some(old) = st.accounts.get(owner) {
                st.due.remove(&(old.since, *owner));
            }
            match new {
                Some(a) => {
                    st.accounts.insert(*owner, *a);
                    st.due.insert((a.since, *owner));
                }
                None => {
                    st.accounts.remove(owner);
                }
            }
        }
        for s in &fx.shares {
            st.shares.insert(*s, height);
        }
        st.mmr.push(MmrNode::leaf(&hash, block.header.difficulty));
        st.main.push(hash);
        for (i, tx) in block.txs.iter().enumerate() {
            self.txindex.insert(tx.txid(), (height, i as u32));
        }
        if !fx.reward.payouts.is_empty() {
            self.payouts.insert(height, fx.reward.payouts.clone());
        }
        self.info.insert(
            hash,
            BlockInfo {
                size,
                n_txs: block.txs.len() as u32,
                n_shares: block.shares.len() as u32,
                fees: fx.fees,
                pool_after: fx.reward.pool,
                spent: fx.spent.clone(),
            },
        );
        self.filters.insert(hash, fx.filter.clone());
        let work = self
            .headers
            .get(&block.header.prev)
            .map_or(0, |p| p.work)
            .saturating_add(block.header.difficulty);
        self.headers.insert(
            hash,
            HeaderRecord {
                header: block.header.clone(),
                work,
                status: BlockStatus::Valid,
            },
        );
        self.undo.insert(hash, undo);
        self.tip = TipInfo {
            header: block.header.clone(),
            hash,
            work,
        };
    }

    /// Fully validates `block` on top of the tip.
    fn validate(
        &self,
        params: &ChainParams,
        pow: &Verifier,
        block: &Block,
        now: u64,
    ) -> Result<BlockEffects, ChainError> {
        let history = self.branch_history(&self.tip.hash)?;
        let ctx = ParentContext {
            parent: &self.tip.header,
            history: &history,
            mmr_root: self.state.mmr.root(),
        };
        Ok(consensus::check_block(
            params,
            pow,
            &self.state,
            &ctx,
            block,
            now,
        )?)
    }

    /// Undoes the tip block exactly and returns it with its undo record.
    fn disconnect_tip(&mut self, mode: StoreMode) -> anyhow::Result<(Arc<Block>, usize, Undo)> {
        let hash = self.tip.hash;
        if self.tip.height() == 0 {
            anyhow::bail!("cannot disconnect genesis");
        }
        let (block, size) = self
            .blocks
            .get(&hash)
            .cloned()
            .context("tip block missing")?;
        let parent = self
            .headers
            .get(&block.header.prev)
            .cloned()
            .context("parent missing")?;
        let undo = self.undo.remove(&hash).context("undo record missing")?;
        let height = block.header.height;
        let st = &mut self.state;
        for s in &undo.fx.shares {
            st.shares.remove(s);
        }
        for (owner, old) in &undo.prev_accounts {
            if let Some(cur) = st.accounts.get(owner) {
                st.due.remove(&(cur.since, *owner));
            }
            match old {
                Some(a) => {
                    st.accounts.insert(*owner, *a);
                    st.due.insert((a.since, *owner));
                }
                None => {
                    st.accounts.remove(owner);
                }
            }
        }
        st.pool = undo.prev_pool;
        for ch in &undo.fx.name_changes {
            match ch.old {
                Some(old) => st.names.insert(ch.name.clone(), old),
                None => st.names.remove(&ch.name),
            };
        }
        for (o, u) in &undo.fx.created {
            if st.utxos.remove(o).is_some() {
                st.utxo_total = st.utxo_total.saturating_sub(u.output.value());
            }
        }
        for (o, u) in &undo.fx.spent {
            st.utxo_total = st.utxo_total.saturating_add(u.output.value());
            st.utxos.insert(*o, u.clone());
        }
        st.mmr.pop();
        st.main.pop();
        for tx in &block.txs {
            self.txindex.remove(&tx.txid());
        }
        self.payouts.remove(&height);
        if mode.is_archive() {
            self.archive.unindex(&block, &undo.fx);
        }
        self.tip = TipInfo {
            header: parent.header,
            hash: block.header.prev,
            work: parent.work,
        };
        Ok((block, size, undo))
    }

    fn mark_invalid(&mut self, hash: &Hash32) {
        if let Some(rec) = self.headers.get_mut(hash) {
            rec.status = BlockStatus::Invalid;
        }
        self.blocks.remove(hash);
    }
}

impl Archive {
    /// The commitment and value of what each input of each transaction
    /// spends, resolved from the block's effects and the block itself.
    fn resolve<'a>(
        block: &'a Block,
        fx: &'a BlockEffects,
    ) -> impl Fn(&OutPoint) -> Option<&'a TxOut> {
        let earlier: HashMap<OutPoint, &TxOut> =
            fx.spent.iter().map(|(o, u)| (*o, &u.output)).collect();
        let mut own: HashMap<OutPoint, &TxOut> = HashMap::new();
        for tx in &block.txs {
            let txid = tx.txid();
            for (j, out) in tx.outputs.iter().enumerate() {
                own.insert(
                    OutPoint {
                        txid,
                        index: j as u32,
                    },
                    out,
                );
            }
        }
        move |o| earlier.get(o).or_else(|| own.get(o)).copied()
    }

    fn index(&mut self, block: &Block, fx: &BlockEffects) {
        let height = block.header.height;
        let spent_of = Self::resolve(block, fx);
        for tx in &block.txs {
            let txid = tx.txid();
            // Net effect per commitment.
            let mut touched: BTreeMap<Hash32, (u64, u64)> = BTreeMap::new();
            let mut record_owner: Option<Hash32> = None;
            for input in &tx.inputs {
                self.spenders.insert(*input, txid);
                if let Some(out) = spent_of(input)
                    && let Some(c) = out.commitment()
                {
                    let e = touched.entry(*c).or_default();
                    e.1 = e.1.saturating_add(out.value());
                    if matches!(out, TxOut::Name { .. }) {
                        record_owner = Some(*c);
                    }
                }
            }
            for out in &tx.outputs {
                if let Some(c) = out.commitment() {
                    let e = touched.entry(*c).or_default();
                    e.0 = e.0.saturating_add(out.value());
                }
            }
            for (c, (received, sent)) in &touched {
                self.history.entry(*c).or_default().push(AddressTx {
                    height,
                    txid,
                    received: *received,
                    sent: *sent,
                    reward: false,
                });
            }
            for out in &tx.outputs {
                let TxOut::Name {
                    commitment,
                    op,
                    name,
                    target,
                    ..
                } = out
                else {
                    continue;
                };
                self.names.entry(name.clone()).or_default().push(NameEvent {
                    height,
                    txid,
                    op: op.code(),
                    owner: *commitment,
                    target: *target,
                });
                // A sale: the owner changes and the same transaction pays
                // the previous owner.
                if matches!(op, NameOp::Update)
                    && let Some(prev) = record_owner
                    && prev != *commitment
                {
                    let price: u64 = tx
                        .outputs
                        .iter()
                        .filter_map(|o| match o {
                            TxOut::Pay { value, commitment } if *commitment == prev => Some(*value),
                            _ => None,
                        })
                        .fold(0u64, |a, v| a.saturating_add(v));
                    if price > 0 {
                        self.sales.push(NameSale {
                            name: name.clone(),
                            height,
                            txid,
                            price,
                        });
                    }
                }
            }
        }
        for (o, u) in fx.created.iter().filter(|(_, u)| u.reward) {
            if let Some(c) = u.output.commitment() {
                self.history.entry(*c).or_default().push(AddressTx {
                    height,
                    txid: o.txid,
                    received: u.output.value(),
                    sent: 0,
                    reward: true,
                });
            }
        }
    }

    fn unindex(&mut self, block: &Block, _fx: &BlockEffects) {
        let height = block.header.height;
        for tx in &block.txs {
            for input in &tx.inputs {
                self.spenders.remove(input);
            }
        }
        self.history.retain(|_, v| {
            while v.last().is_some_and(|e| e.height >= height) {
                v.pop();
            }
            !v.is_empty()
        });
        self.names.retain(|_, v| {
            while v.last().is_some_and(|e| e.height >= height) {
                v.pop();
            }
            !v.is_empty()
        });
        while self.sales.last().is_some_and(|s| s.height >= height) {
            self.sales.pop();
        }
    }
}

impl MemStore {
    /// A store holding only the genesis block, kept in memory only.
    pub fn new(params: ChainParams, mode: StoreMode) -> Self {
        let genesis = genesis_block(&params);
        let hash = genesis.hash();
        let pow = Arc::new(Verifier::new(params.pow, hash));
        let mut state = State::default();
        state
            .mmr
            .push(MmrNode::leaf(&hash, genesis.header.difficulty));
        state.main.push(hash);
        let tip = TipInfo {
            header: genesis.header.clone(),
            hash,
            work: genesis.header.difficulty,
        };
        let size = genesis.encoded_len();
        let mut headers = HashMap::new();
        headers.insert(
            hash,
            HeaderRecord {
                header: genesis.header.clone(),
                work: tip.work,
                status: BlockStatus::Valid,
            },
        );
        let mut blocks = HashMap::new();
        let mut info = HashMap::new();
        info.insert(
            hash,
            BlockInfo {
                size,
                n_txs: 0,
                n_shares: 0,
                fees: 0,
                pool_after: 0,
                spent: vec![],
            },
        );
        let mut filters = HashMap::new();
        filters.insert(hash, qubiqoin_core::filter::build_filter(&[0; 32], 0, &[]));
        blocks.insert(hash, (Arc::new(genesis), size));
        Self {
            domain: params.domain(),
            params,
            pow,
            genesis: hash,
            mode,
            writer: Mutex::new(()),
            inner: RwLock::new(Inner {
                headers,
                blocks,
                undo: HashMap::new(),
                info,
                filters,
                payouts: HashMap::new(),
                txindex: HashMap::new(),
                state,
                archive: Archive::default(),
                tip: tip.clone(),
            }),
            tip: RwLock::new(tip),
            disconnected: Mutex::new(Vec::new()),
            admitted: Mutex::new(std::collections::HashSet::new()),
        }
    }

    fn publish_tip(&self, inner: &Inner) {
        *self.tip.write() = inner.tip.clone();
    }

    /// Validates `block` on the tip (under the read lock) and applies it.
    fn connect(&self, block: &Block, size: usize, now: u64) -> Result<(), ChainError> {
        let fx = self
            .inner
            .read()
            .validate(&self.params, &self.pow, block, now)?;
        let mut inner = self.inner.write();
        inner.apply(self.mode, block, size, fx);
        if let StoreMode::Pruned { keep } = self.mode {
            let tip = inner.tip.height();
            if let Some(old) = tip.checked_sub(keep.max(1))
                && old > 0
                && let Some(h) = usize::try_from(old)
                    .ok()
                    .and_then(|i| inner.state.main.get(i))
                    .copied()
            {
                inner.blocks.remove(&h);
                inner.undo.remove(&h);
            }
        }
        self.publish_tip(&inner);
        Ok(())
    }

    fn reorganize(&self, new_tip: Hash32, now: u64) -> Result<Outcome, ChainError> {
        // Branch from the new tip back to the main chain.
        let mut branch = Vec::new();
        let fork_height;
        {
            let inner = self.inner.read();
            let mut cur = new_tip;
            loop {
                if inner.is_main(&cur) {
                    break;
                }
                let rec = inner
                    .headers
                    .get(&cur)
                    .ok_or_else(|| storage("missing branch header"))?;
                if rec.status == BlockStatus::Invalid {
                    return Err(ChainError::Invalid(CoreError::Invalid(
                        "branch contains an invalid block",
                    )));
                }
                branch.push(cur);
                cur = rec.header.prev;
            }
            branch.reverse();
            // Every body must be at hand before the current chain is touched.
            for h in &branch {
                if !inner.blocks.contains_key(h) {
                    return Ok(Outcome::Orphan { missing: *h });
                }
            }
            fork_height = inner
                .headers
                .get(&cur)
                .ok_or_else(|| storage("fork point missing"))?
                .header
                .height;
            // The blocks to disconnect must all have their undo records.
            let depth = inner.tip.height() - fork_height;
            let have = inner
                .state
                .main
                .iter()
                .rev()
                .take(depth as usize)
                .all(|h| inner.undo.contains_key(h) && inner.blocks.contains_key(h));
            if !have {
                return Err(storage(
                    "the fork point is below what this pruned store can undo",
                ));
            }
        }
        let mut old: Vec<(Arc<Block>, usize, Undo)> = Vec::new();
        {
            let mut inner = self.inner.write();
            while inner.tip.height() > fork_height {
                old.push(inner.disconnect_tip(self.mode)?);
            }
        }
        for (i, h) in branch.iter().enumerate() {
            let stored = self.inner.read().blocks.get(h).cloned();
            let result = match stored {
                Some((block, size)) => self.connect(&block, size, now),
                None => Err(storage("branch block missing")),
            };
            if let Err(e) = result {
                tracing::warn!("reorganization failed at branch block {i}: {e}");
                let mut inner = self.inner.write();
                if e.is_permanent() {
                    for bad in &branch[i..] {
                        inner.mark_invalid(bad);
                    }
                }
                while inner.tip.height() > fork_height {
                    inner.disconnect_tip(self.mode)?;
                }
                // The previous chain was valid: its effects are applied
                // again as they were, without validating it once more.
                for (block, size, undo) in old.into_iter().rev() {
                    inner.apply(self.mode, &block, size, undo.fx);
                }
                self.publish_tip(&inner);
                return Err(e);
            }
        }
        let reorg_depth = old.len() as u64;
        tracing::info!(depth = reorg_depth, "reorganized chain");
        let mut d = self.disconnected.lock();
        d.extend(
            old.into_iter()
                .rev()
                .flat_map(|(b, _, _)| b.txs.clone().into_iter()),
        );
        let excess = d.len().saturating_sub(MAX_DISCONNECTED_TXS);
        d.drain(..excess);
        Ok(Outcome::Connected { reorg_depth })
    }

    fn page<T>(all: Vec<T>, offset: u64, limit: usize) -> Page<T> {
        let total = all.len() as u64;
        let items: Vec<T> = all
            .into_iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(limit)
            .collect();
        let end = offset.saturating_add(items.len() as u64);
        Page {
            items,
            next: (end < total).then_some(end),
        }
    }

    fn archive<T>(&self, f: impl FnOnce(&Inner) -> T) -> ArchiveResult<T> {
        if !self.mode.is_archive() {
            return Ok(Err(NotArchive));
        }
        Ok(Ok(f(&self.inner.read())))
    }
}

impl ChainStore for MemStore {
    fn params(&self) -> &ChainParams {
        &self.params
    }
    fn pow(&self) -> Arc<Verifier> {
        self.pow.clone()
    }
    fn genesis_hash(&self) -> Hash32 {
        self.genesis
    }
    fn mode(&self) -> StoreMode {
        self.mode
    }
    fn tip(&self) -> TipInfo {
        self.tip.read().clone()
    }
    fn header_record(&self, hash: &Hash32) -> anyhow::Result<Option<HeaderRecord>> {
        Ok(self.inner.read().headers.get(hash).cloned())
    }
    fn block(&self, hash: &Hash32) -> anyhow::Result<Option<Block>> {
        Ok(self
            .inner
            .read()
            .blocks
            .get(hash)
            .map(|(b, _)| b.as_ref().clone()))
    }
    fn has_block(&self, hash: &Hash32) -> anyhow::Result<bool> {
        Ok(self.inner.read().blocks.contains_key(hash))
    }
    fn main_hash(&self, height: u64) -> anyhow::Result<Option<Hash32>> {
        Ok(usize::try_from(height)
            .ok()
            .and_then(|h| self.inner.read().state.main.get(h).copied()))
    }
    fn is_main(&self, hash: &Hash32) -> anyhow::Result<bool> {
        Ok(self.inner.read().is_main(hash))
    }

    fn locator(&self) -> anyhow::Result<Vec<Hash32>> {
        let inner = self.inner.read();
        let main = &inner.state.main;
        let mut v = Vec::new();
        let mut step = 1usize;
        let mut h = main.len().saturating_sub(1);
        loop {
            if let Some(x) = main.get(h) {
                v.push(*x);
            }
            if v.len() >= 10 {
                step = step.saturating_mul(2);
            }
            if h < step {
                break;
            }
            h -= step;
        }
        if v.last() != Some(&self.genesis) {
            v.push(self.genesis);
        }
        Ok(v)
    }

    fn hashes_after(&self, locator: &[Hash32], max: usize) -> anyhow::Result<Vec<Hash32>> {
        let inner = self.inner.read();
        let mut start = 0usize;
        for h in locator {
            if inner.is_main(h) {
                start = inner
                    .headers
                    .get(h)
                    .and_then(|r| usize::try_from(r.header.height).ok())
                    .map_or(0, |x| x.saturating_add(1));
                break;
            }
        }
        Ok(inner
            .state
            .main
            .iter()
            .skip(start)
            .take(max)
            .copied()
            .collect())
    }

    fn process_block(&self, block: &Block, now: u64) -> Result<Outcome, ChainError> {
        let _w = self.writer.lock();
        let hash = block.hash();
        let (parent, tip) = {
            let inner = self.inner.read();
            if let Some(rec) = inner.headers.get(&hash) {
                if rec.status == BlockStatus::Invalid {
                    return Err(ChainError::Invalid(CoreError::Invalid(
                        "block previously found invalid",
                    )));
                }
                if let Some((_, size)) = inner.blocks.get(&hash) {
                    // Stored but never connected because of a passing error:
                    // try it again, or a node could be held one block behind
                    // by its own earlier refusal.
                    if rec.status == BlockStatus::Unverified && block.header.prev == inner.tip.hash
                    {
                        let size = *size;
                        drop(inner);
                        return match self.connect(block, size, now) {
                            Ok(()) => Ok(Outcome::Connected { reorg_depth: 0 }),
                            Err(e) => {
                                if e.is_permanent() {
                                    self.inner.write().mark_invalid(&hash);
                                }
                                Err(e)
                            }
                        };
                    }
                    return Ok(Outcome::AlreadyKnown);
                }
                if rec.status == BlockStatus::Valid {
                    // A main-chain block whose body was pruned.
                    return Ok(Outcome::AlreadyKnown);
                }
            }
            let Some(parent) = inner.headers.get(&block.header.prev).cloned() else {
                return Ok(Outcome::Orphan {
                    missing: block.header.prev,
                });
            };
            if parent.status == BlockStatus::Invalid {
                return Err(ChainError::Invalid(CoreError::Invalid("parent is invalid")));
            }
            // Cheap checks first: header context and proof of work on its
            // own branch. The MMR root is checked when the block connects.
            let history = inner.branch_history(&block.header.prev)?;
            let ctx = ParentContext {
                parent: &parent.header,
                history: &history,
                mmr_root: block.header.mmr_root,
            };
            consensus::check_header(&self.params, &self.pow, &ctx, &block.header, now)?;
            // Anyone can relay a real header with an altered body. Such a
            // block is refused before anything is stored, so the header is
            // never remembered as invalid.
            consensus::check_body_commitments(block)?;
            (parent, inner.tip.clone())
        };
        let size = block.encoded_len();
        if size > qubiqoin_core::params::MAX_BLOCK_BYTES {
            return Err(ChainError::Invalid(CoreError::Invalid("block too large")));
        }
        let work = parent.work.saturating_add(block.header.difficulty);
        // A side-branch block of far less difficulty than the tip is not
        // stored. Judged by the block's own work, never by how far behind
        // its branch started.
        // its branch started. A block admitted by proof of header work is
        // stored whatever its own difficulty (finding QBQ-N-1).
        if block.header.prev != tip.hash
            && !self.admitted.lock().contains(&hash)
            && block.header.difficulty
                < (tip.header.difficulty / SIDE_BRANCH_MIN_DIFFICULTY_DIVISOR).max(1)
        {
            return Ok(Outcome::SideChain);
        }
        {
            let mut inner = self.inner.write();
            inner.headers.insert(
                hash,
                HeaderRecord {
                    header: block.header.clone(),
                    work,
                    status: BlockStatus::Unverified,
                },
            );
            inner.blocks.insert(hash, (Arc::new(block.clone()), size));
        }
        if block.header.prev == tip.hash {
            match self.connect(block, size, now) {
                Ok(()) => Ok(Outcome::Connected { reorg_depth: 0 }),
                Err(e) => {
                    if e.is_permanent() {
                        self.inner.write().mark_invalid(&hash);
                    }
                    Err(e)
                }
            }
        } else if work > tip.work {
            self.reorganize(hash, now)
        } else {
            Ok(Outcome::SideChain)
        }
    }

    fn take_disconnected_txs(&self) -> Vec<Transaction> {
        std::mem::take(&mut *self.disconnected.lock())
    }

    fn branch_history(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<(u64, u128)>>> {
        let inner = self.inner.read();
        if !inner.headers.contains_key(hash) {
            return Ok(None);
        }
        Ok(Some(inner.branch_history(hash)?))
    }
    fn admit_side_blocks(&self, hashes: &[Hash32]) {
        let mut a = self.admitted.lock();
        if a.len().saturating_add(hashes.len()) > qubiqoin_store::MAX_ADMITTED {
            a.clear();
        }
        a.extend(hashes.iter().copied());
    }

    fn template(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> Result<Block, ChainError> {
        let inner = self.inner.read();
        let history = inner.branch_history(&inner.tip.hash)?;
        let ctx = ParentContext {
            parent: &inner.tip.header,
            history: &history,
            mmr_root: inner.state.mmr.root(),
        };
        Ok(consensus::build_template(
            &self.params,
            &inner.state,
            &ctx,
            miner,
            shares,
            txs,
            timestamp,
        )?)
    }

    fn share_includable(&self, share: &BlockHeader) -> anyhow::Result<bool> {
        let inner = self.inner.read();
        let history = inner.branch_history(&inner.tip.hash)?;
        let sc = ShareContext {
            height: inner.tip.height() + 1,
            prev: inner.tip.hash,
            difficulty: consensus::expected_difficulty(&self.params, &history),
            block_hash: None,
            history: &history,
        };
        Ok(consensus::check_share_context(&inner.state, &sc, share).is_ok())
    }

    fn share_height(&self, hash: &Hash32) -> anyhow::Result<Option<u64>> {
        Ok(self.inner.read().state.shares.get(hash).copied())
    }

    fn check_tx(
        &self,
        overlay: &TxOverlay,
        tx: &Transaction,
    ) -> Result<(PendingTx, Hash32), CoreError> {
        let inner = self.inner.read();
        let history = inner
            .branch_history(&inner.tip.hash)
            .map_err(|e| CoreError::Storage(e.to_string()))?;
        let ctx = TxContext {
            params: &self.params,
            domain: self.domain,
            height: inner.tip.height() + 1,
            mtp: consensus::median_time_past(&history),
        };
        let pending = consensus::check_tx(&ctx, &inner.state, overlay, tx)?;
        Ok((pending, inner.tip.hash))
    }

    fn utxo(&self, outpoint: &OutPoint) -> anyhow::Result<Option<Utxo>> {
        Ok(self.inner.read().state.utxos.get(outpoint).cloned())
    }
    fn name(&self, name: &[u8]) -> anyhow::Result<Option<NameRecord>> {
        Ok(self.inner.read().state.names.get(name).copied())
    }
    fn account(&self, owner: &Hash32) -> anyhow::Result<Option<Account>> {
        Ok(self.inner.read().state.accounts.get(owner).copied())
    }
    fn pool(&self) -> anyhow::Result<u64> {
        Ok(self.inner.read().state.pool)
    }

    fn supply(&self) -> anyhow::Result<Supply> {
        let inner = self.inner.read();
        let height = inner.tip.height();
        let unpaid: u64 = inner
            .state
            .accounts
            .values()
            .fold(0u64, |a, x| a.saturating_add(x.amount));
        // Reward outputs the next block cannot spend yet. They cannot have
        // been spent, so the payouts of the last blocks are all of them.
        let next = height + 1;
        let maturity = self.params.reward_maturity;
        let mut immature = 0u64;
        let first = (next + 1).saturating_sub(maturity);
        for h in first..=height {
            if let Some(v) = inner.payouts.get(&h) {
                for p in v {
                    immature = immature.saturating_add(p.value);
                }
            }
        }
        Ok(Supply {
            height,
            issued: emission::issued_through(height),
            pool: inner.state.pool,
            unpaid_credits: unpaid,
            utxo_total: inner.state.utxo_total,
            immature_rewards: immature,
        })
    }

    fn payouts_at(&self, height: u64) -> anyhow::Result<Vec<Payout>> {
        Ok(self
            .inner
            .read()
            .payouts
            .get(&height)
            .cloned()
            .unwrap_or_default())
    }
    fn block_info(&self, hash: &Hash32) -> anyhow::Result<Option<BlockInfo>> {
        Ok(self.inner.read().info.get(hash).cloned())
    }
    fn filter(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<u8>>> {
        let inner = self.inner.read();
        Ok(inner
            .is_main(hash)
            .then(|| inner.filters.get(hash).cloned())
            .flatten())
    }
    fn tx_location(&self, txid: &Hash32) -> anyhow::Result<Option<TxLocation>> {
        let inner = self.inner.read();
        Ok(inner.txindex.get(txid).and_then(|(height, index)| {
            let block = usize::try_from(*height)
                .ok()
                .and_then(|h| inner.state.main.get(h))?;
            Some(TxLocation {
                height: *height,
                block: *block,
                index: *index,
            })
        }))
    }
    fn mmr_proof(&self, leaf: u64, at_height: u64) -> anyhow::Result<Option<MmrProof>> {
        let inner = self.inner.read();
        if at_height > inner.tip.height() {
            return Ok(None);
        }
        Ok(mmr::prove(&inner.state.mmr, at_height + 1, leaf))
    }

    fn state_digest(&self) -> anyhow::Result<Hash32> {
        let inner = self.inner.read();
        let st = &inner.state;
        let mut w = Writer::default();
        let mut utxos: Vec<(&OutPoint, &Utxo)> = st.utxos.iter().collect();
        utxos.sort_by_key(|(o, _)| **o);
        w.u64(utxos.len() as u64);
        for (o, u) in utxos {
            o.encode(&mut w);
            w.bytes(&u.output.to_bytes());
            w.u64(u.height).u8(u.reward as u8);
        }
        let mut names: Vec<(&Vec<u8>, &NameRecord)> = st.names.iter().collect();
        names.sort_by_key(|(n, _)| (*n).clone());
        w.u64(names.len() as u64);
        for (name, rec) in names {
            w.bytes(name);
            w.raw(&rec.to_bytes());
        }
        w.u64(st.pool);
        w.u64(st.accounts.len() as u64);
        for (owner, a) in &st.accounts {
            w.raw(owner).raw(&a.to_bytes());
        }
        let mut shares: Vec<&Hash32> = st.shares.keys().collect();
        shares.sort();
        w.u64(shares.len() as u64);
        for s in shares {
            w.raw(s);
        }
        w.u64(st.main.len() as u64);
        for h in &st.main {
            w.raw(h);
        }
        w.raw(&st.mmr.root());
        Ok(qubiqoin_crypto::hash::tagged(
            "Qubiqoin/node/state-digest/v1",
            &w.0,
        ))
    }

    fn spent_by(&self, outpoint: &OutPoint) -> ArchiveResult<Option<Hash32>> {
        self.archive(|i| i.archive.spenders.get(outpoint).copied())
    }

    fn address_summary(&self, commitment: &Hash32) -> ArchiveResult<AddressSummary> {
        let maturity = self.params.reward_maturity;
        self.archive(|i| {
            let next = i.tip.height() + 1;
            let mut s = AddressSummary::default();
            for u in i.state.utxos.values() {
                if u.output.commitment() != Some(commitment) {
                    continue;
                }
                s.utxo_count += 1;
                if u.reward && next < u.height.saturating_add(maturity) {
                    s.immature = s.immature.saturating_add(u.output.value());
                } else {
                    s.confirmed = s.confirmed.saturating_add(u.output.value());
                }
                if matches!(u.output, TxOut::Name { .. }) {
                    s.names += 1;
                }
            }
            if let Some(h) = i.archive.history.get(commitment) {
                s.tx_count = h.len() as u64;
                s.first_seen_height = h.first().map(|e| e.height);
            }
            s
        })
    }

    fn address_utxos(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<UtxoEntry>> {
        self.archive(|i| {
            let mut all: Vec<UtxoEntry> = i
                .state
                .utxos
                .iter()
                .filter(|(_, u)| u.output.commitment() == Some(commitment))
                .map(|(o, u)| UtxoEntry {
                    outpoint: *o,
                    utxo: u.clone(),
                })
                .collect();
            all.sort_by_key(|e| (e.utxo.height, e.outpoint));
            Self::page(all, offset, limit)
        })
    }

    fn address_txs(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<AddressTx>> {
        self.archive(|i| {
            let all: Vec<AddressTx> = i
                .archive
                .history
                .get(commitment)
                .map(|v| v.iter().rev().cloned().collect())
                .unwrap_or_default();
            Self::page(all, offset, limit)
        })
    }

    fn richlist(&self, offset: u64, limit: usize) -> ArchiveResult<Page<RichEntry>> {
        self.archive(|i| {
            let mut by: HashMap<Hash32, u64> = HashMap::new();
            for u in i.state.utxos.values() {
                if let Some(c) = u.output.commitment() {
                    let e = by.entry(*c).or_default();
                    *e = e.saturating_add(u.output.value());
                }
            }
            let mut all: Vec<RichEntry> = by
                .into_iter()
                .map(|(commitment, balance)| RichEntry {
                    commitment,
                    balance,
                })
                .collect();
            all.sort_by(|a, b| {
                b.balance
                    .cmp(&a.balance)
                    .then(a.commitment.cmp(&b.commitment))
            });
            Self::page(all, offset, limit)
        })
    }

    fn balances(&self) -> ArchiveResult<Vec<u64>> {
        self.archive(|i| {
            let mut by: HashMap<Hash32, u64> = HashMap::new();
            for u in i.state.utxos.values() {
                if let Some(c) = u.output.commitment() {
                    let e = by.entry(*c).or_default();
                    *e = e.saturating_add(u.output.value());
                }
            }
            by.into_values().collect()
        })
    }

    fn name_history(&self, name: &[u8]) -> ArchiveResult<Vec<NameEvent>> {
        self.archive(|i| {
            i.archive
                .names
                .get(name)
                .map(|v| v.iter().rev().cloned().collect())
                .unwrap_or_default()
        })
    }

    fn names_by_owner(
        &self,
        owner: Option<&Hash32>,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<NameEntry>> {
        let grace = self.params.qid_grace;
        self.archive(|i| {
            let height = i.tip.height();
            let mut all: Vec<NameEntry> = i
                .state
                .names
                .iter()
                .filter(|(_, r)| r.is_live(height, grace))
                .filter_map(|(name, record)| {
                    let u = i.state.utxos.get(&record.outpoint)?;
                    let TxOut::Name {
                        commitment, target, ..
                    } = &u.output
                    else {
                        return None;
                    };
                    if owner.is_some_and(|o| o != commitment) {
                        return None;
                    }
                    Some(NameEntry {
                        name: name.clone(),
                        record: *record,
                        owner: *commitment,
                        target: *target,
                    })
                })
                .collect();
            all.sort_by(|a, b| a.name.cmp(&b.name));
            Self::page(all, offset, limit)
        })
    }

    fn name_sales(&self, offset: u64, limit: usize) -> ArchiveResult<Page<NameSale>> {
        self.archive(|i| {
            let all: Vec<NameSale> = i.archive.sales.iter().rev().cloned().collect();
            Self::page(all, offset, limit)
        })
    }
}
