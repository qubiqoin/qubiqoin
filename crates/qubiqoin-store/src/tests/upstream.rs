// Derived from Genoryn Krypton (krypton-store/src/tests.rs); see NOTICE.

//! The upstream store tests, ported.
//!
//! Not ported, because what they test no longer exists:
//!
//! * `undoing_a_block_without_new_leaves_keeps_the_anchor` and the anchor
//!   half of `startup_repair_restores_anchor_roots_and_clears_wrong_invalid_marks`
//!   (note-tree anchors);
//! * `coin_registry_follows_reorganizations` (assets); its role is taken by
//!   the name tests in `reorg`;
//! * the note-tree auth-path part of `extend_reopen_and_reorganize`.
//!
//! `a_partition_longer_than_a_thousand_blocks_heals` is covered by
//! `reorg::long_partition_heals_in_both_directions`.

use super::support::*;
use crate::chain::retire_foreign_chain;
use crate::error::ChainError;
use crate::tables::BLOCKS;
use crate::types::*;
use crate::{Chain, StoreError};
use qubiqoin_core::mmr::{self, MmrNode};
use qubiqoin_core::reward::{Account, Payout};
use qubiqoin_core::{Block, CoreError, Hash32, Network, consensus};

#[test]
fn extend_reopen_and_reorganize() {
    let d1 = tempfile::tempdir().unwrap();
    let d2 = tempfile::tempdir().unwrap();
    let a = open(d1.path());
    let b = open(d2.path());
    assert_eq!(a.genesis.hash(), b.genesis.hash());
    assert!(a.open_report().created);

    // Shared prefix of 3 blocks.
    for _ in 0..3 {
        let blk = mine_next(&a, 0);
        assert_eq!(
            a.process_block(&blk, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 }
        );
        assert_eq!(
            b.process_block(&blk, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 }
        );
        assert_eq!(a.process_block(&blk, NOW).unwrap(), Outcome::AlreadyKnown);
    }
    // Fork: A mines 2 blocks, B mines 4 blocks.
    let mut a_branch = vec![];
    for _ in 0..2 {
        let blk = mine_next(&a, 1);
        a.process_block(&blk, NOW).unwrap();
        a_branch.push(blk);
    }
    let mut b_branch = vec![];
    for _ in 0..4 {
        let blk = mine_next(&b, 7);
        b.process_block(&blk, NOW).unwrap();
        b_branch.push(blk);
    }
    let a_digest_before = a.state_digest().unwrap();
    assert_eq!(a.tip().height(), 5);
    let outcomes = offer(&a, &b_branch);
    assert!(
        outcomes.contains(&Outcome::Connected { reorg_depth: 2 }),
        "{outcomes:?}"
    );
    assert_eq!(a.tip().hash, b.tip().hash);
    assert_eq!(a.state_digest().unwrap(), b.state_digest().unwrap());
    assert_ne!(a.state_digest().unwrap(), a_digest_before);

    // Reorg back is impossible with less work; feeding A's old blocks keeps B's chain.
    for blk in &a_branch {
        assert_eq!(a.process_block(blk, NOW).unwrap(), Outcome::AlreadyKnown);
    }
    assert_eq!(a.tip().hash, b.tip().hash);
    // MMR proofs of any block against the tip's header commitment.
    let tip = a.tip();
    for leaf in 0..tip.height() {
        let p = a.mmr_proof(leaf, tip.height()).unwrap().unwrap();
        let hdr = a.header_at(leaf).unwrap().unwrap();
        assert!(mmr::verify(
            &tip.header.mmr_root,
            &MmrNode::leaf(&hdr.hash(), hdr.difficulty),
            &p
        ));
        // And against an earlier header's commitment.
        if leaf < 3 {
            let p = a.mmr_proof(leaf, 3).unwrap().unwrap();
            assert!(mmr::verify(
                &a.header_at(3).unwrap().unwrap().mmr_root,
                &MmrNode::leaf(&hdr.hash(), hdr.difficulty),
                &p
            ));
        }
    }
    assert!(a.mmr_proof(tip.height(), tip.height()).unwrap().is_none());
    assert!(a.mmr_proof(0, tip.height() + 2).unwrap().is_none());
    drop(a);
    let a2 = open(d1.path());
    assert!(!a2.open_report().created);
    assert_eq!(a2.tip().hash, b.tip().hash);
    assert_eq!(a2.tip().work, b.tip().work);
    assert_eq!(a2.state_digest().unwrap(), b.state_digest().unwrap());
    a2.verify_supply().unwrap();
}

#[test]
fn rejects_invalid_blocks_and_orphans() {
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    let blk = mine_next(&c, 0);
    let mut orphan = blk.clone();
    orphan.header.prev = [9; 32];
    assert_eq!(
        c.process_block(&orphan, NOW).unwrap(),
        Outcome::Orphan { missing: [9; 32] }
    );
    let mut bad = blk.clone();
    bad.header.payout_digest[0] ^= 1;
    miner().mine(&mut bad.header);
    assert!(c.process_block(&bad, NOW).is_err());
    assert!(matches!(
        c.process_block(&bad, NOW),
        Err(ChainError::Invalid(CoreError::Invalid(
            "block previously found invalid"
        )))
    ));
    assert_eq!(
        c.header_record(&bad.hash()).unwrap().unwrap().status,
        STATUS_INVALID
    );
    assert!(!c.has_block(&bad.hash()).unwrap());
    // A child of an invalid block is refused and not stored.
    assert_eq!(
        c.process_block(&blk, NOW).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    assert_eq!(c.tip().height(), 1);
}

#[test]
fn database_from_another_genesis_is_set_aside() {
    let d = tempfile::tempdir().unwrap();
    {
        let c = open(d.path());
        let blk = mine_next(&c, 0);
        c.process_block(&blk, NOW).unwrap();
        assert_eq!(c.tip().height(), 1);
    }
    let aside = retire_foreign_chain(d.path(), &[7; 32]).unwrap().unwrap();
    assert!(aside.exists(), "moved, not deleted");
    assert!(!d.path().join("chain.redb").exists());
    let retired: Vec<_> = std::fs::read_dir(d.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".redb.retired"))
        .collect();
    assert_eq!(retired.len(), 1);
    let c = open(d.path());
    assert_eq!(c.tip().height(), 0);
    drop(c);
    let genesis = consensus::genesis_block(&Network::Devnet.params()).hash();
    assert!(retire_foreign_chain(d.path(), &genesis).unwrap().is_none());
    assert!(d.path().join("chain.redb").exists());
    // The same through `open`: a devnet directory opened as testnet.
    let c = Chain::open_with(d.path(), Network::Testnet, opts()).unwrap();
    assert_eq!(c.tip().height(), 0);
    assert!(c.open_report().created);
    assert_eq!(c.open_report().notes.len(), 1);
    drop(c);
    let retired = std::fs::read_dir(d.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".redb.retired"))
        .count();
    assert_eq!(retired, 2, "nothing was deleted");
    // Mainnet has no genesis yet.
    assert!(matches!(
        Chain::open(d.path(), Network::Mainnet),
        Err(StoreError::Config(_))
    ));
}

#[test]
fn relayed_block_with_altered_body_does_not_poison_its_header() {
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    for _ in 0..2 {
        let b = mine_next(&c, 0);
        c.process_block(&b, NOW).unwrap();
    }
    let s = mine_share(&c, owner(2), 1);
    let genuine = mine_with(&c, owner(1), vec![s], vec![], 0);
    assert_eq!(genuine.shares.len(), 1);
    // Same header (valid proof of work), body stripped by a relaying peer.
    let mut altered = genuine.clone();
    altered.shares.clear();
    assert_eq!(altered.hash(), genuine.hash());
    assert!(matches!(
        c.process_block(&altered, NOW),
        Err(ChainError::Invalid(_))
    ));
    assert!(
        c.header_record(&genuine.hash())
            .unwrap()
            .is_none_or(|r| r.status != STATUS_INVALID),
        "header must not be remembered as invalid"
    );
    assert_eq!(
        c.process_block(&genuine, NOW).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    assert_eq!(c.tip().hash, genuine.hash());
}

/// Upstream cleared wrongly set invalid marks once at startup. Here that is
/// an explicit operation (no release has the fault that needed it).
#[test]
fn invalid_marks_persist_and_can_be_reset() {
    let d = tempfile::tempdir().unwrap();
    let side = {
        let c = open(d.path());
        for _ in 0..2 {
            let b = mine_next(&c, 0);
            c.process_block(&b, NOW).unwrap();
        }
        // Two valid blocks at height 3; the first seen stays main.
        let main3 = mine_next(&c, 0);
        let side = mine_next(&c, 5);
        assert_eq!(
            c.process_block(&main3, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 }
        );
        assert_eq!(c.process_block(&side, NOW).unwrap(), Outcome::SideChain);
        c.mark_invalid(&[(side.hash(), None)]).unwrap();
        assert!(c.process_block(&side, NOW).is_err());
        side
    };
    // The mark survives a restart.
    let c = open(d.path());
    assert_eq!(
        c.header_record(&side.hash()).unwrap().unwrap().status,
        STATUS_INVALID
    );
    assert!(!c.has_block(&side.hash()).unwrap());
    assert_eq!(c.reset_invalid_marks().unwrap(), 1);
    assert_eq!(c.reset_invalid_marks().unwrap(), 0);
    let rec = c.header_record(&side.hash()).unwrap().unwrap();
    assert_eq!(rec.status, STATUS_UNVERIFIED);
    assert_eq!(rec.block_status(), BlockStatus::Unverified);
    assert_eq!(c.process_block(&side, NOW).unwrap(), Outcome::SideChain);
    assert!(c.has_block(&side.hash()).unwrap());
}

#[test]
fn reorganization_with_a_missing_body_leaves_the_chain_untouched() {
    let d1 = tempfile::tempdir().unwrap();
    let d2 = tempfile::tempdir().unwrap();
    let a = open(d1.path());
    let b = open(d2.path());
    for _ in 0..2 {
        let blk = mine_next(&a, 0);
        a.process_block(&blk, NOW).unwrap();
        b.process_block(&blk, NOW).unwrap();
    }
    let blk = mine_next(&a, 1);
    a.process_block(&blk, NOW).unwrap();
    let branch: Vec<Block> = (0..3)
        .map(|_| {
            let blk = mine_next(&b, 9);
            b.process_block(&blk, NOW).unwrap();
            blk
        })
        .collect();
    let tip = a.tip().hash;
    let digest = a.state_digest().unwrap();
    a.process_block(&branch[0], NOW).unwrap();
    a.raw_put(BLOCKS, &branch[0].hash(), None);
    // The second block already carries more work: the reorganization stops
    // at the missing body before anything is disconnected.
    assert_eq!(
        a.process_block(&branch[1], NOW).unwrap(),
        Outcome::Orphan {
            missing: branch[0].hash()
        }
    );
    let out = a.process_block(&branch[2], NOW).unwrap();
    assert_eq!(
        out,
        Outcome::Orphan {
            missing: branch[0].hash()
        }
    );
    assert_eq!(a.tip().hash, tip, "nothing was disconnected");
    assert_eq!(a.state_digest().unwrap(), digest);
    // Once the body arrives again the heavier branch wins.
    a.process_block(&branch[0], NOW).unwrap();
    let next = mine_next(&b, 9);
    b.process_block(&next, NOW).unwrap();
    assert!(matches!(
        a.process_block(&next, NOW).unwrap(),
        Outcome::Connected { .. }
    ));
    assert_eq!(a.tip().hash, b.tip().hash);
    assert_eq!(a.state_digest().unwrap(), b.state_digest().unwrap());
}

fn reward_state(c: &Chain, owners: &[Hash32]) -> (u64, Vec<Option<Account>>, Vec<Vec<Payout>>) {
    let tip = c.tip().height();
    (
        c.pool().unwrap(),
        owners.iter().map(|o| c.account(o).unwrap()).collect(),
        (0..=tip).map(|h| c.payouts_at(h).unwrap()).collect(),
    )
}

#[test]
fn shares_rewards_and_reorgs_are_exact() {
    let d1 = tempfile::tempdir().unwrap();
    let d2 = tempfile::tempdir().unwrap();
    let d3 = tempfile::tempdir().unwrap();
    let a = open(d1.path());
    let b = open(d2.path());
    let (fa, fb, sh) = (owner(11), owner(12), owner(13));
    let owners = [fa, fb, sh];
    let mut common = vec![];
    for i in 0..6 {
        let s = mine_share(&a, sh, i);
        assert!(a.check_share(&s).is_ok());
        assert!(a.share_includable(&s).unwrap());
        let blk = mine_with(&a, fa, vec![s.clone()], vec![], 0);
        assert_eq!(blk.shares, vec![s.clone()]);
        a.process_block(&blk, NOW).unwrap();
        b.process_block(&blk, NOW).unwrap();
        assert_eq!(a.share_height(&s.hash()).unwrap(), Some(blk.header.height));
        assert!(
            a.check_share(&s).is_err(),
            "credited shares are not accepted again"
        );
        assert!(!a.share_includable(&s).unwrap());
        a.verify_supply().unwrap();
        common.push(blk);
    }
    // Fork: A extends with shares; B extends further without them and wins.
    for i in 0..3 {
        let s = mine_share(&a, sh, 100 + i);
        let blk = mine_with(&a, fa, vec![s], vec![], 1);
        a.process_block(&blk, NOW).unwrap();
    }
    let mut b_branch = vec![];
    for _ in 0..5 {
        let blk = mine_with(&b, fb, vec![], vec![], 7);
        b.process_block(&blk, NOW).unwrap();
        b_branch.push(blk);
    }
    for blk in &b_branch {
        a.process_block(blk, NOW).unwrap();
    }
    assert_eq!(a.tip().hash, b.tip().hash);
    assert_eq!(reward_state(&a, &owners), reward_state(&b, &owners));
    // A chain built straight along the winning branch has exactly the same state.
    let c = open(d3.path());
    for blk in common.iter().chain(&b_branch) {
        c.process_block(blk, NOW).unwrap();
    }
    assert_eq!(reward_state(&a, &owners), reward_state(&c, &owners));
    assert_eq!(a.state_digest().unwrap(), c.state_digest().unwrap());
    // Payouts happened; every coin is in the pool, an account or an output.
    let paid: u64 = (0..=c.tip().height())
        .flat_map(|h| c.payouts_at(h).unwrap())
        .map(|p| p.value)
        .sum();
    assert!(paid > 0);
    let unpaid = c.pool().unwrap()
        + owners
            .iter()
            .filter_map(|o| c.account(o).unwrap())
            .map(|a| a.amount)
            .sum::<u64>();
    let supply = c.verify_supply().unwrap();
    assert_eq!(paid + unpaid, supply.issued, "rewards are conserved");
    assert_eq!(supply.utxo_total, paid, "no reward output was spent");
    assert_eq!(supply.height, c.tip().height());
    assert_eq!(c.supply().unwrap(), supply);
    // The last block's payouts, if any, are immature (devnet maturity 2).
    let last: u64 = c
        .payouts_at(c.tip().height())
        .unwrap()
        .iter()
        .map(|p| p.value)
        .sum();
    assert_eq!(supply.immature_rewards, last);
    // The payout queue and one account's place in it.
    let due = c.due_accounts(10).unwrap();
    for (i, (o, acc)) in due.iter().enumerate() {
        let info = c.payout_info(o).unwrap().unwrap();
        assert_eq!(info.account, *acc);
        assert_eq!(info.queue_position, i as u64);
        assert_eq!(info.due_height, acc.since + c.params.payout_interval);
    }
    assert!(c.payout_info(&owner(99)).unwrap().is_none());
}

#[test]
fn a_cheap_chain_seen_first_does_not_strand_the_node() {
    // The 1.0.53 audit's proof of concept: a short branch that lowers its own difficulty
    // reaches the victim first; the honest chain must still win once it arrives.
    let (d1, d2, d3) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let honest = open(d1.path());
    let attacker = open(d2.path());
    let victim = open(d3.path());
    let good = mine_run(&honest, 150, 60);
    let cheap = mine_run(&attacker, 120, 3_660);
    assert!(attacker.tip().header.difficulty * 16 < honest.tip().header.difficulty);
    assert!(attacker.tip().work < honest.tip().work);
    for b in &cheap {
        victim.process_block(b, NOW).unwrap();
    }
    assert_eq!(victim.tip().hash, attacker.tip().hash);
    for b in &good {
        victim.process_block(b, NOW).unwrap();
    }
    assert_eq!(victim.tip().hash, honest.tip().hash, "on the honest chain");
    assert_eq!(
        victim.state_digest().unwrap(),
        honest.state_digest().unwrap()
    );
    // The cheap branch cannot take it back.
    for b in &cheap {
        victim.process_block(b, NOW).unwrap();
    }
    assert_eq!(victim.tip().hash, honest.tip().hash);
    // Nor can more cheap blocks: far below the tip's difficulty, they are not even stored
    // (and what builds on them has no parent here).
    let more = mine_run(&attacker, 5, 3_660);
    for (k, b) in more.iter().enumerate() {
        let out = victim.process_block(b, NOW).unwrap();
        if k == 0 {
            assert_eq!(out, Outcome::SideChain);
        } else {
            assert!(matches!(out, Outcome::Orphan { .. }), "{out:?}");
        }
        assert!(!victim.has_block(&b.hash()).unwrap());
    }
    assert_eq!(victim.tip().hash, honest.tip().hash);
}

#[test]
fn full_nodes_keep_the_release_checkpoint() {
    let (d1, d2, d3, d4, d5) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let mut ours = open(d1.path());
    let other = open(d2.path());
    let mut control = open(d3.path());
    for blk in mine_run(&ours, 3, 60) {
        other.process_block(&blk, NOW).unwrap();
        control.process_block(&blk, NOW).unwrap();
    }
    let mine = mine_run(&ours, 7, 60);
    for blk in &mine {
        control.process_block(blk, NOW).unwrap();
    }
    // Another branch from block 3, heavier than ours.
    let theirs = mine_run(&other, 9, 61);
    assert!(other.tip().work > ours.tip().work);
    let cp_hash = ours.main_hash(5).unwrap().unwrap();
    let cp = qubiqoin_core::params::Checkpoint {
        height: 5,
        hash: Box::leak(hex::encode(cp_hash).into_boxed_str()),
        difficulty: ours.header_at(5).unwrap().unwrap().difficulty,
        work: ours.header_record(&cp_hash).unwrap().unwrap().work,
    };
    ours.params.checkpoint = Some(cp);
    let tip = ours.tip().hash;
    for blk in &theirs {
        let out = ours.process_block(blk, NOW).unwrap();
        if blk.header.height == 4 {
            // It leaves the main chain below the checkpoint: not stored.
            assert_eq!(out, Outcome::SideChain);
        } else {
            // So what builds on it has no parent here.
            assert!(matches!(out, Outcome::Orphan { .. }), "{out:?}");
        }
        assert!(!ours.has_block(&blk.hash()).unwrap());
    }
    assert_eq!(
        ours.tip().hash,
        tip,
        "the heavier branch without the checkpoint is not followed"
    );
    // Another block at the checkpoint's height, on our own block 4: refused as invalid.
    let fork5 = open(d5.path());
    for h in 1..=4 {
        fork5
            .process_block(&ours.block_at(h).unwrap().unwrap(), NOW)
            .unwrap();
    }
    let at_cp = mine_next(&fork5, 1);
    assert_eq!(at_cp.header.height, 5);
    assert!(matches!(
        ours.process_block(&at_cp, NOW),
        Err(ChainError::Invalid(_))
    ));
    assert!(!ours.has_block(&at_cp.hash()).unwrap());
    // Without the checkpoint the same blocks are followed (they carry more work).
    for blk in &theirs {
        control.process_block(blk, NOW).unwrap();
    }
    assert_eq!(control.tip().hash, other.tip().hash);
    // A node that followed that branch before this release goes back to the checkpoint's
    // chain once it hears it, and does not extend the other branch any more.
    control.params.checkpoint = Some(cp);
    assert!(!control.main_has_checkpoint().unwrap());
    let stranded_tip = control.tip().hash;
    for blk in &mine {
        control.process_block(blk, NOW).unwrap();
    }
    assert_eq!(control.tip().hash, stranded_tip, "ours is lighter so far");
    let more = mine_run(&ours, 3, 60);
    for blk in &more {
        control.process_block(blk, NOW).unwrap();
    }
    assert_eq!(
        control.tip().hash,
        ours.tip().hash,
        "back on the checkpoint's chain"
    );
    assert!(control.main_has_checkpoint().unwrap());
    let next = mine_next(&other, 0);
    assert!(
        control.process_block(&next, NOW).is_err(),
        "the other branch stays refused"
    );
    // A fresh node can still sync the checkpoint's chain from genesis.
    let mut fresh = open(d4.path());
    fresh.params.checkpoint = Some(cp);
    for h in 1..=ours.tip().height() {
        let blk = ours.block_at(h).unwrap().unwrap();
        assert_eq!(
            fresh.process_block(&blk, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 }
        );
    }
    assert_eq!(fresh.tip().hash, ours.tip().hash);
}

/// Locator and `hashes_after` as the sync protocol uses them.
#[test]
fn locator_and_hashes_after() {
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    let blocks = mine_run(&c, 40, 60);
    let loc = c.locator().unwrap();
    assert_eq!(loc[0], c.tip().hash);
    assert_eq!(*loc.last().unwrap(), c.genesis_hash());
    assert!(loc.len() < 20);
    // Recent hashes one by one, then sparser.
    for (i, h) in loc.iter().take(10).enumerate() {
        assert_eq!(*h, c.main_hash(40 - i as u64).unwrap().unwrap());
    }
    let after = c.hashes_after(&[blocks[9].hash()], 5).unwrap();
    assert_eq!(
        after,
        blocks[10..15].iter().map(Block::hash).collect::<Vec<_>>()
    );
    // An unknown locator entry is skipped; with none known, from genesis.
    let after = c.hashes_after(&[[5; 32], blocks[37].hash()], 100).unwrap();
    assert_eq!(after.len(), 2);
    assert_eq!(c.hashes_after(&[[5; 32]], 3).unwrap()[0], c.genesis_hash());
    assert_eq!(c.headers_range(38, 10).unwrap().len(), 3);
    assert_eq!(c.recent_history(5).unwrap().len(), 5);
    assert_eq!(
        c.mtp().unwrap(),
        consensus::median_time_past(&c.recent_history(91).unwrap())
    );
}
