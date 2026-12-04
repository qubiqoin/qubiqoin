//! Node modes: the archive indexes against a brute-force model, index
//! rebuild, dropping the indexes, pruning.

use super::support::*;
use crate::error::ChainError;
use crate::tables::*;
use crate::types::*;
use crate::{Chain, StoreError, is_payout_position};
use qubiqoin_core::reward::payout_outpoint;
use qubiqoin_core::{Block, Hash32, Network, OutPoint, TxOut};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// What the archive indexes should hold, computed from nothing but the
/// blocks of the main chain and the payouts each made.
#[derive(Default)]
struct Model {
    utxos: BTreeMap<OutPoint, (TxOut, u64, bool)>,
    /// Per commitment, in chain order.
    history: BTreeMap<Hash32, Vec<AddressTx>>,
    spent_by: BTreeMap<OutPoint, SpentBy>,
    names: BTreeMap<Vec<u8>, Vec<NameEvent>>,
}

fn model(c: &Chain) -> Model {
    let mut m = Model::default();
    for height in 1..=c.tip().height() {
        let block = c.block_at(height).unwrap().unwrap();
        for (pos, tx) in block.txs.iter().enumerate() {
            let txid = tx.txid();
            let mut touched: BTreeMap<Hash32, (u64, u64)> = BTreeMap::new();
            for (i, input) in tx.inputs.iter().enumerate() {
                let (out, _, _) = m.utxos.remove(input).expect("input is unspent");
                touched.entry(*out.commitment().unwrap()).or_default().1 += out.value();
                m.spent_by.insert(
                    *input,
                    SpentBy {
                        txid,
                        height,
                        input: i as u32,
                    },
                );
            }
            for (j, out) in tx.outputs.iter().enumerate() {
                let Some(commitment) = out.commitment() else {
                    continue;
                };
                let outpoint = OutPoint {
                    txid,
                    index: j as u32,
                };
                touched.entry(*commitment).or_default().0 += out.value();
                m.utxos.insert(outpoint, (out.clone(), height, false));
                if let TxOut::Name {
                    op, name, target, ..
                } = out
                {
                    m.names.entry(name.clone()).or_default().push(NameEvent {
                        height,
                        position: pos as u32,
                        txid,
                        op: op.code(),
                        owner: *commitment,
                        target: *target,
                        outpoint,
                    });
                }
            }
            for (commitment, (received, sent)) in touched {
                m.history.entry(commitment).or_default().push(AddressTx {
                    height,
                    position: pos as u32,
                    txid,
                    received,
                    sent,
                    reward: false,
                });
            }
        }
        for (j, p) in c.payouts_at(height).unwrap().iter().enumerate() {
            let outpoint = payout_outpoint(&block.header.prev, height, j as u32);
            m.utxos.insert(
                outpoint,
                (
                    TxOut::Pay {
                        value: p.value,
                        commitment: p.owner,
                    },
                    height,
                    true,
                ),
            );
            m.history.entry(p.owner).or_default().push(AddressTx {
                height,
                position: 0x8000_0000 + j as u32,
                txid: outpoint.txid,
                received: p.value,
                sent: 0,
                reward: true,
            });
        }
    }
    m
}

/// Every page of a listing, fetched `page` items at a time.
fn all_pages<T>(page: usize, fetch: impl Fn(u64, usize) -> Page<T>) -> Vec<T> {
    let mut out = Vec::new();
    let mut offset = 0;
    loop {
        let p = fetch(offset, page);
        assert!(p.items.len() <= page);
        out.extend(p.items);
        match p.next {
            Some(n) => {
                assert_eq!(n, out.len() as u64);
                offset = n;
            }
            None => return out,
        }
    }
}

/// Compares every archive query with the model.
fn check_archive(c: &Chain) {
    let m = model(c);
    let tip = c.tip().height();
    let maturity = c.params.reward_maturity;
    let mut commitments: BTreeSet<Hash32> = m.history.keys().copied().collect();
    commitments.extend(m.utxos.values().map(|(o, _, _)| *o.commitment().unwrap()));
    // An address nothing ever touched.
    commitments.insert([0x77; 32]);
    let mut balances: Vec<(u64, Hash32)> = Vec::new();
    for commitment in &commitments {
        // Unspent outputs, in outpoint order.
        let expected: Vec<(OutPoint, (TxOut, u64, bool))> = m
            .utxos
            .iter()
            .filter(|(_, (o, _, _))| o.commitment() == Some(commitment))
            .map(|(o, u)| (*o, u.clone()))
            .collect();
        let got = all_pages(2, |off, n| c.address_utxos(commitment, off, n).unwrap());
        assert_eq!(got.len(), expected.len());
        for (g, (o, (out, height, reward))) in got.iter().zip(&expected) {
            assert_eq!(g.outpoint, *o);
            assert_eq!(
                (&g.utxo.output, g.utxo.height, g.utxo.reward),
                (out, *height, *reward)
            );
            assert_eq!(c.utxo(o).unwrap().as_ref(), Some(&g.utxo));
        }
        // Balance, split into spendable and immature.
        let total: u64 = expected.iter().map(|(_, (o, _, _))| o.value()).sum();
        let immature: u64 = expected
            .iter()
            .filter(|(_, (_, h, reward))| *reward && h + maturity > tip + 1)
            .map(|(_, (o, _, _))| o.value())
            .sum();
        let history = m.history.get(commitment).cloned().unwrap_or_default();
        let summary = c.address_summary(commitment).unwrap();
        assert_eq!(
            summary,
            AddressSummary {
                confirmed: total - immature,
                immature,
                utxo_count: expected.len() as u64,
                tx_count: history.len() as u64,
                first_seen_height: history.first().map(|e| e.height),
            }
        );
        assert_eq!(summary.total(), total);
        if total > 0 {
            balances.push((total, *commitment));
        }
        // History, newest first.
        let got = all_pages(3, |off, n| c.address_txs(commitment, off, n).unwrap());
        let newest_first: Vec<AddressTx> = history.into_iter().rev().collect();
        assert_eq!(got, newest_first);
        for e in &got {
            assert_eq!(e.reward, is_payout_position(e.position));
        }
    }
    // Spent-by: every spent outpoint, and no unspent one.
    for (o, by) in &m.spent_by {
        assert_eq!(c.spent_by(o).unwrap(), Some(*by));
    }
    for o in m.utxos.keys() {
        assert_eq!(c.spent_by(o).unwrap(), None);
    }
    // Name history, newest first.
    for (name, events) in &m.names {
        let newest_first: Vec<NameEvent> = events.iter().rev().copied().collect();
        assert_eq!(c.name_history(name).unwrap(), newest_first);
    }
    assert!(c.name_history(b"nobody").unwrap().is_empty());
    // A name that is a prefix of another is not confused with it.
    assert!(c.name_history(&NAME[..4]).unwrap().is_empty());
    // Rich list: largest balance first.
    balances.sort();
    balances.reverse();
    let rich = all_pages(2, |off, n| c.rich_list(off, n).unwrap());
    let expected: Vec<RichEntry> = balances
        .iter()
        .map(|(balance, commitment)| RichEntry {
            commitment: *commitment,
            balance: *balance,
        })
        .collect();
    assert_eq!(rich, expected);
    assert!(rich.windows(2).all(|w| w[0].balance >= w[1].balance));
    assert_eq!(
        c.balances().unwrap(),
        balances.iter().map(|b| b.0).collect::<Vec<_>>()
    );
    // Distribution bands.
    let bounds = [COIN, COIN / 10, 10 * COIN];
    let bands = c.distribution(&bounds).unwrap();
    let limits = [0, COIN / 10, COIN, 10 * COIN, u64::MAX];
    assert_eq!(bands.len(), 4);
    for (i, band) in bands.iter().enumerate() {
        let inside: Vec<u64> = balances
            .iter()
            .map(|b| b.0)
            .filter(|b| *b >= limits[i] && *b < limits[i + 1])
            .collect();
        assert_eq!(band.min, limits[i]);
        assert_eq!(band.max, (i < 3).then(|| limits[i + 1]));
        assert_eq!(band.addresses, inside.len() as u64, "band {i}");
        assert_eq!(band.total, inside.iter().sum::<u64>(), "band {i}");
    }
    assert_eq!(
        bands.iter().map(|b| b.total).sum::<u64>(),
        c.supply().unwrap().utxo_total,
        "every unspent coin is in exactly one band"
    );
}

#[test]
fn archive_indexes_equal_a_brute_force_recomputation() {
    let s = scenario();
    let d = tempfile::tempdir().unwrap();
    let c = open_mode(d.path(), NodeMode::Archive);
    assert_eq!(c.mode(), NodeMode::Archive);
    assert!(c.service_info().address_index);
    check_archive(&c);
    feed(&c, &s.prefix);
    check_archive(&c);
    // Payments (one spent inside its own block) and a name commitment.
    feed(&c, &s.a[..1]);
    check_archive(&c);
    // Registration and update.
    feed(&c, &s.a[1..6]);
    check_archive(&c);
    let history = c.name_history(NAME).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!((history[0].op, history[0].owner), (1, s.carol));
    assert_eq!((history[1].op, history[1].owner), (0, s.alice));
    assert_eq!(
        c.spent_by(&s.reward(5)).unwrap().unwrap().txid,
        s.txs.t1.txid()
    );
    // Alice received 0.1 QBQ and spent it in the same block: no balance, one
    // history entry with both sides.
    let alice = c.address_summary(&s.alice).unwrap();
    assert_eq!((alice.total(), alice.utxo_count), (0, 0));
    let entries = c.address_txs(&s.alice, 0, 10).unwrap().items;
    assert!(
        entries
            .iter()
            .any(|e| e.txid == s.txs.t1.txid() && e.received == 10 * FEE)
    );
    assert!(
        entries
            .iter()
            .any(|e| e.txid == s.txs.t3.txid() && e.sent == 10 * FEE)
    );
    feed(&c, &s.a[6..20]);
    check_archive(&c);
    assert_eq!(c.state_digest().unwrap(), s.digests_a[40]);

    // After a reorganization to branch B the indexes describe branch B.
    let out = offer(&c, &s.b[..21]);
    assert_eq!(out[20], Outcome::Connected { reorg_depth: 20 });
    check_archive(&c);
    assert_eq!(
        c.spent_by(&s.reward(5)).unwrap().unwrap().txid,
        s.txs.t1b.txid()
    );
    assert!(c.spent_by(&s.reward(15)).unwrap().is_none());
    assert!(c.address_txs(&s.alice, 0, 10).unwrap().items.is_empty());
    let history = c.name_history(NAME).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!((history[0].op, history[0].owner), (0, s.bob));
    assert_eq!(c.state_digest().unwrap(), s.digests_b[41]);
    c.verify_supply().unwrap();
    // And back.
    let out = offer(&c, &s.a[20..22]);
    assert_eq!(out[1], Outcome::Connected { reorg_depth: 21 });
    check_archive(&c);
    assert_eq!(c.name_history(NAME).unwrap().len(), 2);
    // Rolled back to the fork point the indexes are those of the prefix.
    c.rollback_to(FORK).unwrap();
    check_archive(&c);
    // The indexes survive a restart, and connecting goes on.
    drop(c);
    let c = open(d.path());
    assert_eq!(c.mode(), NodeMode::Archive, "the recorded mode is kept");
    feed(&c, &s.a[..12]);
    check_archive(&c);
}

fn index_dump(c: &Chain) -> Vec<Vec<(Vec<u8>, Vec<u8>)>> {
    INDEX_TABLES.iter().map(|t| c.raw_dump(*t)).collect()
}

/// The sequence both stores of the rebuild test see: a chain, a
/// reorganization, a few more blocks.
fn history_with_a_reorg(c: &Chain) {
    let s = scenario();
    feed(c, &s.prefix);
    feed(c, &s.a[..8]);
    let out = offer(c, &s.b[..12]);
    assert_eq!(out[8], Outcome::Connected { reorg_depth: 8 });
}

#[test]
fn full_to_archive_rebuild_equals_an_archive_built_from_scratch() {
    let s = scenario();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // From scratch.
    let scratch = open_mode(d1.path(), NodeMode::Archive);
    history_with_a_reorg(&scratch);
    // Full first.
    let full = open(d2.path());
    assert_eq!(full.mode(), NodeMode::Full);
    history_with_a_reorg(&full);
    // A full node has no indexes and says so.
    let not_here = |e: StoreError| {
        assert!(
            matches!(
                e,
                StoreError::NotAvailableInThisMode {
                    mode: NodeMode::Full,
                    ..
                }
            ),
            "{e}"
        );
    };
    not_here(full.address_summary(&s.m).unwrap_err());
    not_here(full.address_utxos(&s.m, 0, 10).unwrap_err());
    not_here(full.address_txs(&s.m, 0, 10).unwrap_err());
    not_here(full.name_history(NAME).unwrap_err());
    not_here(full.rich_list(0, 10).unwrap_err());
    not_here(full.balances().unwrap_err());
    not_here(full.distribution(&[COIN]).unwrap_err());
    not_here(full.spent_by(&s.reward(5)).unwrap_err());
    assert!(index_dump(&full).iter().all(Vec::is_empty));
    assert_ne!(full.raw_dump(UNDO), scratch.raw_dump(UNDO));
    drop(full);

    // Reopened as archive: the indexes are built by replaying the blocks.
    let progress: Arc<Mutex<Vec<Progress>>> = Arc::default();
    let seen = progress.clone();
    let options = StoreOptions {
        progress: Some(Arc::new(move |p| seen.lock().unwrap().push(p))),
        ..opts_mode(NodeMode::Archive)
    };
    let rebuilt = Chain::open_with(d2.path(), Network::Devnet, options).unwrap();
    let report = rebuilt.open_report();
    assert_eq!(
        report.mode_changed,
        Some((NodeMode::Full, NodeMode::Archive))
    );
    assert_eq!(report.indexed_blocks, 32);
    let progress = progress.lock().unwrap().clone();
    assert_eq!(
        progress.first(),
        Some(&Progress {
            phase: "build-indexes",
            done: 0,
            total: 32
        })
    );
    assert_eq!(progress.last().unwrap().done, 32);
    assert_eq!(index_dump(&rebuilt), index_dump(&scratch));
    assert!(index_dump(&rebuilt).iter().all(|t| !t.is_empty()));
    // The undo records were given their archive sections.
    assert_eq!(rebuilt.raw_dump(UNDO), scratch.raw_dump(UNDO));
    check_archive(&rebuilt);
    // Both go on identically: more blocks, and a reorganization that has to
    // undo blocks indexed by the rebuild.
    for c in [&rebuilt, &scratch] {
        let out = offer(c, &s.a[8..14]);
        assert_eq!(out[4], Outcome::Connected { reorg_depth: 12 });
        assert_eq!(c.state_digest().unwrap(), s.digests_a[34]);
    }
    assert_eq!(index_dump(&rebuilt), index_dump(&scratch));
    assert_eq!(rebuilt.raw_dump(UNDO), scratch.raw_dump(UNDO));
    check_archive(&rebuilt);
    drop(rebuilt);

    // Archive -> Full drops the indexes; Full -> Archive builds them again.
    let full = open_mode(d2.path(), NodeMode::Full);
    assert_eq!(
        full.open_report().mode_changed,
        Some((NodeMode::Archive, NodeMode::Full))
    );
    assert!(index_dump(&full).iter().all(Vec::is_empty));
    not_here(full.rich_list(0, 10).unwrap_err());
    assert_eq!(full.state_digest().unwrap(), s.digests_a[34]);
    feed(&full, &s.a[14..16]);
    drop(full);
    let again = open_mode(d2.path(), NodeMode::Archive);
    feed(&scratch, &s.a[14..16]);
    assert_eq!(index_dump(&again), index_dump(&scratch));
    assert_eq!(again.raw_dump(UNDO), scratch.raw_dump(UNDO));
    check_archive(&again);
    drop(again);

    // Archive -> Pruned drops the indexes too (nothing to prune this early).
    let pruned = open_mode(d2.path(), NodeMode::Pruned { keep: 2_880 });
    assert_eq!(pruned.mode(), NodeMode::Pruned { keep: 2_880 });
    assert_eq!(pruned.open_report().pruned_blocks, 0);
    assert!(index_dump(&pruned).iter().all(Vec::is_empty));
    assert!(matches!(
        pruned.rich_list(0, 1),
        Err(StoreError::NotAvailableInThisMode { .. })
    ));
    assert_eq!(
        pruned.state_digest().unwrap(),
        scratch.state_digest().unwrap()
    );
    assert_eq!(pruned.service_info().bodies_from, 0);
}

/// An index build that dies between two batches is resumed by the next open
/// as archive and discarded by the next open as full.
#[test]
fn an_interrupted_index_build_is_resumed_or_discarded() {
    let s = scenario();
    let l = long();
    // 600 blocks: three index batches.
    let blocks: Vec<Block> = s.prefix.iter().chain(&l.a[..580]).cloned().collect();
    let (d1, d2, d3) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let scratch = open_mode(d3.path(), NodeMode::Archive);
    feed(&scratch, &blocks);
    for (d, then) in [(&d1, NodeMode::Archive), (&d2, NodeMode::Full)] {
        feed(&open(d.path()), &blocks);
        // The second batch fails to commit.
        crate::hooks::arm_next_open(crate::hooks::TestHooks {
            fail_at: Some(("commit", 1)),
            ..Default::default()
        });
        let e = Chain::open_with(d.path(), Network::Devnet, opts_mode(NodeMode::Archive))
            .err()
            .expect("the build was interrupted");
        assert!(matches!(e, StoreError::Injected("commit")), "{e}");
        let c = open_mode(d.path(), then);
        assert_eq!(c.mode(), then);
        assert_eq!(c.state_digest().unwrap(), scratch.state_digest().unwrap());
        if then == NodeMode::Archive {
            // Resumed after the first batch of 256 blocks.
            assert_eq!(c.open_report().indexed_blocks, 600 - 256);
            assert_eq!(index_dump(&c), index_dump(&scratch));
            assert_eq!(c.raw_dump(UNDO), scratch.raw_dump(UNDO));
            assert_eq!(
                c.address_summary(&s.m).unwrap(),
                scratch.address_summary(&s.m).unwrap()
            );
        } else {
            // The partial indexes are gone, and the mode was never archive.
            assert!(c.open_report().mode_changed.is_none());
            assert!(index_dump(&c).iter().all(Vec::is_empty));
            assert!(c.raw_get(META, META_INDEX_BUILD).is_none());
            drop(c);
            // A later build starts from the beginning.
            let c = open_mode(d.path(), NodeMode::Archive);
            assert_eq!(c.open_report().indexed_blocks, 600);
            assert_eq!(index_dump(&c), index_dump(&scratch));
            assert_eq!(c.raw_dump(UNDO), scratch.raw_dump(UNDO));
        }
    }
}

/// A pruned node validates everything, serves the window it claims, refuses
/// the rest, reorganizes inside its window and cannot become full again.
#[test]
fn pruned_node_serves_its_window_and_refuses_the_rest() {
    const KEEP: u64 = 2_880;
    let s = scenario();
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // A window below the minimum is refused.
    assert!(matches!(
        Chain::open_with(
            d1.path(),
            Network::Devnet,
            opts_mode(NodeMode::Pruned { keep: KEEP - 1 })
        ),
        Err(StoreError::Config(_))
    ));
    let full = open(d1.path());
    let pruned = open_mode(d2.path(), NodeMode::Pruned { keep: KEEP });
    let feed_both = |blocks: &[Block]| {
        feed(&full, blocks);
        feed(&pruned, blocks);
    };
    feed_both(&s.prefix);
    feed_both(&s.a);
    // Nothing is pruned while the chain is shorter than the window.
    assert_eq!(pruned.service_info().bodies_from, 0);
    assert_eq!(pruned.block_at(21).unwrap().as_ref(), Some(&s.a[0]));
    // 2,900 more blocks.
    for _ in 0..2_900 {
        let b = mine_next(&full, 0);
        feed_both(std::slice::from_ref(&b));
    }
    let tip = 2_960;
    let from = tip + 1 - KEEP;
    assert_eq!(from, 81);
    assert_eq!(
        pruned.service_info(),
        ServiceInfo {
            mode: NodeMode::Pruned { keep: KEEP },
            tip_height: tip,
            headers_from: 0,
            bodies_from: from,
            address_index: false,
        }
    );
    assert_eq!(pruned.snapshot().unwrap().bodies_from().unwrap(), from);
    // It validated everything: same state as the full node.
    assert_eq!(pruned.tip(), full.tip());
    assert_eq!(pruned.state_digest().unwrap(), full.state_digest().unwrap());
    assert_eq!(
        pruned.verify_supply().unwrap(),
        full.verify_supply().unwrap()
    );

    // Inside the window: everything a full node serves.
    for h in [from, from + 1, 1_000, tip] {
        assert_eq!(pruned.block_at(h).unwrap(), full.block_at(h).unwrap());
        assert!(pruned.block_at(h).unwrap().is_some());
        assert_eq!(pruned.filter_at(h).unwrap(), full.filter_at(h).unwrap());
        let hash = pruned.main_hash(h).unwrap().unwrap();
        assert_eq!(
            pruned.block_info(&hash).unwrap(),
            full.block_info(&hash).unwrap()
        );
    }
    // Below it: block data is refused with what is available...
    let is_pruned = |e: StoreError, height: u64| {
        assert!(
            matches!(e, StoreError::Pruned { height: h, available_from } if h == height && available_from == from),
            "{e}"
        );
    };
    for h in [1, 21, from - 1] {
        is_pruned(pruned.block_at(h).unwrap_err(), h);
        is_pruned(pruned.filter_at(h).unwrap_err(), h);
        let hash = pruned.main_hash(h).unwrap().unwrap();
        is_pruned(pruned.block(&hash).unwrap_err(), h);
        is_pruned(pruned.block_info(&hash).unwrap_err(), h);
        assert!(!pruned.has_block(&hash).unwrap());
        assert!(pruned.raw_get(UNDO, &hash).is_none());
        assert!(pruned.raw_get(FILTERS, &hash).is_none());
    }
    is_pruned(pruned.tx(&s.txs.t1.txid()).unwrap_err(), 21);
    // ...while headers, the index, payouts, summaries, proofs, the
    // transaction index and the state are served at every height.
    assert_eq!(pruned.block_at(0).unwrap().unwrap(), pruned.genesis);
    for h in [1, 21, from - 1] {
        assert_eq!(pruned.header_at(h).unwrap(), full.header_at(h).unwrap());
        assert_eq!(pruned.payouts_at(h).unwrap(), full.payouts_at(h).unwrap());
        assert_eq!(
            pruned.mmr_proof(h, tip).unwrap(),
            full.mmr_proof(h, tip).unwrap()
        );
    }
    assert_eq!(
        pruned.block_summaries(15, 20).unwrap(),
        full.block_summaries(15, 20).unwrap()
    );
    assert_eq!(pruned.headers_range(0, 3_000).unwrap().len(), 2_961);
    assert_eq!(
        pruned
            .tx_location(&s.txs.t1.txid())
            .unwrap()
            .unwrap()
            .height,
        21
    );
    assert_eq!(pruned.name(NAME).unwrap(), full.name(NAME).unwrap());
    assert!(pruned.verify_integrity(0, u64::MAX).unwrap().is_empty());
    // A pruned main-chain block offered again is known, not stored again.
    assert_eq!(
        pruned.process_block(&s.a[0], NOW).unwrap(),
        Outcome::AlreadyKnown
    );
    assert!(!pruned.has_block(&s.a[0].hash()).unwrap());

    // It still validates: an invalid block is refused.
    let mut bad = mine_next(&full, 0);
    bad.header.payout_digest[0] ^= 1;
    miner().mine(&mut bad.header);
    assert!(matches!(
        pruned.process_block(&bad, NOW),
        Err(ChainError::Invalid(_))
    ));
    // And it reorganizes inside its window: a branch from three blocks back.
    full.rollback_to(tip - 3).unwrap();
    let branch: Vec<Block> = (0..4)
        .map(|_| {
            let b = mine_with(&full, owner(7), vec![], vec![], 5);
            feed(&full, std::slice::from_ref(&b));
            b
        })
        .collect();
    let out = offer(&pruned, &branch);
    assert_eq!(
        out,
        vec![
            Outcome::SideChain,
            Outcome::SideChain,
            Outcome::SideChain,
            Outcome::Connected { reorg_depth: 3 }
        ]
    );
    assert_eq!(pruned.tip(), full.tip());
    assert_eq!(pruned.state_digest().unwrap(), full.state_digest().unwrap());
    assert_eq!(pruned.service_info().bodies_from, from + 1);
    pruned.verify_supply().unwrap();
    // Below the window nothing can be undone: refused, nothing changed.
    let digest = pruned.state_digest().unwrap();
    assert!(matches!(
        pruned.rollback_to(from - 10),
        Err(StoreError::Pruned { .. })
    ));
    assert_eq!(pruned.tip(), full.tip());
    assert_eq!(pruned.state_digest().unwrap(), digest);
    drop(pruned);

    // A pruned database cannot become full or archive again.
    for mode in [NodeMode::Full, NodeMode::Archive] {
        let e = Chain::open_with(d2.path(), Network::Devnet, opts_mode(mode))
            .err()
            .expect("refused");
        assert!(matches!(e, StoreError::ModeChange(_)), "{e}");
        assert!(e.to_string().contains("pruned"), "{e}");
    }
    // Opened without a mode it stays pruned; with a larger window too.
    let pruned = open(d2.path());
    assert_eq!(pruned.mode(), NodeMode::Pruned { keep: KEEP });
    assert_eq!(pruned.state_digest().unwrap(), digest);
    drop(pruned);
    let pruned = open_mode(d2.path(), NodeMode::Pruned { keep: 3_000 });
    assert_eq!(pruned.mode(), NodeMode::Pruned { keep: 3_000 });
    assert_eq!(pruned.service_info().bodies_from, from + 1);
    drop(pruned);

    // Full -> Pruned: the conversion prunes at open and reports it.
    let digest = full.state_digest().unwrap();
    drop(full);
    let progress: Arc<Mutex<Vec<Progress>>> = Arc::default();
    let seen = progress.clone();
    let options = StoreOptions {
        progress: Some(Arc::new(move |p| seen.lock().unwrap().push(p))),
        ..opts_mode(NodeMode::Pruned { keep: KEEP })
    };
    let converted = Chain::open_with(d1.path(), Network::Devnet, options).unwrap();
    let report = converted.open_report();
    assert_eq!(
        report.mode_changed,
        Some((NodeMode::Full, NodeMode::Pruned { keep: KEEP }))
    );
    assert_eq!(report.pruned_blocks, from);
    assert!(progress.lock().unwrap().iter().all(|p| p.phase == "prune"));
    assert_eq!(progress.lock().unwrap().last().unwrap().done, from + 1);
    assert_eq!(converted.service_info().bodies_from, from + 1);
    assert_eq!(converted.state_digest().unwrap(), digest);
    is_pruned_at(&converted, 50, from + 1);
    assert!(converted.block_at(from + 1).unwrap().is_some());
    assert!(converted.verify_integrity(0, u64::MAX).unwrap().is_empty());
    converted.verify_supply().unwrap();
}

fn is_pruned_at(c: &Chain, height: u64, from: u64) {
    let e = c.block_at(height).unwrap_err();
    assert!(
        matches!(e, StoreError::Pruned { height: h, available_from } if h == height && available_from == from),
        "{e}"
    );
}
