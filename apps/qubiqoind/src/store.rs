//! The node's chain state on disk: an adapter that implements
//! [`ChainStore`] over `qubiqoin-store`.
//!
//! The adapter is thin: the store keeps upstream's method names, so most
//! methods forward to the store's `Chain` or to one of its snapshots. What
//! the store does not offer is derived here from what it does:
//!
//! * the number of names an address owns and the names of one owner
//!   (`names_by_owner`): by walking the store's name table;
//! * confirmed name sales (`name_sales`): by walking the name histories of
//!   the archive index and reading the transferring transactions.
//!
//! Both are scans, bounded by the number of names. An index in the store
//! would make them cheap; until then they are computed on demand.

use crate::chain::{
    AddressSummary, AddressTx, ArchiveResult, BlockInfo, BlockStatus, ChainError, ChainStore,
    HeaderRecord, NameEntry, NameEvent, NameSale, NotArchive, Outcome, Page, RichEntry, StoreMode,
    Supply, TipInfo, TxLocation, UtxoEntry,
};
use qubiqoin_core::consensus::{PendingTx, TxOverlay, Utxo};
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::{Account, Payout};
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{Block, BlockHeader, ChainParams, CoreError, Hash32, OutPoint, Transaction};
use qubiqoin_pow::Verifier;
use qubiqoin_store::{NodeMode, Snapshot, StoreError, StoreOptions};
use std::path::Path;
use std::sync::Arc;

/// Names read from the store in one step of a scan.
const NAME_SCAN_PAGE: usize = 1_000;
/// Unspent outputs of one address looked at when counting its names.
const NAME_COUNT_SCAN: u64 = 20_000;

pub struct StoreChain {
    inner: qubiqoin_store::Chain,
}

fn any(e: StoreError) -> anyhow::Error {
    anyhow::anyhow!("{e}")
}

fn to_node_mode(m: StoreMode) -> NodeMode {
    match m {
        StoreMode::Full => NodeMode::Full,
        StoreMode::Archive => NodeMode::Archive,
        StoreMode::Pruned { keep } => NodeMode::Pruned { keep },
    }
}

fn from_node_mode(m: NodeMode) -> StoreMode {
    match m {
        NodeMode::Full => StoreMode::Full,
        NodeMode::Archive => StoreMode::Archive,
        NodeMode::Pruned { keep } => StoreMode::Pruned { keep },
    }
}

fn chain_error(e: qubiqoin_store::ChainError) -> ChainError {
    match e {
        qubiqoin_store::ChainError::Invalid(c) => ChainError::Invalid(c),
        qubiqoin_store::ChainError::Storage(s) => ChainError::Storage(any(s)),
    }
}

/// An archive query's answer: "this mode has no such index" is not a
/// failure of the store.
fn archive<T>(r: Result<T, StoreError>) -> ArchiveResult<T> {
    match r {
        Ok(v) => Ok(Ok(v)),
        Err(StoreError::NotAvailableInThisMode { .. }) => Ok(Err(NotArchive)),
        Err(e) => Err(any(e)),
    }
}

/// A read of block data: "pruned" is an answer (the data is not kept), not
/// a failure.
fn kept<T>(r: Result<Option<T>, StoreError>) -> anyhow::Result<Option<T>> {
    match r {
        Ok(v) => Ok(v),
        Err(StoreError::Pruned { .. }) => Ok(None),
        Err(e) => Err(any(e)),
    }
}

impl StoreChain {
    /// Opens (or creates) the chain database in `dir` in the given mode.
    pub fn open(dir: &Path, params: ChainParams, mode: StoreMode) -> Result<Self, StoreError> {
        let inner = qubiqoin_store::Chain::open_params(
            dir,
            params,
            StoreOptions::with_mode(to_node_mode(mode)),
        )?;
        Ok(Self { inner })
    }

    /// What opening the database found and did, for the log.
    pub fn open_notes(&self) -> Vec<String> {
        let r = self.inner.open_report();
        let mut notes = r.notes.clone();
        if r.created {
            notes.push("a new chain database was created".into());
        }
        if let Some(t) = r.tip_repaired {
            notes.push(format!(
                "the tip pointer was restored at height {}",
                t.height
            ));
        }
        if let Some((from, to)) = r.mode_changed {
            notes.push(format!("the mode changed from {from} to {to}"));
        }
        if r.pruned_blocks > 0 {
            notes.push(format!("{} old blocks were pruned", r.pruned_blocks));
        }
        if r.indexed_blocks > 0 {
            notes.push(format!(
                "{} blocks were indexed for the archive",
                r.indexed_blocks
            ));
        }
        notes
    }

    fn snap(&self) -> anyhow::Result<Snapshot> {
        self.inner.snapshot().map_err(any)
    }

    /// Every live name with its owner and target, in name order.
    fn live_names(&self, snap: &Snapshot) -> Result<Vec<NameEntry>, StoreError> {
        let mut out = Vec::new();
        let mut offset = 0u64;
        loop {
            let page = snap.names(offset, NAME_SCAN_PAGE)?;
            for n in page.items {
                if let (true, Some(owner), Some(target)) = (n.live, n.owner, n.target) {
                    out.push(NameEntry {
                        name: n.name,
                        record: n.record,
                        owner,
                        target,
                    });
                }
            }
            match page.next {
                Some(next) => offset = next,
                None => break,
            }
        }
        Ok(out)
    }

    fn sales(&self, snap: &Snapshot) -> Result<Vec<NameSale>, StoreError> {
        let mut out: Vec<(u64, u32, NameSale)> = Vec::new();
        let mut offset = 0u64;
        loop {
            let page = snap.names(offset, NAME_SCAN_PAGE)?;
            for n in &page.items {
                // Oldest first.
                let mut events = snap.name_history(&n.name)?;
                events.reverse();
                let mut prev: Option<Hash32> = None;
                for e in events {
                    if e.op == 1
                        && let Some(seller) = prev
                        && seller != e.owner
                    {
                        // The transaction that moved the name: what it paid
                        // the previous owner is the price.
                        let tx = match snap.tx(&e.txid) {
                            Ok(Some(t)) => Some(t.tx),
                            Ok(None) | Err(StoreError::Pruned { .. }) => None,
                            Err(err) => return Err(err),
                        };
                        let price = tx.map_or(0u64, |t| {
                            t.outputs
                                .iter()
                                .filter_map(|o| match o {
                                    TxOut::Pay { value, commitment } if *commitment == seller => {
                                        Some(*value)
                                    }
                                    _ => None,
                                })
                                .fold(0u64, |a, v| a.saturating_add(v))
                        });
                        if price > 0 {
                            out.push((
                                e.height,
                                e.position,
                                NameSale {
                                    name: n.name.clone(),
                                    height: e.height,
                                    txid: e.txid,
                                    price,
                                },
                            ));
                        }
                    }
                    prev = Some(e.owner);
                }
            }
            match page.next {
                Some(next) => offset = next,
                None => break,
            }
        }
        // Newest first.
        out.sort_by_key(|a| std::cmp::Reverse((a.0, a.1)));
        Ok(out.into_iter().map(|x| x.2).collect())
    }

    /// Names whose record is an unspent output of `commitment`.
    fn names_owned(&self, snap: &Snapshot, commitment: &Hash32) -> Result<u64, StoreError> {
        let mut count = 0u64;
        let mut offset = 0u64;
        while offset < NAME_COUNT_SCAN {
            let page = snap.address_utxos(commitment, offset, NAME_SCAN_PAGE)?;
            for e in &page.items {
                if let TxOut::Name { name, .. } = &e.utxo.output
                    && snap
                        .name_info(name)?
                        .is_some_and(|i| i.live && i.record.outpoint == e.outpoint)
                {
                    count += 1;
                }
            }
            match page.next {
                Some(next) => offset = next,
                None => break,
            }
        }
        Ok(count)
    }
}

fn page_of<T>(all: Vec<T>, offset: u64, limit: usize) -> Page<T> {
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

impl ChainStore for StoreChain {
    fn params(&self) -> &ChainParams {
        &self.inner.params
    }
    fn pow(&self) -> Arc<Verifier> {
        self.inner.pow.clone()
    }
    fn genesis_hash(&self) -> Hash32 {
        self.inner.genesis_hash()
    }
    fn mode(&self) -> StoreMode {
        from_node_mode(self.inner.mode())
    }
    fn tip(&self) -> TipInfo {
        let t = self.inner.tip();
        TipInfo {
            header: t.header,
            hash: t.hash,
            work: t.work,
        }
    }
    fn header_record(&self, hash: &Hash32) -> anyhow::Result<Option<HeaderRecord>> {
        Ok(self.snap()?.header_record(hash).map_err(any)?.map(|r| {
            let status = match r.block_status() {
                qubiqoin_store::BlockStatus::Valid => BlockStatus::Valid,
                qubiqoin_store::BlockStatus::Invalid => BlockStatus::Invalid,
                qubiqoin_store::BlockStatus::Unverified => BlockStatus::Unverified,
            };
            HeaderRecord {
                header: r.header,
                work: r.work,
                status,
            }
        }))
    }
    fn block(&self, hash: &Hash32) -> anyhow::Result<Option<Block>> {
        kept(self.snap()?.block(hash))
    }
    fn has_block(&self, hash: &Hash32) -> anyhow::Result<bool> {
        self.snap()?.has_block(hash).map_err(any)
    }
    fn main_hash(&self, height: u64) -> anyhow::Result<Option<Hash32>> {
        self.snap()?.main_hash(height).map_err(any)
    }
    fn is_main(&self, hash: &Hash32) -> anyhow::Result<bool> {
        self.snap()?.is_main(hash).map_err(any)
    }
    fn locator(&self) -> anyhow::Result<Vec<Hash32>> {
        self.inner.locator().map_err(any)
    }
    fn hashes_after(&self, locator: &[Hash32], max: usize) -> anyhow::Result<Vec<Hash32>> {
        self.inner.hashes_after(locator, max).map_err(any)
    }

    fn process_block(&self, block: &Block, now: u64) -> Result<Outcome, ChainError> {
        match self.inner.process_block(block, now) {
            Ok(qubiqoin_store::Outcome::Connected { reorg_depth }) => {
                Ok(Outcome::Connected { reorg_depth })
            }
            Ok(qubiqoin_store::Outcome::SideChain) => Ok(Outcome::SideChain),
            Ok(qubiqoin_store::Outcome::AlreadyKnown) => Ok(Outcome::AlreadyKnown),
            Ok(qubiqoin_store::Outcome::Orphan { missing }) => Ok(Outcome::Orphan { missing }),
            Err(e) => Err(chain_error(e)),
        }
    }

    fn take_disconnected_txs(&self) -> Vec<Transaction> {
        self.inner.take_disconnected_txs()
    }

    fn branch_history(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<(u64, u128)>>> {
        self.inner.branch_history(hash).map_err(any)
    }
    fn admit_side_blocks(&self, hashes: &[Hash32]) {
        self.inner.admit_side_blocks(hashes);
    }

    fn template(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> Result<Block, ChainError> {
        self.inner
            .template(miner, shares, txs, timestamp)
            .map_err(chain_error)
    }

    fn share_includable(&self, share: &BlockHeader) -> anyhow::Result<bool> {
        self.inner.share_includable(share).map_err(any)
    }
    fn share_height(&self, hash: &Hash32) -> anyhow::Result<Option<u64>> {
        self.snap()?.share_height(hash).map_err(any)
    }

    fn check_tx(
        &self,
        overlay: &TxOverlay,
        tx: &Transaction,
    ) -> Result<(PendingTx, Hash32), CoreError> {
        self.inner.check_tx(overlay, tx)
    }

    fn utxo(&self, outpoint: &OutPoint) -> anyhow::Result<Option<Utxo>> {
        self.snap()?.utxo(outpoint).map_err(any)
    }
    fn name(&self, name: &[u8]) -> anyhow::Result<Option<NameRecord>> {
        self.snap()?.name(name).map_err(any)
    }
    fn account(&self, owner: &Hash32) -> anyhow::Result<Option<Account>> {
        self.snap()?.account(owner).map_err(any)
    }
    fn pool(&self) -> anyhow::Result<u64> {
        self.snap()?.pool().map_err(any)
    }
    fn supply(&self) -> anyhow::Result<Supply> {
        let s = self.inner.supply().map_err(any)?;
        Ok(Supply {
            height: s.height,
            issued: s.issued,
            pool: s.pool,
            unpaid_credits: s.unpaid_credits,
            utxo_total: s.utxo_total,
            immature_rewards: s.immature_rewards,
        })
    }
    fn payouts_at(&self, height: u64) -> anyhow::Result<Vec<Payout>> {
        self.snap()?.payouts_at(height).map_err(any)
    }
    fn block_info(&self, hash: &Hash32) -> anyhow::Result<Option<BlockInfo>> {
        Ok(kept(self.snap()?.block_info(hash))?.map(|i| BlockInfo {
            size: i.size,
            n_txs: i.n_txs,
            n_shares: i.n_shares,
            fees: i.fees,
            pool_after: i.pool_after,
            spent: i.spent,
        }))
    }
    fn filter(&self, hash: &Hash32) -> anyhow::Result<Option<Vec<u8>>> {
        kept(self.snap()?.filter(hash))
    }
    fn tx_location(&self, txid: &Hash32) -> anyhow::Result<Option<TxLocation>> {
        Ok(self
            .snap()?
            .tx_location(txid)
            .map_err(any)?
            .map(|l| TxLocation {
                height: l.height,
                block: l.block,
                index: l.index,
            }))
    }
    fn mmr_proof(&self, leaf: u64, at_height: u64) -> anyhow::Result<Option<MmrProof>> {
        // The store counts the blocks under the root; this trait names the
        // last of them.
        let Some(leaves) = at_height.checked_add(1) else {
            return Ok(None);
        };
        self.snap()?.mmr_proof(leaf, leaves).map_err(any)
    }
    fn state_digest(&self) -> anyhow::Result<Hash32> {
        self.snap()?.state_digest().map_err(any)
    }

    fn spent_by(&self, outpoint: &OutPoint) -> ArchiveResult<Option<Hash32>> {
        archive(self.snap()?.spent_by(outpoint).map(|s| s.map(|x| x.txid)))
    }

    fn address_summary(&self, commitment: &Hash32) -> ArchiveResult<AddressSummary> {
        let snap = self.snap()?;
        archive((|| {
            let s = snap.address_summary(commitment)?;
            Ok(AddressSummary {
                confirmed: s.confirmed,
                immature: s.immature,
                utxo_count: s.utxo_count,
                tx_count: s.tx_count,
                first_seen_height: s.first_seen_height,
                names: self.names_owned(&snap, commitment)?,
            })
        })())
    }

    fn address_utxos(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<UtxoEntry>> {
        archive(
            self.snap()?
                .address_utxos(commitment, offset, limit)
                .map(|p| Page {
                    items: p
                        .items
                        .into_iter()
                        .map(|e| UtxoEntry {
                            outpoint: e.outpoint,
                            utxo: e.utxo,
                        })
                        .collect(),
                    next: p.next,
                }),
        )
    }

    fn address_txs(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<AddressTx>> {
        archive(
            self.snap()?
                .address_txs(commitment, offset, limit)
                .map(|p| Page {
                    items: p
                        .items
                        .into_iter()
                        .map(|e| AddressTx {
                            height: e.height,
                            txid: e.txid,
                            received: e.received,
                            sent: e.sent,
                            reward: e.reward,
                        })
                        .collect(),
                    next: p.next,
                }),
        )
    }

    fn richlist(&self, offset: u64, limit: usize) -> ArchiveResult<Page<RichEntry>> {
        archive(self.snap()?.rich_list(offset, limit).map(|p| {
            Page {
                items: p
                    .items
                    .into_iter()
                    .map(|e| RichEntry {
                        commitment: e.commitment,
                        balance: e.balance,
                    })
                    .collect(),
                next: p.next,
            }
        }))
    }

    fn balances(&self) -> ArchiveResult<Vec<u64>> {
        archive(self.snap()?.balances())
    }

    fn name_history(&self, name: &[u8]) -> ArchiveResult<Vec<NameEvent>> {
        archive(self.snap()?.name_history(name).map(|v| {
            v.into_iter()
                .map(|e| NameEvent {
                    height: e.height,
                    txid: e.txid,
                    op: e.op,
                    owner: e.owner,
                    target: e.target,
                })
                .collect()
        }))
    }

    fn names_by_owner(
        &self,
        owner: Option<&Hash32>,
        offset: u64,
        limit: usize,
    ) -> ArchiveResult<Page<NameEntry>> {
        if !self.mode().is_archive() {
            return Ok(Err(NotArchive));
        }
        let snap = self.snap()?;
        archive(self.live_names(&snap).map(|all| {
            let mine: Vec<NameEntry> = all
                .into_iter()
                .filter(|n| owner.is_none_or(|o| *o == n.owner))
                .collect();
            page_of(mine, offset, limit)
        }))
    }

    fn name_sales(&self, offset: u64, limit: usize) -> ArchiveResult<Page<NameSale>> {
        if !self.mode().is_archive() {
            return Ok(Err(NotArchive));
        }
        let snap = self.snap()?;
        archive(self.sales(&snap).map(|all| page_of(all, offset, limit)))
    }
}
