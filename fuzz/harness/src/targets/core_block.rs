//! `qubiqoin-core`: headers and blocks (specification section 8), what a
//! node does with a block from the network, and the difficulty rule.

use super::common::{EmptyView, Gen, devnet};
use super::core_tx::{TX_ALLOC, check_decoded_tx, gen_tx};
use crate::alloc::{self, Bound};
use crate::{prop, prop_eq};
use qubiqoin_core::consensus::{
    ParentContext, ShareContext, check_body_commitments, check_header, check_share_context,
    check_share_pow, median_time_past,
};
use qubiqoin_core::difficulty::{MIN_DIFFICULTY, checked_next_difficulty, floor, next_difficulty};
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK};
use qubiqoin_core::reward::share_root;
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::types::{
    Block, BlockHeader, HEADER_LEN, block_len, genesis_block, tx_root, tx_root_from_ids,
    witness_root, witness_root_from_ids,
};
use qubiqoin_core::{CoreError, Hash32, Network};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged;
use qubiqoin_light::merkle::{self, Tree};
use qubiqoin_pow::Verifier;
use std::sync::{Mutex, OnceLock};

/// A block decodes to its transactions (see `TX_ALLOC`) plus one `Vec` of
/// headers and one of transactions.
pub const BLOCK_ALLOC: Bound = Bound::new(TX_ALLOC.per_byte, 64 * 1024);

fn devnet_pow() -> &'static (Verifier, Hash32, BlockHeader) {
    static V: OnceLock<(Verifier, Hash32, BlockHeader)> = OnceLock::new();
    V.get_or_init(|| {
        let p = devnet();
        let genesis = genesis_block(p).header;
        let hash = genesis.hash();
        (Verifier::new(p.pow, hash), hash, genesis)
    })
}

/// Everything that must hold for a header the strict decoder returned.
pub fn check_decoded_header(h: &BlockHeader, bytes: &[u8]) {
    prop!(
        bytes.len() == HEADER_LEN,
        "a header of {} bytes decoded",
        bytes.len()
    );
    prop_eq!(
        h.to_bytes().as_slice(),
        bytes,
        "BlockHeader is not canonical"
    );
    prop!(
        h.version_is_valid(),
        "a header with an unsupported version decoded"
    );
    prop_eq!(
        h.hash(),
        tagged(domains::BLOCK, bytes),
        "block hash is not the hash of the header bytes"
    );
    // The proof-of-work input covers everything but the nonce.
    let mut other = h.clone();
    other.nonce = h.nonce.wrapping_add(1);
    prop_eq!(
        other.pow_hash(),
        h.pow_hash(),
        "pow_hash depends on the nonce"
    );
    prop!(
        other.hash() != h.hash(),
        "block hash does not depend on the nonce"
    );
    let mut other = h.clone();
    other.timestamp = h.timestamp.wrapping_add(1);
    prop!(
        other.pow_hash() != h.pow_hash(),
        "pow_hash does not cover the timestamp"
    );
    // The JSON form (what the HTTP API and the light client exchange).
    let json = serde_json::to_string(h).expect("header to JSON");
    let back: Result<BlockHeader, _> = serde_json::from_str(&json);
    prop!(
        back.as_ref().ok() == Some(h),
        "header does not round-trip through JSON"
    );
}

/// `BlockHeader::from_bytes`, the JSON form of a header and the contextual
/// header checks.
pub fn header_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| BlockHeader::from_bytes(data));
    alloc::check(
        "BlockHeader::from_bytes",
        data.len(),
        used,
        Bound::new(0, 0),
    );
    if let Ok(h) = &res {
        check_decoded_header(h, data);
        // Contextual checks on top of the devnet genesis block: no panic,
        // and a header that passes them extends the genesis block.
        let (pow, genesis_hash, genesis) = devnet_pow();
        let history = [(genesis.timestamp, genesis.difficulty)];
        let ctx = ParentContext {
            parent: genesis,
            history: &history,
            mmr_root: h.mmr_root,
        };
        match check_header(devnet(), pow, &ctx, h, h.timestamp) {
            Ok(()) => {
                prop!(
                    h.height == 1 && h.prev == *genesis_hash && h.timestamp > genesis.timestamp,
                    "check_header accepted a header that does not extend its parent"
                );
            }
            Err(CoreError::Invalid(_) | CoreError::Future) => {}
            Err(e) => panic!("PROPERTY VIOLATED: check_header failed with {e}"),
        }
        // As a share.
        let sc = ShareContext {
            height: 1,
            prev: *genesis_hash,
            difficulty: genesis.difficulty,
            block_hash: None,
            history: &history,
        };
        if check_share_context(&EmptyView, &sc, h).is_ok() {
            prop!(
                h.height == 1 && h.prev == *genesis_hash,
                "a share outside its window"
            );
            let _ = check_share_pow(pow, h);
        }
    }
    // A header as JSON text: it must parse or fail, never panic, and what
    // parses writes back to the same value.
    let (res, used) = alloc::measured(|| serde_json::from_slice::<BlockHeader>(data));
    alloc::check(
        "BlockHeader from JSON",
        data.len(),
        used,
        Bound::new(4, 4096),
    );
    if let Ok(h) = res {
        let json = serde_json::to_string(&h).expect("header to JSON");
        let back: Result<BlockHeader, _> = serde_json::from_str(&json);
        prop!(
            back.ok().as_ref() == Some(&h),
            "JSON header does not round-trip"
        );
        // The binary decoder is stricter (version); when it accepts, the
        // two agree.
        if let Ok(b) = BlockHeader::from_bytes(&h.to_bytes()) {
            prop_eq!(b, h, "binary and JSON forms of a header disagree");
        } else {
            prop!(!h.version_is_valid(), "a valid header does not re-decode");
        }
    }
}

/// Everything that must hold for a block the strict decoder returned.
pub fn check_decoded_block(b: &Block, bytes: &[u8]) {
    prop_eq!(
        b.to_bytes().as_slice(),
        bytes,
        "Block::from_bytes accepted a non-canonical encoding (consensus split)"
    );
    prop!(b.encoded_len() == bytes.len(), "Block::encoded_len");
    prop!(
        bytes.len() <= MAX_BLOCK_BYTES,
        "a block above the size limit decoded"
    );
    prop!(
        b.shares.len() <= MAX_SHARES_PER_BLOCK,
        "too many shares decoded"
    );
    prop_eq!(
        block_len(b.shares.len(), b.txs.iter().map(|t| t.encoded_len())),
        bytes.len(),
        "block_len"
    );
    check_decoded_header(&b.header, bytes.get(..HEADER_LEN).unwrap_or(&[]));
    prop_eq!(b.hash(), b.header.hash(), "Block::hash");
    let hashes: Vec<Hash32> = b.shares.iter().map(BlockHeader::hash).collect();
    prop!(
        hashes.windows(2).all(|w| w[0] < w[1]),
        "shares are not strictly ascending by hash"
    );
    for s in &b.shares {
        prop!(
            s.version_is_valid(),
            "a share with an unsupported version decoded"
        );
    }
    // Roots: the consensus functions, the id-based ones and the light
    // client's tree must agree.
    let txids: Vec<Hash32> = b.txs.iter().map(|t| t.txid()).collect();
    let wtxids: Vec<Hash32> = b.txs.iter().map(|t| t.wtxid()).collect();
    let root = tx_root(&b.txs);
    let wroot = witness_root(&b.txs);
    prop_eq!(
        root,
        tx_root_from_ids(&txids),
        "tx_root != tx_root_from_ids"
    );
    prop_eq!(
        wroot,
        witness_root_from_ids(&wtxids),
        "witness_root != witness_root_from_ids"
    );
    prop_eq!(
        root,
        merkle::root(Tree::Transactions, &txids),
        "light merkle root != tx_root"
    );
    prop_eq!(
        wroot,
        merkle::root(Tree::Witnesses, &wtxids),
        "light merkle root != witness_root"
    );
    // The body commitments hold exactly when the three roots are the header's.
    let committed = b.header.tx_root == root
        && b.header.witness_root == wroot
        && b.header.share_root == share_root(&b.shares);
    let checked = check_body_commitments(b);
    prop!(
        checked.is_ok() == committed,
        "check_body_commitments says {:?} but the roots {}",
        checked,
        if committed { "match" } else { "do not match" }
    );
    // The light client's block check is the decoder plus the commitments.
    let light = qubiqoin_light::verify::verify_block(&b.header, bytes);
    prop!(
        light.is_ok() == committed,
        "light verify_block and check_body_commitments disagree"
    );
    let mut wrong = b.header.clone();
    wrong.nonce = wrong.nonce.wrapping_add(1);
    prop!(
        qubiqoin_light::verify::verify_block(&wrong, bytes).is_err(),
        "light verify_block accepted a block for another header"
    );
    // Every transaction inside is a transaction on its own.
    for t in b.txs.iter().take(4) {
        check_decoded_tx(t, &t.to_bytes());
    }
}

/// `Block::from_bytes` on raw bytes.
pub fn block_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| Block::from_bytes(data));
    alloc::check("Block::from_bytes", data.len(), used, BLOCK_ALLOC);
    match res {
        Ok(b) => check_decoded_block(&b, data),
        Err(CoreError::Decode(_)) => {}
        Err(e) => {
            panic!("PROPERTY VIOLATED: Block::from_bytes failed with a non-decode error: {e}")
        }
    }
}

pub fn gen_header(g: &mut Gen) -> BlockHeader {
    BlockHeader {
        version: if g.chance(15, 16) {
            1 | (u32::from(g.u16()) << 16)
        } else {
            g.u32()
        },
        height: u64::from(g.u8()),
        prev: g.hash(),
        mmr_root: g.hash(),
        tx_root: g.hash(),
        witness_root: g.hash(),
        share_root: g.hash(),
        filter_hash: g.hash(),
        payout_digest: g.hash(),
        miner: g.hash(),
        timestamp: g.u64(),
        difficulty: g.u128(),
        nonce: g.u64(),
    }
}

/// A block built in memory: it decodes exactly when it obeys the decoder's
/// rules.
pub fn block_structured(data: &[u8]) {
    let mut g = Gen::new(data);
    let mut header = gen_header(&mut g);
    let n_shares = g.range(0, 4);
    let mut shares: Vec<BlockHeader> = (0..n_shares).map(|_| gen_header(&mut g)).collect();
    if g.chance(7, 8) {
        shares.sort_by_key(BlockHeader::hash);
    }
    if n_shares >= 2 && g.chance(1, 8) {
        if let Some(first) = shares.first().cloned()
            && let Some(last) = shares.last_mut()
        {
            *last = first;
        }
    }
    let n_txs = g.range(0, 2);
    let txs: Vec<_> = (0..n_txs).map(|_| gen_tx(&mut g)).collect();
    if g.chance(1, 2) {
        header.tx_root = tx_root(&txs);
        header.witness_root = witness_root(&txs);
        header.share_root = share_root(&shares);
    }
    let block = Block {
        header,
        shares,
        txs,
    };
    let bytes = block.to_bytes();
    let hashes: Vec<Hash32> = block.shares.iter().map(BlockHeader::hash).collect();
    let well_formed = block.header.version_is_valid()
        && block.shares.iter().all(BlockHeader::version_is_valid)
        && hashes.windows(2).all(|w| w[0] < w[1])
        && block.txs.iter().all(|t| t.check_bounds().is_ok())
        && bytes.len() <= MAX_BLOCK_BYTES;
    let (res, used) = alloc::measured(|| Block::from_bytes(&bytes));
    alloc::check("Block::from_bytes", bytes.len(), used, BLOCK_ALLOC);
    match res {
        Ok(d) => {
            prop!(
                well_formed,
                "Block::from_bytes accepted a block that breaks a decoding rule"
            );
            prop_eq!(d, block, "decode(encode(block)) != block");
            check_decoded_block(&d, &bytes);
        }
        Err(e) => {
            prop!(
                !well_formed,
                "Block::from_bytes refused a well-formed block: {e}"
            );
        }
    }
}

// ---- A block from the network, against a chain ----

/// Blocks mined on devnet before the block under test.
pub const FIXTURE_BLOCKS: u64 = 6;

/// The miner of the fixture chain: test wallet 1's single-owner commitment.
pub fn fixture_miner() -> Hash32 {
    qubiqoin_core::testutil::wallet(1).commitment()
}

/// A fresh copy of the fixture chain (deterministic: the devnet miner
/// searches nonces in order).
pub fn fixture_chain() -> MemChain {
    let mut chain = MemChain::new(Network::Devnet);
    chain.extend_empty(fixture_miner(), FIXTURE_BLOCKS);
    chain
}

struct Fixture {
    chain: Mutex<MemChain>,
    digest: Hash32,
    height: u64,
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let chain = fixture_chain();
        Fixture {
            digest: chain.state_digest(),
            height: chain.height(),
            chain: Mutex::new(chain),
        }
    })
}

/// What a node does with a block from the network: decode, validate against
/// the chain state, apply. A rejected block leaves the state untouched; an
/// accepted one keeps the supply invariant and can be undone exactly.
pub fn chain_submit(data: &[u8]) {
    let fx = fixture();
    let mut chain = fx.chain.lock().unwrap_or_else(|e| e.into_inner());
    match chain.submit_bytes(data) {
        Err(_) => {
            prop!(
                chain.height() == fx.height,
                "a rejected block changed the height"
            );
            prop_eq!(
                chain.state_digest(),
                fx.digest,
                "a rejected block changed the chain state"
            );
        }
        Ok(effects) => {
            prop!(
                chain.height() == fx.height + 1,
                "an accepted block did not extend the chain"
            );
            if let Err(e) = chain.check_supply() {
                panic!("PROPERTY VIOLATED: supply invariant broken by an accepted block: {e}");
            }
            let block = Block::from_bytes(data).expect("an accepted block decodes");
            check_decoded_block(&block, data);
            prop_eq!(
                chain.tip(),
                &block.header,
                "the tip is not the accepted block"
            );
            prop!(
                check_body_commitments(&block).is_ok(),
                "a block with wrong body commitments was accepted"
            );
            let created: u128 = effects
                .created
                .iter()
                .map(|(_, u)| u128::from(u.output.value()))
                .sum();
            let spent: u128 = effects
                .spent
                .iter()
                .map(|(_, u)| u128::from(u.output.value()))
                .sum();
            prop!(
                created
                    <= spent + u128::from(effects.subsidy) + u128::from(chain.params_pool_bound()),
                "an accepted block created more value than it spent plus what could be issued"
            );
            let undone = chain.undo();
            prop!(
                undone.as_ref() == Some(&block.header),
                "undo did not return the block"
            );
            prop_eq!(
                chain.state_digest(),
                fx.digest,
                "undo did not restore the chain state"
            );
        }
    }
}

/// A bound for the value one block can pay out besides its own subsidy:
/// everything issued so far (the pool and the accounts hold part of it).
trait PoolBound {
    fn params_pool_bound(&self) -> u64;
}

impl PoolBound for MemChain {
    fn params_pool_bound(&self) -> u64 {
        qubiqoin_core::emission::issued_through(self.height())
    }
}

/// The difficulty rule and the median time on arbitrary histories (the
/// timestamps and difficulties of headers are network input).
pub fn difficulty(data: &[u8]) {
    let mut g = Gen::new(data);
    // The initial difficulty is a chain parameter and at least 1.
    let initial = match g.range(0, 3) {
        0 => 1,
        1 => u128::MAX,
        _ => g.u128().max(1),
    };
    let n = g.range(0, 100);
    let mut t = g.u64();
    let monotone = g.bool();
    let history: Vec<(u64, u128)> = (0..n)
        .map(|_| {
            t = if monotone {
                t.saturating_add(u64::from(g.u16()))
            } else {
                g.u64()
            };
            let d = match g.range(0, 7) {
                0 => 0,
                1 => u128::MAX,
                2 => 1,
                _ => g.u128() >> g.range(0, 120),
            };
            (t, d)
        })
        .collect();
    let checked = checked_next_difficulty(&history, initial);
    if let Some(d) = checked {
        prop!(d >= MIN_DIFFICULTY, "difficulty below the minimum");
        prop_eq!(
            next_difficulty(&history, initial),
            d,
            "next_difficulty and checked_next_difficulty disagree"
        );
    } else {
        // The unchecked form must still not panic.
        let d = next_difficulty(&history, initial);
        prop!(d >= MIN_DIFFICULTY, "difficulty below the minimum");
    }
    // Section 8.4: blocks 1 and 2 have the initial difficulty; after that
    // ceil(D * 3600 / (3540 + s)) from the parent and the grandparent, at
    // least the floor, and no history whose parent is dated before the
    // grandparent.
    match history.as_slice() {
        [.., (t_gp, _), (t_p, d)] if history.len() >= 3 => {
            if t_p < t_gp {
                prop!(
                    checked.is_none(),
                    "a parent before its grandparent was accepted"
                );
            } else if let Some(num) = d.checked_mul(3600) {
                let want = num
                    .div_ceil(3540 + u128::from(t_p - t_gp))
                    .max(floor(initial));
                prop_eq!(
                    checked,
                    Some(want),
                    "the difficulty is not that of section 8.4"
                );
            }
        }
        _ => prop!(
            checked == Some(initial),
            "a history shorter than three blocks gives the initial difficulty"
        ),
    }
    if !history.is_empty() {
        let mtp = median_time_past(&history);
        prop!(
            history.iter().any(|h| h.0 == mtp),
            "the median time is not one of the timestamps"
        );
    }
    let _ = median_time_past(&[]);
}
