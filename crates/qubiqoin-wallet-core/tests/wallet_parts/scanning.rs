//! Scanning with compact filters: false positives, data that does not
//! match its header, and reorganisations.

use crate::common::*;
use qubiqoin_core::address::Address;
use qubiqoin_core::filter::{FILTER_M, Filter, filter_key, siphash24};
use qubiqoin_core::tx::{OutPoint, TX_VERSION, Transaction, TxOut, Witness};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_wallet_core::WalletError;
use qubiqoin_wallet_core::chain::ChainSource;
use qubiqoin_wallet_core::state::PendingStatus;
use qubiqoin_wallet_core::wallet::Wallet;

/// A 32-byte value that is not in the block but that the block's filter
/// reports as a possible member: a false positive, found by search (one
/// value in 784,931 is one).
fn false_positive(node: &TestNode, height: u64) -> Hash32 {
    let header = node.header(height).unwrap().unwrap();
    let filter = Filter::decode(&node.filter_at(height)).unwrap();
    assert!(!filter.is_empty());
    let key = filter_key(&header.prev, height);
    let f = filter.len() as u64 * FILTER_M;
    let mut n = 0u64;
    loop {
        n += 1;
        let mut element = [0xfau8; 32];
        element[..8].copy_from_slice(&n.to_le_bytes());
        let value = ((siphash24(&key, &element) as u128 * f as u128) >> 64) as u64;
        if filter.values().binary_search(&value).is_ok() {
            assert!(filter.matches(&header.prev, height, &element));
            return element;
        }
    }
}

fn watch(w: &mut Wallet, commitment: Hash32) {
    w.watch_address(&Address::new(NET, commitment).encode(), "watched")
        .unwrap();
}

#[test]
fn a_filter_false_positive_costs_one_block_and_nothing_else() {
    let node = base().node.fork();
    let height = 10;
    let fake = false_positive(&node, height);
    // The element really is not in the block.
    let block = node.block_at(height);
    assert!(block.txs.is_empty());
    assert!(node.payouts_at(height).iter().all(|p| p.owner != fake));

    let mut w = wallet(40);
    watch(&mut w, fake);
    let report = w.sync(&node).unwrap();
    assert_eq!(report.scanned_from, 0);
    assert_eq!(report.scanned_until, BASE_HEIGHT + 1);
    assert_eq!(report.blocks_fetched, 1);
    assert_eq!(report.false_positives, 1);
    assert_eq!((report.outputs_found, report.outputs_spent), (0, 0));
    assert_eq!(w.balance().total() + w.balance().watched, 0);
    assert!(w.state().outputs.is_empty());
    assert!(w.state().history.is_empty());
    assert_eq!(w.height(), Some(BASE_HEIGHT));
    // A wallet that watches nothing in the chain fetches no block at all.
    let mut idle = wallet(41);
    let report = idle.sync(&node).unwrap();
    assert_eq!((report.blocks_fetched, report.false_positives), (0, 0));
    // A second sync has nothing to do.
    let report = w.sync(&node).unwrap();
    assert_eq!(report.scanned_from, report.scanned_until);
    assert_eq!(report.blocks_fetched, 0);
}

#[test]
fn data_that_does_not_match_its_header_is_rejected() {
    let node = base().node.fork();
    let miner = base().miners[0];
    // The wallet watches the first miner, whose payouts are in blocks 5,
    // 10, .., 40.
    let expected: u64 = (1..=BASE_HEIGHT)
        .flat_map(|h| node.payouts_at(h))
        .filter(|p| p.owner == miner)
        .map(|p| p.value)
        .sum();
    assert!(expected > 0);
    let first: u64 = node
        .payouts_at(5)
        .iter()
        .filter(|p| p.owner == miner)
        .map(|p| p.value)
        .sum();
    let honest = node.block_at(10);
    let rejected = |tamper: Tamper, what: &str| {
        node.set_tamper(tamper);
        let mut w = wallet_with_gap(42, 1);
        watch(&mut w, miner);
        let err = w.sync(&node).unwrap_err();
        assert!(
            matches!(&err, WalletError::ChainData(m) if m.contains(what)),
            "{what}: {err}"
        );
        // Everything before the bad block was applied, nothing of it.
        assert_eq!(w.next_height(), 10);
        assert_eq!(w.balance().watched, first);
        assert_eq!(w.state().outputs.len(), 1);
        // With honest data the same wallet continues from where it stopped.
        node.set_tamper(Tamper::default());
        let report = w.sync(&node).unwrap();
        assert_eq!(report.scanned_from, 10);
        assert_eq!(w.balance().watched, expected);
    };

    // A block with an invented transaction that pays the watched address.
    let mut forged = honest.clone();
    forged.txs.push(Transaction {
        version: TX_VERSION,
        inputs: vec![OutPoint {
            txid: [0x77; 32],
            index: 0,
        }],
        outputs: vec![TxOut::Pay {
            value: 1_000 * COIN,
            commitment: miner,
        }],
        witnesses: vec![Witness {
            policy: Vec::new(),
            branch: 0,
            preimage: None,
            auths: Vec::new(),
        }],
    });
    rejected(
        Tamper {
            block: Some((10, forged.clone())),
            ..Tamper::default()
        },
        "does not match its header",
    );
    // The same forgery with the header's transaction root adjusted: the
    // header is then not the one the wallet got from the chain of headers.
    let mut reheadered = forged.clone();
    reheadered.header.tx_root = qubiqoin_core::types::tx_root(&reheadered.txs);
    reheadered.header.witness_root = qubiqoin_core::types::witness_root(&reheadered.txs);
    rejected(
        Tamper {
            block: Some((10, reheadered)),
            ..Tamper::default()
        },
        "not the block its header names",
    );
    // Another block of the chain served in its place.
    rejected(
        Tamper {
            block: Some((10, node.block_at(15))),
            ..Tamper::default()
        },
        "not the block its header names",
    );
    // Payouts with a changed value, an added payout, or none.
    let honest_payouts = node.payouts_at(10);
    let mut inflated = honest_payouts.clone();
    inflated[0].value += 1;
    let mut added = honest_payouts.clone();
    added.push(qubiqoin_core::reward::Payout {
        owner: miner,
        value: 5 * COIN,
    });
    for payouts in [inflated, added, Vec::new()] {
        rejected(
            Tamper {
                payouts: Some((10, payouts)),
                ..Tamper::default()
            },
            "payouts of block 10 do not match",
        );
    }
    // A filter that is not the one the header commits to: here the empty
    // filter, which would hide the block from the wallet.
    rejected(
        Tamper {
            filter: Some((10, vec![0, 0, 0, 0])),
            ..Tamper::default()
        },
        "filter of block 10 does not match",
    );
    let mut flipped = node.filter_at(10);
    let last = flipped.len() - 1;
    flipped[last] ^= 0x10;
    rejected(
        Tamper {
            filter: Some((10, flipped)),
            ..Tamper::default()
        },
        "filter of block 10 does not match",
    );
}

#[test]
fn reward_payouts_are_immature_until_their_maturity_height() {
    let node = base().node.fork();
    let m = base().miners;
    let mut a = synced(0, &node);
    let before = a.balance();
    // Every payout of the base chain (the last at height 40) is mature.
    assert_eq!(before.immature, 0);
    assert!(before.available > 0);
    assert_eq!(before.total(), before.available);
    // Block 45 pays out what the wallet earned in blocks 41 to 45.
    node.mine_block(m[1], &m, 4, vec![]);
    a.sync(&node).unwrap();
    let payout: u64 = node
        .payouts_at(BASE_HEIGHT + 1)
        .iter()
        .filter(|p| p.owner == m[0])
        .map(|p| p.value)
        .sum();
    assert!(payout > 0);
    let b = a.balance();
    assert_eq!(b.immature, payout);
    assert_eq!(b.available, before.available);
    let coin = a
        .unspent_outputs()
        .iter()
        .find(|o| o.reward && o.height == BASE_HEIGHT + 1)
        .expect("the new payout")
        .outpoint;
    assert!(!a.spendable_coins().iter().any(|o| o.outpoint == coin));
    let with_coin = || qubiqoin_wallet_core::send::PlanSpec {
        coins: Some(vec![coin]),
        ..qubiqoin_wallet_core::send::PlanSpec::pay(
            vec![TxOut::Pay {
                value: payout / 2,
                commitment: [0x21; 32],
            }],
            RATE,
        )
    };
    assert!(
        a.plan(with_coin()).is_err(),
        "an immature reward is no coin"
    );
    let mined = a
        .state()
        .history
        .iter()
        .find(|e| e.height == BASE_HEIGHT + 1)
        .unwrap();
    assert_eq!(mined.kind, qubiqoin_wallet_core::state::HistoryKind::Mined);
    assert_eq!(mined.received, payout);
    // Devnet maturity is two blocks: the payout of block 45 can be spent in
    // block 47, that is once block 46 is the tip.
    node.mine_block(m[1], &[], 0, vec![]);
    a.sync(&node).unwrap();
    let b = a.balance();
    assert_eq!(b.immature, 0);
    assert_eq!(b.available, before.available + payout);
    assert!(a.spendable_coins().iter().any(|o| o.outpoint == coin));
    let plan = a.plan(with_coin()).unwrap();
    assert_eq!(plan.psqt.inputs[0].spent_height, BASE_HEIGHT + 1);
    assert!(plan.psqt.inputs[0].reward);
}

#[test]
fn a_source_on_another_chain_is_refused() {
    let other = TestNode::for_network(Network::Testnet);
    let mut w = wallet(43);
    let err = w.sync(&other).unwrap_err();
    assert!(
        matches!(&err, WalletError::ChainData(m) if m.contains("another network")),
        "{err}"
    );
    assert_eq!(w.next_height(), 0);
    assert_eq!(w.height(), None);
}

#[test]
fn a_reorganisation_is_rewound_exactly() {
    let node = base().node.fork();
    let m = base().miners;
    let mut a = synced(0, &node);
    let mut c = synced(2, &node);
    let at_fork = a.state().clone();
    let balance_at_fork = a.balance();
    assert_eq!(a.height(), Some(BASE_HEIGHT));

    // ---- Branch one: a payment by the wallet, and three blocks ----
    let dest = c.new_address(None).unwrap().commitment;
    let plan = a.plan_payment(&[(dest, COIN)], RATE).unwrap();
    let change = plan.change.unwrap().1;
    let tx = run(&mut a, plan, &node);
    let spent_coin = tx.tx().inputs[0];
    node.mine_block(m[0], &m, 4, node.mempool());
    node.mine_block(m[0], &m, 4, vec![]);
    node.mine_block(m[0], &m, 4, vec![]);
    let report = a.sync(&node).unwrap();
    assert_eq!(report.rewound_to, None);
    assert!(report.outputs_found >= 2, "change and a payout");
    assert_eq!(report.outputs_spent, 1);
    let on_branch_one = a.state().clone();
    let balance_one = a.balance();
    assert_eq!(
        a.pending()[0].status,
        PendingStatus::Confirmed {
            height: BASE_HEIGHT + 1
        }
    );
    assert_ne!(balance_one, balance_at_fork);
    assert!(a.state().outputs[&spent_coin].spent.is_some());

    // ---- Branch two replaces it: four other blocks without the payment ----
    let branch_one = node.fork();
    let removed = node.undo(3);
    assert_eq!(removed.len(), 1);
    node.clear_mempool();
    for _ in 0..4 {
        node.mine_block(m[1], &m, 2, vec![]);
    }
    assert_eq!(node.height(), BASE_HEIGHT + 4);
    let report = a.sync(&node).unwrap();
    assert_eq!(report.rewound_to, Some(BASE_HEIGHT));
    assert_eq!(report.scanned_from, BASE_HEIGHT + 1);
    assert_eq!(report.scanned_until, BASE_HEIGHT + 5);

    // The wallet now holds exactly what a wallet that never saw branch one
    // holds: the same outputs, none of them spent, the same history.
    let mut fresh = synced(0, &node);
    assert_eq!(a.state().outputs, fresh.state().outputs);
    assert_eq!(a.state().history, fresh.state().history);
    assert_eq!(a.state().scan, fresh.state().scan);
    assert!(a.state().outputs[&spent_coin].spent.is_none());
    assert!(
        !a.state().outputs.keys().any(|o| o.txid == tx.txid()),
        "the change of the undone payment is gone"
    );
    // Its payment is unconfirmed again: the coin is reserved, the change
    // is pending, and nothing else differs from the fresh wallet.
    assert_eq!(a.pending()[0].status, PendingStatus::Broadcast);
    let (b, f) = (a.balance(), fresh.balance());
    let coin_value = fresh.state().outputs[&spent_coin].output.value();
    assert_eq!(b.available, f.available - coin_value);
    assert_eq!(b.unconfirmed, change);
    assert_eq!(b.immature, f.immature);
    assert_eq!(b.total(), f.total() - COIN - tx.fee());

    // The payment is still valid on the new branch: broadcast again, mined.
    assert_eq!(a.rebroadcast(&node), 1);
    confirm(&node, &mut [&mut a, &mut c, &mut fresh]);
    assert_eq!(
        a.pending()[0].status,
        PendingStatus::Confirmed {
            height: BASE_HEIGHT + 5
        }
    );
    assert_eq!(a.state().outputs, fresh.state().outputs);
    assert_eq!(a.balance(), fresh.balance());
    assert_eq!(a.balance().unconfirmed, 0);
    assert!(
        c.unspent_outputs()
            .iter()
            .any(|o| o.output.commitment() == Some(&dest) && o.output.value() == COIN)
    );

    // ---- And back: a wallet on branch two follows a switch to branch one ----
    // (Branch one is shorter here; the wallet follows its source, which is
    // responsible for serving the chain with the most work.)
    let report = fresh.sync(&branch_one).unwrap();
    assert_eq!(report.rewound_to, Some(BASE_HEIGHT));
    assert_eq!(fresh.state().outputs, on_branch_one.outputs);
    assert_eq!(fresh.state().history, on_branch_one.history);
    assert_eq!(fresh.balance(), balance_one);

    // ---- Rewinding to the fork point by hand gives the state at the fork ----
    let mut rewound = synced(0, &branch_one);
    rewound.rescan_from(BASE_HEIGHT + 1);
    assert_eq!(rewound.state().outputs, at_fork.outputs);
    assert_eq!(rewound.state().history, at_fork.history);
    assert_eq!(rewound.state().scan, at_fork.scan);
    assert_eq!(rewound.balance(), balance_at_fork);
    rewound.sync(&branch_one).unwrap();
    assert_eq!(rewound.state().outputs, on_branch_one.outputs);
    // A rescan from the very beginning finds everything again.
    rewound.rescan_from(0);
    assert!(rewound.state().outputs.is_empty());
    assert_eq!(rewound.height(), None);
    rewound.sync(&branch_one).unwrap();
    assert_eq!(rewound.state().outputs, on_branch_one.outputs);
    assert_eq!(rewound.balance(), balance_one);
}
