//! Payments in a row from one coin before any block: the wallet spends the
//! change of its own unconfirmed transactions, counts it once, and follows
//! the chain of them through the block that confirms it, a reorganisation
//! that returns it to the pool, a pool that dropped it, and a conflict.

use crate::common::*;
use qubiqoin_core::Hash32;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_wallet_core::WalletError;
use qubiqoin_wallet_core::send::{PAY_OUTPUT_BYTES, PlanSpec, SINGLE_OWNER_INPUT_BYTES, fee_for};
use qubiqoin_wallet_core::state::PendingStatus;
use qubiqoin_wallet_core::wallet::Wallet;

/// What `w` holds unspent on `commitment`.
fn held(w: &Wallet, commitment: &Hash32) -> u64 {
    w.unspent_outputs()
        .iter()
        .filter(|o| o.output.commitment() == Some(commitment))
        .map(|o| o.output.value())
        .sum()
}

fn status(w: &Wallet, txid: Hash32) -> Option<PendingStatus> {
    w.pending()
        .iter()
        .find(|p| p.txid == txid)
        .map(|p| p.status)
}

fn change_of(txid: Hash32) -> OutPoint {
    OutPoint { txid, index: 1 }
}

#[test]
fn eight_signed_batches_from_one_coin_then_confirm_and_reorganise() {
    use qubiqoin_wallet_core::wallet::MAX_UNCONFIRMED_CHAIN;
    use std::collections::BTreeSet;

    const ROWS: usize = 1_000;
    const VALUE: u64 = COIN / 1_000;
    const INITIAL: u64 = 12 * COIN;
    let node = base().node.fork();
    let mut funding = synced(0, &node);
    let mut payer = synced(81, &node);
    let mut recipient = synced(82, &node);
    let destination = recipient.new_address(None).unwrap().commitment;
    let address = payer.new_address(None).unwrap().commitment;
    let deposit = funding.plan_payment(&[(address, INITIAL)], RATE).unwrap();
    let deposited = run(&mut funding, deposit, &node);
    confirm(&node, &mut [&mut payer, &mut recipient]);
    payer.set_spend_unconfirmed_change(true);
    payer.set_unconfirmed_change_allowlist(Some(BTreeSet::new()));
    let mut point = OutPoint {
        txid: deposited.txid(),
        index: 0,
    };
    let mut remaining = INITIAL;
    let mut ids = Vec::new();
    for depth in 1..=MAX_UNCONFIRMED_CHAIN {
        let mut payments = vec![(destination, VALUE)];
        for row in 1..ROWS {
            let mut commitment = [0x72; 32];
            commitment[..8].copy_from_slice(&((depth * ROWS + row) as u64).to_be_bytes());
            payments.push((commitment, VALUE));
        }
        let plan = payer.plan_payment(&payments, RATE).unwrap();
        assert_eq!(plan.psqt.tx.inputs, [point]);
        assert_eq!(plan.own_signatures, 1);
        assert_eq!(
            plan.size,
            6 + SINGLE_OWNER_INPUT_BYTES + (ROWS + 1) * PAY_OUTPUT_BYTES
        );
        let fee = fee_for(plan.size, RATE);
        assert_eq!(plan.fee, fee);
        remaining -= fee + ROWS as u64 * VALUE;
        assert_eq!(plan.change, Some((ROWS, remaining)));
        payer.check_change_inputs(&[point]).unwrap();
        let tx = run(&mut payer, plan, &node);
        assert!(payer.check_change_inputs(&[point]).is_err());
        assert_eq!(payer.spendable_balance(), 0, "no fresh pool evidence");
        assert_eq!(payer.balance().total(), remaining);
        assert_eq!(payer.balance().unconfirmed, remaining);
        ids.push(tx.txid());
        let pool = node.mempool();
        assert_eq!(pool.iter().map(|t| t.txid()).collect::<Vec<_>>(), ids);
        assert_eq!(pool.last().unwrap().outputs[ROWS].value(), remaining);
        point = OutPoint {
            txid: tx.txid(),
            index: ROWS as u32,
        };
        payer.set_unconfirmed_change_allowlist(Some(BTreeSet::from([point])));
        if depth < MAX_UNCONFIRMED_CHAIN {
            assert_eq!(payer.spendable_balance(), remaining);
            payer.check_change_inputs(&[point]).unwrap();
        }
    }
    assert_eq!(payer.spendable_balance(), 0);
    assert!(payer.check_change_inputs(&[point]).is_err());
    assert!(payer.plan_payment(&[(destination, VALUE)], RATE).is_err());
    assert_eq!(recipient.spendable_balance(), 0);
    confirm(&node, &mut [&mut payer, &mut recipient]);
    assert_eq!(payer.spendable_balance(), remaining);
    assert_eq!(
        recipient.spendable_balance(),
        MAX_UNCONFIRMED_CHAIN as u64 * VALUE
    );
    assert_eq!(payer.balance().unconfirmed, 0);
    payer.check_change_inputs(&[point]).unwrap();
    for id in &ids {
        assert_eq!(
            status(&payer, *id),
            Some(PendingStatus::Confirmed {
                height: node.height()
            })
        );
    }
    assert_eq!(node.undo(1).len(), MAX_UNCONFIRMED_CHAIN);
    node.clear_mempool();
    node.mine_block(base().miners[1], &base().miners, 2, vec![]);
    payer.sync(&node).unwrap();
    assert_eq!(payer.unconfirmed_change_allowlist(), Some(&BTreeSet::new()));
    assert_eq!(payer.spendable_balance(), 0);
    assert_eq!(payer.balance().total(), remaining);
    assert_eq!(payer.rebroadcast(&node), MAX_UNCONFIRMED_CHAIN);
    confirm(&node, &mut [&mut payer, &mut recipient]);
    assert_eq!(payer.spendable_balance(), remaining);
    assert_eq!(
        recipient.spendable_balance(),
        MAX_UNCONFIRMED_CHAIN as u64 * VALUE
    );
}

#[test]
fn payments_in_a_row_from_one_coin() {
    let node = base().node.fork();
    let m = base().miners;
    let mut a = synced(0, &node);
    let mut b = synced(51, &node);
    let mut c = synced(52, &node);
    let dest = c.new_address(None).unwrap().commitment;

    // ---- One coin of 2 QBQ ----
    let to_b = b.new_address(None).unwrap().commitment;
    let plan = a.plan_payment(&[(to_b, 2 * COIN)], RATE).unwrap();
    run(&mut a, plan, &node);
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    assert_eq!(b.spendable_coins().len(), 1);
    assert_eq!(b.balance().available, 2 * COIN);
    let fee = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES, RATE);

    // ---- 1 QBQ ----
    let p1 = b.plan_payment(&[(dest, COIN)], RATE).unwrap();
    let t1 = run(&mut b, p1, &node);
    assert_eq!(t1.fee(), fee);
    let change1 = 2 * COIN - COIN - fee;
    let bal = b.balance();
    assert_eq!((bal.available, bal.unconfirmed), (0, change1));
    assert_eq!(bal.total(), change1, "the balance does not vanish");
    // Without the setting the next payment waits for a block (the wallet
    // daemon of an exchange keeps it off).
    assert!(matches!(
        b.plan_payment(&[(dest, 3 * COIN / 10)], RATE),
        Err(WalletError::InsufficientFunds { available: 0, .. })
    ));
    b.set_spend_unconfirmed_change(true);

    // ---- 0.3 QBQ: two payments in a row ----
    let p2 = b.plan_payment(&[(dest, 3 * COIN / 10)], RATE).unwrap();
    assert_eq!(p2.psqt.tx.inputs, vec![change_of(t1.txid())]);
    let t2 = run(&mut b, p2, &node);
    let change2 = change1 - 3 * COIN / 10 - fee;
    let bal = b.balance();
    assert_eq!(
        (bal.available, bal.unconfirmed),
        (0, change2),
        "counted once"
    );
    assert_eq!(bal.total(), change2);
    assert_eq!(node.mempool().len(), 2, "the node took the chain");

    // ---- 0.001 QBQ: three in a row ----
    let p3 = b.plan_payment(&[(dest, COIN / 1000)], RATE).unwrap();
    assert_eq!(p3.psqt.tx.inputs, vec![change_of(t2.txid())]);
    let t3 = run(&mut b, p3, &node);
    let change3 = change2 - COIN / 1000 - fee;
    let bal = b.balance();
    assert_eq!((bal.available, bal.unconfirmed), (0, change3));
    assert_eq!(bal.spendable_with_change(), change3);
    let left = b.unconfirmed_change();
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].coin.outpoint, left[0].depth),
        (change_of(t3.txid()), 3)
    );
    let ids = [t1.txid(), t2.txid(), t3.txid()];
    let order: Vec<Hash32> = b.pending_in_order().iter().map(|p| p.txid).collect();
    assert_eq!(order, ids);
    let pool: Vec<Hash32> = node.mempool().iter().map(|t| t.txid()).collect();
    assert_eq!(pool, ids);

    // ---- One block confirms all three ----
    confirm(&node, &mut [&mut b, &mut c]);
    let height = node.height();
    for id in ids {
        assert_eq!(status(&b, id), Some(PendingStatus::Confirmed { height }));
    }
    let bal = b.balance();
    assert_eq!(
        (bal.available, bal.unconfirmed, bal.total()),
        (change3, 0, change3)
    );
    assert_eq!(held(&c, &dest), COIN + 3 * COIN / 10 + COIN / 1000);

    // ---- A reorganisation returns the chain to the pool ----
    assert_eq!(node.undo(1).len(), 3);
    node.clear_mempool();
    node.mine_block(m[1], &m, 2, vec![]);
    node.mine_block(m[1], &m, 2, vec![]);
    let report = b.sync(&node).unwrap();
    assert_eq!(report.rewound_to, Some(height - 1));
    for id in ids {
        assert_eq!(status(&b, id), Some(PendingStatus::Broadcast));
    }
    let bal = b.balance();
    assert_eq!(
        (bal.available, bal.unconfirmed, bal.total()),
        (0, change3, change3),
        "the coin is spent by the chain; only its newest change counts"
    );
    assert_eq!(b.spendable_unconfirmed_change().len(), 1);
    // Handed back parents first, so that the node takes every link.
    assert_eq!(b.rebroadcast(&node), 3);
    let pool: Vec<Hash32> = node.mempool().iter().map(|t| t.txid()).collect();
    assert_eq!(pool, ids);
    confirm(&node, &mut [&mut b, &mut c]);
    assert_eq!(b.balance().available, change3);
    assert_eq!(b.balance().unconfirmed, 0);

    // ---- The pool drops two newer payments; they are handed over again ----
    let p4 = b.plan_payment(&[(dest, COIN / 10)], RATE).unwrap();
    let t4 = run(&mut b, p4, &node);
    assert_eq!(t4.tx().inputs, vec![change_of(t3.txid())]);
    let p5 = b.plan_payment(&[(dest, COIN / 20)], RATE).unwrap();
    assert_eq!(p5.psqt.tx.inputs, vec![change_of(t4.txid())]);
    let t5 = run(&mut b, p5, &node);
    let change5 = change3 - COIN / 10 - COIN / 20 - 2 * fee;
    assert_eq!(b.balance().unconfirmed, change5);
    // Replacing the first would take the second out of the pool.
    assert!(matches!(
        b.plan_fee_bump(&t4.txid(), 3 * RATE),
        Err(WalletError::Refused(_))
    ));
    let bump = b.plan_fee_bump(&t5.txid(), 3 * RATE).unwrap();
    assert_eq!(bump.psqt.tx.inputs, t5.tx().inputs);
    node.clear_mempool();
    b.sync(&node).unwrap();
    assert_eq!(status(&b, t4.txid()), Some(PendingStatus::Broadcast));
    assert_eq!(status(&b, t5.txid()), Some(PendingStatus::Broadcast));
    assert_eq!(b.balance().unconfirmed, change5, "still the wallet's");
    assert_eq!(b.rebroadcast(&node), 2);
    let pool: Vec<Hash32> = node.mempool().iter().map(|t| t.txid()).collect();
    assert_eq!(pool, vec![t4.txid(), t5.txid()]);

    // ---- A conflict: another copy of the wallet spends the same coin ----
    node.clear_mempool();
    let mut copy = synced(51, &node);
    let coin = change_of(t3.txid());
    let other = copy
        .plan(PlanSpec {
            coins: Some(vec![coin]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN / 5,
                    commitment: dest,
                }],
                RATE,
            )
        })
        .unwrap();
    run(&mut copy, other, &node);
    confirm(&node, &mut [&mut b, &mut copy]);
    let height = node.height();
    assert_eq!(
        status(&b, t4.txid()),
        Some(PendingStatus::Conflicted { height })
    );
    assert_eq!(
        status(&b, t5.txid()),
        Some(PendingStatus::Conflicted { height }),
        "what spent its change can never be confirmed either"
    );
    let bal = b.balance();
    assert_eq!(bal.unconfirmed, 0);
    assert!(b.unconfirmed_change().is_empty());
    assert_eq!(bal, copy.balance(), "exactly what the other copy holds");
    assert_eq!(bal.available, change3 - COIN / 5 - fee);
}
