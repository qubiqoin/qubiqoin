//! The wallet's own unconfirmed change, on unconfirmed transactions put
//! into the wallet's state by hand: their graph does not depend on
//! signatures, so these tests sign nothing. The signed story against a
//! node is in `tests/wallet_parts/unconfirmed.rs`.
//!
//! The phrase is made from fixed public entropy and is for these tests only.

use crate::error::WalletError;
use crate::keys::{KeyPath, Purpose, RecoveryPhrase};
use crate::send::{PlanSpec, RELAY_DUST_THRESHOLD};
use crate::state::{OwnedOutput, Owner, PendingStatus, PendingTx};
use crate::wallet::{MAX_UNCONFIRMED_CHAIN, Wallet, WalletOptions};
use qubiqoin_core::tx::{OutPoint, TX_VERSION, Transaction, TxOut};
use qubiqoin_core::{Hash32, Network};

const COIN: u64 = 100_000_000;
const RATE: u64 = 1_000;
const SOMEONE: Hash32 = [0x5a; 32];

fn wallet() -> Wallet {
    // TEST entropy: never use it for anything else.
    let phrase = RecoveryPhrase::from_entropy(&[0x5e; 48]);
    let opts = WalletOptions {
        gap_limit: 2,
        ..WalletOptions::default()
    };
    let mut w = Wallet::create(Network::Devnet, &phrase, "", opts).expect("wallet");
    w.set_spend_unconfirmed_change(true);
    w
}

fn own(w: &mut Wallet, purpose: Purpose, index: u32) -> (KeyPath, Hash32) {
    let path = KeyPath::new(0, purpose, index);
    (path, w.key_at(path).expect("key").commitment)
}

/// A confirmed coin of `value` on the first receiving key.
fn coin(w: &mut Wallet, value: u64, seed: u8) -> OutPoint {
    let (path, commitment) = own(w, Purpose::Receive, 0);
    let outpoint = OutPoint {
        txid: [seed; 32],
        index: 0,
    };
    w.state.outputs.insert(
        outpoint,
        OwnedOutput {
            outpoint,
            output: TxOut::Pay { value, commitment },
            height: 3,
            reward: false,
            owner: Owner::Key(path),
            spent: None,
            name: None,
        },
    );
    outpoint
}

/// Records an unconfirmed transaction of the wallet.
fn push(w: &mut Wallet, inputs: Vec<OutPoint>, outputs: Vec<TxOut>) -> Hash32 {
    let tx = Transaction {
        version: TX_VERSION,
        inputs,
        outputs,
        witnesses: Vec::new(),
    };
    let txid = tx.txid();
    w.state.pending.push(PendingTx {
        txid,
        tx,
        fee: 40_000,
        submitted_height: 9,
        status: PendingStatus::Broadcast,
        replaces: None,
    });
    txid
}

/// A payment of `amount` to someone else from `input` worth `value`, with
/// change to change key `index`. Returns the txid and the change outpoint.
fn pay_from(
    w: &mut Wallet,
    input: OutPoint,
    value: u64,
    amount: u64,
    index: u32,
) -> (Hash32, OutPoint, u64) {
    let (_, change_to) = own(w, Purpose::Change, index);
    let change = value - amount - 40_000;
    let txid = push(
        w,
        vec![input],
        vec![
            TxOut::Pay {
                value: amount,
                commitment: SOMEONE,
            },
            TxOut::Pay {
                value: change,
                commitment: change_to,
            },
        ],
    );
    (txid, OutPoint { txid, index: 1 }, change)
}

#[test]
fn change_is_counted_once_and_spent_in_a_chain_no_deeper_than_the_nodes_relay() {
    let mut w = wallet();
    let first = coin(&mut w, 10 * COIN, 1);
    assert_eq!(w.balance().available, 10 * COIN);
    let (mut input, mut value) = (first, 10 * COIN);
    let mut chain = Vec::new();
    for depth in 1..=MAX_UNCONFIRMED_CHAIN {
        let (txid, change, left) = pay_from(&mut w, input, value, COIN / 10, depth as u32);
        chain.push(txid);
        (input, value) = (change, left);
        // Only the newest change counts: the earlier change is spent by the
        // next transaction of the wallet.
        let b = w.balance();
        assert_eq!(b.available, 0, "the coin is spent by the first payment");
        assert_eq!(b.unconfirmed, left, "depth {depth}");
        assert_eq!(b.unconfirmed_untrusted, 0);
        assert_eq!(b.spendable_with_change(), left);
        let listed = w.unconfirmed_change();
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].coin.outpoint, listed[0].depth), (change, depth));
        // A transaction spending it must be relayed: at most eight deep.
        let offered = w.spendable_unconfirmed_change();
        if depth < MAX_UNCONFIRMED_CHAIN {
            assert_eq!(offered.len(), 1, "depth {depth}");
            let plan = w
                .plan(PlanSpec::pay(
                    vec![TxOut::Pay {
                        value: COIN / 10,
                        commitment: SOMEONE,
                    }],
                    RATE,
                ))
                .expect("plan from unconfirmed change");
            assert_eq!(plan.psqt.tx.inputs, vec![change]);
        } else {
            assert!(offered.is_empty(), "a ninth link would be refused");
            assert!(matches!(
                w.plan(PlanSpec::pay(
                    vec![TxOut::Pay {
                        value: COIN / 10,
                        commitment: SOMEONE,
                    }],
                    RATE,
                )),
                Err(WalletError::InsufficientFunds { .. })
            ));
        }
    }
    // Parents before children, whatever order the file lists them in.
    w.state.pending.reverse();
    let order: Vec<Hash32> = w.pending_in_order().iter().map(|p| p.txid).collect();
    assert_eq!(order, chain);
    // Replacing a transaction whose change a later one spends would take
    // that one out of the pool: only the newest can be bumped.
    assert!(matches!(
        w.plan_fee_bump(&chain[0], 3 * RATE),
        Err(WalletError::Refused(m)) if m.contains("bump the latest")
    ));
    let last = *chain.last().unwrap();
    let bump = w.plan_fee_bump(&last, 3 * RATE).expect("the newest");
    assert_eq!(
        bump.psqt.tx.inputs,
        vec![OutPoint {
            txid: chain[6],
            index: 1
        }],
        "it spends the change of the one before"
    );

    // Abandoning a transaction forgets everything built on its change, and
    // its coin is free again.
    w.abandon_pending(&chain[3]).unwrap();
    assert_eq!(w.pending().len(), 3);
    assert_eq!(
        w.balance().unconfirmed,
        w.unconfirmed_change()[0].coin.output.value()
    );
    assert_eq!(w.unconfirmed_change()[0].depth, 3);
    w.abandon_pending(&chain[0]).unwrap();
    assert!(w.pending().is_empty());
    assert_eq!(w.balance().available, 10 * COIN);
    assert_eq!(w.balance().unconfirmed, 0);
}

#[test]
fn change_funded_by_others_is_neither_trusted_nor_spent() {
    let mut w = wallet();
    let mine = coin(&mut w, 2 * COIN, 2);
    let theirs = OutPoint {
        txid: [0x77; 32],
        index: 4,
    };
    let (_, to_me) = own(&mut w, Purpose::Receive, 1);
    let joint = push(
        &mut w,
        vec![mine, theirs],
        vec![TxOut::Pay {
            value: 3 * COIN,
            commitment: to_me,
        }],
    );
    let b = w.balance();
    assert_eq!(
        (b.available, b.unconfirmed, b.unconfirmed_untrusted),
        (0, 0, 3 * COIN)
    );
    assert_eq!(b.total(), 3 * COIN);
    assert!(w.unconfirmed_change().is_empty());
    assert!(w.coins_for_spending().is_empty());
    // What is built on it is not the wallet's alone either.
    let (_, change_to) = own(&mut w, Purpose::Change, 0);
    push(
        &mut w,
        vec![OutPoint {
            txid: joint,
            index: 0,
        }],
        vec![TxOut::Pay {
            value: 2 * COIN,
            commitment: change_to,
        }],
    );
    let b = w.balance();
    assert_eq!((b.unconfirmed, b.unconfirmed_untrusted), (0, 2 * COIN));
    assert!(w.unconfirmed_change().is_empty());
    assert!(matches!(
        w.plan(PlanSpec {
            coins: Some(vec![OutPoint {
                txid: joint,
                index: 0
            }]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN,
                    commitment: SOMEONE
                }],
                RATE
            )
        }),
        Err(WalletError::Invalid(m)) if m.contains("not a spendable coin")
    ));
}

#[test]
fn without_the_setting_unconfirmed_change_waits_for_a_block() {
    let mut w = wallet();
    w.set_spend_unconfirmed_change(false);
    let first = coin(&mut w, 2 * COIN, 3);
    let (_, receive) = own(&mut w, Purpose::Receive, 0);
    assert_eq!(w.address_balances()[&receive].confirmed, 2 * COIN);
    let (_, change, left) = pay_from(&mut w, first, 2 * COIN, COIN, 0);
    // Per address as in the balance: the coin is spent, the change confirming.
    let (_, change_to) = own(&mut w, Purpose::Change, 0);
    let by = w.address_balances();
    assert!(!by.contains_key(&receive), "an address that holds nothing");
    assert_eq!(
        (by[&change_to].confirmed, by[&change_to].unconfirmed),
        (0, left)
    );
    // Shown, and counted once, but not offered.
    assert_eq!(w.balance().unconfirmed, left);
    assert_eq!(w.unconfirmed_change().len(), 1);
    assert!(w.spendable_unconfirmed_change().is_empty());
    assert!(matches!(
        w.plan(PlanSpec::pay(
            vec![TxOut::Pay {
                value: COIN / 10,
                commitment: SOMEONE
            }],
            RATE
        )),
        Err(WalletError::InsufficientFunds { available: 0, .. })
    ));
    w.set_spend_unconfirmed_change(true);
    let plan = w
        .plan(PlanSpec::pay(
            vec![TxOut::Pay {
                value: COIN / 10,
                commitment: SOMEONE,
            }],
            RATE,
        ))
        .unwrap();
    assert_eq!(plan.psqt.tx.inputs, vec![change]);
}

#[test]
fn confirmed_coins_are_chosen_before_unconfirmed_change() {
    let mut w = wallet();
    let big = coin(&mut w, 5 * COIN, 4);
    let small = coin(&mut w, COIN, 5);
    let (_, change, _) = pay_from(&mut w, big, 5 * COIN, COIN / 2, 0);
    let pay = |v| {
        PlanSpec::pay(
            vec![TxOut::Pay {
                value: v,
                commitment: SOMEONE,
            }],
            RATE,
        )
    };
    // The confirmed coin suffices: the change (about 4.5 QBQ) is not used.
    let plan = w.plan(pay(COIN * 9 / 10)).unwrap();
    assert_eq!(plan.psqt.tx.inputs, vec![small]);
    // It does not: a selection among all coins, and one input (37 kB) is
    // better than the confirmed coin and the change.
    let plan = w.plan(pay(2 * COIN)).unwrap();
    assert_eq!(plan.psqt.tx.inputs, vec![change]);
    // Both are needed.
    let plan = w.plan(pay(5 * COIN)).unwrap();
    assert_eq!(plan.psqt.tx.inputs, vec![change, small]);
}

#[test]
fn the_dust_threshold_of_the_node_is_respected() {
    let mut w = wallet();
    coin(&mut w, 2 * COIN, 6);
    assert_eq!(w.dust_threshold(RATE), RELAY_DUST_THRESHOLD);
    // A node of 1.0.0 or 1.0.1 refuses outputs below 111,468 qubit.
    w.set_node_dust_threshold(111_468);
    assert_eq!(w.dust_threshold(RATE), 111_468);
    assert_eq!(
        w.dust_threshold(10 * RATE),
        371_560,
        "the input cost is larger"
    );
    let pay = |v| {
        PlanSpec::pay(
            vec![TxOut::Pay {
                value: v,
                commitment: SOMEONE,
            }],
            RATE,
        )
    };
    assert!(matches!(
        w.plan(pay(100_000)),
        Err(WalletError::Invalid(m)) if m.contains("dust") && m.contains("111468")
    ));
    w.plan(pay(111_468)).unwrap();
    w.set_node_dust_threshold(0);
    w.plan(pay(100_000)).unwrap();
}
