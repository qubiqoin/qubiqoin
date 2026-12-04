//! Scanning the chain with compact block filters.
//!
//! For every block from the wallet's birthday the wallet takes the header
//! and the block's compact filter from the chain source. The filter must
//! hash to the header's `filter_hash`. Only when it matches one of the
//! wallet's commitments (or the name element of one of its names) is the
//! block fetched, and before a single transaction of it is believed the
//! block must be exactly the one the header names: same header, and
//! transactions that hash to `tx_root` and `witness_root`. Reward payouts
//! are not in a block's body; the list is taken from the source and must
//! hash to the header's `payout_digest`.
//!
//! So a source can withhold data, but it cannot make the wallet see a
//! payment that is not in the chain of headers it serves, and the wallet
//! does not tell the source which addresses are its own.
//!
//! The wallet keeps the hashes of the last 288 blocks. When the source's
//! chain no longer contains the newest of them, the wallet walks back to
//! the last block both have, undoes everything above it and scans again.
//! Beyond 288 blocks it starts over from its birthday.

use crate::chain::ChainSource;
use crate::error::{Result, WalletError};
use crate::state::{
    HistoryEntry, HistoryKind, NameMeta, OwnedOutput, Owner, PendingStatus, REORG_WINDOW,
    RecentBlock, Spent,
};
use crate::wallet::Wallet;
use qubiqoin_core::Hash32;
use qubiqoin_core::filter::{Filter, filter_hash, name_element};
use qubiqoin_core::reward::{self, Payout, payout_digest, payout_outpoint};
use qubiqoin_core::tx::{NameOp, OutPoint, TxOut};
use qubiqoin_core::types::{Block, BlockHeader, tx_root, witness_root};

/// What one [`Wallet::sync`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// The first height scanned by this call.
    pub scanned_from: u64,
    /// One past the last height scanned.
    pub scanned_until: u64,
    /// Blocks fetched because their filter matched.
    pub blocks_fetched: usize,
    /// Fetched blocks that held nothing of the wallet's (the filter's
    /// false-positive rate is about one in 784,931 per element).
    pub false_positives: usize,
    /// The height the wallet rewound to after a reorganisation.
    pub rewound_to: Option<u64>,
    pub outputs_found: usize,
    pub outputs_spent: usize,
}

fn rejected<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::ChainData(m.into()))
}

impl Wallet {
    /// Brings the wallet up to the source's best block.
    ///
    /// On an error nothing of the block that caused it has been applied;
    /// calling again continues from the same block.
    pub fn sync(&mut self, source: &dyn ChainSource) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        if !self.state.scan.genesis_checked {
            let Some(genesis) = source.header(0)? else {
                return rejected("the source has no genesis block");
            };
            if genesis.hash() != self.genesis {
                return rejected("the source serves another network or another chain");
            }
            self.state.scan.genesis_checked = true;
        }
        self.follow_reorganisation(source, &mut report)?;
        let tip = source.tip()?;
        if self.state.scan.recent.is_empty() {
            self.load_anchors(source)?;
        }
        report.scanned_from = self.state.scan.next_height;
        while self.state.scan.next_height <= tip.height {
            let height = self.state.scan.next_height;
            self.scan_block(source, height, &mut report)?;
        }
        report.scanned_until = self.state.scan.next_height;
        self.after_sync(source)?;
        Ok(report)
    }

    /// Scans again from `height` (for example after importing a contract
    /// that may already hold coins). Everything the wallet learned from
    /// blocks at or above `height` is forgotten and found again by the
    /// next [`Wallet::sync`].
    pub fn rescan_from(&mut self, height: u64) {
        self.state.birthday = self.state.birthday.min(height);
        match height.checked_sub(1) {
            Some(keep) => self.rewind_to(keep),
            None => self.clear_chain_state(),
        }
        self.state.scan.next_height = height;
    }

    /// Finds the last block the wallet and the source agree on and rewinds
    /// to it.
    fn follow_reorganisation(
        &mut self,
        source: &dyn ChainSource,
        report: &mut SyncReport,
    ) -> Result<()> {
        let mut common = None;
        let mut diverged = false;
        for r in self.state.scan.recent.iter().rev() {
            match source.header(r.height)? {
                Some(h) if h.hash() == r.hash => {
                    common = Some(r.height);
                    break;
                }
                _ => diverged = true,
            }
        }
        if !diverged {
            return Ok(());
        }
        match common {
            Some(height) => {
                self.rewind_to(height);
                report.rewound_to = Some(height);
            }
            None => {
                // Nothing of the window is left on the source's chain.
                self.clear_chain_state();
                report.rewound_to = Some(self.state.birthday.saturating_sub(1));
            }
        }
        Ok(())
    }

    /// Undoes everything learned from blocks above `keep`.
    pub(crate) fn rewind_to(&mut self, keep: u64) {
        self.state.outputs.retain(|_, o| o.height <= keep);
        for o in self.state.outputs.values_mut() {
            if o.spent.is_some_and(|s| s.height > keep) {
                o.spent = None;
            }
        }
        self.state.history.retain(|e| e.height <= keep);
        for p in self.state.pending.iter_mut() {
            match p.status {
                PendingStatus::Confirmed { height } | PendingStatus::Conflicted { height }
                    if height > keep =>
                {
                    p.status = PendingStatus::Broadcast;
                }
                _ => {}
            }
        }
        self.state.scan.recent.retain(|r| r.height <= keep);
        self.state.scan.next_height = keep.saturating_add(1);
    }

    /// Forgets everything learned from the chain; the next sync starts at
    /// the birthday.
    fn clear_chain_state(&mut self) {
        self.state.outputs.clear();
        self.state.history.clear();
        for p in self.state.pending.iter_mut() {
            if matches!(
                p.status,
                PendingStatus::Confirmed { .. } | PendingStatus::Conflicted { .. }
            ) {
                p.status = PendingStatus::Broadcast;
            }
        }
        self.state.scan.recent.clear();
        self.state.scan.next_height = self.state.birthday;
    }

    /// The headers just below the first block to scan: the scan needs the
    /// hash of the block before it and the timestamps for the median time
    /// past.
    fn load_anchors(&mut self, source: &dyn ChainSource) -> Result<()> {
        let start = self.state.scan.next_height;
        if start == 0 {
            return Ok(());
        }
        let from = start.saturating_sub(11);
        let headers = source.headers(from, (start - from) as u32)?;
        if headers.len() as u64 != start - from {
            return rejected("the source's chain is shorter than the wallet's birthday");
        }
        let mut prev: Option<Hash32> = None;
        for (i, h) in headers.iter().enumerate() {
            let height = from + i as u64;
            if h.height != height
                || prev.is_some_and(|p| p != h.prev)
                || (height == 0 && h.hash() != self.genesis)
            {
                return rejected("the source's headers do not form a chain");
            }
            prev = Some(h.hash());
            self.state.scan.recent.push(RecentBlock {
                height,
                hash: h.hash(),
                time: h.timestamp,
            });
        }
        Ok(())
    }

    /// Everything the wallet looks for in a filter.
    fn watch_elements(&self) -> Vec<Hash32> {
        let mut elements: Vec<Hash32> = self.owners.keys().copied().collect();
        for o in self.state.outputs.values() {
            if o.spent.is_none()
                && let TxOut::Name { name, .. } = &o.output
            {
                elements.push(name_element(name));
            }
        }
        elements
    }

    fn scan_block(
        &mut self,
        source: &dyn ChainSource,
        height: u64,
        report: &mut SyncReport,
    ) -> Result<()> {
        let Some(header) = source.header(height)? else {
            return rejected(format!("the source has no header at height {height}"));
        };
        if header.height != height {
            return rejected(format!(
                "the header at height {height} states another height"
            ));
        }
        match self.state.scan.recent.last() {
            Some(last) => {
                if last.height.checked_add(1) != Some(height) || header.prev != last.hash {
                    return rejected(format!(
                        "the header at height {height} does not extend the chain the wallet has seen"
                    ));
                }
            }
            None => {
                if height != 0 || header.hash() != self.genesis {
                    return rejected("the first header is not the genesis block");
                }
            }
        }
        let Some(filter_bytes) = source.filter(height)? else {
            return rejected(format!("the source has no filter for height {height}"));
        };
        if filter_hash(&filter_bytes) != header.filter_hash {
            return rejected(format!(
                "the filter of block {height} does not match its header"
            ));
        }
        let Ok(filter) = Filter::decode(&filter_bytes) else {
            return rejected(format!("the filter of block {height} is malformed"));
        };
        let mut fetched: Option<(Block, Vec<Payout>)> = None;
        let mut touched = false;
        loop {
            if !filter.matches_any(&header.prev, height, &self.watch_elements()) {
                break;
            }
            if fetched.is_none() {
                fetched = Some(self.fetch_block(source, height, &header)?);
                report.blocks_fetched += 1;
            }
            let Some((block, payouts)) = &fetched else {
                break;
            };
            let (found, spent) = self.apply_block(&header, block, payouts);
            report.outputs_found += found;
            report.outputs_spent += spent;
            touched |= found + spent > 0;
            // A payment to a key near the end of the look-ahead extends it;
            // the new keys may be paid in this very block.
            if !self.ensure_keys()? {
                break;
            }
        }
        if fetched.is_some() && !touched {
            report.false_positives += 1;
        }
        self.state.scan.recent.push(RecentBlock {
            height,
            hash: header.hash(),
            time: header.timestamp,
        });
        let excess = self.state.scan.recent.len().saturating_sub(REORG_WINDOW);
        self.state.scan.recent.drain(..excess);
        self.state.scan.next_height = height + 1;
        Ok(())
    }

    /// Fetches the block and its payouts and checks them against `header`.
    fn fetch_block(
        &self,
        source: &dyn ChainSource,
        height: u64,
        header: &BlockHeader,
    ) -> Result<(Block, Vec<Payout>)> {
        let Some(block) = source.block(height)? else {
            return rejected(format!("the source has no block at height {height}"));
        };
        if block.header != *header {
            return rejected(format!(
                "the block served for height {height} is not the block its header names"
            ));
        }
        if tx_root(&block.txs) != header.tx_root
            || witness_root(&block.txs) != header.witness_root
            || reward::share_root(&block.shares) != header.share_root
        {
            return rejected(format!(
                "the body of block {height} does not match its header"
            ));
        }
        let payouts = if header.payout_digest == payout_digest(&[]) {
            Vec::new()
        } else {
            match source.payouts(height)? {
                Some(p) => p,
                None => return rejected(format!("the source has no payouts for height {height}")),
            }
        };
        if payout_digest(&payouts) != header.payout_digest {
            return rejected(format!(
                "the payouts of block {height} do not match its header"
            ));
        }
        Ok((block, payouts))
    }

    fn insert_output(&mut self, o: OwnedOutput) -> bool {
        if self.state.outputs.contains_key(&o.outpoint) {
            return false;
        }
        if let Owner::Key(path) = o.owner {
            self.mark_used(&path);
        }
        self.state.outputs.insert(o.outpoint, o);
        true
    }

    fn put_history(&mut self, entry: HistoryEntry) {
        self.state
            .history
            .retain(|e| !(e.txid == entry.txid && e.height == entry.height));
        self.state.history.push(entry);
    }

    /// Applies a verified block. Returns how many outputs of the wallet it
    /// created and how many it spent. Applying the same block twice changes
    /// nothing the second time.
    fn apply_block(
        &mut self,
        header: &BlockHeader,
        block: &Block,
        payouts: &[Payout],
    ) -> (usize, usize) {
        let height = header.height;
        let (mut found, mut spent) = (0usize, 0usize);

        // Reward payouts (consensus section 10.1).
        let mut mined = 0u64;
        let mut payout_id = None;
        for (j, p) in payouts.iter().enumerate() {
            let Some(owner) = self.owners.get(&p.owner).copied() else {
                continue;
            };
            let Ok(index) = u32::try_from(j) else {
                continue;
            };
            let outpoint = payout_outpoint(&header.prev, height, index);
            payout_id = Some(outpoint.txid);
            mined = mined.saturating_add(p.value);
            if self.insert_output(OwnedOutput {
                outpoint,
                output: TxOut::Pay {
                    value: p.value,
                    commitment: p.owner,
                },
                height,
                reward: true,
                owner,
                spent: None,
                name: None,
            }) {
                found += 1;
            }
        }
        if let Some(txid) = payout_id {
            self.put_history(HistoryEntry {
                txid,
                height,
                time: header.timestamp,
                kind: HistoryKind::Mined,
                received: mined,
                spent: 0,
                fee: None,
                recipients: Vec::new(),
            });
        }

        for tx in &block.txs {
            let ours = tx.inputs.iter().any(|i| self.state.outputs.contains_key(i))
                || tx
                    .outputs
                    .iter()
                    .any(|o| o.commitment().is_some_and(|c| self.owners.contains_key(c)));
            if !ours {
                continue;
            }
            let txid = tx.txid();
            let mut spent_value = 0u64;
            let mut all_inputs_ours = true;
            let mut contract = false;
            let mut name_tx = false;
            // The record of a name this transaction spends, if it was ours.
            let mut spent_name: Option<(Vec<u8>, Option<NameMeta>)> = None;
            for input in &tx.inputs {
                let Some(o) = self.state.outputs.get_mut(input) else {
                    all_inputs_ours = false;
                    continue;
                };
                if o.spent.is_none() {
                    o.spent = Some(Spent { height, txid });
                    spent += 1;
                }
                spent_value = spent_value.saturating_add(o.output.value());
                contract |= matches!(o.owner, Owner::Contract { .. });
                match &o.output {
                    TxOut::Name { name, .. } => {
                        name_tx = true;
                        spent_name = Some((name.clone(), o.name));
                    }
                    TxOut::NameCommit { .. } => name_tx = true,
                    _ => {}
                }
            }
            let mut received = 0u64;
            let mut recipients = Vec::new();
            for (i, out) in tx.outputs.iter().enumerate() {
                let Some(commitment) = out.commitment() else {
                    continue;
                };
                let Some(owner) = self.owners.get(commitment).copied() else {
                    if spent_value > 0 {
                        recipients.push(self.address_of(commitment));
                    }
                    continue;
                };
                let Ok(index) = u32::try_from(i) else {
                    continue;
                };
                let name = match out {
                    TxOut::Name { name, op, .. } => {
                        name_tx = true;
                        let before = spent_name
                            .as_ref()
                            .filter(|(n, _)| n == name)
                            .and_then(|(_, m)| *m);
                        match op {
                            NameOp::Register { .. } => Some(NameMeta {
                                registered: height,
                                expiry: height.saturating_add(self.params.qid_period),
                                from_scan: true,
                            }),
                            NameOp::Update => before,
                            NameOp::Renew => before.map(|m| NameMeta {
                                expiry: m.expiry.max(height).saturating_add(self.params.qid_period),
                                ..m
                            }),
                        }
                    }
                    TxOut::NameCommit { .. } => {
                        name_tx = true;
                        None
                    }
                    _ => None,
                };
                contract |= matches!(owner, Owner::Contract { .. });
                received = received.saturating_add(out.value());
                if self.insert_output(OwnedOutput {
                    outpoint: OutPoint { txid, index },
                    output: out.clone(),
                    height,
                    reward: false,
                    owner,
                    spent: None,
                    name,
                }) {
                    found += 1;
                }
            }
            let kind = if name_tx {
                HistoryKind::Name
            } else if contract {
                HistoryKind::Contract
            } else if spent_value == 0 {
                HistoryKind::Received
            } else if recipients.is_empty() {
                HistoryKind::Internal
            } else {
                HistoryKind::Sent
            };
            let fee = if all_inputs_ours {
                tx.output_value().and_then(|v| spent_value.checked_sub(v))
            } else {
                None
            };
            self.put_history(HistoryEntry {
                txid,
                height,
                time: header.timestamp,
                kind,
                received,
                spent: spent_value,
                fee,
                recipients,
            });

            // The wallet's own unconfirmed transactions.
            for p in self.state.pending.iter_mut() {
                if p.txid == txid {
                    p.status = PendingStatus::Confirmed { height };
                } else if p.status == PendingStatus::Broadcast
                    && p.tx.inputs.iter().any(|i| tx.inputs.contains(i))
                {
                    p.status = PendingStatus::Conflicted { height };
                }
            }
        }
        (found, spent)
    }

    /// Housekeeping at the end of a sync.
    fn after_sync(&mut self, source: &dyn ChainSource) -> Result<()> {
        // Records of names that came from someone else: the registration
        // and expiry heights are not in the transaction that handed the
        // name over, so they are asked from the source.
        let unknown: Vec<(OutPoint, Vec<u8>)> = self
            .state
            .outputs
            .values()
            .filter(|o| o.spent.is_none() && o.name.is_none() && matches!(o.owner, Owner::Key(_)))
            .filter_map(|o| match &o.output {
                TxOut::Name { name, .. } => Some((o.outpoint, name.clone())),
                _ => None,
            })
            .collect();
        for (outpoint, name) in unknown {
            if let Some(info) = source.name_record(&name)?
                && info.record.outpoint == outpoint
                && let Some(o) = self.state.outputs.get_mut(&outpoint)
            {
                o.name = Some(NameMeta {
                    registered: info.record.registered,
                    expiry: info.record.expiry,
                    from_scan: false,
                });
            }
        }
        // A stored PSQT one of whose inputs was spent in a block is of no
        // use any more.
        let stale: Vec<Hash32> = self
            .state
            .psqt_sessions
            .iter()
            .filter_map(|s| crate::psqt::Psqt::from_base64(&s.psqt).ok())
            .filter(|p| {
                p.tx.inputs
                    .iter()
                    .any(|i| self.state.outputs.get(i).is_some_and(|o| o.spent.is_some()))
            })
            .map(|p| p.txid())
            .collect();
        for txid in stale {
            self.drop_psqt(&txid);
        }
        // Forget what can no longer be reorganised away.
        let Some(tip) = self.height() else {
            return Ok(());
        };
        let deep = |height: u64| height.saturating_add(REORG_WINDOW as u64) < tip;
        self.state
            .outputs
            .retain(|_, o| !o.spent.is_some_and(|s| deep(s.height)));
        let live: Vec<Hash32> = self
            .state
            .pending
            .iter()
            .filter(|p| p.status == PendingStatus::Broadcast)
            .map(|p| p.txid)
            .collect();
        self.state.pending.retain(|p| match p.status {
            PendingStatus::Broadcast => true,
            PendingStatus::Confirmed { height } | PendingStatus::Conflicted { height } => {
                !deep(height)
            }
            PendingStatus::Replaced { by } => live.contains(&by),
        });
        Ok(())
    }
}
