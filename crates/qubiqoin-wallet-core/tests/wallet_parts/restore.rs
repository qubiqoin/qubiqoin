//! Restoring from the recovery phrase alone.

use crate::assert_both_components_verify;
use crate::common::*;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::keys::{KeyPath, Purpose};
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::send::PlanSpec;
use qubiqoin_wallet_core::state::{HistoryKind, Owner, PendingStatus};
use qubiqoin_wallet_core::wallet::{VerifiedTx, Wallet};

/// The spent output of every input of `tx`, from the wallet's records.
fn spent_outputs(w: &Wallet, tx: &VerifiedTx) -> Vec<TxOut> {
    tx.tx()
        .inputs
        .iter()
        .map(|i| w.state().outputs[i].output.clone())
        .collect()
}

#[test]
fn a_wallet_restored_from_its_phrase_finds_and_spends_everything() {
    let node = base().node.fork();
    let m = base().miners;
    let mine = |node: &TestNode| node.mine_block(m[0], &m, 4, node.mempool());
    let mut a = synced(0, &node);
    let mut payer = synced(1, &node);
    let mut other = synced(2, &node);

    // A payment by the wallet (which leaves change), and a name:
    // pre-commitment now, registration two blocks later.
    let to = other.new_address(None).unwrap();
    let plan = a.plan_payment(&[(to.commitment, COIN / 2)], RATE).unwrap();
    assert!(plan.change.is_some());
    let payment = run(&mut a, plan, &node);
    // The name will resolve to the wallet's first receive address, which
    // is handed out further down; the pre-commitment binds it.
    let first_receive = a
        .state()
        .keys
        .iter()
        .find(|k| k.path == KeyPath::new(0, Purpose::Receive, 0))
        .expect("the first receive key")
        .commitment;
    let plan = a
        .plan_name_commit_for("restore-test", Some(first_receive), RATE)
        .unwrap();
    assert!(
        plan.psqt
            .tx
            .inputs
            .iter()
            .all(|i| !payment.tx().inputs.contains(i))
    );
    run(&mut a, plan, &node);
    mine(&node);
    mine(&node);
    a.sync(&node).unwrap();
    payer.sync(&node).unwrap();

    // Payments to two receive addresses, with an unused one between them,
    // in the block that also registers the name.
    let r0 = a.new_address(Some("first")).unwrap();
    assert_eq!(r0.commitment, first_receive);
    let _r1 = a.new_address(None).unwrap();
    let r2 = a.new_address(None).unwrap();
    let plan = payer
        .plan_payment(&[(r0.commitment, 2 * COIN), (r2.commitment, COIN)], RATE)
        .unwrap();
    run(&mut payer, plan, &node);
    let plan = a
        .plan_name_register("restore-test", Some(r0.commitment), RATE, &node)
        .unwrap();
    assert_eq!(plan.psqt.tx.inputs.len(), 1, "the commitment pays for it");
    assert_eq!(plan.name_fee, COIN);
    run(&mut a, plan, &node);
    for _ in 0..6 {
        mine(&node);
    }
    a.sync(&node).unwrap();
    assert_eq!(node.height(), BASE_HEIGHT + 8);
    // The payment to index 2 extended the look-ahead: three more keys.
    assert!(
        a.public_bundle(&KeyPath::new(0, Purpose::Receive, 5))
            .is_some()
    );

    let has = |w: &Wallet, purpose: Purpose, reward: bool| {
        w.spendable_coins()
            .iter()
            .any(|o| matches!(o.owner, Owner::Key(p) if p.purpose == purpose) && o.reward == reward)
    };
    assert!(has(&a, Purpose::Receive, false));
    assert!(has(&a, Purpose::Change, false));
    assert!(has(&a, Purpose::Mining, true));
    assert_eq!(a.names().len(), 1);

    // ---- The restore: nothing but the phrase ----
    let mut restored = wallet(0);
    let report = restored.sync(&node).unwrap();
    assert!(report.blocks_fetched > 0);
    assert_eq!(report.false_positives, 0);

    // Byte-identical public keys, key ids and addresses on every chain.
    for k in &restored.state().keys {
        let original = a
            .state()
            .keys
            .iter()
            .find(|x| x.path == k.path)
            .expect("the original wallet has the key");
        assert_eq!(original.key_id, k.key_id);
        assert_eq!(original.commitment, k.commitment);
        assert_eq!(original.used, k.used, "{}", k.path);
        // The cache holds no public key bundle; it is derived on demand.
        assert!(k.bundle.is_empty() && original.bundle.is_empty());
    }
    for path in [
        KeyPath::new(0, Purpose::Receive, 2),
        KeyPath::new(0, Purpose::Change, 0),
        KeyPath::new(0, Purpose::Mining, 0),
    ] {
        let bundle = restored.public_bundle(&path).expect("a cached key");
        assert_eq!(bundle.len(), 2657);
        assert_eq!(Some(bundle), a.public_bundle(&path));
    }
    let purposes: Vec<Purpose> = restored
        .state()
        .keys
        .iter()
        .map(|k| k.path.purpose)
        .collect();
    for p in [
        Purpose::Receive,
        Purpose::Change,
        Purpose::Mining,
        Purpose::Name,
    ] {
        assert!(purposes.contains(&p));
    }
    for p in [Purpose::Swap, Purpose::Identity] {
        let path = KeyPath::new(0, p, 1);
        assert_eq!(restored.key(path).unwrap(), a.key(path).unwrap());
    }
    assert_eq!(
        restored.identity_address().unwrap(),
        a.identity_address().unwrap()
    );
    assert_eq!(restored.mining_address().unwrap().commitment, m[0]);

    // Every output, the name, the history and the balance.
    assert_eq!(restored.state().outputs, a.state().outputs);
    assert_eq!(restored.balance(), a.balance());
    assert_eq!(restored.names(), a.names());
    assert_eq!(restored.state().history, a.state().history);
    let b = restored.balance();
    assert!(b.available > 0 && b.names > 0 && b.unconfirmed == 0);
    let name = &restored.names()[0];
    assert_eq!(name.name, "restore-test");
    assert_eq!(name.state, NameState::Active);
    assert!(name.verified);
    assert_eq!(name.target, r0.commitment);
    assert_eq!(name.registered, Some(BASE_HEIGHT + 3));
    assert_eq!(name.expiry, Some(BASE_HEIGHT + 3 + 60));
    let kinds: Vec<HistoryKind> = restored.state().history.iter().map(|e| e.kind).collect();
    for k in [
        HistoryKind::Mined,
        HistoryKind::Received,
        HistoryKind::Sent,
        HistoryKind::Name,
    ] {
        assert!(kinds.contains(&k), "{k:?}");
    }
    // What the phrase does not give back: labels.
    assert!(restored.state().labels.is_empty());
    assert_eq!(a.state().labels.len(), 1);

    // ---- The restored wallet spends one coin of every kind ----
    let pick = |w: &Wallet, purpose: Purpose| -> OutPoint {
        w.spendable_coins()
            .iter()
            .find(|o| matches!(o.owner, Owner::Key(p) if p.purpose == purpose))
            .expect("a coin of this kind")
            .outpoint
    };
    let coins = vec![
        pick(&restored, Purpose::Receive),
        pick(&restored, Purpose::Change),
        pick(&restored, Purpose::Mining),
    ];
    let dest = other.new_address(None).unwrap().commitment;

    // ---- A signer with a shorter key cache follows a derivation hint ----
    // The coin at receive index 2 is beyond the cache of a wallet with a
    // gap limit of one. The PSQT names the path; the signer believes it
    // only because deriving that path gives the key the policy names.
    let far_coin = restored
        .spendable_coins()
        .iter()
        .find(|o| o.output.commitment() == Some(&r2.commitment))
        .expect("the payment to index 2")
        .outpoint;
    let hinted = restored
        .plan(PlanSpec {
            coins: Some(vec![far_coin]),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN / 4,
                    commitment: dest,
                }],
                RATE,
            )
        })
        .unwrap();
    let small = wallet_with_gap(0, 1);
    let far = KeyPath::new(0, Purpose::Receive, 2);
    assert!(small.public_bundle(&far).is_none());
    assert_eq!(hinted.psqt.inputs[0].hints[0].path, far);
    let sign = |psqt: &mut qubiqoin_wallet_core::Psqt| {
        small
            .sign_psqt(psqt, &qubiqoin_wallet_core::SignOptions::default())
            .unwrap()
    };
    // Without the hint, or with a hint to another key, nothing is signed.
    let mut no_hint = hinted.psqt.clone();
    no_hint.inputs[0].hints.clear();
    assert_eq!(sign(&mut no_hint).signed, 0);
    let mut wrong_hint = hinted.psqt.clone();
    wrong_hint.inputs[0].hints[0].path = KeyPath::new(0, Purpose::Receive, 1);
    assert_eq!(sign(&mut wrong_hint).signed, 0);
    let mut with_hint = hinted.psqt.clone();
    let report = sign(&mut with_hint);
    assert_eq!(report.signed, 1);
    assert_eq!(
        report.unverified_inputs,
        vec![0],
        "this signer has no view of the chain"
    );
    // It also recognises its change through the hint on the output.
    let review = small.review_psqt(&with_hint).unwrap();
    assert_eq!(review.own_outputs, vec![hinted.change.unwrap().0]);
    assert!(review.own_inputs.is_empty());
    // The signature is good: the wallet with the chain view accepts it.
    let tx = restored.finalize_psqt(&mut with_hint, &node, None).unwrap();
    assert_eq!(tx.size(), hinted.size);

    let plan = restored
        .plan(PlanSpec {
            coins: Some(coins.clone()),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: COIN / 4,
                    commitment: dest,
                }],
                RATE,
            )
        })
        .unwrap();
    assert_eq!(plan.own_signatures, 3);
    let spend = run(&mut restored, plan, &node);
    assert_eq!(spend.tx().inputs, coins);
    assert_both_components_verify(
        spend.tx(),
        &spent_outputs(&restored, &spend),
        restored.domain(),
    );
    // And the name: its target moves to another address of the wallet.
    let plan = restored
        .plan_name_update("restore-test", r2.commitment, RATE)
        .unwrap();
    let update = run(&mut restored, plan, &node);
    assert_both_components_verify(
        update.tx(),
        &spent_outputs(&restored, &update),
        restored.domain(),
    );
    assert_eq!(node.mempool().len(), 2);
    mine(&node);
    restored.sync(&node).unwrap();
    a.sync(&node).unwrap();
    other.sync(&node).unwrap();
    for tx in [&spend, &update] {
        let p = restored
            .pending()
            .iter()
            .find(|p| p.txid == tx.txid())
            .unwrap();
        assert_eq!(
            p.status,
            PendingStatus::Confirmed {
                height: node.height()
            }
        );
    }
    let name = &restored.names()[0];
    assert_eq!(name.target, r2.commitment);
    assert_eq!(
        name.expiry,
        Some(BASE_HEIGHT + 3 + 60),
        "an update keeps the expiry"
    );
    assert!(name.verified);
    // The original wallet followed the same chain to the same state.
    assert_eq!(a.state().outputs, restored.state().outputs);
    assert_eq!(a.balance(), restored.balance());
    assert_eq!(a.names(), restored.names());
    assert!(
        other
            .unspent_outputs()
            .iter()
            .any(|o| o.output.value() == COIN / 4 && o.output.commitment() == Some(&dest))
    );

    // ---- The restored wallet survives its file ----
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("restored.wallet");
    restored
        .save_as(
            &path,
            "TEST password: restored wallet 42",
            Argon2Params::TEST,
        )
        .unwrap();
    let opened = Wallet::open(&path, "TEST password: restored wallet 42", None).unwrap();
    assert_eq!(opened.state(), restored.state());
    assert_eq!(opened.balance(), restored.balance());
    assert_eq!(opened.names(), restored.names());
}
