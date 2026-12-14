//! Coin selection, exact sizes and fees, the fee ceiling, the dry run,
//! interrupted signing and fee bumping.

use crate::assert_both_components_verify;
use crate::common::*;
use qubiqoin_core::CoreError;
use qubiqoin_core::params::MAX_TX_BYTES;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_wallet_core::WalletError;
use qubiqoin_wallet_core::chain::ChainSource;
use qubiqoin_wallet_core::send::{
    CoinStrategy, PAY_OUTPUT_BYTES, Plan, PlanSpec, RELAY_DUST_THRESHOLD, SINGLE_OWNER_INPUT_BYTES,
    dust_threshold, fee_for, input_cost, max_sweep_inputs,
};
use qubiqoin_wallet_core::state::PendingStatus;
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet};
use rayon::prelude::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The wallet's coins, largest first.
fn coins_of(w: &Wallet) -> Vec<(u64, OutPoint)> {
    let mut coins: Vec<(u64, OutPoint)> = w
        .spendable_coins()
        .iter()
        .map(|o| (o.output.value(), o.outpoint))
        .collect();
    coins.sort_by(|a, b| b.cmp(a));
    coins
}

fn pay(value: u64, commitment: [u8; 32]) -> Vec<TxOut> {
    vec![TxOut::Pay { value, commitment }]
}

#[test]
fn fee_arithmetic() {
    assert_eq!(fee_for(0, 1000), 0);
    assert_eq!(fee_for(1, 1000), 1);
    assert_eq!(fee_for(1000, 1), 1);
    assert_eq!(fee_for(1001, 1), 2);
    assert_eq!(fee_for(999, 1), 1);
    assert_eq!(fee_for(37_156, 1000), 37_156);
    assert_eq!(fee_for(37_156, 2500), 92_890);
    assert_eq!(fee_for(usize::MAX, u64::MAX), u64::MAX);
    assert_eq!(input_cost(1000), 37_156);
    // The nodes refuse a PAY output below 37,156 qubit at any rate.
    assert_eq!(dust_threshold(1), RELAY_DUST_THRESHOLD);
    assert_eq!(dust_threshold(1000), 37_156);
    assert_eq!(dust_threshold(2999), fee_for(37_156, 2999));
    assert_eq!(dust_threshold(3001), fee_for(37_156, 3001));
    assert_eq!(dust_threshold(10_000), 371_560);
    assert_eq!(SINGLE_OWNER_INPUT_BYTES, 36 + 2 + 37 + 1 + 1 + 1 + 37_078);
    // 28 single-owner inputs fit into a transaction; 29 do not.
    assert_eq!(max_sweep_inputs(), 28);
    const { assert!(6 + PAY_OUTPUT_BYTES + 28 * SINGLE_OWNER_INPUT_BYTES <= MAX_TX_BYTES) };
    const { assert!(6 + PAY_OUTPUT_BYTES + 29 * SINGLE_OWNER_INPUT_BYTES > MAX_TX_BYTES) };
}

#[test]
fn ordinary_selection_saves_dust_without_adding_inputs() {
    let node = base().node.fork();
    let mut funder = synced(0, &node);
    let mut recipient = synced(3, &node);
    let owner = recipient.new_address(None).unwrap().commitment;
    let small = COIN / 10;
    let funding = funder
        .plan_payment(
            &[(owner, small), (owner, 2 * small), (owner, 4 * small)],
            RATE,
        )
        .unwrap();
    run(&mut funder, funding, &node);
    confirm(&node, &mut [&mut recipient]);
    let coins = coins_of(&recipient);
    assert_eq!(coins.len(), 3);
    let dest = [0xaa; 32];

    for rate in [RATE, 1_501] {
        let plain = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES, rate);
        let change = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES, rate);
        let extra = change - plain;
        let dust = recipient.dust_threshold(rate);
        // Exact, cheaper than change, and equal cost all keep the small input.
        for remainder in [0, extra - 1, extra] {
            let spec = PlanSpec::pay(pay(small - plain - remainder, dest), rate);
            let plan = recipient.plan(spec).unwrap();
            assert_eq!(plan.psqt.tx.inputs, [coins[2].1]);
            assert_eq!((plan.fee, plan.change), (plain + remainder, None));
        }
        let amount = small - change - dust + 1;
        let auto = PlanSpec::pay(pay(amount, dest), rate);
        // The smallest coin burns dust minus one. The next coin makes
        // change and meets even a ceiling set exactly to the change fee.
        let saved = recipient
            .plan(PlanSpec {
                fee_ceiling: Some(change),
                ..auto.clone()
            })
            .unwrap();
        assert_eq!(saved.psqt.tx.inputs, [coins[1].1]);
        assert_eq!(saved.fee, change);
        assert_eq!(saved.change.unwrap().1, small + dust - 1);
        let manual = recipient
            .plan(PlanSpec {
                coins: Some(vec![coins[2].1]),
                ..auto.clone()
            })
            .unwrap();
        assert_eq!(manual.psqt.tx.inputs, [coins[2].1]);
        assert_eq!((manual.fee, manual.change), (change + dust - 1, None));
        assert!(matches!(
            recipient.plan(PlanSpec {
                fee_ceiling: Some(change - 1),
                ..auto
            }),
            Err(WalletError::FeeAboveCeiling { .. })
        ));
        // When the first coin can pay exactly dust in change, keep it.
        let boundary = recipient.plan_payment(&[(dest, amount - 1)], rate).unwrap();
        assert_eq!(boundary.psqt.tx.inputs, [coins[2].1]);
        assert_eq!(boundary.change.unwrap().1, dust);
        // Never buy an additional signature just to eliminate dust.
        let largest = recipient
            .plan_payment(&[(dest, 4 * small - change - 1)], rate)
            .unwrap();
        assert_eq!(largest.psqt.tx.inputs, [coins[0].1]);
        assert_eq!((largest.fee, largest.change), (change + 1, None));
    }

    // Honor the node's higher dust limit. The same rule covers a two-input
    // split payment using two recipients and no call to the manual selector.
    recipient.set_node_dust_threshold(111_468);
    let split_fee = fee_for(
        6 + 2 * SINGLE_OWNER_INPUT_BYTES + 3 * PAY_OUTPUT_BYTES,
        RATE,
    );
    let amount = 5 * small - split_fee - 80_000;
    let split = recipient
        .plan_payment(&[(dest, small), ([0xbb; 32], amount - small)], RATE)
        .unwrap();
    assert_eq!(split.psqt.tx.inputs, [coins[0].1, coins[1].1]);
    assert_eq!(split.fee, split_fee);
    assert_eq!(split.change.unwrap().1, small + 80_000);
}

#[test]
fn coin_selection_minimises_inputs_then_change() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    let dest = [0x5a; 32];
    let coins = coins_of(&a);
    assert!(coins.len() >= 6, "the base chain gives eight payouts");
    let values: Vec<u64> = coins.iter().map(|c| c.0).collect();
    let total: u64 = values.iter().sum();
    let largest = values[0];
    let smallest = *values.last().unwrap();
    let fee1 = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES, RATE);
    let fee1_change = fee_for(6 + SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES, RATE);
    let input_values =
        |p: &Plan| -> Vec<u64> { p.psqt.inputs.iter().map(|i| i.spent.value()).collect() };

    // A small amount: one input, and of all coins that suffice the
    // smallest (least change), not the largest.
    let amount = smallest / 2;
    let plan = a.plan(PlanSpec::pay(pay(amount, dest), RATE)).unwrap();
    assert_eq!(input_values(&plan), vec![smallest]);
    assert_eq!(plan.fee, fee1_change);
    assert_eq!(
        plan.size,
        6 + SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES
    );
    assert_eq!(plan.change.unwrap().1, smallest - amount - fee1_change);
    assert_eq!(plan.own_signatures, 1);
    // An amount only the largest coin covers.
    let amount = values[1] + 1;
    let plan = a.plan(PlanSpec::pay(pay(amount, dest), RATE)).unwrap();
    assert_eq!(input_values(&plan), vec![largest]);
    // More than any one coin: two inputs, never three, and less change
    // than the two largest would leave.
    let amount = largest + smallest / 2;
    let plan = a.plan(PlanSpec::pay(pay(amount, dest), RATE)).unwrap();
    let chosen = input_values(&plan);
    assert_eq!(chosen.len(), 2);
    let fee2 = fee_for(
        6 + 2 * SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES,
        RATE,
    );
    assert_eq!(plan.fee, fee2);
    let change = plan.change.unwrap().1;
    assert_eq!(change, chosen.iter().sum::<u64>() - amount - fee2);
    assert!(change <= values[0] + values[1] - amount - fee2);
    assert!(chosen.iter().sum::<u64>() <= values[0] + values[1]);
    // The same request always gives the same plan.
    let again = a.plan(PlanSpec::pay(pay(amount, dest), RATE)).unwrap();
    assert_eq!(again.psqt.tx.inputs, plan.psqt.tx.inputs);

    // Not enough.
    let err = a.plan(PlanSpec::pay(pay(total, dest), RATE)).unwrap_err();
    assert!(
        matches!(err, WalletError::InsufficientFunds { needed, available } if needed > total && available == total),
        "{err}"
    );

    // The consolidation-aware variant: the payment plus the smallest
    // coins, up to the stated number of inputs.
    let amount = smallest / 2;
    let plan = a
        .plan(PlanSpec {
            strategy: CoinStrategy::Consolidate { max_inputs: 4 },
            ..PlanSpec::pay(pay(amount, dest), RATE)
        })
        .unwrap();
    let mut chosen = input_values(&plan);
    chosen.sort_unstable();
    let mut want: Vec<u64> = values.iter().rev().take(4).copied().collect();
    want.sort_unstable();
    assert_eq!(chosen, want, "the four smallest coins");
    assert_eq!(
        plan.fee,
        fee_for(
            6 + 4 * SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES,
            RATE
        )
    );
    assert_eq!(
        plan.size,
        6 + 4 * SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES
    );
    // Consolidation never goes over the fee ceiling: with a ceiling that
    // allows two inputs it stops there.
    let ceiling = fee_for(
        6 + 2 * SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES,
        RATE,
    );
    let plan = a
        .plan(PlanSpec {
            strategy: CoinStrategy::Consolidate { max_inputs: 8 },
            fee_ceiling: Some(ceiling),
            ..PlanSpec::pay(pay(amount, dest), RATE)
        })
        .unwrap();
    assert_eq!(plan.psqt.inputs.len(), 2);

    // Dust-aware change, with one chosen coin: change of exactly the dust
    // threshold is made; one qubit less goes to the fee instead.
    let coin = coins[0];
    let dust = dust_threshold(RATE);
    // At the minimum rate the nodes' relay rule decides, not the cost of
    // spending (QBQ-SOAK-1: change of 89,991 qubit was refused by every node).
    assert_eq!(dust, RELAY_DUST_THRESHOLD);
    let with_coin = |amount: u64| PlanSpec {
        coins: Some(vec![coin.1]),
        ..PlanSpec::pay(pay(amount, dest), RATE)
    };
    let plan = a.plan(with_coin(coin.0 - fee1_change - dust)).unwrap();
    assert_eq!(plan.change.map(|c| c.1), Some(dust));
    assert_eq!(plan.fee, fee1_change);
    assert_eq!(plan.psqt.tx.outputs.len(), 2);
    let plan = a.plan(with_coin(coin.0 - fee1_change - dust + 1)).unwrap();
    assert_eq!(plan.change, None);
    assert_eq!(plan.psqt.tx.outputs.len(), 1);
    assert_eq!(plan.fee, fee1_change + dust - 1);
    assert_eq!(plan.size, 6 + SINGLE_OWNER_INPUT_BYTES + PAY_OUTPUT_BYTES);
    // Exactly the coin: no change, the plain fee.
    let plan = a.plan(with_coin(coin.0 - fee1)).unwrap();
    assert_eq!((plan.change, plan.fee), (None, fee1));
    // One qubit more than the coin can pay.
    assert!(matches!(
        a.plan(with_coin(coin.0 - fee1 + 1)),
        Err(WalletError::InsufficientFunds { .. })
    ));
    // A payment that is itself dust is refused.
    let err = a
        .plan(PlanSpec::pay(pay(dust - 1, dest), RATE))
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Invalid(m) if m.contains("dust")),
        "{err}"
    );
    a.plan(PlanSpec::pay(pay(dust, dest), RATE)).unwrap();
    // A coin that is not the wallet's, a zero rate, no outputs.
    let foreign = OutPoint {
        txid: [9; 32],
        index: 0,
    };
    assert!(
        a.plan(PlanSpec {
            coins: Some(vec![foreign]),
            ..PlanSpec::pay(pay(COIN, dest), RATE)
        })
        .is_err()
    );
    assert!(a.plan(PlanSpec::pay(pay(COIN, dest), 0)).is_err());
    assert!(a.plan(PlanSpec::pay(vec![], RATE)).is_err());

    // The fee ceiling: of the request, and of the wallet's settings.
    let err = a
        .plan(PlanSpec {
            fee_ceiling: Some(fee1_change - 1),
            ..PlanSpec::pay(pay(smallest / 2, dest), RATE)
        })
        .unwrap_err();
    assert_eq!(
        err,
        WalletError::FeeAboveCeiling {
            fee: fee1_change,
            ceiling: fee1_change - 1
        }
    );
    a.plan(PlanSpec {
        fee_ceiling: Some(fee1_change),
        ..PlanSpec::pay(pay(smallest / 2, dest), RATE)
    })
    .unwrap();
    // The default ceiling is 1 QBQ: at three thousand times the usual rate
    // a one-input payment would cost 1.1 QBQ.
    let err = a
        .plan_payment(&[(dest, 2 * COIN)], 3_000 * RATE)
        .unwrap_err();
    assert!(
        matches!(err, WalletError::FeeAboveCeiling { ceiling, .. } if ceiling == COIN),
        "{err}"
    );
    a.settings_mut().fee_ceiling = 10;
    assert!(matches!(
        a.plan_payment(&[(dest, smallest / 2)], RATE),
        Err(WalletError::FeeAboveCeiling { ceiling: 10, .. })
    ));
    a.settings_mut().fee_ceiling = COIN;

    // Sweeping: the estimate is exactly what the plans add up to.
    let estimate = a.estimate_sweep(RATE);
    assert_eq!(estimate.inputs, coins.len());
    assert_eq!(estimate.skipped, 0);
    assert_eq!(estimate.transactions, 1);
    assert_eq!(
        estimate.size,
        6 + PAY_OUTPUT_BYTES + coins.len() * SINGLE_OWNER_INPUT_BYTES
    );
    assert_eq!(estimate.fee, fee_for(estimate.size, RATE));
    assert_eq!(estimate.output, total - estimate.fee);
    let own = a.new_address(None).unwrap().commitment;
    let plans = a.plan_sweep(own, RATE, None).unwrap();
    assert_eq!(plans.len(), estimate.transactions);
    assert_eq!(plans.iter().map(|p| p.size).sum::<usize>(), estimate.size);
    assert_eq!(plans.iter().map(|p| p.fee).sum::<u64>(), estimate.fee);
    assert_eq!(plans[0].psqt.tx.outputs, pay(estimate.output, own));
    assert_eq!(plans[0].change, None);
    assert_eq!(plans[0].own_signatures, coins.len());
    // At a rate at which the smallest coin costs more than it holds, it is
    // left out and reported.
    let high = smallest * 1000 / SINGLE_OWNER_INPUT_BYTES as u64 + 1;
    let e = a.estimate_sweep(high);
    assert!(e.skipped >= 1);
    assert_eq!(e.inputs + e.skipped, coins.len());
}

#[test]
fn sizes_are_exact_and_only_complete_transactions_leave_the_wallet() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    let mut c = synced(2, &node);
    let dest = c.new_address(None).unwrap().commitment;
    let coins = coins_of(&a);
    let amount = COIN / 4;

    // ---- Plans with one to five inputs: sizes and fees before signing ----
    let mut plans: Vec<Plan> = Vec::new();
    for n in 1..=5usize {
        let chosen: Vec<OutPoint> = coins[..n].iter().map(|c| c.1).collect();
        let plan = a
            .plan(PlanSpec {
                coins: Some(chosen.clone()),
                ..PlanSpec::pay(pay(amount, dest), RATE)
            })
            .unwrap();
        assert_eq!(plan.psqt.tx.inputs, chosen);
        assert_eq!(
            plan.size,
            6 + n * SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES
        );
        assert_eq!(plan.fee, fee_for(plan.size, RATE));
        assert_eq!(plan.psqt.final_size(), Some(plan.size));
        let value: u64 = coins[..n].iter().map(|c| c.0).sum();
        assert_eq!(plan.change.unwrap().1, value - amount - plan.fee);
        assert_eq!(plan.own_signatures, n);
        // Nothing is signed yet, and nothing can be extracted.
        assert!(plan.psqt.extract().is_err());
        assert!(!plan.psqt.inspect().unwrap().complete);
        plans.push(plan);
    }

    // ---- Signing: four plans in parallel, the three-input plan
    //      sequentially with an interruption ----
    let mut interrupted_plan = plans.remove(2);
    let cancel = AtomicBool::new(false);
    let seen: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    let record = |done: usize, total: usize| seen.lock().unwrap().push((done, total));
    // Stops the signing after the first signature.
    let progress = |done: usize, total: usize| {
        record(done, total);
        if done == 1 {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let a_ref = &a;
    let (interrupted, signed) = rayon::join(
        || {
            a_ref.sign_psqt(
                &mut interrupted_plan.psqt,
                &SignOptions {
                    progress: Some(&progress),
                    cancel: Some(&cancel),
                    batch: Some(1),
                    ..SignOptions::default()
                },
            )
        },
        || {
            plans
                .par_iter_mut()
                .map(|p| {
                    let counted: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
                    let count =
                        |done: usize, total: usize| counted.lock().unwrap().push((done, total));
                    let report = a_ref.sign_psqt(
                        &mut p.psqt,
                        &SignOptions {
                            progress: Some(&count),
                            ..SignOptions::default()
                        },
                    );
                    (report, counted.into_inner().unwrap())
                })
                .collect::<Vec<_>>()
        },
    );
    // The interrupted signing: one signature made, two missing.
    assert_eq!(
        interrupted.unwrap_err(),
        WalletError::SigningInterrupted { done: 1, total: 3 }
    );
    assert_eq!(*seen.lock().unwrap(), vec![(1, 3)]);
    let summary = interrupted_plan.psqt.inspect().unwrap();
    assert!(!summary.complete);
    assert_eq!(summary.inputs.iter().filter(|i| i.complete).count(), 1);
    // It never yields a transaction: not by extraction, not by the dry run.
    assert!(interrupted_plan.psqt.extract().is_err());
    let err = a
        .finalize_psqt(&mut interrupted_plan.psqt, &node, None)
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("0 of 1 required")),
        "{err}"
    );
    assert!(interrupted_plan.psqt.extract().is_err());
    // The partial state survives export and import ...
    let mut resumed =
        qubiqoin_wallet_core::Psqt::from_base64(&interrupted_plan.psqt.to_base64()).unwrap();
    assert_eq!(resumed, interrupted_plan.psqt);
    // ... and signing continues where it stopped.
    seen.lock().unwrap().clear();
    let report = a
        .sign_psqt(
            &mut resumed,
            &SignOptions {
                progress: Some(&record),
                ..SignOptions::default()
            },
        )
        .unwrap();
    assert_eq!(report.signed, 2);
    let mut calls = seen.lock().unwrap().clone();
    calls.sort_unstable();
    assert_eq!(calls, vec![(1, 2), (2, 2)]);
    // Signing a complete PSQT again does nothing.
    assert_eq!(
        a.sign_psqt(&mut resumed, &SignOptions::default())
            .unwrap()
            .signed,
        0
    );
    interrupted_plan.psqt = resumed;

    // The plans signed in parallel reported every signature.
    for (p, (report, calls)) in plans.iter().zip(&signed) {
        let n = p.psqt.tx.inputs.len();
        assert_eq!(report.as_ref().unwrap().signed, n);
        let mut calls = calls.clone();
        calls.sort_unstable();
        assert_eq!(calls, (1..=n).map(|i| (i, n)).collect::<Vec<_>>());
    }
    plans.insert(2, interrupted_plan);

    // ---- The dry run: predicted size and fee equal the actual ones ----
    let mut verified = Vec::new();
    for plan in plans.iter_mut() {
        let tx = a
            .finalize_psqt(&mut plan.psqt, &node, Some(plan.fee_ceiling))
            .unwrap();
        assert_eq!(tx.size(), plan.size);
        assert_eq!(tx.tx().to_bytes().len(), plan.size);
        assert_eq!(tx.tx().encoded_len(), plan.size);
        assert_eq!(tx.fee(), plan.fee);
        assert_eq!(tx.txid(), plan.psqt.txid());
        let spent: Vec<TxOut> = plan.psqt.spent_outputs();
        assert_both_components_verify(tx.tx(), &spent, a.domain());
        verified.push(tx);
    }
    // The ceiling is enforced again at the dry run.
    let fee0 = plans[0].fee;
    let err = a
        .finalize_psqt(&mut plans[0].psqt, &node, Some(fee0 - 1))
        .unwrap_err();
    assert_eq!(
        err,
        WalletError::FeeAboveCeiling {
            fee: fee0,
            ceiling: fee0 - 1
        }
    );

    // ---- The dry run catches a broken signature ----
    let good = verified[0].tx().clone();
    a.dry_run(&good, &node, None).unwrap();
    let bad_auth = WalletError::Consensus(CoreError::Invalid("invalid authorization"));
    let mut bad = good.clone();
    bad.witnesses[0].auths[0].slh_sig[1000] ^= 0x01;
    assert_eq!(a.dry_run(&bad, &node, None).unwrap_err(), bad_auth);
    assert!(node.submit_tx(&bad).is_err(), "the node refuses it as well");
    let mut bad = good.clone();
    bad.witnesses[0].auths[0].ml_sig[1000] ^= 0x01;
    assert_eq!(a.dry_run(&bad, &node, None).unwrap_err(), bad_auth);
    // An output changed after signing.
    let mut bad = good.clone();
    bad.outputs[0] = TxOut::Pay {
        value: amount + 1,
        commitment: dest,
    };
    assert_eq!(a.dry_run(&bad, &node, None).unwrap_err(), bad_auth);
    // The same through a PSQT: a signature that does not verify is not
    // finalized, and the PSQT gives no transaction.
    let mut broken = plans[1].psqt.clone();
    broken.inputs[1].auths[0].ml_sig.as_mut().unwrap()[7] ^= 0x01;
    let err = a.finalize_psqt(&mut broken, &node, None).unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("do not verify")),
        "{err}"
    );
    assert!(broken.extract().is_err());
    assert!(node.mempool().is_empty(), "nothing was broadcast so far");

    // ---- Broadcast, then replace with a higher fee ----
    let before = a.balance();
    let tx1 = verified.remove(0);
    let txid1 = a.broadcast(tx1.clone(), &node).unwrap();
    assert_eq!(txid1, tx1.txid());
    let after = a.balance();
    let change1 = plans[0].change.unwrap().1;
    assert_eq!(after.unconfirmed, change1);
    assert_eq!(after.available, before.available - coins[0].0);
    assert_eq!(a.pending().len(), 1);
    assert_eq!(a.pending()[0].status, PendingStatus::Broadcast);
    // The coin is reserved: a new payment does not use it.
    let other = a.plan(PlanSpec::pay(pay(amount, dest), RATE)).unwrap();
    assert!(!other.psqt.tx.inputs.contains(&coins[0].1));

    assert!(a.plan_fee_bump(&txid1, RATE).is_err(), "not a higher fee");
    assert!(
        a.plan_fee_bump(&[0; 32], 3 * RATE).is_err(),
        "unknown transaction"
    );
    let bump = a.plan_fee_bump(&txid1, 3 * RATE).unwrap();
    assert_eq!(bump.psqt.tx.inputs, tx1.tx().inputs);
    assert_eq!(bump.psqt.tx.outputs[0], tx1.tx().outputs[0]);
    assert_eq!(bump.size, tx1.size());
    assert_eq!(bump.fee, 3 * tx1.fee());
    let (change_index, change2) = bump.change.unwrap();
    assert_eq!(change2, change1 - 2 * tx1.fee());
    // The change stays on the same key.
    assert_eq!(
        bump.psqt.tx.outputs[change_index].commitment(),
        tx1.tx().outputs[1].commitment()
    );
    let tx2 = run(&mut a, bump, &node);
    assert_ne!(tx2.txid(), txid1);
    let status = |w: &Wallet, txid| {
        w.pending()
            .iter()
            .find(|p| p.txid == txid)
            .map(|p| p.status)
    };
    assert_eq!(
        status(&a, txid1),
        Some(PendingStatus::Replaced { by: tx2.txid() })
    );
    assert_eq!(status(&a, tx2.txid()), Some(PendingStatus::Broadcast));
    assert_eq!(
        a.pending()
            .iter()
            .find(|p| p.txid == tx2.txid())
            .unwrap()
            .replaces,
        Some(txid1)
    );
    assert_eq!(a.balance().unconfirmed, change2);
    let pool: Vec<_> = node.mempool().iter().map(|t| t.txid()).collect();
    assert_eq!(pool, vec![tx2.txid()], "the node replaced the transaction");
    // A replacement that does not pay more is refused by the node.
    assert!(node.submit_tx(tx1.tx()).is_err());

    confirm(&node, &mut [&mut a, &mut c]);
    let height = node.height();
    assert_eq!(
        status(&a, tx2.txid()),
        Some(PendingStatus::Confirmed { height })
    );
    assert_eq!(status(&a, txid1), None, "the replaced transaction is gone");
    let received: u64 = c
        .unspent_outputs()
        .iter()
        .filter(|o| o.output.commitment() == Some(&dest))
        .map(|o| o.output.value())
        .sum();
    assert_eq!(received, amount, "paid once");
    // The wallet's total: what it had, minus the payment and the higher
    // fee, plus the reward paid out in the new block.
    let mined: u64 = node
        .payouts_at(height)
        .iter()
        .filter(|p| p.owner == base().miners[0])
        .map(|p| p.value)
        .sum();
    assert_eq!(
        a.balance().total(),
        before.total() - amount - tx2.fee() + mined
    );
    assert_eq!(a.balance().unconfirmed, 0);
    // The other dry-run transactions spent the same coin: they are no
    // longer valid, and the wallet's dry run says so.
    assert_eq!(
        a.dry_run(verified[0].tx(), &node, None).unwrap_err(),
        WalletError::Consensus(CoreError::MissingInput)
    );
}
