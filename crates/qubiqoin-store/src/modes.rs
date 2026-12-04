//! Node modes: what changing the mode of an existing database does.
//!
//! | recorded | requested | effect |
//! |---|---|---|
//! | Full | Archive | the indexes are built by replaying the stored blocks |
//! | Archive | Full | the indexes are dropped |
//! | Full, Archive | Pruned | indexes dropped, block data below the window removed |
//! | Pruned | Pruned | the window is adjusted (it never grows back) |
//! | Pruned | Full, Archive | refused: the block bodies are gone |

use crate::chain::{Chain, Cx};
use crate::error::{Result, StoreError};
use crate::index::{self, Idx};
use crate::records::{UndoRecord, decode_payouts};
use crate::snapshot::load_block;
use crate::tables::*;
use crate::types::*;
use crate::view::get_main;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::reward::{Payout, payout_outpoint};
use qubiqoin_core::{Block, Hash32, OutPoint, TxOut};
use std::collections::HashMap;

/// Blocks indexed per transaction while the archive indexes are built.
const INDEX_BATCH: u64 = 256;
/// Heights pruned per transaction when a database is converted to pruned.
const PRUNE_BATCH: u64 = 1024;

/// The outputs a block added to the unspent set (`created`, from its undo
/// record), rebuilt from its body and payouts.
pub(crate) fn created_utxos(
    block: &Block,
    txids: &[Hash32],
    created: &[OutPoint],
    payouts: &[Payout],
) -> Result<Vec<(OutPoint, Utxo)>> {
    let height = block.header.height;
    let mut all: HashMap<OutPoint, Utxo> = HashMap::new();
    for (tx, txid) in block.txs.iter().zip(txids) {
        for (j, out) in tx.outputs.iter().enumerate() {
            if out.is_spendable() {
                all.insert(
                    OutPoint {
                        txid: *txid,
                        index: j as u32,
                    },
                    Utxo {
                        output: out.clone(),
                        height,
                        reward: false,
                    },
                );
            }
        }
    }
    for (j, p) in payouts.iter().enumerate() {
        all.insert(
            payout_outpoint(&block.header.prev, height, j as u32),
            Utxo {
                output: TxOut::Pay {
                    value: p.value,
                    commitment: p.owner,
                },
                height,
                reward: true,
            },
        );
    }
    created
        .iter()
        .map(|o| {
            all.get(o).cloned().map(|u| (*o, u)).ok_or_else(|| {
                StoreError::Inconsistent(format!(
                    "block {height}: its undo record names a created output its body does not have"
                ))
            })
        })
        .collect()
}

impl Chain {
    fn progress(&self, phase: &'static str, done: u64, total: u64) {
        if let Some(f) = &self.options.progress {
            f(Progress { phase, done, total });
        }
    }

    /// Brings the database from the recorded mode to the requested one.
    pub(crate) fn switch_mode(&mut self) -> Result<()> {
        let recorded = self.mode;
        let requested = self.options.mode.unwrap_or(recorded);
        // An index build that was interrupted left partial indexes behind.
        let partial = self.snapshot()?.index_build_marker()?;
        match (recorded, requested) {
            (NodeMode::Pruned { .. }, NodeMode::Full | NodeMode::Archive) => {
                return Err(StoreError::ModeChange(format!(
                    "this database was pruned and cannot run as {requested}: the block bodies below its window are gone. Open it as pruned, or synchronize a new {requested} database"
                )));
            }
            (NodeMode::Full, NodeMode::Full) => {
                if partial.is_some() {
                    self.drop_indexes(NodeMode::Full)?;
                }
            }
            (NodeMode::Archive, NodeMode::Archive) => self.ensure_index_tables()?,
            (NodeMode::Full, NodeMode::Archive) => self.build_indexes(partial)?,
            (NodeMode::Archive, NodeMode::Full) => self.drop_indexes(NodeMode::Full)?,
            (NodeMode::Full | NodeMode::Archive, NodeMode::Pruned { .. }) => {
                if recorded.is_archive() || partial.is_some() {
                    self.drop_indexes(NodeMode::Full)?;
                }
                self.prune_to_window(requested)?;
            }
            (NodeMode::Pruned { .. }, NodeMode::Pruned { .. }) => {
                self.prune_to_window(requested)?;
            }
        }
        if recorded != requested {
            self.report.mode_changed = Some((recorded, requested));
            tracing::info!(%recorded, %requested, "node mode changed");
        }
        Ok(())
    }

    /// Creates the index tables of a new archive database, so that read
    /// snapshots can open them. An archive database with blocks but without
    /// its index tables is not one this software wrote.
    fn ensure_index_tables(&self) -> Result<()> {
        let exists = {
            let r = self.db.begin_read()?;
            match r.open_table(IDX_BAL) {
                Ok(_) => true,
                Err(redb::TableError::TableDoesNotExist(_)) => false,
                Err(e) => return Err(e.into()),
            }
        };
        if !exists && self.tip().height() > 0 {
            return Err(StoreError::ResyncRequired(
                "the database is recorded as archive but has no indexes".into(),
            ));
        }
        let w = self.begin_write()?;
        Idx::open(&w)?;
        w.commit()?;
        Ok(())
    }

    /// Archive -> Full: removes the index tables. The archive sections of
    /// the undo records stay; they are ignored without indexes and rewritten
    /// by a later build.
    fn drop_indexes(&mut self, mode: NodeMode) -> Result<()> {
        let w = self.begin_write()?;
        for def in INDEX_TABLES {
            w.delete_table(def)?;
        }
        {
            let mut meta = w.open_table(META)?;
            meta.remove(META_INDEX_BUILD)?;
            meta.insert(META_MODE, crate::records::encode_mode(mode).as_slice())?;
        }
        w.commit()?;
        self.mode = mode;
        Ok(())
    }

    /// Full -> Archive: builds the indexes by replaying every stored block
    /// with its undo record, in batches. The mode becomes archive only when
    /// the last batch is committed; an interrupted build is resumed by the
    /// next open as archive and discarded by the next open as full.
    fn build_indexes(&mut self, partial: Option<u64>) -> Result<()> {
        let tip = self.tip().height();
        let mut next = match partial {
            Some(done) => done.saturating_add(1),
            None => {
                let w = self.begin_write()?;
                for def in INDEX_TABLES {
                    w.delete_table(def)?;
                }
                Idx::open(&w)?;
                w.open_table(META)?
                    .insert(META_INDEX_BUILD, 0u64.to_le_bytes().as_slice())?;
                w.commit()?;
                1
            }
        };
        self.progress("build-indexes", next - 1, tip);
        while next <= tip {
            let end = next.saturating_add(INDEX_BATCH - 1).min(tip);
            self.write_with(true, |cx| -> Result<()> {
                for height in next..=end {
                    self.cx_index_block(cx, height)?;
                }
                cx.t.meta
                    .insert(META_INDEX_BUILD, end.to_le_bytes().as_slice())?;
                Ok(())
            })?;
            self.report.indexed_blocks += end - next + 1;
            self.progress("build-indexes", end, tip);
            next = end + 1;
        }
        self.write_with(true, |cx| -> Result<()> {
            cx.t.meta.remove(META_INDEX_BUILD)?;
            self.record_mode(cx, NodeMode::Archive)
        })?;
        self.mode = NodeMode::Archive;
        Ok(())
    }

    /// Adds the main-chain block at `height` to the indexes from its stored
    /// body, undo record and payouts, and gives its undo record the archive
    /// section a later disconnect needs.
    fn cx_index_block(&self, cx: &mut Cx<'_>, height: u64) -> Result<()> {
        let missing =
            |what, hash| StoreError::corrupt_at(what, Some(height), hash, "missing (index build)");
        let hash =
            get_main(&cx.t.main, height)?.ok_or_else(|| missing("main-chain index", None))?;
        let (block, _) =
            load_block(&cx.t.blocks, &hash)?.ok_or_else(|| missing("block body", Some(hash)))?;
        let raw =
            cx.t.undo
                .get_vec(&hash)?
                .ok_or_else(|| missing("undo record", Some(hash)))?;
        let mut undo = UndoRecord::decode(&raw)?;
        if undo.txids.len() != block.txs.len() {
            return Err(StoreError::corrupt_at(
                "undo record",
                Some(height),
                Some(hash),
                "does not match the block body",
            ));
        }
        let payouts = match cx.t.payouts.get_at(height)? {
            Some(v) => decode_payouts(&v)?,
            None => Vec::new(),
        };
        let created = created_utxos(&block, &undo.txids, &undo.created, &payouts)?;
        let rows = index::block_rows(&block, &undo.txids, &undo.spent, &payouts)?;
        let Some(idx) = cx.t.idx.as_mut() else {
            return Err(StoreError::Inconsistent(
                "index build without index tables".into(),
            ));
        };
        index::apply_block(idx, height, &rows, &undo.spent, &created)?;
        undo.archive = Some(rows.undo());
        cx.t.undo
            .insert(hash.as_slice(), undo.encode().as_slice())?;
        Ok(())
    }

    /// Records the pruned mode and removes block data below its window.
    fn prune_to_window(&mut self, mode: NodeMode) -> Result<()> {
        let before = self.state.read().bodies_from;
        self.mode = mode;
        self.write(|cx| self.record_mode(cx, mode))?;
        let tip = self.tip().height();
        loop {
            let done = self.write(|cx| self.cx_prune(cx, PRUNE_BATCH))?;
            let at = self.state.read().bodies_from;
            self.progress("prune", at, tip);
            if done {
                break;
            }
        }
        self.report.pruned_blocks = self.state.read().bodies_from.saturating_sub(before.max(1));
        Ok(())
    }
}
