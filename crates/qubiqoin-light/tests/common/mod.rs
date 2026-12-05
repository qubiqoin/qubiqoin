//! Shared fixture of the light-client tests: one devnet chain, mined and
//! validated by the consensus code, that every test reads from.
//!
//! The story of the chain (devnet: Q-ID opens at height 5, a name
//! commitment must be 2 blocks old, a registration lasts 60 blocks, the
//! grace period is 20):
//!
//! | Height | What happens |
//! |---|---|
//! | 1..=10 | blocks of the miner, each crediting 60 of its shares (so rewards are paid: block 5 pays the miner) |
//! | 11 | `commit`: the miner spends its reward of block 5 into a name commitment for alice, 1 QBQ to bob, change |
//! | 14 | `register`: alice registers `alice` with target `TARGET_1` (expiry 74, live until 94) |
//! | 20 | `transfer`: alice updates the record: owner bob, target `TARGET_2` |
//! | 21..=100 | empty blocks; the name expires after 74 and stops being live after 94 |
//!
//! Signing takes seconds per authorization, so the three transactions are
//! signed once, in parallel, and the chain is built once per test binary.

#![allow(dead_code)]

use qubiqoin_core::consensus::expected_difficulty;
use qubiqoin_core::names::registration_commit_hash;
use qubiqoin_core::params::{ChainParams, Checkpoint};
use qubiqoin_core::testutil::{SpendInput, build_signed_tx, pay, unsigned_tx, wallet};
use qubiqoin_core::tx::{NameOp, OutPoint, Transaction, TxOut};
use qubiqoin_core::types::{BlockHeader, HEADER_VERSION, genesis_block};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_light::memory::{MemoryNode, MemorySource};
use qubiqoin_light::{LightClient, SyncOptions};
use qubiqoin_pow::Verifier;
use std::sync::OnceLock;

pub const COIN: u64 = 100_000_000;
pub const FEE: u64 = COIN / 10;
pub const NAME: &[u8] = b"alice";
pub const SALT: [u8; 32] = [0xa1; 32];
pub const TARGET_1: Hash32 = [0x71; 32];
pub const TARGET_2: Hash32 = [0x72; 32];

pub const COMMIT_HEIGHT: u64 = 11;
pub const REGISTER_HEIGHT: u64 = 14;
pub const TRANSFER_HEIGHT: u64 = 20;
pub const EXPIRY: u64 = REGISTER_HEIGHT + 60;
pub const LAST_LIVE: u64 = EXPIRY + 20;
pub const TIP: u64 = 100;
/// Every block of the fixture has the devnet initial difficulty (blocks are
/// dated 60 seconds apart, so the rule of section 8.4 keeps it).
pub const DIFFICULTY: u128 = 200;

pub struct Fixture {
    /// The honest node, tip 100.
    pub node: MemoryNode,
    pub params: ChainParams,
    /// A clock a little after the tip's timestamp.
    pub now: u64,
    pub miner: Hash32,
    pub alice: Hash32,
    pub bob: Hash32,
    pub commit: Transaction,
    pub register: Transaction,
    pub transfer: Transaction,
}

impl Fixture {
    /// The headers of the honest chain, genesis first.
    pub fn headers(&self) -> Vec<BlockHeader> {
        self.node.chain.headers.clone()
    }
    pub fn pow(&self) -> &Verifier {
        &self.node.chain.pow
    }
    /// A source for the honest chain as it is at the tip.
    pub fn source(&self) -> MemorySource {
        self.node.source("honest")
    }
    /// A source for the honest chain when its tip was at `height`.
    pub fn source_at(&self, height: u64) -> MemorySource {
        self.node.source_at(&format!("honest@{height}"), height)
    }
    pub fn options(&self) -> SyncOptions {
        SyncOptions::at(self.now).with_seed(7)
    }
    /// A client that has verified the honest chain up to `height`.
    pub fn client_at(&self, height: u64) -> LightClient {
        let mut c = LightClient::new(self.params.clone()).unwrap();
        c.add_source(Box::new(self.source_at(height)));
        let r = c.sync_with(self.options());
        assert_eq!(r.tip_height, height, "{r:?}");
        c
    }
    /// A client that has verified the whole honest chain.
    pub fn client(&self) -> LightClient {
        self.client_at(TIP)
    }
    /// Total work of the honest chain through `height`.
    pub fn work_at(&self, height: u64) -> u128 {
        DIFFICULTY * (height as u128 + 1)
    }
}

pub fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(build)
}

fn build() -> Fixture {
    std::thread::scope(|s| {
        for i in 0..3u32 {
            s.spawn(move || {
                wallet(i);
            });
        }
    });
    let (miner_w, alice_w) = (wallet(0), wallet(1));
    let (m, a, b) = (
        wallet(0).commitment(),
        wallet(1).commitment(),
        wallet(2).commitment(),
    );
    let mut node = MemoryNode::new(Network::Devnet);
    let params = node.chain.params.clone();
    let domain = node.chain.domain;
    for _ in 0..10 {
        node.mine_with_shares(m, 60);
    }
    assert_eq!(node.height(), 10);

    // The reward of block 5 is mature at 7.
    let rewards = node.chain.spendable_of(&m);
    let (reward_outpoint, reward) = rewards.first().cloned().expect("a mature reward");
    assert!(reward.reward && reward.height == 5, "{reward:?}");
    let total = reward.output.value();
    assert!(
        total > 5 * COIN,
        "the reward of block 5 is only {total} qubit"
    );

    // Transaction ids do not cover witnesses, so the whole story is laid
    // out first and signed in parallel.
    let commit_outs = vec![
        TxOut::NameCommit {
            value: 3 * COIN,
            commitment: a,
            commit_hash: registration_commit_hash(NAME, &SALT, &a, &TARGET_1, &a),
        },
        pay(COIN, b),
        pay(total - 4 * COIN - FEE, m),
    ];
    let commit_plan = unsigned_tx(&[reward_outpoint], commit_outs.clone());
    let commit_out = OutPoint {
        txid: commit_plan.txid(),
        index: 0,
    };
    let register_outs = vec![TxOut::Name {
        value: 2 * COIN - FEE,
        commitment: a,
        op: NameOp::Register { salt: SALT },
        name: NAME.to_vec(),
        target: TARGET_1,
    }];
    let register_plan = unsigned_tx(&[commit_out], register_outs.clone());
    let record_out = OutPoint {
        txid: register_plan.txid(),
        index: 0,
    };
    let transfer_outs = vec![TxOut::Name {
        value: 2 * COIN - 2 * FEE,
        commitment: b,
        op: NameOp::Update,
        name: NAME.to_vec(),
        target: TARGET_2,
    }];
    let miner_policy = miner_w.policy();
    let alice_policy = alice_w.policy();
    let (mut commit, mut register, mut transfer) = (None, None, None);
    std::thread::scope(|s| {
        s.spawn(|| {
            commit = Some(build_signed_tx(
                &domain,
                &[SpendInput::simple(
                    reward_outpoint,
                    reward.output.clone(),
                    &miner_policy,
                    &[miner_w],
                )],
                commit_outs.clone(),
            ));
        });
        s.spawn(|| {
            register = Some(build_signed_tx(
                &domain,
                &[SpendInput::simple(
                    commit_out,
                    commit_outs[0].clone(),
                    &alice_policy,
                    &[alice_w],
                )],
                register_outs.clone(),
            ));
        });
        s.spawn(|| {
            transfer = Some(build_signed_tx(
                &domain,
                &[SpendInput::simple(
                    record_out,
                    register_outs[0].clone(),
                    &alice_policy,
                    &[alice_w],
                )],
                transfer_outs.clone(),
            ));
        });
    });
    let (commit, register, transfer) = (commit.unwrap(), register.unwrap(), transfer.unwrap());

    node.mine(m, vec![commit.clone()]);
    assert_eq!(node.height(), COMMIT_HEIGHT);
    node.mine_empty(m, REGISTER_HEIGHT - COMMIT_HEIGHT - 1);
    node.mine(m, vec![register.clone()]);
    assert_eq!(node.height(), REGISTER_HEIGHT);
    node.mine_empty(m, TRANSFER_HEIGHT - REGISTER_HEIGHT - 1);
    node.mine(m, vec![transfer.clone()]);
    assert_eq!(node.height(), TRANSFER_HEIGHT);
    node.mine_empty(m, TIP - TRANSFER_HEIGHT);
    assert_eq!(node.height(), TIP);
    node.chain.check_supply().unwrap();
    assert!(
        node.chain
            .headers
            .iter()
            .all(|h| h.difficulty == DIFFICULTY),
        "the fixture assumes a constant difficulty"
    );
    let now = node.chain.tip().timestamp + 600;
    Fixture {
        node,
        params,
        now,
        miner: m,
        alice: a,
        bob: b,
        commit,
        register,
        transfer,
    }
}

/// Searches the nonce that gives `h` a valid proof of work for its own
/// difficulty.
pub fn mine(pow: &Verifier, h: &mut BlockHeader) {
    let ph = h.pow_hash();
    while !pow.verify(h.height, &ph, h.nonce, h.difficulty) {
        h.nonce = h.nonce.wrapping_add(1);
    }
}

/// Searches a nonce with which `h` does **not** have a valid proof of work.
pub fn unmine(pow: &Verifier, h: &mut BlockHeader) {
    let ph = h.pow_hash();
    while pow.verify(h.height, &ph, h.nonce, h.difficulty) {
        h.nonce = h.nonce.wrapping_add(1);
    }
}

/// How the made-up headers of a fake chain are built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fake {
    /// The difficulty the rule sets, and no proof of work; the tip alone is
    /// mined.
    Unworked,
    /// Difficulty 1 (so any nonce is "proof of work"); the tip has the
    /// difficulty the rule of section 8.4 gives after the made-up headers, and is
    /// mined for it.
    Cheap,
}

/// What a server can produce without doing work: `prefix` (a part of the
/// honest chain) followed by `n` made-up headers. Every made-up header
/// links to the one before it, carries the right MMR root over everything
/// before it, and is dated 60 seconds after its parent.
pub fn fake_chain(
    params: &ChainParams,
    pow: &Verifier,
    prefix: &[BlockHeader],
    n: usize,
    kind: Fake,
) -> Vec<BlockHeader> {
    let empty = genesis_block(params).header;
    let mut chain = prefix.to_vec();
    for i in 0..n {
        let parent = chain.last().unwrap().clone();
        let from = chain.len().saturating_sub(91);
        let history: Vec<(u64, u128)> = chain[from..]
            .iter()
            .map(|h| (h.timestamp, h.difficulty))
            .collect();
        let is_tip = i + 1 == n;
        let mut h = BlockHeader {
            version: HEADER_VERSION,
            height: parent.height + 1,
            prev: parent.hash(),
            mmr_root: MemorySource::mmr_root_over(&chain),
            tx_root: empty.tx_root,
            witness_root: empty.witness_root,
            share_root: empty.share_root,
            filter_hash: empty.filter_hash,
            payout_digest: empty.payout_digest,
            miner: [0xee; 32],
            timestamp: parent.timestamp + 60,
            difficulty: match kind {
                Fake::Cheap if !is_tip => 1,
                _ => expected_difficulty(params, &history),
            },
            nonce: 0,
        };
        if is_tip {
            mine(pow, &mut h);
        } else if kind == Fake::Unworked {
            unmine(pow, &mut h);
        }
        chain.push(h);
    }
    chain
}

/// Devnet parameters with a checkpoint (the checkpoint is not part of the
/// genesis commitment, so the chain is the devnet chain).
pub fn with_checkpoint(
    params: &ChainParams,
    block: &BlockHeader,
    difficulty: u128,
    work: u128,
) -> ChainParams {
    let hash: &'static str = Box::leak(hex::encode(block.hash()).into_boxed_str());
    ChainParams {
        checkpoint: Some(Checkpoint {
            height: block.height,
            hash,
            difficulty,
            work,
        }),
        ..params.clone()
    }
}
