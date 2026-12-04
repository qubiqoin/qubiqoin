// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! Validation against the tip for the node: templates, shares, mempool
//! transactions, and the block locator.

use crate::chain::Chain;
use crate::error::{ChainError, Result, StoreError};
use crate::types::Tip;
use crate::view::View;
use qubiqoin_core::consensus::{
    self, ParentContext, PendingTx, ShareContext, TxContext, TxEffects, TxOverlay,
};
use qubiqoin_core::{Block, BlockHeader, CoreError, Hash32, Transaction};

fn storage(e: StoreError) -> CoreError {
    CoreError::Storage(e.to_string())
}

/// The tip of one snapshot with what validating on top of it needs.
struct Next {
    view: View,
    tip: Tip,
    /// (timestamp, difficulty) of the last 91 blocks, oldest first.
    history: Vec<(u64, u128)>,
    mmr_root: Hash32,
}

impl Chain {
    /// One snapshot: the tip, its history and a validation view with the
    /// reward state of the next block read in advance for `owners`.
    fn next(&self, owners: impl IntoIterator<Item = Hash32>, strict: bool) -> Result<Next> {
        let snap = self.snapshot()?;
        let tip = snap.tip()?;
        let history = snap.branch_history(&tip.hash)?;
        let mmr_root = snap.mmr_root(tip.mmr_leaves())?;
        let view = snap.view_for(&tip, owners, strict)?;
        Ok(Next {
            view,
            tip,
            history,
            mmr_root,
        })
    }

    /// A read-only snapshot of the state at the tip for validation (see
    /// [`View`] for how read failures are reported).
    pub fn view(&self) -> Result<View> {
        Ok(self.next([], false)?.view)
    }

    /// Median-time-past of the tip: what `after_time` conditions of the next
    /// block's transactions are compared with.
    pub fn mtp(&self) -> Result<u64> {
        let snap = self.snapshot()?;
        let tip = snap.tip()?;
        Ok(consensus::median_time_past(
            &snap.branch_history(&tip.hash)?,
        ))
    }

    /// Builds an unmined block on the current tip paying `miner`, crediting every
    /// includable share in `shares` and carrying `txs`. Transactions are not
    /// signature-checked here (see `consensus::build_template`).
    pub fn template(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> std::result::Result<Block, ChainError> {
        let owners: Vec<Hash32> = std::iter::once(miner)
            .chain(shares.iter().map(|s| s.miner))
            .collect();
        let n = self.next(owners, true)?;
        let ctx = ParentContext {
            parent: &n.tip.header,
            history: &n.history,
            mmr_root: n.mmr_root,
        };
        let block =
            consensus::build_template(&self.params, &n.view, &ctx, miner, shares, txs, timestamp)?;
        if n.view.failed() {
            return Err(StoreError::Read(
                "the template needed reward state that was not read in advance".into(),
            )
            .into());
        }
        Ok(block)
    }

    /// Checks a share for inclusion in the next block (context and proof of
    /// work) and returns its weight. A read failure is
    /// `Err(CoreError::Storage)`, which says nothing about the share.
    pub fn check_share(&self, share: &BlockHeader) -> std::result::Result<u128, CoreError> {
        let n = self.next([], false).map_err(storage)?;
        let sc = ShareContext {
            height: n.tip.height().saturating_add(1),
            prev: n.tip.hash,
            difficulty: consensus::expected_difficulty(&self.params, &n.history),
            block_hash: None,
            history: &n.history,
        };
        let w = consensus::check_share_context(&n.view, &sc, share)?;
        consensus::check_share_pow(&self.pow, share)?;
        Ok(w)
    }

    /// Whether a share can still be credited on top of the current tip (no
    /// proof of work). A read failure is an error, not `false`.
    pub fn share_includable(&self, share: &BlockHeader) -> Result<bool> {
        let n = self.next([], false)?;
        let sc = ShareContext {
            height: n.tip.height().saturating_add(1),
            prev: n.tip.hash,
            difficulty: consensus::expected_difficulty(&self.params, &n.history),
            block_hash: None,
            history: &n.history,
        };
        match consensus::check_share_context(&n.view, &sc, share) {
            Ok(_) => Ok(true),
            Err(CoreError::Storage(e)) => Err(StoreError::Read(e)),
            Err(_) => Ok(false),
        }
    }

    fn tx_context(&self, n: &Next) -> TxContext<'_> {
        TxContext {
            params: &self.params,
            domain: self.domain,
            height: n.tip.height().saturating_add(1),
            mtp: consensus::median_time_past(&n.history),
        }
    }

    /// Every check of a transaction for the next block except its
    /// signatures, against the chain state plus `overlay`. Also returns the
    /// hash of the tip the check was made on. The result's signatures are
    /// NOT verified (see `PendingTx`).
    pub fn check_tx(
        &self,
        overlay: &TxOverlay,
        tx: &Transaction,
    ) -> std::result::Result<(PendingTx, Hash32), CoreError> {
        let n = self.next([], false).map_err(storage)?;
        let pending = consensus::check_tx(&self.tx_context(&n), &n.view, overlay, tx)?;
        Ok((pending, n.tip.hash))
    }

    /// Full validation of a mempool transaction against the tip state,
    /// signatures included.
    pub fn check_mempool_tx(&self, tx: &Transaction) -> std::result::Result<TxEffects, CoreError> {
        let n = self.next([], false).map_err(storage)?;
        consensus::check_tx_full(&self.tx_context(&n), &n.view, &TxOverlay::new(), tx)
    }

    /// Cheap re-check of a pooled transaction after the tip changed (no
    /// signature verification).
    pub fn check_tx_state(&self, tx: &Transaction) -> std::result::Result<(), CoreError> {
        self.check_tx(&TxOverlay::new(), tx).map(|_| ())
    }

    /// Block locator for sync: recent hashes, then exponentially sparser.
    pub fn locator(&self) -> Result<Vec<Hash32>> {
        let snap = self.snapshot()?;
        let tip = snap.tip()?.height();
        let mut v = Vec::new();
        let mut step = 1u64;
        let mut h = Some(tip);
        while let Some(height) = h {
            if let Some(x) = snap.main_hash(height)? {
                v.push(x);
            }
            if v.len() >= 10 {
                step = step.saturating_mul(2);
            }
            h = height.checked_sub(step);
        }
        if v.last() != Some(&self.genesis_hash) {
            v.push(self.genesis_hash);
        }
        Ok(v)
    }

    /// Main-chain hashes after the first locator entry we know (for peers syncing from us).
    pub fn hashes_after(&self, locator: &[Hash32], max: usize) -> Result<Vec<Hash32>> {
        let snap = self.snapshot()?;
        let mut start = 0;
        for h in locator {
            if let Some(rec) = snap.header_record(h)?
                && snap.main_hash(rec.header.height)? == Some(*h)
            {
                start = rec.header.height.saturating_add(1);
                break;
            }
        }
        let tip = snap.tip()?.height();
        let mut v = Vec::new();
        let mut h = start;
        while h <= tip && v.len() < max {
            if let Some(x) = snap.main_hash(h)? {
                v.push(x);
            }
            h += 1;
        }
        Ok(v)
    }
}
