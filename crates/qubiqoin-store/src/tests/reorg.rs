//! Undo exactness, fork choice, the long partition, failure injection,
//! double spends and names across branches.

use super::support::*;
use crate::error::ChainError;
use crate::types::*;
use crate::{Chain, StoreError};
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::{Block, CoreError, Hash32, Transaction};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The database file photographed at a named point: everything written so
/// far, and what was flushed.
type Photo = (&'static str, Vec<u8>, Vec<u8>);

fn txids(txs: &[&Transaction]) -> Vec<Hash32> {
    txs.iter().map(|t| t.txid()).collect()
}

/// The store's digest is the reference chain's digest at every height on the
/// way up, and undoing every block in reverse gives every digest back.
#[test]
fn digests_match_the_reference_and_undo_is_exact() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    assert_eq!(c.state_digest().unwrap(), s.genesis_digest());
    assert_eq!(
        c.state_digest().unwrap(),
        MemChain::new(qubiqoin_core::Network::Devnet).state_digest()
    );
    let blocks: Vec<Block> = s.prefix.iter().chain(&s.a).cloned().collect();
    for b in &blocks {
        feed(&c, std::slice::from_ref(b));
        let h = b.header.height as usize;
        assert_eq!(c.state_digest().unwrap(), s.digests_a[h], "height {h}");
    }
    assert_eq!(c.state_digest().unwrap(), s.mem_a.state_digest());
    let top = c.tip().height();
    assert_eq!(top, 60);
    // Down again, one block at a time.
    for h in (0..top).rev() {
        let report = c.rollback_to(h).unwrap();
        assert_eq!(report.disconnected.len(), 1);
        assert_eq!(report.disconnected[0].height, h + 1);
        assert!(report.missing_bodies.is_empty());
        assert_eq!(c.tip().height(), h);
        assert_eq!(
            c.state_digest().unwrap(),
            s.digests_a[h as usize],
            "height {h}"
        );
        c.verify_supply().unwrap();
    }
    assert_eq!(c.state_digest().unwrap(), s.genesis_digest());
    assert_eq!(c.supply().unwrap().utxo_total, 0);
    assert!(c.rollback_to(1).is_err());
    // The disconnected blocks are still stored and connect again in order.
    for b in &blocks {
        assert_eq!(
            c.process_block(b, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 }
        );
    }
    assert_eq!(c.state_digest().unwrap(), s.digests_a[60]);
    // The same after a restart.
    drop(c);
    let c = open(d.path());
    assert_eq!(c.state_digest().unwrap(), s.digests_a[60]);
    // All at once.
    let report = c.rollback_to(0).unwrap();
    assert_eq!(report.disconnected.len(), 60);
    assert_eq!(report.disconnected[0].height, 60);
    assert_eq!(c.state_digest().unwrap(), s.genesis_digest());
}

/// A 1,100-block chain, a competing 1,150-block branch from height 20, then
/// an extension of the first chain to 1,200.
#[test]
fn long_partition_heals_in_both_directions() {
    let s = scenario();
    let l = long();
    let started = Instant::now();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    feed(&c, &l.a);
    assert_eq!(c.tip().height(), 1_100);
    assert_eq!(c.state_digest().unwrap(), l.digest_a);
    let work_a = c.tip().work;

    // The other side of the partition arrives, in order.
    let mut events = Vec::new();
    let mut first_switch = None;
    for b in &l.b {
        let t = Instant::now();
        match c.process_block_with_events(b, NOW).unwrap() {
            (Outcome::SideChain, None) => {
                assert!(c.header_record(&b.hash()).unwrap().unwrap().work <= work_a);
            }
            (Outcome::Connected { reorg_depth: 0 }, None) => {}
            (Outcome::Connected { reorg_depth }, Some(ev)) => {
                first_switch = Some((b.header.height, reorg_depth, t.elapsed()));
                events.push(ev);
            }
            other => panic!("block {}: {other:?}", b.header.height),
        }
    }
    // The branch is adopted with its first block of strictly more work.
    let (at, depth, switch_time) = first_switch.unwrap();
    assert_eq!((at, depth), (1_101, 1_080));
    assert_eq!(events.len(), 1);
    let ev = &events[0];
    assert_eq!(ev.fork_height, FORK);
    assert_eq!(ev.disconnected.len(), 1_080);
    assert_eq!(ev.disconnected[0].height, 1_100);
    assert_eq!(ev.connected.len(), 1_081);
    assert_eq!(ev.connected[0].height, 21);
    assert!(!ev.returned_truncated);
    // Transactions of the old branch that the new one does not contain.
    let returned: Vec<Hash32> = ev.returned_txs.iter().map(Transaction::txid).collect();
    assert_eq!(
        returned,
        txids(&[&s.txs.t1, &s.txs.t3, &s.txs.tca, &s.txs.tra, &s.txs.tua])
    );
    assert_eq!(
        c.take_disconnected_txs().len(),
        0,
        "not queued by this call"
    );
    assert_eq!(c.tip().hash, l.b.last().unwrap().hash());
    assert_eq!(c.tip().height(), 1_150);
    assert_eq!(c.state_digest().unwrap(), l.digest_b);
    c.verify_supply().unwrap();

    // A store that only ever saw the heavier branch has the same state.
    let d2 = tempfile::tempdir().unwrap();
    let fresh = open(d2.path());
    feed(&fresh, &s.prefix);
    feed(&fresh, &l.b);
    assert_eq!(fresh.state_digest().unwrap(), l.digest_b);
    assert_eq!(fresh.tip().work, c.tip().work);
    assert_eq!(fresh.supply().unwrap(), c.supply().unwrap());
    drop(fresh);

    // The first side mines on and becomes the heavier one again.
    let t = Instant::now();
    let outcomes = offer(&c, &l.a2);
    let back_time = t.elapsed();
    let switches: Vec<&Outcome> = outcomes
        .iter()
        .filter(|o| {
            !matches!(
                o,
                Outcome::SideChain | Outcome::Connected { reorg_depth: 0 }
            )
        })
        .collect();
    assert_eq!(switches, vec![&Outcome::Connected { reorg_depth: 1_130 }]);
    assert_eq!(outcomes[50], Outcome::Connected { reorg_depth: 1_130 });
    assert_eq!(c.tip().hash, l.a2.last().unwrap().hash());
    assert_eq!(c.tip().height(), 1_200);
    assert_eq!(c.state_digest().unwrap(), l.digest_a2);
    c.verify_supply().unwrap();
    let ev = c.take_reorg_events();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].connected.len(), 1_131);
    let returned: Vec<Hash32> = ev[0].returned_txs.iter().map(Transaction::txid).collect();
    assert_eq!(
        returned,
        txids(&[&s.txs.t1b, &s.txs.tcb, &s.txs.t5, &s.txs.trb])
    );
    assert_eq!(c.take_disconnected_txs().len(), 4);
    assert!(c.take_disconnected_txs().is_empty());

    let d3 = tempfile::tempdir().unwrap();
    let fresh = open(d3.path());
    feed(&fresh, &s.prefix);
    feed(&fresh, &l.a);
    feed(&fresh, &l.a2);
    assert_eq!(fresh.state_digest().unwrap(), l.digest_a2);
    assert_eq!(fresh.state_digest().unwrap(), c.state_digest().unwrap());

    // After a restart the reorganized store is still the same.
    drop(c);
    let c = open(d.path());
    assert_eq!(c.state_digest().unwrap(), l.digest_a2);
    eprintln!(
        "long partition test: total {:.2?} (blocks were mined before the clock started); switch to the 1,150-block branch (1,080 disconnected, 1,081 connected) {:.2?}; feeding 100 more blocks including the switch back (1,130 disconnected, 1,131 connected) {:.2?}",
        started.elapsed(),
        switch_time,
        back_time
    );
}

/// A branch is adopted only if its work is strictly greater. A valid branch
/// with equal or less work is stored and not marked invalid.
#[test]
fn equal_work_does_not_replace_the_tip() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    feed(&c, &s.a[..3]);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    // Two blocks of the other branch: less work. The third: equal work.
    for (i, b) in s.b[..3].iter().enumerate() {
        assert_eq!(
            c.process_block(b, NOW).unwrap(),
            Outcome::SideChain,
            "side block {i}"
        );
        let rec = c.header_record(&b.hash()).unwrap().unwrap();
        assert_eq!(rec.status, STATUS_UNVERIFIED, "not marked invalid");
        assert!(c.has_block(&b.hash()).unwrap(), "stored");
        assert!(!c.is_main(&b.hash()).unwrap());
        assert_eq!(c.block(&b.hash()).unwrap().as_ref(), Some(b));
        assert_eq!(c.tip(), tip);
    }
    assert_eq!(
        c.header_record(&s.b[2].hash()).unwrap().unwrap().work,
        tip.work
    );
    assert_eq!(c.state_digest().unwrap(), digest);
    // Offered again they are known and still not adopted.
    assert_eq!(offer(&c, &s.b[..3]), vec![Outcome::AlreadyKnown; 3]);
    assert_eq!(c.tip(), tip);
    assert!(c.take_reorg_events().is_empty());
    // One more block of work and the branch wins.
    assert_eq!(
        c.process_block(&s.b[3], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 3 }
    );
    assert_eq!(c.state_digest().unwrap(), s.digests_b[24]);
    assert!(c.is_main(&s.b[0].hash()).unwrap());
    assert_eq!(
        c.header_record(&s.b[0].hash()).unwrap().unwrap().status,
        STATUS_VALID
    );
    // The old blocks are side blocks now.
    assert_eq!(
        c.header_record(&s.a[0].hash()).unwrap().unwrap().status,
        STATUS_UNVERIFIED
    );
    assert!(c.has_block(&s.a[0].hash()).unwrap());
}

/// A block whose only fault is a timestamp too far ahead of the clock is
/// refused for now and accepted later; it is never marked invalid.
#[test]
fn a_block_from_the_future_is_not_marked_invalid() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix[..3]);
    let b = &s.prefix[3];
    let early = b.header.timestamp - 301;
    let e = c.process_block(b, early).unwrap_err();
    assert!(matches!(e, ChainError::Invalid(CoreError::Future)), "{e}");
    assert!(!e.is_permanent());
    assert!(c.header_record(&b.hash()).unwrap().is_none());
    assert_eq!(c.tip().height(), 3);
    // Exactly at the limit it is accepted.
    assert_eq!(
        c.process_block(b, b.header.timestamp - 300).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    // The same on a side branch.
    let d2 = tempfile::tempdir().unwrap();
    let c = open(d2.path());
    feed(&c, &s.prefix);
    feed(&c, &s.a[..2]);
    let side = &s.b[0];
    assert!(matches!(
        c.process_block(side, side.header.timestamp - 301),
        Err(ChainError::Invalid(CoreError::Future))
    ));
    assert!(c.header_record(&side.hash()).unwrap().is_none());
    assert_eq!(c.process_block(side, NOW).unwrap(), Outcome::SideChain);
}

/// A block that is stored but not connected (here: disconnected by a
/// rollback) and is offered again with another body for the same header:
/// refused, and the genuine block is not remembered as invalid.
#[test]
fn a_known_block_offered_with_another_body_is_not_poisoned() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    feed(&c, &s.a[..2]);
    c.rollback_to(FORK).unwrap();
    let genuine = &s.a[0];
    assert!(c.has_block(&genuine.hash()).unwrap());
    assert_eq!(genuine.header.prev, c.tip().hash);
    let mut altered = genuine.clone();
    altered.txs.pop();
    assert_eq!(altered.hash(), genuine.hash());
    for _ in 0..2 {
        let e = c.process_block(&altered, NOW).unwrap_err();
        assert!(
            matches!(
                e,
                ChainError::Invalid(CoreError::Invalid("block commitments do not match body"))
            ),
            "{e}"
        );
        assert_eq!(
            c.header_record(&genuine.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED,
            "the header must not be remembered as invalid"
        );
        assert!(c.has_block(&genuine.hash()).unwrap());
        assert_eq!(c.tip().height(), FORK);
    }
    assert_eq!(
        c.process_block(genuine, NOW).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    assert_eq!(c.block_at(21).unwrap().as_ref(), Some(genuine));
    assert_eq!(c.state_digest().unwrap(), s.digests_a[21]);
}

/// A block with a wrong payout digest at height 25 on top of branch B.
fn invalid_block_on_b(s: &Scenario) -> Block {
    let mut mem = s.mem_prefix.clone();
    for b in &s.b[..4] {
        mem.accept(b).unwrap();
    }
    let mut bad = mem.mine_block(s.m, vec![], vec![]);
    bad.header.payout_digest[0] ^= 1;
    miner().mine(&mut bad.header);
    bad
}

/// A reorganization whose new branch ends in an invalid block leaves the old
/// chain exactly as it was and marks only the invalid block.
#[test]
fn reorg_to_a_branch_with_an_invalid_block_changes_nothing() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    feed(&c, &s.a[..4]);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    let supply = c.supply().unwrap();
    assert_eq!(offer(&c, &s.b[..4]), vec![Outcome::SideChain; 4]);
    let bad = invalid_block_on_b(s);
    assert_eq!(bad.header.height, 25);
    let e = c.process_block(&bad, NOW).unwrap_err();
    assert!(
        matches!(e, ChainError::Invalid(CoreError::Invalid("wrong payouts"))),
        "{e}"
    );
    assert!(e.is_permanent());
    // The old chain: same tip, same state, same main-chain index.
    assert_eq!(c.tip(), tip);
    assert_eq!(c.state_digest().unwrap(), digest);
    assert_eq!(c.supply().unwrap(), supply);
    c.verify_supply().unwrap();
    assert!(c.verify_integrity(0, 24).unwrap().is_empty());
    for (i, b) in s.a[..4].iter().enumerate() {
        assert_eq!(c.main_hash(21 + i as u64).unwrap(), Some(b.hash()));
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_VALID
        );
    }
    assert!(c.take_reorg_events().is_empty());
    assert!(c.take_disconnected_txs().is_empty());
    // Only the invalid block is marked; the valid part of the branch is kept.
    assert_eq!(
        c.header_record(&bad.hash()).unwrap().unwrap().status,
        STATUS_INVALID
    );
    assert!(!c.has_block(&bad.hash()).unwrap());
    for b in &s.b[..4] {
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED
        );
        assert!(c.has_block(&b.hash()).unwrap());
    }
    assert!(c.process_block(&bad, NOW).is_err());
    // The genuine block at that height is accepted and the branch wins.
    assert_eq!(
        c.process_block(&s.b[4], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 4 }
    );
    assert_eq!(c.state_digest().unwrap(), s.digests_b[25]);
    // After a restart too.
    drop(c);
    let c = open(d.path());
    assert_eq!(c.state_digest().unwrap(), s.digests_b[25]);
}

/// A storage failure in the middle of a reorganization: the old chain is
/// intact, nothing is marked invalid, and the same block succeeds later.
#[test]
fn storage_failure_during_a_reorg_changes_nothing() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    feed(&c, &s.a[..6]);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    assert_eq!(offer(&c, &s.b[..6]), vec![Outcome::SideChain; 6]);
    for (point, skip) in [
        ("reorg/disconnected", 0),
        ("reorg/connected", 0),
        ("reorg/connected", 4),
        ("connect/mid", 2),
        ("commit", 0),
    ] {
        c.hooks.inner.lock().fail_at = Some((point, skip));
        let e = c.process_block(&s.b[6], NOW).unwrap_err();
        assert!(
            matches!(e, ChainError::Storage(StoreError::Injected(p)) if p == point),
            "{point}: {e}"
        );
        assert!(!e.is_permanent() && e.is_local());
        assert_eq!(c.tip(), tip, "{point}");
        assert_eq!(c.state_digest().unwrap(), digest, "{point}");
        c.verify_supply().unwrap();
        for b in &s.b[..7] {
            let rec = c.header_record(&b.hash()).unwrap();
            assert!(
                rec.is_none_or(|r| r.status != STATUS_INVALID),
                "{point}: nothing is marked invalid"
            );
        }
    }
    assert!(c.hooks.inner.lock().fail_at.is_none());
    // The block is stored now; offering it again completes the switch.
    assert_eq!(
        c.process_block(&s.b[6], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 6 }
    );
    assert_eq!(c.state_digest().unwrap(), s.digests_b[27]);
}

/// A simulated write failure in the middle of connecting a block leaves the
/// database at the previous state, also after reopening.
#[test]
fn write_failure_in_the_middle_of_connect_leaves_the_previous_state() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    // The block at height 21 spends, creates, registers nothing yet but has
    // three transactions: the failure hits after their inputs were removed.
    let b = &s.a[0];
    assert_eq!(b.txs.len(), 3);
    for point in ["connect/mid", "connect/end", "commit"] {
        c.hooks.inner.lock().fail_at = Some((point, 0));
        let e = c.process_block(b, NOW).unwrap_err();
        assert!(
            matches!(e, ChainError::Storage(StoreError::Injected(_))),
            "{e}"
        );
        assert_eq!(c.tip(), tip);
        assert_eq!(c.state_digest().unwrap(), digest);
        assert_eq!(c.utxo(&s.reward(5)).unwrap().map(|u| u.height), Some(5));
        assert!(c.header_record(&b.hash()).unwrap().is_none());
        assert!(c.tx_location(&s.txs.t1.txid()).unwrap().is_none());
    }
    c.hooks.inner.lock().fail_at = Some(("connect/mid", 0));
    assert!(c.process_block(b, NOW).is_err());
    drop(c);
    let c = open(d.path());
    assert!(c.open_report().tip_repaired.is_none());
    assert_eq!(c.tip(), tip);
    assert_eq!(c.state_digest().unwrap(), digest);
    c.verify_supply().unwrap();
    assert!(c.verify_integrity(0, 20).unwrap().is_empty());
    feed(&c, &s.a[..1]);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[21]);
}

/// The process dies in the middle of a reorganization. Whatever point the
/// database file is photographed at (everything written so far, or only what
/// was flushed), reopening it gives a consistent chain: the old one until
/// the reorganization has committed, the new one after.
#[test]
fn hard_drop_in_the_middle_of_a_reorg_reopens_consistently() {
    let s = scenario();
    let file = MemBackend::default();
    let c = file.open(StoreOptions::default()).unwrap();
    feed(&c, &s.prefix);
    feed(&c, &s.a[..8]);
    let old_tip = c.tip();
    let old_digest = c.state_digest().unwrap();
    assert_eq!(old_digest, s.digests_a[28]);
    assert_eq!(offer(&c, &s.b[..8]), vec![Outcome::SideChain; 8]);

    // Photograph the file at every step of the reorganization.
    let photos: Arc<Mutex<Vec<Photo>>> = Arc::default();
    {
        let (photos, file) = (photos.clone(), file.clone());
        c.hooks.inner.lock().observer = Some(Box::new(move |point| {
            photos
                .lock()
                .unwrap()
                .push((point, file.written(), file.synced()));
        }));
    }
    assert_eq!(
        c.process_block(&s.b[8], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 8 }
    );
    c.hooks.inner.lock().observer = None;
    let new_digest = c.state_digest().unwrap();
    assert_eq!(new_digest, s.digests_b[29]);
    let after = (file.written(), file.synced());
    drop(c);

    let photos = std::mem::take(&mut *photos.lock().unwrap());
    let points: Vec<&str> = photos.iter().map(|p| p.0).collect();
    assert!(points.contains(&"reorg/disconnected"));
    assert_eq!(
        points.iter().filter(|p| **p == "reorg/connected").count(),
        9
    );
    assert!(points.contains(&"connect/mid") && points.contains(&"commit"));
    // Every photo was taken before the commit: the old chain, exactly.
    for (point, written, synced) in photos {
        for (kind, bytes) in [("killed", written), ("power loss", synced)] {
            let c = MemBackend::from_bytes(bytes)
                .open(StoreOptions::default())
                .unwrap_or_else(|e| panic!("{point}, {kind}: {e}"));
            assert_eq!(c.tip(), old_tip, "{point}, {kind}");
            assert_eq!(c.state_digest().unwrap(), old_digest, "{point}, {kind}");
            assert!(c.open_report().tip_repaired.is_none());
            c.verify_supply().unwrap();
            assert!(c.verify_integrity(0, 28).unwrap().is_empty());
            // And it can still make the switch.
            if point == "reorg/disconnected" {
                let out = offer(&c, &s.b[..9]);
                assert_eq!(out[8], Outcome::Connected { reorg_depth: 8 }, "{out:?}");
                assert_eq!(c.state_digest().unwrap(), new_digest);
            }
        }
    }
    // After the commit: the new chain.
    for bytes in [after.0, after.1] {
        let c = MemBackend::from_bytes(bytes)
            .open(StoreOptions::default())
            .unwrap();
        assert_eq!(c.state_digest().unwrap(), new_digest);
        c.verify_supply().unwrap();
    }
}

/// An outpoint spent on one branch is spendable again on a branch that does
/// not spend it, in both directions; a second spend on the same chain is
/// rejected.
#[test]
fn double_spends_across_blocks_and_branches() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    // Before the fork every reward of the prefix is unspent.
    for h in [5, 10, 15, 20] {
        assert_eq!(c.utxo(&s.reward(h)).unwrap().map(|u| u.reward), Some(true));
    }
    c.check_mempool_tx(&s.txs.t1).unwrap();
    c.check_mempool_tx(&s.txs.t1b).unwrap();
    feed(&c, &s.a[..5]);
    // On branch A: rewards 5 and 15 are spent, 10 and 20 are not.
    let spent_on_a = |c: &Chain| {
        assert!(c.utxo(&s.reward(5)).unwrap().is_none());
        assert!(c.utxo(&s.reward(15)).unwrap().is_none());
        assert!(c.utxo(&s.reward(10)).unwrap().is_some());
        assert!(c.utxo(&s.reward(20)).unwrap().is_some());
        assert_eq!(c.check_mempool_tx(&s.txs.tca), Err(CoreError::MissingInput));
        assert_eq!(c.check_tx_state(&s.txs.t1b), Err(CoreError::MissingInput));
        // What branch B would spend is spendable here, signatures included.
        c.check_mempool_tx(&s.txs.t5).unwrap();
        c.check_mempool_tx(&s.txs.tcb).unwrap();
        assert_eq!(c.tx_height(&s.txs.t1.txid()).unwrap(), Some(21));
        assert_eq!(c.tx_height(&s.txs.t1b.txid()).unwrap(), None);
    };
    spent_on_a(&c);
    // A second spend of the same output in a later block of the same chain.
    let mut mem = s.mem_prefix.clone();
    for b in &s.a[..5] {
        mem.accept(b).unwrap();
    }
    let twice = mem.mine_block_unchecked(s.m, vec![s.txs.t1b.clone()]);
    let e = c.process_block(&twice, NOW).unwrap_err();
    assert!(
        matches!(e, ChainError::Invalid(CoreError::MissingInput)),
        "{e}"
    );
    assert_eq!(
        c.header_record(&twice.hash()).unwrap().unwrap().status,
        STATUS_INVALID
    );
    // Two spends of one output inside one block.
    let both = s
        .mem_prefix
        .mine_block_unchecked(s.m, vec![s.txs.t1.clone(), s.txs.t1b.clone()]);
    let d2 = tempfile::tempdir().unwrap();
    let c2 = open(d2.path());
    feed(&c2, &s.prefix);
    assert!(matches!(
        c2.process_block(&both, NOW),
        Err(ChainError::Invalid(CoreError::DoubleSpend))
    ));
    assert_eq!(c2.state_digest().unwrap(), s.digests_a[20]);

    // Switch to branch B: rewards 5, 10 and 20 are spent there, 15 is not.
    let out = offer(&c, &s.b[..6]);
    assert_eq!(out[5], Outcome::Connected { reorg_depth: 5 });
    let spent_on_b = |c: &Chain| {
        assert!(c.utxo(&s.reward(5)).unwrap().is_none());
        assert!(c.utxo(&s.reward(10)).unwrap().is_none());
        assert!(c.utxo(&s.reward(20)).unwrap().is_none());
        // Spent on A, spendable again here.
        assert_eq!(
            c.utxo(&s.reward(15)).unwrap().unwrap().output,
            s.rewards[&15].1
        );
        c.check_mempool_tx(&s.txs.tca).unwrap();
        assert_eq!(c.check_mempool_tx(&s.txs.t5), Err(CoreError::MissingInput));
        assert_eq!(c.check_tx_state(&s.txs.t1), Err(CoreError::MissingInput));
        assert_eq!(c.tx_height(&s.txs.t1.txid()).unwrap(), None);
        assert_eq!(c.tx_height(&s.txs.t1b.txid()).unwrap(), Some(21));
        // The output `t1` created for alice does not exist on this branch.
        assert_eq!(c.check_tx_state(&s.txs.t3), Err(CoreError::MissingInput));
    };
    spent_on_b(&c);
    assert_eq!(c.state_digest().unwrap(), s.digests_b[26]);
    // And back to branch A.
    let out = offer(&c, &s.a[5..7]);
    assert_eq!(out[1], Outcome::Connected { reorg_depth: 6 });
    spent_on_a(&c);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[27]);
    let tx = c.tx(&s.txs.t3.txid()).unwrap().unwrap();
    assert_eq!(tx.tx, s.txs.t3);
    assert_eq!(
        tx.location,
        TxLocation {
            height: 21,
            block: s.a[0].hash(),
            index: 1
        }
    );
    c.verify_supply().unwrap();
}

/// A name registered on branch A, the same name registered by someone else
/// on branch B: after the switch the record is B's, and switching back
/// restores A's record byte for byte.
#[test]
fn names_follow_the_branch() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    assert!(c.name(NAME).unwrap().is_none());
    feed(&c, &s.a[..10]);
    // Registered at 24 by alice, handed to carol at 26.
    let on_a = c.name(NAME).unwrap().unwrap();
    assert_eq!(on_a.registered, 24);
    assert_eq!(on_a.expiry, 24 + c.params.qid_period);
    assert_eq!(on_a.outpoint.txid, s.txs.tua.txid());
    let info_a = c.name_info(NAME).unwrap().unwrap();
    assert_eq!((info_a.owner, info_a.target), (Some(s.carol), Some(s.dave)));
    assert!(info_a.active && info_a.live);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[30]);

    // Branch B: bob registered the same name at 25.
    let out = offer(&c, &s.b[..11]);
    assert_eq!(out[10], Outcome::Connected { reorg_depth: 10 });
    let on_b = c.name(NAME).unwrap().unwrap();
    assert_ne!(on_b, on_a);
    assert_eq!(on_b.registered, 25);
    assert_eq!(on_b.outpoint.txid, s.txs.trb.txid());
    let info_b = c.name_info(NAME).unwrap().unwrap();
    assert_eq!((info_b.owner, info_b.target), (Some(s.bob), Some(s.bob)));
    assert_eq!(c.state_digest().unwrap(), s.digests_b[31]);
    // The miner of this branch's first block was paid here and only here.
    assert!(c.payouts_at(25).unwrap().iter().any(|p| p.owner == s.n));
    // Alice's registration is not valid here: the name is taken.
    assert!(c.utxo(&on_a.outpoint).unwrap().is_none());

    // Back to A: the record is exactly what it was.
    let out = offer(&c, &s.a[10..12]);
    assert_eq!(out[1], Outcome::Connected { reorg_depth: 11 });
    let again = c.name(NAME).unwrap().unwrap();
    assert_eq!(again.to_bytes(), on_a.to_bytes());
    assert_eq!(c.name_info(NAME).unwrap().unwrap(), info_a);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[32]);
    let page = c.names(0, 10).unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(page.next.is_none());
    assert_eq!(page.items[0].name, NAME);

    // A fork below the registration: the name does not exist at all.
    let report = c.rollback_to(23).unwrap();
    assert_eq!(report.disconnected.len(), 9);
    assert!(c.name(NAME).unwrap().is_none());
    assert_eq!(c.state_digest().unwrap(), s.digests_a[23]);
}
