//! Corruption, supply accounting, read-error propagation and side-branch
//! bounds.

use super::support::*;
use crate::error::ChainError;
use crate::tables::*;
use crate::types::*;
use crate::{Chain, StoreError};
use qubiqoin_core::emission::issued_through;
use qubiqoin_core::reward::Account;
use qubiqoin_core::testutil::{TestRng, pay};
use qubiqoin_core::{Block, CoreError, Network};
use std::path::Path;

/// A store holding the prefix and the first `n` blocks of branch A.
fn store_a(dir: &Path, n: usize) -> Chain {
    let s = scenario();
    let c = open(dir);
    feed(&c, &s.prefix);
    feed(&c, &s.a[..n]);
    c
}

// ---- corruption ------------------------------------------------------------

/// A flipped byte in a stored block body: detected on read and by the
/// integrity scan; recovery rolls back to the height below it using the undo
/// records, marks the body missing, and the node's re-download restores the
/// chain.
#[test]
fn a_corrupt_block_body_is_detected_and_recovered() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 20);
    let digest = c.state_digest().unwrap();
    assert!(c.verify_integrity(0, u64::MAX).unwrap().is_empty());
    let hash = c.main_hash(30).unwrap().unwrap();
    c.raw_flip(BLOCKS, &hash, 123);

    // Reading it is an error, never another block and never "not found".
    for r in [c.block_at(30), c.block(&hash)] {
        assert!(
            matches!(
                r,
                Err(StoreError::Corrupt {
                    what: "block body",
                    ..
                })
            ),
            "{r:?}"
        );
    }
    assert!(c.block_and_size_at(30).unwrap_err().is_corruption());
    // The consensus state does not depend on the body.
    assert_eq!(c.state_digest().unwrap(), digest);
    let issue = IntegrityIssue {
        height: 30,
        hash,
        kind: IssueKind::BodyCorrupt,
    };
    assert_eq!(c.verify_integrity(0, u64::MAX).unwrap(), vec![issue]);
    assert!(c.verify_integrity(31, 40).unwrap().is_empty());

    let report = c.recover(30).unwrap();
    assert_eq!((report.from_height, report.to_height), (40, 29));
    assert_eq!(report.disconnected.len(), 11);
    assert_eq!(report.disconnected[0].height, 40);
    assert_eq!(report.missing_bodies, vec![BlockRef { height: 30, hash }]);
    assert_eq!(report.notes.len(), 1);
    assert_eq!(c.tip().height(), 29);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[29]);
    c.verify_supply().unwrap();
    assert!(c.verify_integrity(0, u64::MAX).unwrap().is_empty());
    // The bad body is gone, so the node asks for it again; the good bodies
    // above it are kept.
    assert!(!c.has_block(&hash).unwrap());
    assert_eq!(
        c.header_record(&hash).unwrap().unwrap().status,
        STATUS_UNVERIFIED
    );
    for b in &s.a[10..20] {
        assert!(c.has_block(&b.hash()).unwrap());
    }
    // It holds after a restart, and the re-download restores the chain.
    drop(c);
    let c = open(d.path());
    assert_eq!(c.tip().height(), 29);
    feed(&c, &s.a[9..20]);
    assert_eq!(c.state_digest().unwrap(), digest);
    assert_eq!(c.block_at(30).unwrap().unwrap(), s.a[9]);
}

/// A main-chain body that went missing is taken back without a rollback
/// when the node offers the block again; a wrong body for that header is
/// not.
#[test]
fn a_missing_main_chain_body_is_restored_in_place() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 10);
    let digest = c.state_digest().unwrap();
    let block = &s.a[0];
    c.raw_put(BLOCKS, &block.hash(), None);
    assert!(c.block_at(21).unwrap().is_none());
    assert_eq!(
        c.verify_integrity(0, 30).unwrap()[0].kind,
        IssueKind::BodyMissing
    );
    // The header with another body (its transactions stripped).
    let mut stripped = block.clone();
    stripped.txs.clear();
    assert!(matches!(
        c.process_block(&stripped, NOW),
        Err(ChainError::Invalid(_))
    ));
    assert!(!c.has_block(&block.hash()).unwrap());
    assert_eq!(
        c.header_record(&block.hash()).unwrap().unwrap().status,
        STATUS_VALID
    );
    assert_eq!(c.process_block(block, NOW).unwrap(), Outcome::AlreadyKnown);
    assert_eq!(c.block_at(21).unwrap().as_ref(), Some(block));
    assert_eq!(c.tip().height(), 30);
    assert_eq!(c.state_digest().unwrap(), digest);
    assert!(c.verify_integrity(0, 30).unwrap().is_empty());
}

/// A flipped byte in an undo record: detected; the state is unaffected; but
/// nothing below that block can be reached any more, so rollback, recovery
/// and a reorganization across it all refuse without changing anything, and
/// recovery says a resync is required.
#[test]
fn a_corrupt_undo_record_requires_a_resync() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 20);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    let hash = c.main_hash(30).unwrap().unwrap();
    c.raw_flip(UNDO, &hash, 77);

    assert_eq!(
        c.verify_integrity(0, u64::MAX).unwrap(),
        vec![IntegrityIssue {
            height: 30,
            hash,
            kind: IssueKind::UndoCorrupt
        }]
    );
    assert!(c.block_info(&hash).unwrap_err().is_corruption());
    assert_eq!(c.state_digest().unwrap(), digest);
    c.verify_supply().unwrap();
    // New blocks still connect: the damage is behind the tip.
    assert_eq!(c.block_at(30).unwrap().unwrap(), s.a[9]);

    // A heavier branch that forks below the damaged record.
    assert_eq!(offer(&c, &s.b[..20]), vec![Outcome::SideChain; 20]);
    let e = c.process_block(&s.b[20], NOW).unwrap_err();
    assert!(
        matches!(
            e,
            ChainError::Storage(StoreError::Corrupt {
                what: "undo record",
                height: Some(30),
                ..
            })
        ),
        "{e}"
    );
    assert!(!e.is_permanent());
    assert_eq!(c.tip(), tip);
    assert_eq!(c.state_digest().unwrap(), digest);
    for b in &s.b[..21] {
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED
        );
    }

    for h in [30, 12, 1] {
        let e = c.recover(h).unwrap_err();
        assert!(matches!(e, StoreError::ResyncRequired(_)), "{e}");
        assert!(e.is_corruption());
    }
    assert!(matches!(
        c.rollback_to(29),
        Err(StoreError::ResyncRequired(_))
    ));
    assert_eq!(c.tip(), tip, "a refused rollback changes nothing");
    assert_eq!(c.state_digest().unwrap(), digest);
    // Above the damaged record the chain can still be rolled back.
    let report = c.rollback_to(30).unwrap();
    assert_eq!(report.disconnected.len(), 10);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[30]);
    assert!(matches!(c.recover(30), Err(StoreError::ResyncRequired(_))));
    assert_eq!(c.tip().height(), 30);

    // What the node does then: the database is set aside, never deleted,
    // and a new one starts from genesis.
    drop(c);
    let aside = Chain::set_aside(d.path()).unwrap().unwrap();
    assert!(aside.exists());
    assert!(std::fs::metadata(&aside).unwrap().len() > 0);
    assert!(Chain::set_aside(d.path()).unwrap().is_none());
    let c = open(d.path());
    assert!(c.open_report().created);
    assert_eq!(c.tip().height(), 0);
}

/// A corrupt body of a side-branch block: the reorganization that needs it
/// changes nothing, the body is dropped and asked for again.
#[test]
fn a_corrupt_side_branch_body_is_asked_for_again() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 5);
    let tip = c.tip();
    assert_eq!(offer(&c, &s.b[..5]), vec![Outcome::SideChain; 5]);
    c.raw_flip(BLOCKS, &s.b[2].hash(), 40);
    assert_eq!(
        c.process_block(&s.b[5], NOW).unwrap(),
        Outcome::Orphan {
            missing: s.b[2].hash()
        }
    );
    assert_eq!(c.tip(), tip);
    assert!(!c.has_block(&s.b[2].hash()).unwrap());
    assert_eq!(
        c.header_record(&s.b[2].hash()).unwrap().unwrap().status,
        STATUS_UNVERIFIED
    );
    assert_eq!(c.process_block(&s.b[2], NOW).unwrap(), Outcome::SideChain);
    assert_eq!(
        c.process_block(&s.b[5], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 5 }
    );
    assert_eq!(c.state_digest().unwrap(), s.digests_b[26]);
}

/// A stored copy of a block that no longer verifies is replaced by the
/// validated bytes when the block is offered again and connects.
#[test]
fn a_corrupt_stored_body_is_replaced_when_the_block_connects() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 2);
    c.rollback_to(FORK).unwrap();
    let block = &s.a[0];
    c.raw_flip(BLOCKS, &block.hash(), 2_000);
    assert!(c.block(&block.hash()).unwrap_err().is_corruption());
    assert_eq!(
        c.process_block(block, NOW).unwrap(),
        Outcome::Connected { reorg_depth: 0 }
    );
    assert_eq!(c.block_at(21).unwrap().as_ref(), Some(block));
    assert!(c.verify_integrity(0, 21).unwrap().is_empty());
    assert_eq!(c.state_digest().unwrap(), s.digests_a[21]);
}

/// A damaged tip pointer is detected at open and restored from the
/// main-chain index, which is reported.
#[test]
fn a_corrupt_tip_pointer_is_repaired_at_open() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 10);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    let good = c.raw_get(META, META_TIP).unwrap();
    let other = c.main_hash(25).unwrap().unwrap();
    let damages: Vec<Option<Vec<u8>>> = vec![
        // One flipped bit.
        Some({
            let mut v = good.clone();
            v[7] ^= 4;
            v
        }),
        // A wrong length.
        Some(vec![1, 2, 3]),
        Some(Vec::new()),
        // Gone.
        None,
        // Another block of the main chain.
        Some(other.to_vec()),
        // A side-branch block.
        Some(s.b[0].hash().to_vec()),
    ];
    let mut c = c;
    c.process_block(&s.b[0], NOW).unwrap();
    for (i, damage) in damages.into_iter().enumerate() {
        c.raw_put(META, META_TIP, damage.as_deref());
        // Queries that start from the tip pointer fail; they do not answer
        // from a wrong tip.
        assert!(c.snapshot().unwrap().tip().is_err(), "damage {i}");
        assert!(c.state_digest().is_err(), "damage {i}");
        assert!(c.verify_supply().is_err(), "damage {i}");
        drop(c);
        c = open(d.path());
        assert_eq!(
            c.open_report().tip_repaired,
            Some(BlockRef {
                height: 30,
                hash: tip.hash
            }),
            "damage {i}"
        );
        assert_eq!(c.open_report().notes.len(), 1);
        assert_eq!(c.tip(), tip, "damage {i}");
        assert_eq!(c.state_digest().unwrap(), digest, "damage {i}");
        c.verify_supply().unwrap();
        // The repair is written back: the next open finds nothing to do.
        drop(c);
        c = open(d.path());
        assert!(c.open_report().tip_repaired.is_none());
        assert_eq!(c.raw_get(META, META_TIP).unwrap(), good);
    }
    feed(&c, &s.a[10..12]);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[32]);
}

/// Damage the consistency check at open cannot repair is answered with
/// `ResyncRequired`, and the database file is left where it is.
#[test]
fn inconsistent_databases_are_refused_at_open() {
    type Damage = fn(&Chain);
    let damages: [(&str, Damage); 8] = [
        ("MMR node removed", |c| {
            c.raw_remove_u64(MMR, qubiqoin_core::mmr::node_count(31) - 1)
        }),
        ("main-chain entry removed", |c| c.raw_remove_u64(MAIN, 30)),
        ("supply totals changed", |c| {
            c.raw_flip(META, META_TOTALS, 0)
        }),
        ("pool changed", |c| c.raw_flip(META, META_POOL, 1)),
        ("pool removed", |c| c.raw_put(META, META_POOL, None)),
        ("tip header record damaged", |c| {
            c.raw_flip(HEADERS, &c.tip().hash, 90)
        }),
        ("tip header record removed", |c| {
            c.raw_put(HEADERS, &c.tip().hash, None)
        }),
        ("node mode unreadable", |c| {
            c.raw_put(META, META_MODE, Some(&[9, 9]))
        }),
    ];
    for (what, damage) in damages {
        let d = tempfile::tempdir().unwrap();
        let c = store_a(d.path(), 10);
        damage(&c);
        drop(c);
        let size = std::fs::metadata(d.path().join("chain.redb"))
            .unwrap()
            .len();
        match Chain::open_with(d.path(), Network::Devnet, opts()) {
            Err(StoreError::ResyncRequired(detail)) => assert!(!detail.is_empty()),
            Err(e) => panic!("{what}: unexpected error {e}"),
            Ok(_) => panic!("{what}: the damaged database was opened"),
        }
        assert!(d.path().join("chain.redb").exists(), "{what}: not deleted");
        assert!(
            std::fs::metadata(d.path().join("chain.redb"))
                .unwrap()
                .len()
                >= size
        );
    }
    // A database of another schema version is refused, not reinterpreted.
    let d = tempfile::tempdir().unwrap();
    let c = store_a(d.path(), 1);
    c.raw_put(META, META_SCHEMA, Some(&99u32.to_le_bytes()));
    drop(c);
    assert!(matches!(
        Chain::open_with(d.path(), Network::Devnet, opts()),
        Err(StoreError::Config(_))
    ));
}

/// Random single-bit damage anywhere in the database: whatever the store
/// then does (refuse to open, report corruption, carry on), it does not
/// panic, and damage to a checksummed record never passes unnoticed.
#[test]
fn random_damage_never_panics() {
    let s = scenario();
    let base = tempfile::tempdir().unwrap();
    let c = store_a(base.path(), 12);
    offer(&c, &s.b[..6]);
    let tables: Vec<(&str, BytesDef)> = vec![
        ("headers", HEADERS),
        ("blocks", BLOCKS),
        ("undo", UNDO),
        ("meta", META),
        ("txindex", TXINDEX),
        ("shares", SHARES),
        ("accounts", ACCOUNTS),
        ("due", DUE),
        ("utxos", UTXOS),
        ("names", NAMES),
        ("filters", FILTERS),
        ("side", SIDE),
    ];
    let dumps: Vec<Vec<(Vec<u8>, Vec<u8>)>> = tables.iter().map(|(_, t)| c.raw_dump(*t)).collect();
    let good_digest = c.state_digest().unwrap();
    drop(c);
    let mut rng = TestRng(0x51_0BE5);
    let (mut refused, mut detected, mut unnoticed) = (0, 0, 0);
    for round in 0..72 {
        let ti = round % tables.len();
        let (name, def) = tables[ti];
        let entries = &dumps[ti];
        if entries.is_empty() {
            continue;
        }
        let (key, value) = &entries[rng.below(entries.len() as u64) as usize];
        let d = tempfile::tempdir().unwrap();
        std::fs::copy(base.path().join("chain.redb"), d.path().join("chain.redb")).unwrap();
        // Damage one entry: flip a bit of the value, or of the key.
        {
            let db = redb::Database::create(d.path().join("chain.redb")).unwrap();
            let w = db.begin_write().unwrap();
            {
                let mut t = w.open_table(def).unwrap();
                if value.is_empty() || round % 5 == 4 {
                    let mut k = key.clone();
                    let i = rng.below(k.len() as u64) as usize;
                    k[i] ^= 1 << rng.below(8);
                    t.remove(key.as_slice()).unwrap();
                    t.insert(k.as_slice(), value.as_slice()).unwrap();
                } else {
                    let mut v = value.clone();
                    let i = rng.below(v.len() as u64) as usize;
                    v[i] ^= 1 << rng.below(8);
                    t.insert(key.as_slice(), v.as_slice()).unwrap();
                }
            }
            w.commit().unwrap();
        }
        let c = match Chain::open_with(d.path(), Network::Devnet, opts()) {
            Ok(c) => c,
            Err(e) => {
                assert!(
                    matches!(e, StoreError::ResyncRequired(_) | StoreError::Config(_)),
                    "{name}: {e}"
                );
                refused += 1;
                continue;
            }
        };
        // Everything a node does with a store. Errors are fine; panics are not.
        let tip = c.tip().height();
        let digest = c.state_digest();
        let supply = c.verify_supply();
        let issues = c.verify_integrity(0, u64::MAX);
        for h in 0..=tip {
            let _ = c.block_at(h);
            let _ = c.filter_at(h);
            let _ = c.header_at(h);
            let _ = c.payouts_at(h);
            let _ = c.mmr_proof(h, tip);
        }
        let _ = c.block_summaries(0, 100);
        let _ = c.names(0, 10);
        let _ = c.due_accounts(100);
        let _ = c.locator();
        let _ = c.check_tx_state(&s.txs.t5);
        let _ = c.template(s.m, vec![], vec![s.txs.t5.clone()], NOW);
        let next = c.process_block(&s.a[12], NOW);
        let reorg: Vec<_> = s.b[..15].iter().map(|b| c.process_block(b, NOW)).collect();
        let rolled = c.rollback_to(tip.saturating_sub(8));
        let noticed = digest.as_ref().is_ok_and(|d| *d != good_digest)
            || digest.is_err()
            || supply.is_err()
            || issues.as_ref().is_ok_and(|i| !i.is_empty())
            || issues.is_err()
            || next.is_err()
            || reorg.iter().any(|r| r.is_err())
            || rolled.is_err();
        if noticed {
            detected += 1;
        } else {
            unnoticed += 1;
            // What may pass without an error from these operations:
            // * the transaction index and the side-branch bookkeeping
            //   (derived data without checksums);
            // * meta entries the open repairs (tip pointer, genesis marker,
            //   pruning marker, side counters);
            // * the body of a side-branch block: the reorganization that
            //   needs it drops it and asks for it again (`Orphan`);
            // * the header record of a side-branch block that was lost (its
            //   key damaged): the block is simply learned again.
            // Never a main-chain body or header, an undo record, a filter or
            // any part of the consensus state.
            assert!(
                matches!(name, "txindex" | "side" | "meta" | "blocks" | "headers"),
                "round {round}: damage to {name} went unnoticed"
            );
            assert_eq!(digest.unwrap(), good_digest, "round {round}: {name}");
            let on_side = s.b[..6].iter().any(|b| b.hash().as_slice() == key);
            if name == "blocks" {
                assert!(on_side, "round {round}: a main-chain body");
                // A body whose bytes were damaged must not be used: the
                // reorganization that needs it drops it and reports the
                // block as missing. A body that was lost (its key damaged)
                // is another case: the header is known without a body, so
                // the block is stored again from the bytes offered next,
                // after the same checks as any block, and no reorganization
                // ever meets a damaged copy.
                let lost = value.is_empty() || round % 5 == 4;
                assert!(
                    lost || reorg
                        .iter()
                        .any(|r| matches!(r, Ok(Outcome::Orphan { .. }))),
                    "round {round}: a damaged side-branch body was used"
                );
            }
            if name == "headers" {
                assert!(on_side, "round {round}: a main-chain header");
                assert!(round % 5 == 4, "round {round}: a damaged header value");
            }
        }
    }
    eprintln!(
        "random damage: {refused} refused at open, {detected} detected, {unnoticed} passed (derived data or repaired)"
    );
    assert!(refused + detected >= 30);
}

/// Damage to the database file itself, below the store's own records. With
/// the engine check at open, a damaged file is either repaired by the engine
/// from its last sound commit (a whole earlier state) or refused; what is
/// opened is never a mixture.
#[test]
fn raw_file_damage_is_caught_by_the_engine_check() {
    let s = scenario();
    let base = tempfile::tempdir().unwrap();
    drop(store_a(base.path(), 10));
    let bytes = std::fs::read(base.path().join("chain.redb")).unwrap();
    let mut rng = TestRng(0xD15C);
    let (mut clean, mut repaired, mut refused) = (0, 0, 0);
    for round in 0..48 {
        let mut damaged = bytes.clone();
        // A burst of damaged bytes; every fourth round in the first pages,
        // where the engine keeps its own header.
        let span = if round % 4 == 0 {
            8192
        } else {
            bytes.len() as u64
        };
        let at = rng.below(span) as usize;
        let n = 1 + rng.below(64) as usize;
        for b in damaged.iter_mut().skip(at).take(n) {
            *b ^= 0xA5;
        }
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("chain.redb"), &damaged).unwrap();
        let options = StoreOptions {
            verify_engine: true,
            ..opts()
        };
        match Chain::open_with(d.path(), Network::Devnet, options) {
            Ok(c) => {
                // Whatever the engine kept is one committed state of this chain.
                let h = c.tip().height() as usize;
                assert_eq!(c.state_digest().unwrap(), s.digests_a[h], "round {round}");
                c.verify_supply().unwrap();
                assert!(c.verify_integrity(0, u64::MAX).unwrap().is_empty());
                assert!(h >= 29, "round {round}: fell back further than one commit");
                if c.open_report().notes.iter().any(|n| n.contains("repaired")) {
                    repaired += 1;
                } else {
                    assert_eq!(h, 30);
                    clean += 1;
                }
            }
            Err(e) => {
                assert!(
                    matches!(e, StoreError::ResyncRequired(_) | StoreError::Db(_)),
                    "round {round}: {e}"
                );
                refused += 1;
            }
        }
    }
    eprintln!(
        "raw file damage: {clean} not affected, {repaired} repaired by the engine, {refused} refused"
    );
    assert!(refused + repaired > 0);
    // Without damage the check passes and says so.
    let options = StoreOptions {
        verify_engine: true,
        ..opts()
    };
    let c = Chain::open_with(base.path(), Network::Devnet, options).unwrap();
    assert_eq!(
        c.open_report().notes,
        vec!["the database engine verified all its pages".to_string()]
    );
    // A file that is not a database at all is refused, not replaced.
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("chain.redb"), vec![0x5Au8; 100_000]).unwrap();
    assert!(Chain::open_with(d.path(), Network::Devnet, opts()).is_err());
    assert_eq!(
        std::fs::read(d.path().join("chain.redb")).unwrap(),
        vec![0x5Au8; 100_000]
    );
}

// ---- supply ----------------------------------------------------------------

/// The running totals equal a recomputation from the tables after every
/// block of a chain with payments, fees, name fees and payouts, and the
/// invariant of specification section 10.2 holds.
#[test]
fn supply_is_verified_after_every_block() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    let blocks: Vec<Block> = s.prefix.iter().chain(&s.a).cloned().collect();
    let mut fees = 0u64;
    let mut payouts = 0u64;
    for b in &blocks {
        feed(&c, std::slice::from_ref(b));
        let h = b.header.height;
        let sup = c.verify_supply().unwrap();
        assert_eq!(sup, c.supply().unwrap());
        assert_eq!(sup, c.snapshot().unwrap().supply().unwrap());
        assert_eq!(sup.height, h);
        assert_eq!(sup.issued, issued_through(h));
        assert!(sup.is_balanced());
        assert_eq!(
            sup.issued,
            sup.pool + sup.unpaid_credits + sup.utxo_total,
            "height {h}"
        );
        // Immature rewards: the payouts of the last `maturity - 1` blocks.
        let immature: u64 = c.payouts_at(h).unwrap().iter().map(|p| p.value).sum();
        assert_eq!(sup.immature_rewards, immature, "height {h}");
        let info = c.block_info(&b.hash()).unwrap().unwrap();
        fees += info.fees;
        payouts += info.payout_total;
        assert_eq!(info.pool_after, sup.pool);
        assert_eq!(info.size, b.to_bytes().len());
        assert_eq!(info.n_txs as usize, b.txs.len());
    }
    // Payments, a name registration (1 QBQ) and an update paid fees.
    assert_eq!(fees, 5 * FEE + COIN);
    assert!(payouts > 0);
    let sup = c.supply().unwrap();
    assert_eq!(sup.pool, s.mem_a.pool);
    assert_eq!(sup.utxo_total as u128, s.mem_a.utxo_value());
    assert_eq!(sup.unpaid_credits as u128, s.mem_a.account_value());
    // The name fee went to the pool: nothing was burned, nothing created.
    assert_eq!(
        sup.utxo_total + sup.unpaid_credits + sup.pool,
        issued_through(60)
    );
    // A recomputation notices when a table disagrees with the totals.
    let key = outpoint_key(&s.reward(10));
    let good = c.raw_get(UTXOS, &key).unwrap();
    let mut more = good.clone();
    more[1] ^= 1; // the lowest value byte of a PAY output
    c.raw_put(UTXOS, &key, Some(&more));
    assert!(matches!(
        c.verify_supply(),
        Err(StoreError::Inconsistent(_))
    ));
    c.raw_put(UTXOS, &key, Some(&good));
    c.verify_supply().unwrap();
    // (Block 60 paid the only account out; one block earlier it exists.)
    assert!(c.due_accounts(1).unwrap().is_empty());
    c.rollback_to(59).unwrap();
    c.verify_supply().unwrap();
    let owner = c.due_accounts(1).unwrap()[0].0;
    let acc = c.raw_get(ACCOUNTS, &owner).unwrap();
    c.raw_put(ACCOUNTS, &owner, None);
    assert!(c.verify_supply().is_err());
    c.raw_put(ACCOUNTS, &owner, Some(&acc));
    c.verify_supply().unwrap();
}

/// The immature-reward total with a maturity other than devnet's 2: a chain
/// with its own parameters (maturity 5), checked against the tables after
/// every block on the way up and on the way down.
#[test]
fn immature_rewards_are_tracked_for_any_maturity() {
    let mut params = Network::Devnet.params();
    params.reward_maturity = 5;
    let mut mem = qubiqoin_core::testutil::MemChain::with_params(params.clone());
    let d = tempfile::tempdir().unwrap();
    let c = Chain::open_params(d.path(), params, opts()).unwrap();
    assert_ne!(c.genesis_hash(), scenario().mem_prefix.headers[0].hash());
    let mut digests = vec![mem.state_digest()];
    let mut immature_at = vec![0u64];
    for h in 1..=40u64 {
        let b = mem.extend([0x33; 32], vec![]);
        feed(&c, std::slice::from_ref(&b));
        // Rewards created at heights h - 3 ..= h cannot be spent by block h + 1.
        let expected: u64 = (h.saturating_sub(3)..=h)
            .flat_map(|x| c.payouts_at(x).unwrap())
            .map(|p| p.value)
            .sum();
        let sup = c.verify_supply().unwrap();
        assert_eq!(sup.immature_rewards, expected, "height {h}");
        assert_eq!(c.state_digest().unwrap(), mem.state_digest());
        digests.push(mem.state_digest());
        immature_at.push(expected);
    }
    assert!(immature_at.iter().any(|v| *v > 0));
    for h in (0..40u64).rev() {
        c.rollback_to(h).unwrap();
        let sup = c.verify_supply().unwrap();
        assert_eq!(sup.immature_rewards, immature_at[h as usize], "height {h}");
        assert_eq!(c.state_digest().unwrap(), digests[h as usize]);
    }
}

/// Effects that would break the supply invariant, or that do not fit the
/// stored state, are refused and nothing is committed. This is a defence
/// against bugs, so it is exercised through a test-only hook that changes
/// the effects of a valid block after validation.
#[test]
fn inconsistent_effects_are_refused_and_nothing_is_committed() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    let supply = c.supply().unwrap();
    let block = &s.a[0];
    type Tamper = fn(&mut qubiqoin_core::consensus::BlockEffects);
    let tampers: [(&str, Tamper, bool); 7] = [
        ("pool one qubit too high", |fx| fx.reward.pool += 1, true),
        ("pool one qubit too low", |fx| fx.reward.pool -= 1, true),
        (
            "a created output worth one qubit more",
            |fx| {
                let (_, u) = &mut fx.created[0];
                u.output = pay(u.output.value() + 1, *u.output.commitment().unwrap());
            },
            true,
        ),
        (
            "a spent output not removed",
            |fx| {
                fx.spent.pop();
            },
            true,
        ),
        (
            "an account credited one qubit more",
            |fx| {
                let (_, a) = &mut fx.reward.accounts[0];
                let old = a.unwrap();
                *a = Some(Account {
                    amount: old.amount + 1,
                    since: old.since,
                });
            },
            true,
        ),
        (
            "a spent output that is not the stored one",
            |fx| fx.spent[0].1.height += 1,
            false,
        ),
        (
            "an output created twice",
            |fx| {
                let first = fx.created[0].clone();
                fx.created.push(first);
            },
            false,
        ),
    ];
    for (what, tamper, is_supply) in tampers {
        c.hooks.inner.lock().tamper = Some(Box::new(tamper));
        let e = c.process_block(block, NOW).unwrap_err();
        match &e {
            ChainError::Storage(StoreError::SupplyInvariant { height: 21, .. }) if is_supply => {}
            ChainError::Storage(StoreError::Inconsistent(_)) if !is_supply => {}
            _ => panic!("{what}: {e}"),
        }
        // Not a verdict on the block, and nothing was written.
        assert!(!e.is_permanent(), "{what}");
        assert!(c.header_record(&block.hash()).unwrap().is_none(), "{what}");
        assert_eq!(c.tip(), tip, "{what}");
        assert_eq!(c.state_digest().unwrap(), digest, "{what}");
        assert_eq!(c.supply().unwrap(), supply, "{what}");
        c.verify_supply().unwrap();
        assert!(c.utxo(&s.reward(5)).unwrap().is_some(), "{what}");
    }
    // The same inside a reorganization: the old chain stays.
    c.hooks.inner.lock().tamper = None;
    feed(&c, &s.a[..3]);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    assert_eq!(offer(&c, &s.b[..3]), vec![Outcome::SideChain; 3]);
    c.hooks.inner.lock().tamper = Some(Box::new(|fx| fx.reward.pool += 1));
    assert!(matches!(
        c.process_block(&s.b[3], NOW),
        Err(ChainError::Storage(StoreError::SupplyInvariant { .. }))
    ));
    assert_eq!(c.tip(), tip);
    assert_eq!(c.state_digest().unwrap(), digest);
    for b in &s.b[..4] {
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED
        );
    }
    // Without the hook the very same blocks are accepted.
    c.hooks.inner.lock().tamper = None;
    assert_eq!(
        c.process_block(&s.b[3], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 3 }
    );
    assert_eq!(c.state_digest().unwrap(), s.digests_b[24]);
}

// ---- read errors -----------------------------------------------------------

/// When unspent outputs cannot be read, validation reports a storage error.
/// The block is neither accepted nor marked invalid, and a transaction is
/// not reported as spending a missing output.
#[test]
fn read_errors_are_storage_errors_not_verdicts() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    let tip = c.tip();
    let digest = c.state_digest().unwrap();
    c.hooks.inner.lock().fail_utxo_reads = true;
    let block = &s.a[0];
    let e = c.process_block(block, NOW).unwrap_err();
    assert!(matches!(e, ChainError::Storage(StoreError::Read(_))), "{e}");
    assert!(!e.is_permanent() && e.is_local());
    assert!(c.header_record(&block.hash()).unwrap().is_none());
    assert_eq!(c.tip(), tip);
    // Mempool checks and templates say "storage", not "missing input".
    assert!(matches!(
        c.check_mempool_tx(&s.txs.t1),
        Err(CoreError::Storage(_))
    ));
    assert!(matches!(
        c.check_tx_state(&s.txs.t1),
        Err(CoreError::Storage(_))
    ));
    assert!(matches!(
        c.template(s.m, vec![], vec![s.txs.t1.clone()], NOW),
        Err(ChainError::Storage(StoreError::Read(_)))
    ));
    // On a side branch: the reorganization fails as a storage error and
    // marks nothing.
    c.hooks.inner.lock().fail_utxo_reads = false;
    feed(&c, &s.a[..2]);
    let tip = c.tip();
    assert_eq!(offer(&c, &s.b[..2]), vec![Outcome::SideChain; 2]);
    c.hooks.inner.lock().fail_utxo_reads = true;
    let e = c.process_block(&s.b[2], NOW).unwrap_err();
    assert!(matches!(e, ChainError::Storage(StoreError::Read(_))), "{e}");
    assert_eq!(c.tip(), tip);
    for b in &s.b[..3] {
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED
        );
    }
    c.hooks.inner.lock().fail_utxo_reads = false;
    assert_eq!(
        c.process_block(&s.b[2], NOW).unwrap(),
        Outcome::Connected { reorg_depth: 2 }
    );
    let _ = digest;

    // The same with real damage instead of the hook: an unreadable stored
    // output is a storage error for whoever spends it.
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix);
    c.raw_put(UTXOS, &outpoint_key(&s.reward(5)), Some(&[0xEE; 7]));
    let e = c.process_block(block, NOW).unwrap_err();
    assert!(matches!(e, ChainError::Storage(StoreError::Read(_))), "{e}");
    assert!(c.header_record(&block.hash()).unwrap().is_none());
    assert!(matches!(
        c.check_mempool_tx(&s.txs.t1),
        Err(CoreError::Storage(_))
    ));
    assert!(c.utxo(&s.reward(5)).is_err());
    // And an unreadable account: the reward state is read before validation
    // and the error surfaces from there.
    let d = tempfile::tempdir().unwrap();
    let c = open(d.path());
    feed(&c, &s.prefix[..18]);
    let owner = c.due_accounts(1).unwrap()[0].0;
    assert_eq!(owner, s.m);
    c.raw_put(ACCOUNTS, &owner, Some(&[1, 2, 3]));
    let block = &s.prefix[18];
    let e = c.process_block(block, NOW).unwrap_err();
    assert!(
        matches!(e, ChainError::Storage(StoreError::Corrupt { .. })),
        "{e}"
    );
    assert!(c.header_record(&block.hash()).unwrap().is_none());
    assert!(c.account(&owner).is_err());
    assert!(c.template(s.m, vec![], vec![], NOW).is_err());
}

// ---- side-branch bounds ----------------------------------------------------

/// Side-branch storage is bounded by count and by bytes; the lowest-work
/// blocks go first and the side branch with the most work is never evicted.
#[test]
fn side_branch_storage_is_bounded() {
    let s = scenario();
    // A third, short branch from the fork point.
    let mut mem = s.mem_prefix.clone();
    let third: Vec<Block> = (0..5).map(|_| mem.extend([0xC0; 32], vec![])).collect();

    let d = tempfile::tempdir().unwrap();
    let with = |max_blocks: u64, max_bytes: u64| StoreOptions {
        side: SideLimits {
            max_blocks,
            max_bytes,
        },
        ..opts()
    };
    let c = Chain::open_with(d.path(), Network::Devnet, with(12, u64::MAX)).unwrap();
    feed(&c, &s.prefix);
    feed(&c, &s.a[..30]);
    let tip = c.tip();
    assert_eq!(offer(&c, &s.b[..10]), vec![Outcome::SideChain; 10]);
    assert_eq!(c.state.read().side.count, 10);
    assert_eq!(offer(&c, &third), vec![Outcome::SideChain; 5]);
    // 15 side blocks, 12 allowed: the three lowest-work blocks outside the
    // best side branch were evicted.
    assert_eq!(c.state.read().side.count, 12);
    let stored = |blocks: &[Block]| -> Vec<bool> {
        blocks
            .iter()
            .map(|b| c.has_block(&b.hash()).unwrap())
            .collect()
    };
    assert_eq!(stored(&s.b[..10]), vec![true; 10], "the best side branch");
    assert_eq!(stored(&third), vec![false, false, false, true, true]);
    for b in &third {
        // Evicted is not invalid: the header stays known.
        assert_eq!(
            c.header_record(&b.hash()).unwrap().unwrap().status,
            STATUS_UNVERIFIED
        );
    }
    let bytes: u64 = s.b[..10]
        .iter()
        .chain(&third[3..])
        .map(|b| b.to_bytes().len() as u64)
        .sum();
    assert_eq!(c.state.read().side.bytes, bytes);
    assert_eq!(c.raw_dump(SIDE).len(), 12);
    assert_eq!(c.tip(), tip);
    drop(c);

    // A byte bound nothing but the best branch could meet: everything else
    // goes; the best branch stays although it alone exceeds the bound.
    let c = Chain::open_with(d.path(), Network::Devnet, with(u64::MAX, 1)).unwrap();
    assert_eq!(c.state.read().side.count, 12, "counters survive a restart");
    assert_eq!(c.process_block(&third[0], NOW).unwrap(), Outcome::SideChain);
    assert_eq!(stored_in(&c, &third), vec![false; 5]);
    assert_eq!(stored_in(&c, &s.b[..10]), vec![true; 10]);
    assert_eq!(c.state.read().side.count, 10);
    // The protected branch can still win, and then the old main chain is
    // the side branch that is kept.
    let out = offer(&c, &s.b[10..31]);
    assert_eq!(out[20], Outcome::Connected { reorg_depth: 30 });
    assert_eq!(c.state_digest().unwrap(), s.digests_b[51]);
    assert_eq!(c.state.read().side.count, 30);
    assert_eq!(stored_in(&c, &s.a[..30]), vec![true; 30]);
    // And win back.
    let out = offer(&c, &s.a[30..32]);
    assert_eq!(out[1], Outcome::Connected { reorg_depth: 31 });
    assert_eq!(c.state_digest().unwrap(), s.digests_a[52]);
}

fn stored_in(c: &Chain, blocks: &[Block]) -> Vec<bool> {
    blocks
        .iter()
        .map(|b| c.has_block(&b.hash()).unwrap())
        .collect()
}
