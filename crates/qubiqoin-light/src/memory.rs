//! An in-memory [`Source`] over the test chain of `qubiqoin-core`
//! (`testutil`), for the tests of this and of other crates.
//!
//! [`MemoryNode`] plays an honest full node: it validates every block with
//! the consensus code before it serves it, keeps the blocks, their filters
//! and their payouts, and answers every request of [`Source`] from them.
//! [`MemorySource`] is a view of such a node as its chain was at some
//! height, so one mined chain can stand in for a node at many points in
//! time. [`MemorySource::from_headers`] serves an arbitrary list of headers,
//! valid or not, with an MMR built over exactly those headers: what a
//! dishonest server can produce without doing any work.
//!
//! Compiled only with the cargo feature `testutil`. Nothing here belongs in
//! a wallet or node build. No upstream counterpart.

use crate::error::{LightError, Result};
use crate::flyclient::{FlyProof, FlySample};
use crate::source::{NameClaim, Source, TipClaim};
use crate::verify::{TxProof, prove_tx};
use qubiqoin_core::consensus::BlockEffects;
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::mmr::{self, MemMmr, MmrNode, MmrProof};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::params::{ChainParams, Network};
use qubiqoin_core::reward::Payout;
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::tx::Transaction;
use qubiqoin_core::types::{Block, BlockHeader, genesis_block};
use qubiqoin_core::{CoreError, Hash32};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Everything a node serves, by height.
#[derive(Clone, Default)]
struct Data {
    grace: u64,
    headers: Vec<BlockHeader>,
    mmr: MemMmr,
    blocks: Vec<Option<Block>>,
    filters: Vec<Option<Vec<u8>>>,
    payouts: Vec<Option<Vec<Payout>>>,
    /// txid -> (height, index in the block).
    txs: HashMap<Hash32, (u64, usize)>,
    /// Per name: (height of the change, the record after it), ascending.
    names: BTreeMap<Vec<u8>, Vec<(u64, NameRecord)>>,
}

impl Data {
    fn push_header(&mut self, h: &BlockHeader) {
        self.mmr.push(MmrNode::leaf(&h.hash(), h.difficulty));
        self.headers.push(h.clone());
    }
}

impl Data {
    /// Forgets the last block (the inverse of what `MemoryNode::push` adds).
    fn pop(&mut self) {
        let Some(header) = self.headers.pop() else {
            return;
        };
        self.mmr.pop();
        self.blocks.pop();
        self.filters.pop();
        self.payouts.pop();
        self.txs.retain(|_, (h, _)| *h < header.height);
        for changes in self.names.values_mut() {
            changes.retain(|(h, _)| *h < header.height);
        }
        self.names.retain(|_, changes| !changes.is_empty());
    }
}

/// An honest full node in memory.
#[derive(Clone)]
pub struct MemoryNode {
    /// The validated chain state (wallets, mining and transaction building
    /// of `qubiqoin_core::testutil` work on it).
    pub chain: MemChain,
    data: Data,
}

impl MemoryNode {
    /// A node holding only the genesis block of `network`.
    pub fn new(network: Network) -> Self {
        Self::with_params(network.params())
    }

    pub fn with_params(params: ChainParams) -> Self {
        let genesis = genesis_block(&params);
        let mut data = Data {
            grace: params.qid_grace,
            ..Data::default()
        };
        data.push_header(&genesis.header);
        data.filters
            .push(Some(qubiqoin_core::filter::build_filter(&[0; 32], 0, &[])));
        data.payouts.push(Some(Vec::new()));
        data.blocks.push(Some(genesis));
        Self {
            chain: MemChain::with_params(params),
            data,
        }
    }

    pub fn height(&self) -> u64 {
        self.chain.height()
    }

    /// Validates `block` in full on top of the tip (clock at the block's
    /// timestamp), applies it and keeps what a node serves about it.
    pub fn push(&mut self, block: Block) -> core::result::Result<BlockEffects, CoreError> {
        let fx = self.chain.accept(&block)?;
        let height = block.header.height;
        self.data.push_header(&block.header);
        self.data.filters.push(Some(fx.filter.clone()));
        self.data.payouts.push(Some(fx.reward.payouts.clone()));
        for (i, tx) in block.txs.iter().enumerate() {
            self.data.txs.insert(tx.txid(), (height, i));
        }
        for ch in &fx.name_changes {
            self.data
                .names
                .entry(ch.name.clone())
                .or_default()
                .push((height, ch.new));
        }
        self.data.blocks.push(Some(block));
        Ok(fx)
    }

    /// Mines a block for `miner` holding exactly `txs` and applies it.
    ///
    /// # Panics
    ///
    /// Panics if a transaction is not includable or the block is rejected.
    pub fn mine(&mut self, miner: Hash32, txs: Vec<Transaction>) -> Block {
        let n = txs.len();
        let block = self.chain.mine_block(miner, vec![], txs);
        assert_eq!(block.txs.len(), n, "a transaction was not includable");
        self.push(block.clone()).expect("valid block");
        block
    }

    /// Mines a block for `miner` that also credits `shares` freshly mined
    /// shares of the same miner (so that rewards are paid out quickly).
    pub fn mine_with_shares(&mut self, miner: Hash32, shares: u64) -> Block {
        let found: Vec<BlockHeader> = (0..shares)
            .map(|i| self.chain.share(miner, i + 1))
            .collect();
        let block = self.chain.mine_block(miner, found, vec![]);
        self.push(block.clone()).expect("valid block");
        block
    }

    /// Mines `n` empty blocks for `miner`.
    pub fn mine_empty(&mut self, miner: Hash32, n: u64) {
        for _ in 0..n {
            self.mine(miner, vec![]);
        }
    }

    /// A copy of this node with every block above `height` undone: the
    /// starting point of another branch of the same chain.
    pub fn fork_at(&self, height: u64) -> Self {
        assert!(height <= self.height(), "the node has no block {height}");
        let mut fork = self.clone();
        while fork.chain.height() > height {
            fork.chain.undo().expect("a block above the fork point");
            fork.data.pop();
        }
        fork
    }

    /// The block at `height`.
    pub fn block(&self, height: u64) -> Option<&Block> {
        self.data.blocks.get(height as usize)?.as_ref()
    }

    /// A source that serves this node's chain as it is now.
    pub fn source(&self, label: &str) -> MemorySource {
        self.source_at(label, self.height())
    }

    /// A source that serves this node's chain as it was when its tip was at
    /// `height`.
    pub fn source_at(&self, label: &str, height: u64) -> MemorySource {
        assert!(height <= self.height(), "the node has no block {height}");
        MemorySource {
            label: label.to_string(),
            data: Arc::new(self.data.clone()),
            tip: height,
        }
    }
}

/// A [`Source`] over a snapshot of a [`MemoryNode`], or over a bare list of
/// headers.
#[derive(Clone)]
pub struct MemorySource {
    label: String,
    data: Arc<Data>,
    tip: u64,
}

impl MemorySource {
    /// A source that serves exactly `headers` (height 0 first) as its chain,
    /// whatever they are, with MMR proofs over exactly those headers. It
    /// serves no blocks, filters or payouts.
    pub fn from_headers(label: &str, headers: &[BlockHeader]) -> Self {
        assert!(!headers.is_empty(), "a chain has at least a genesis block");
        let mut data = Data::default();
        for h in headers {
            data.push_header(h);
        }
        Self {
            label: label.to_string(),
            tip: headers.len() as u64 - 1,
            data: Arc::new(data),
        }
    }

    /// The MMR root over the given headers: what the next header after them
    /// must carry as `mmr_root`. For tests that build header chains by hand.
    pub fn mmr_root_over(headers: &[BlockHeader]) -> Hash32 {
        let mut m = MemMmr::default();
        for h in headers {
            m.push(MmrNode::leaf(&h.hash(), h.difficulty));
        }
        m.root()
    }

    /// Height of the tip this source serves.
    pub fn tip_height(&self) -> u64 {
        self.tip
    }

    fn missing(what: &str, height: u64) -> LightError {
        LightError::Unavailable(format!("no {what} at height {height}"))
    }

    fn header_at(&self, height: u64) -> Option<&BlockHeader> {
        if height > self.tip {
            return None;
        }
        self.data.headers.get(usize::try_from(height).ok()?)
    }

    /// The sampled proof an honest node builds for `heights`.
    pub fn build_flyclient(&self, heights: &[u64]) -> Result<FlyProof> {
        let tip = self
            .header_at(self.tip)
            .ok_or_else(|| Self::missing("header", self.tip))?
            .clone();
        let need = (WINDOW as u64 + 1).min(self.tip);
        let recent = (self.tip - need..self.tip)
            .filter_map(|h| self.header_at(h).cloned())
            .collect();
        let mut samples = Vec::new();
        for &h in heights {
            if h >= self.tip {
                continue;
            }
            samples.push(FlySample {
                header: self
                    .header_at(h)
                    .ok_or_else(|| Self::missing("header", h))?
                    .clone(),
                proof: self.mmr_proof(h, self.tip)?,
            });
        }
        Ok(FlyProof {
            tip,
            recent,
            samples,
        })
    }
}

impl Source for MemorySource {
    fn label(&self) -> String {
        self.label.clone()
    }

    fn tip(&self) -> Result<TipClaim> {
        let h = self
            .header_at(self.tip)
            .ok_or_else(|| Self::missing("header", self.tip))?;
        Ok(TipClaim {
            height: self.tip,
            hash: h.hash(),
        })
    }

    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>> {
        Ok((from..from.saturating_add(count as u64))
            .map_while(|h| self.header_at(h).cloned())
            .collect())
    }

    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof> {
        self.build_flyclient(heights)
    }

    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof> {
        if tip > self.tip {
            return Err(Self::missing("header", tip));
        }
        // The header at height `tip` commits to the MMR of blocks 0..tip.
        mmr::prove(&self.data.mmr, tip, height).ok_or_else(|| Self::missing("MMR leaf", height))
    }

    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for h in from..from.saturating_add(count as u64) {
            if h > self.tip {
                break;
            }
            match self.data.filters.get(h as usize) {
                Some(Some(f)) => out.push(f.clone()),
                _ => return Err(Self::missing("filter", h)),
            }
        }
        Ok(out)
    }

    fn block(&self, height: u64) -> Result<Vec<u8>> {
        if height > self.tip {
            return Err(Self::missing("block", height));
        }
        match self.data.blocks.get(height as usize) {
            Some(Some(b)) => Ok(b.to_bytes()),
            _ => Err(Self::missing("block", height)),
        }
    }

    fn tx_proof(&self, txid: &Hash32) -> Result<TxProof> {
        let unknown = || LightError::unavailable("unknown transaction");
        let &(height, index) = self.data.txs.get(txid).ok_or_else(unknown)?;
        if height > self.tip {
            return Err(unknown());
        }
        let block = self
            .data
            .blocks
            .get(height as usize)
            .and_then(Option::as_ref)
            .ok_or_else(unknown)?;
        prove_tx(block, index).ok_or_else(unknown)
    }

    fn payouts(&self, height: u64) -> Result<Vec<Payout>> {
        if height > self.tip {
            return Err(Self::missing("block", height));
        }
        match self.data.payouts.get(height as usize) {
            Some(Some(p)) => Ok(p.clone()),
            _ => Err(Self::missing("block", height)),
        }
    }

    fn name(&self, name: &[u8]) -> Result<Option<NameClaim>> {
        // The record as of this source's tip, if it is still live.
        let Some(&(height, record)) = self
            .data
            .names
            .get(name)
            .and_then(|v| v.iter().rev().find(|(h, _)| *h <= self.tip))
        else {
            return Ok(None);
        };
        if !record.is_live(self.tip, self.data.grace) {
            return Ok(None);
        }
        Ok(Some(NameClaim {
            outpoint: record.outpoint,
            height,
            registered: record.registered,
            expiry: record.expiry,
        }))
    }
}
