//! The read-only query API and its snapshot consistency.

use super::support::*;
use crate::types::*;
use crate::{Chain, Snapshot, View};
use qubiqoin_core::consensus::StateView;
use qubiqoin_core::filter::filter_hash;
use qubiqoin_core::reward::RewardView;
use qubiqoin_core::{Block, Hash32};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn store_a(dir: &std::path::Path, n: usize) -> Chain {
    let s = scenario();
    let c = open(dir);
    feed(&c, &s.prefix);
    feed(&c, &s.a[..n]);
    c
}

#[test]
fn the_store_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Chain>();
    shared::<Snapshot>();
    fn sendable<T: Send>() {}
    sendable::<View>();
}

#[test]
fn headers_blocks_transactions_and_filters() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 9);
    let blocks: Vec<&Block> = s.prefix.iter().chain(&s.a[..9]).collect();
    let mut work = c.header_record(&c.genesis_hash()).unwrap().unwrap().work;
    assert_eq!(work, c.genesis.header.difficulty);
    for b in &blocks {
        let (h, hash) = (b.header.height, b.hash());
        assert_eq!(c.main_hash(h).unwrap(), Some(hash));
        assert_eq!(c.header_at(h).unwrap().as_ref(), Some(&b.header));
        assert_eq!(c.block_at(h).unwrap().as_ref(), Some(*b));
        assert_eq!(c.block(&hash).unwrap().as_ref(), Some(*b));
        assert_eq!(
            c.block_and_size_at(h).unwrap().unwrap().1,
            b.to_bytes().len()
        );
        assert!(c.is_main(&hash).unwrap() && c.has_block(&hash).unwrap());
        let rec = c.header_record(&hash).unwrap().unwrap();
        work += b.header.difficulty;
        assert_eq!((rec.work, rec.status), (work, STATUS_VALID));
        assert_eq!(rec.block_status(), BlockStatus::Valid);
        // Every transaction by id, with its block and position.
        for (i, tx) in b.txs.iter().enumerate() {
            let rec = c.tx(&tx.txid()).unwrap().unwrap();
            assert_eq!(rec.tx, *tx);
            assert_eq!(
                rec.location,
                TxLocation {
                    height: h,
                    block: hash,
                    index: i as u32
                }
            );
            assert_eq!(c.tx_location(&tx.txid()).unwrap(), Some(rec.location));
            assert_eq!(c.tx_height(&tx.txid()).unwrap(), Some(h));
        }
        // The filter the header commits to, by height and by hash.
        let f = c.filter_at(h).unwrap().unwrap();
        assert_eq!(filter_hash(&f), b.header.filter_hash);
        assert_eq!(c.filter(&hash).unwrap(), Some(f));
    }
    assert_eq!(c.tip().work, work);
    assert_eq!(c.filter_at(0).unwrap().unwrap(), 0u32.to_le_bytes());
    assert_eq!(c.block_at(0).unwrap().unwrap(), c.genesis);
    // What does not exist is `None`, not an error.
    let nothing: Hash32 = [1; 32];
    assert!(c.block(&nothing).unwrap().is_none());
    assert!(c.header_record(&nothing).unwrap().is_none());
    assert!(c.block_info(&nothing).unwrap().is_none());
    assert!(c.filter(&nothing).unwrap().is_none());
    assert!(c.tx(&nothing).unwrap().is_none());
    assert!(c.block_at(30).unwrap().is_none());
    assert!(c.header_at(30).unwrap().is_none());
    assert!(c.filter_at(30).unwrap().is_none());
    assert!(!c.is_main(&nothing).unwrap() && !c.has_block(&nothing).unwrap());
    assert!(c.share_height(&nothing).unwrap().is_none());
    assert!(c.account(&nothing).unwrap().is_none());
    assert!(c.name(b"nothing").unwrap().is_none());
    assert!(c.name_info(b"nothing").unwrap().is_none());
    // A side-branch block has a body and a header, but no filter or info.
    c.process_block(&s.b[0], NOW).unwrap();
    let side = s.b[0].hash();
    assert_eq!(c.block(&side).unwrap().as_ref(), Some(&s.b[0]));
    assert!(c.filter(&side).unwrap().is_none());
    assert!(c.block_info(&side).unwrap().is_none());
    assert!(c.tx_location(&s.txs.t1b.txid()).unwrap().is_none());

    // Summaries and block info.
    let summaries = c.block_summaries(0, 100).unwrap();
    assert_eq!(summaries.len(), 30);
    assert_eq!(c.block_summaries(28, 100).unwrap().len(), 2);
    assert_eq!(c.block_summaries(5, 3).unwrap().len(), 3);
    for (i, sum) in summaries.iter().enumerate() {
        assert_eq!(sum.height, i as u64);
        assert_eq!(c.main_hash(sum.height).unwrap(), Some(sum.hash));
        assert_eq!(sum.header.hash(), sum.hash);
        let mut info = c.block_info(&sum.hash).unwrap().unwrap();
        let spent = std::mem::take(&mut info.spent);
        assert_eq!(info, sum.info);
        let payouts = c.payouts_at(sum.height).unwrap();
        assert_eq!(info.n_payouts as usize, payouts.len());
        assert_eq!(
            info.payout_total,
            payouts.iter().map(|p| p.value).sum::<u64>()
        );
        assert_eq!(info.subsidy, if i == 0 { 0 } else { 5 * COIN });
        if sum.height == 21 {
            // The outputs of earlier blocks it spent, as they were, in
            // spending order (alice's output lived only inside the block).
            let spent: Vec<_> = spent.into_iter().map(|(o, u)| (o, u.output)).collect();
            assert_eq!(spent, vec![s.rewards[&5].clone(), s.rewards[&15].clone()]);
            assert_eq!((info.n_txs, info.fees), (3, 3 * FEE));
        } else if sum.height != 24 && sum.height != 26 {
            assert!(spent.is_empty());
        }
    }
    // Unspent outputs, the reward state, the names page.
    let utxo = c.utxo(&s.reward(10)).unwrap().unwrap();
    assert_eq!((utxo.height, utxo.reward), (10, true));
    assert_eq!(utxo.output, s.rewards[&10].1);
    assert_eq!(c.pool().unwrap(), c.supply().unwrap().pool);
    let account = c.account(&s.m).unwrap().unwrap();
    assert_eq!(c.due_accounts(10).unwrap(), vec![(s.m, account)]);
    let info = c.payout_info(&s.m).unwrap().unwrap();
    assert_eq!(info.due_height, account.since + 4);
    assert_eq!(c.names(0, 0).unwrap().next, Some(0));
    assert_eq!(c.names(1, 5).unwrap().items.len(), 0);

    // The validation view answers like the queries.
    let view = c.view().unwrap();
    assert_eq!((view.tip_height(), view.tip_hash()), (29, c.tip().hash));
    assert_eq!(view.utxo(&s.reward(10)).unwrap(), Some(utxo));
    assert_eq!(view.utxo(&s.reward(5)).unwrap(), None);
    assert_eq!(view.name(NAME).unwrap(), c.name(NAME).unwrap());
    assert_eq!(view.main_hash(29).unwrap(), Some(c.tip().hash));
    assert_eq!(view.main_hash(30).unwrap(), None);
    assert!(!view.share_seen(&nothing).unwrap());
    assert_eq!(view.pool(), c.pool().unwrap());
    assert_eq!(view.account(&s.m), Some(account));
    assert_eq!(view.account(&nothing), None);
    assert!(!view.failed());
}

/// A snapshot keeps describing the state it was taken at, completely, while
/// the chain behind it reorganizes.
#[test]
fn a_snapshot_is_consistent_across_a_reorganization() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 10);
    let snap = c.snapshot().unwrap();
    let then = snap.tip().unwrap();
    let name_then = snap.name(NAME).unwrap().unwrap();
    let out = offer(&c, &s.b[..11]);
    assert_eq!(out[10], Outcome::Connected { reorg_depth: 10 });
    assert_ne!(c.tip(), then);
    // The old snapshot: branch A at height 30, in every answer.
    assert_eq!(snap.tip().unwrap(), then);
    assert_eq!(snap.state_digest().unwrap(), s.digests_a[30]);
    assert_eq!(snap.supply().unwrap().height, 30);
    snap.verify_supply().unwrap();
    assert_eq!(snap.name(NAME).unwrap(), Some(name_then));
    assert_eq!(snap.main_hash(21).unwrap(), Some(s.a[0].hash()));
    assert_eq!(snap.block_at(25).unwrap().as_ref(), Some(&s.a[4]));
    assert!(snap.utxo(&s.reward(15)).unwrap().is_none());
    assert!(snap.utxo(&s.reward(20)).unwrap().is_some());
    assert_eq!(snap.tx_height(&s.txs.t1.txid()).unwrap(), Some(21));
    assert!(snap.is_main(&s.a[9].hash()).unwrap());
    assert!(snap.verify_integrity(0, 30).unwrap().is_empty());
    // A new snapshot: branch B at height 31.
    let now = c.snapshot().unwrap();
    assert_eq!(now.tip().unwrap(), c.tip());
    assert_eq!(now.state_digest().unwrap(), s.digests_b[31]);
    assert!(now.utxo(&s.reward(15)).unwrap().is_some());
    assert!(now.utxo(&s.reward(20)).unwrap().is_none());
    assert!(!now.is_main(&s.a[9].hash()).unwrap());
}

/// Readers on other threads see one committed state at a time while blocks
/// connect and the chain reorganizes twice.
#[test]
fn readers_see_whole_states_while_the_chain_changes() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = Arc::new(open(d.path()));
    feed(&c, &s.prefix);
    let done = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (c, done) = (c.clone(), done.clone());
            std::thread::spawn(move || {
                let s = scenario();
                let mut seen = std::collections::BTreeSet::new();
                loop {
                    let finished = done.load(Ordering::SeqCst);
                    let snap = c.snapshot().unwrap();
                    let tip = snap.tip().unwrap();
                    let h = tip.height() as usize;
                    let digest = snap.state_digest().unwrap();
                    // Either branch A or branch B at that height: never a
                    // mixture, never a half-applied block.
                    let on_a = s.digests_a.get(h) == Some(&digest);
                    let on_b = s.digests_b.get(h) == Some(&digest);
                    assert!(on_a || on_b, "height {h}");
                    assert!(snap.supply().unwrap().is_balanced());
                    assert_eq!(snap.main_hash(tip.height()).unwrap(), Some(tip.hash));
                    seen.insert((h, on_a));
                    if finished {
                        return seen.len();
                    }
                }
            })
        })
        .collect();
    feed(&c, &s.a[..30]);
    let out = offer(&c, &s.b[..31]);
    assert_eq!(out[30], Outcome::Connected { reorg_depth: 30 });
    let out = offer(&c, &s.a[30..32]);
    assert_eq!(out[1], Outcome::Connected { reorg_depth: 31 });
    done.store(true, Ordering::SeqCst);
    for r in readers {
        assert!(r.join().unwrap() >= 1);
    }
    assert_eq!(c.state_digest().unwrap(), s.digests_a[52]);
}
