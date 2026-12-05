//! Side branches admitted by proof of header work (finding QBQ-N-1).
//!
//! A side-branch block whose own difficulty is below 1/16 of the tip's is
//! not stored. That alone would strand a node whose chain has few blocks
//! of a high difficulty against a longer chain of low-difficulty blocks
//! that carries more work. The node proves such a branch from its headers
//! and admits it; these tests cover what admission does in the store.

use super::support::*;
use crate::chain::{Chain, MAX_ADMITTED};
use crate::types::*;
use qubiqoin_core::{Block, Hash32, Network};

/// Mines one block on `c`, `dt` seconds after its tip, and connects it.
fn mine_at(c: &Chain, who: Hash32, dt: u64) -> Block {
    let mut b = c
        .template(who, vec![], vec![], c.tip().header.timestamp + dt)
        .unwrap();
    miner().mine(&mut b.header);
    assert_eq!(
        c.process_block(&b, NOW).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    b
}

/// The two sides of a partition after a common chain of eight blocks.
struct Sides {
    common: Vec<Block>,
    /// Few blocks, mined one second apart: the difficulty climbs until
    /// 1/16 of it is above the difficulty of every `heavy` block.
    light: Vec<Block>,
    /// Many blocks at the target spacing, all of the low difficulty the
    /// common chain ended with, carrying more work than `light` in all.
    heavy: Vec<Block>,
    heavy_digest: Hash32,
}

fn sides() -> Sides {
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (l, h) = (open(d1.path()), open(d2.path()));
    let common: Vec<Block> = (0..8).map(|_| mine_at(&l, owner(1), 60)).collect();
    feed(&h, &common);
    let base = l.tip().header.difficulty;
    let mut light = Vec::new();
    while l.tip().header.difficulty / 16 <= base {
        light.push(mine_at(&l, owner(1), 1));
        // One block raises the difficulty by at most 3600 / 3540 (section
        // 8.4): about 168 blocks one second apart for a factor of 16.
        assert!(light.len() < 200, "the difficulty did not climb");
    }
    let mut heavy = Vec::new();
    while h.tip().work <= l.tip().work {
        heavy.push(mine_at(&h, owner(2), 60));
    }
    for _ in 0..3 {
        heavy.push(mine_at(&h, owner(2), 60));
    }
    let floor = l.tip().header.difficulty / 16;
    assert!(heavy.iter().all(|b| b.header.difficulty < floor));
    assert!(heavy.len() > light.len());
    Sides {
        common,
        light,
        heavy,
        heavy_digest: h.state_digest().unwrap(),
    }
}

fn hashes(blocks: &[Block]) -> Vec<Hash32> {
    blocks.iter().map(Block::hash).collect()
}

/// The finding in the store: the heavier branch is declined block by block
/// (nothing of it is kept), and it is stored and adopted once admitted.
#[test]
fn a_cheap_branch_is_declined_until_it_is_admitted() {
    let s = sides();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.common);
    feed(&c, &s.light);
    let tip = c.tip();

    // Unasked and unproven: not stored, and what builds on it has no parent.
    assert_eq!(
        c.process_block(&s.heavy[0], NOW).unwrap(),
        Outcome::SideChain
    );
    assert!(!c.has_block(&s.heavy[0].hash()).unwrap());
    assert!(c.header_record(&s.heavy[0].hash()).unwrap().is_none());
    assert_eq!(
        c.process_block(&s.heavy[1], NOW).unwrap(),
        Outcome::Orphan {
            missing: s.heavy[0].hash()
        }
    );
    assert_eq!(c.tip(), tip);

    // What a caller needs to verify the branch's headers by itself.
    let fork = s.common.last().unwrap();
    let history = c.branch_history(&fork.hash()).unwrap().unwrap();
    assert_eq!(
        history.len(),
        s.common.len() + 1,
        "genesis and the common chain"
    );
    assert_eq!(
        *history.last().unwrap(),
        (fork.header.timestamp, fork.header.difficulty)
    );
    assert!(c.branch_history(&s.heavy[0].hash()).unwrap().is_none());

    // Admitted: every block is stored, the branch wins when it carries more
    // work, and not one block earlier.
    let admitted = hashes(&s.heavy);
    c.admit_side_blocks(&admitted);
    assert!(admitted.iter().all(|h| c.is_admitted(h)));
    assert!(!c.is_admitted(&tip.hash));
    let mut switched = false;
    for b in &s.heavy {
        let out = c.process_block(b, NOW).unwrap();
        let work = c.header_record(&b.hash()).unwrap().unwrap().work;
        match out {
            Outcome::SideChain => {
                assert!(!switched && work <= tip.work);
                assert!(c.has_block(&b.hash()).unwrap());
                assert_eq!(c.tip(), tip);
            }
            Outcome::Connected { reorg_depth } if !switched => {
                assert!(work > tip.work, "strictly more work");
                assert_eq!(reorg_depth, s.light.len() as u64);
                switched = true;
            }
            other => assert_eq!(other, Outcome::Connected { reorg_depth: 0 }),
        }
    }
    assert!(switched);
    assert_eq!(c.tip().hash, s.heavy.last().unwrap().hash());
    assert_eq!(c.state_digest().unwrap(), s.heavy_digest);
    c.verify_supply().unwrap();
    assert!(c.verify_integrity(0, u64::MAX).unwrap().is_empty());
}

/// Admission is not validity: an admitted block is checked like any other.
#[test]
fn an_admitted_block_is_still_validated() {
    let s = sides();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.common);
    feed(&c, &s.light);
    let tip = c.tip();

    // A header that claims sixteen times the work it did.
    let mut forged = s.heavy[0].clone();
    forged.header.difficulty *= 16;
    // A header without the work it claims.
    let mut unworked = s.heavy[0].clone();
    while qubiqoin_pow::meets_difficulty(
        &c.pow.pow_hash(
            unworked.header.height,
            &unworked.header.pow_hash(),
            unworked.header.nonce,
        ),
        unworked.header.difficulty,
    ) {
        unworked.header.nonce += 1;
    }
    c.admit_side_blocks(&[forged.hash(), unworked.hash()]);
    for b in [&forged, &unworked] {
        let e = c.process_block(b, NOW).unwrap_err();
        assert!(e.is_permanent(), "{e}");
        assert!(!c.has_block(&b.hash()).unwrap());
    }
    assert_eq!(c.tip(), tip);
}

/// The side-branch bound never evicts an admitted block, so a branch that
/// is being fetched to be adopted survives a bound it exceeds, also while
/// another side branch carries more work than the part fetched so far.
#[test]
fn admitted_blocks_are_not_evicted_by_the_side_bound() {
    let s = sides();
    // Another branch of the light side: its last two blocks, mined again.
    let da = tempfile::tempdir().unwrap();
    let alt = open(da.path());
    feed(&alt, &s.common);
    feed(&alt, &s.light[..s.light.len() - 2]);
    let other: Vec<Block> = (0..2).map(|_| mine_at(&alt, owner(3), 1)).collect();

    let d = tempfile::tempdir().unwrap();
    let options = StoreOptions {
        side: SideLimits {
            max_blocks: 4,
            max_bytes: u64::MAX,
        },
        ..opts()
    };
    let c = Chain::open_with(d.path(), Network::Devnet, options).unwrap();
    feed(&c, &s.common);
    feed(&c, &s.light);
    let tip = c.tip();
    assert_eq!(offer(&c, &other), vec![Outcome::SideChain; 2]);
    assert_eq!(c.state.read().side.count, 2);

    c.admit_side_blocks(&hashes(&s.heavy));
    let part = &s.heavy[..10];
    assert_eq!(offer(&c, part), vec![Outcome::SideChain; 10]);
    // Twelve side blocks against a bound of four. The other branch is the
    // side branch with the most work; the admitted blocks have the least.
    // Neither is evicted.
    assert_eq!(c.state.read().side.count, 12);
    assert!(part.iter().all(|b| c.has_block(&b.hash()).unwrap()));
    assert!(other.iter().all(|b| c.has_block(&b.hash()).unwrap()));
    assert_eq!(c.tip(), tip);

    // The branch arrives in full and wins.
    let out = offer(&c, &s.heavy[10..]);
    assert!(out.contains(&Outcome::Connected {
        reorg_depth: s.light.len() as u64
    }));
    assert_eq!(c.tip().hash, s.heavy.last().unwrap().hash());
    assert_eq!(c.state_digest().unwrap(), s.heavy_digest);
}

/// The set of admitted hashes is bounded; the oldest leave first.
#[test]
fn the_admitted_set_is_bounded() {
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    let hash = |i: u64| -> Hash32 {
        let mut h = [0u8; 32];
        h[..8].copy_from_slice(&i.to_le_bytes());
        h[31] = 1;
        h
    };
    let extra = 10u64;
    let all: Vec<Hash32> = (0..MAX_ADMITTED as u64 + extra).map(hash).collect();
    for chunk in all.chunks(2_000) {
        c.admit_side_blocks(chunk);
    }
    // Admitting a hash twice does not count twice.
    c.admit_side_blocks(&all[all.len() - 5..]);
    assert_eq!(c.admitted.lock().set.len(), MAX_ADMITTED);
    assert_eq!(c.admitted.lock().order.len(), MAX_ADMITTED);
    assert!((0..extra).all(|i| !c.is_admitted(&hash(i))));
    assert!(c.is_admitted(&hash(extra)));
    assert!(c.is_admitted(all.last().unwrap()));
}
