//! Shared parts of the wallet tests: a node made of core's in-memory chain
//! that serves as the `ChainSource`, TEST phrases, and a base chain on
//! which three wallets have mined coins.
//!
//! Every phrase here comes from a fixed, public seed and is marked TEST.
//! Nothing in these tests prints a phrase, a seed or a key.
//!
//! One PQ-DUAL-v1 authorization takes about two seconds to make, so every
//! test file builds its story once (signing in parallel where it can) and
//! its tests assert on the results.

#![allow(dead_code)]

use qubiqoin_core::consensus::{TxOverlay, Utxo, check_tx, check_tx_full};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::shake;
use qubiqoin_wallet_core::chain::{
    ChainSource, ChainTip, FeeEstimate, NameEvent, NameInfo, SourceError, SourceResult,
};
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::send::Plan;
use qubiqoin_wallet_core::wallet::{SignOptions, VerifiedTx, Wallet, WalletOptions};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

pub const COIN: u64 = 100_000_000;
/// Fee rate of the tests: 1000 qubit per 1000 bytes.
pub const RATE: u64 = 1_000;
pub const NET: Network = Network::Devnet;

/// TEST phrase number `i`: its entropy is derived from a fixed public seed.
/// Never use such a phrase outside tests.
pub fn test_phrase(i: u8) -> RecoveryPhrase {
    let mut e = [0u8; 48];
    shake(
        "Qubiqoin/test/wallet-core/phrase-entropy/TEST",
        &[i],
        &mut e,
    );
    RecoveryPhrase::from_entropy(&e)
}

pub fn options(gap_limit: u32) -> WalletOptions {
    WalletOptions {
        account: 0,
        birthday: 0,
        gap_limit,
    }
}

/// A new wallet for TEST phrase `i` with a small gap limit (few keys to
/// generate).
pub fn wallet(i: u8) -> Wallet {
    wallet_with_gap(i, 3)
}

pub fn wallet_with_gap(i: u8, gap_limit: u32) -> Wallet {
    Wallet::create(NET, &test_phrase(i), "", options(gap_limit)).expect("wallet")
}

/// What a test does to the data a node serves.
#[derive(Clone, Default)]
pub struct Tamper {
    pub block: Option<(u64, Block)>,
    pub filter: Option<(u64, Vec<u8>)>,
    pub payouts: Option<(u64, Vec<Payout>)>,
}

#[derive(Clone)]
struct Inner {
    chain: MemChain,
    /// By height; the genesis block is entry 0.
    blocks: Vec<Block>,
    filters: Vec<Vec<u8>>,
    payouts: Vec<Vec<Payout>>,
    mempool: Vec<Transaction>,
    /// Name operations, oldest first.
    name_events: BTreeMap<Vec<u8>, Vec<NameEvent>>,
    serve_name_history: bool,
    tamper: Tamper,
    share_salt: u64,
    /// Transactions handed to `submit_tx`.
    submitted: usize,
}

/// A node: core's in-memory chain with everything a wallet asks for.
pub struct TestNode {
    inner: Mutex<Inner>,
}

impl TestNode {
    pub fn new() -> Self {
        Self::for_network(NET)
    }

    /// A node of `network` that holds only the genesis block.
    pub fn for_network(network: Network) -> Self {
        let chain = MemChain::new(network);
        let genesis = qubiqoin_core::types::genesis_block(&chain.params);
        let filter = qubiqoin_core::filter::build_filter(&[0; 32], 0, &[]);
        Self {
            inner: Mutex::new(Inner {
                chain,
                blocks: vec![genesis],
                filters: vec![filter],
                payouts: vec![vec![]],
                mempool: Vec::new(),
                name_events: BTreeMap::new(),
                serve_name_history: true,
                tamper: Tamper::default(),
                share_salt: 0,
                submitted: 0,
            }),
        }
    }

    /// An independent copy of the node in its current state.
    pub fn fork(&self) -> Self {
        Self {
            inner: Mutex::new(self.inner.lock().unwrap().clone()),
        }
    }

    pub fn height(&self) -> u64 {
        self.inner.lock().unwrap().chain.height()
    }

    pub fn chain(&self) -> MemChain {
        self.inner.lock().unwrap().chain.clone()
    }

    pub fn mempool(&self) -> Vec<Transaction> {
        self.inner.lock().unwrap().mempool.clone()
    }

    pub fn clear_mempool(&self) {
        self.inner.lock().unwrap().mempool.clear();
    }

    pub fn set_tamper(&self, tamper: Tamper) {
        self.inner.lock().unwrap().tamper = tamper;
    }

    pub fn serve_name_history(&self, on: bool) {
        self.inner.lock().unwrap().serve_name_history = on;
    }

    pub fn block_at(&self, height: u64) -> Block {
        self.inner.lock().unwrap().blocks[height as usize].clone()
    }

    pub fn filter_at(&self, height: u64) -> Vec<u8> {
        self.inner.lock().unwrap().filters[height as usize].clone()
    }

    pub fn payouts_at(&self, height: u64) -> Vec<Payout> {
        self.inner.lock().unwrap().payouts[height as usize].clone()
    }

    /// Mines one block for `miner` that credits `shares` shares to each of
    /// `share_miners` and contains `txs`. Panics if a transaction is not
    /// includable or the block is rejected.
    pub fn mine_block(
        &self,
        miner: Hash32,
        share_miners: &[Hash32],
        shares: usize,
        txs: Vec<Transaction>,
    ) -> Block {
        let mut g = self.inner.lock().unwrap();
        let mut share_headers = Vec::new();
        for m in share_miners {
            for _ in 0..shares {
                g.share_salt += 1;
                let salt = g.share_salt;
                share_headers.push(g.chain.share(*m, salt));
            }
        }
        let n = txs.len();
        let block = g.chain.mine_block(miner, share_headers, txs);
        assert_eq!(block.txs.len(), n, "a transaction was not includable");
        let fx = g.chain.accept(&block).expect("valid block");
        g.chain.check_supply().expect("supply invariant");
        let height = block.header.height;
        for change in &fx.name_changes {
            // The NAME output that made this change.
            let made = block.txs.iter().rev().find_map(|t| {
                t.outputs.iter().find_map(|o| match o {
                    TxOut::Name {
                        name,
                        op,
                        commitment,
                        target,
                        ..
                    } if *name == change.name => Some((op.code(), *commitment, *target)),
                    _ => None,
                })
            });
            if let Some((op, owner, target)) = made {
                g.name_events
                    .entry(change.name.clone())
                    .or_default()
                    .push(NameEvent {
                        height,
                        op,
                        owner,
                        target,
                    });
            }
        }
        g.filters.push(fx.filter.clone());
        g.payouts.push(fx.reward.payouts.clone());
        g.blocks.push(block.clone());
        // What was mined leaves the mempool, and so does what conflicts.
        let mined: Vec<Hash32> = block.txs.iter().map(|t| t.txid()).collect();
        let spent: Vec<OutPoint> = block.txs.iter().flat_map(|t| t.inputs.clone()).collect();
        g.mempool
            .retain(|t| !mined.contains(&t.txid()) && !t.inputs.iter().any(|i| spent.contains(i)));
        block
    }

    /// Mines one block for `miner` with everything in the mempool.
    pub fn mine(&self, miner: Hash32) -> Block {
        let txs = self.mempool();
        self.mine_block(miner, &[], 0, txs)
    }

    /// Mines `n` blocks for `miner`, the first with the mempool.
    pub fn mine_n(&self, miner: Hash32, n: u64) {
        for _ in 0..n {
            self.mine(miner);
        }
    }

    /// Removes the last `n` blocks. Their transactions are returned, not
    /// put back into the mempool.
    pub fn undo(&self, n: usize) -> Vec<Transaction> {
        let mut g = self.inner.lock().unwrap();
        let mut txs = Vec::new();
        for _ in 0..n {
            g.chain.undo().expect("a block to undo");
            let block = g.blocks.pop().expect("block");
            g.filters.pop();
            g.payouts.pop();
            txs.extend(block.txs);
        }
        let tip = g.chain.height();
        for events in g.name_events.values_mut() {
            events.retain(|e| e.height <= tip);
        }
        txs
    }
}

impl ChainSource for TestNode {
    fn tip(&self) -> SourceResult<ChainTip> {
        let g = self.inner.lock().unwrap();
        Ok(ChainTip {
            height: g.chain.height(),
            hash: g.chain.tip().hash(),
        })
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        let g = self.inner.lock().unwrap();
        Ok(g.chain.headers.get(height as usize).cloned())
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        let g = self.inner.lock().unwrap();
        if let Some((h, f)) = &g.tamper.filter
            && *h == height
        {
            return Ok(Some(f.clone()));
        }
        Ok(g.filters.get(height as usize).cloned())
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        let g = self.inner.lock().unwrap();
        if let Some((h, b)) = &g.tamper.block
            && *h == height
        {
            return Ok(Some(b.clone()));
        }
        Ok(g.blocks.get(height as usize).cloned())
    }
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        let g = self.inner.lock().unwrap();
        if let Some((h, p)) = &g.tamper.payouts
            && *h == height
        {
            return Ok(Some(p.clone()));
        }
        Ok(g.payouts.get(height as usize).cloned())
    }
    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .chain
            .utxos
            .get(outpoint)
            .cloned())
    }
    /// Full validation against the chain and the mempool. A transaction
    /// that conflicts with mempool transactions replaces them if it pays a
    /// higher fee than all of them together.
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        let mut g = self.inner.lock().unwrap();
        g.submitted += 1;
        let txid = tx.txid();
        if g.mempool.iter().any(|t| t.txid() == txid) {
            return Ok(txid);
        }
        let reject = |e: qubiqoin_core::CoreError| SourceError::Rejected(e.to_string());
        let ctx = g.chain.tx_context();
        let conflicts = |t: &Transaction| t.inputs.iter().any(|i| tx.inputs.contains(i));
        let mut overlay = TxOverlay::new();
        let mut displaced_fee = 0u64;
        for t in &g.mempool {
            let pending = check_tx(&ctx, &g.chain, &overlay, t).map_err(reject)?;
            if conflicts(t) {
                displaced_fee += pending.effects_unverified().fee;
            } else {
                overlay
                    .apply(pending.effects_unverified())
                    .map_err(reject)?;
            }
        }
        let effects = check_tx_full(&ctx, &g.chain, &overlay, tx).map_err(reject)?;
        if displaced_fee > 0 && effects.fee <= displaced_fee {
            return Err(SourceError::Rejected(
                "a replacement must pay a higher fee".into(),
            ));
        }
        g.mempool
            .retain(|t| !t.inputs.iter().any(|i| tx.inputs.contains(i)));
        g.mempool.push(tx.clone());
        Ok(txid)
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        Ok(FeeEstimate {
            min_relay: RATE,
            next: RATE,
            six: RATE,
            day: RATE,
        })
    }
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        let g = self.inner.lock().unwrap();
        let record: Option<NameRecord> = g.chain.names.get(name).copied();
        Ok(record.and_then(|record| {
            g.chain.utxos.get(&record.outpoint).map(|u| NameInfo {
                record,
                output: u.output.clone(),
                height: u.height,
            })
        }))
    }
    fn name_history(&self, name: &[u8], limit: usize) -> SourceResult<Option<Vec<NameEvent>>> {
        let g = self.inner.lock().unwrap();
        if !g.serve_name_history {
            return Ok(None);
        }
        let mut events = g.name_events.get(name).cloned().unwrap_or_default();
        events.reverse();
        events.truncate(limit);
        Ok(Some(events))
    }
}

/// The base chain of the tests: 44 devnet blocks whose rewards went to the
/// mining addresses of the wallets of TEST phrases 0, 1 and 2 (payouts at
/// heights 5, 10, .., 40, all mature).
pub struct Base {
    pub node: TestNode,
    /// The mining commitments of wallets 0, 1 and 2.
    pub miners: [Hash32; 3],
}

pub const BASE_HEIGHT: u64 = 44;

pub fn base() -> &'static Base {
    static BASE: OnceLock<Base> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut miners = [[0u8; 32]; 3];
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..3u8)
                .map(|i| {
                    s.spawn(move || {
                        let mut w = wallet(i);
                        w.mining_address().unwrap().commitment
                    })
                })
                .collect();
            for (slot, h) in miners.iter_mut().zip(handles) {
                *slot = h.join().unwrap();
            }
        });
        let node = TestNode::new();
        for _ in 0..BASE_HEIGHT {
            node.mine_block(miners[0], &miners, 8, vec![]);
        }
        assert_eq!(node.height(), BASE_HEIGHT);
        Base { node, miners }
    })
}

/// A wallet for TEST phrase `i`, synchronised with `node`.
pub fn synced(i: u8, node: &TestNode) -> Wallet {
    synced_with_gap(i, 3, node)
}

pub fn synced_with_gap(i: u8, gap_limit: u32, node: &TestNode) -> Wallet {
    let mut w = wallet_with_gap(i, gap_limit);
    w.mining_address().unwrap();
    w.sync(node).expect("sync");
    w
}

/// Signs, dry-runs and broadcasts a plan.
pub fn run(w: &mut Wallet, plan: Plan, node: &TestNode) -> VerifiedTx {
    w.execute(plan, node, &SignOptions::default())
        .expect("execute")
}

/// Mines a block with the mempool for the first base miner and brings the
/// wallets up to date.
pub fn confirm(node: &TestNode, wallets: &mut [&mut Wallet]) {
    node.mine(base().miners[0]);
    for w in wallets.iter_mut() {
        w.sync(node).expect("sync");
    }
}

/// Mines `n` empty blocks for a miner that is none of the wallets and
/// brings the wallets up to date.
pub fn advance(node: &TestNode, n: u64, wallets: &mut [&mut Wallet]) {
    node.mine_n([0xee; 32], n);
    for w in wallets.iter_mut() {
        w.sync(node).expect("sync");
    }
}
