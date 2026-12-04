//! Contracts: every template funded and spent through every branch, PSQT
//! signing between separate wallets, watch-only wallets and the recovery
//! bundle.

use crate::assert_both_components_verify;
use crate::common::*;
use qubiqoin_core::policy::Policy;
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_core::{CoreError, Hash32};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_crypto::pqdual::{AuthSignatures, KeyBundle};
use qubiqoin_wallet_core::contracts::ContractKey;
use qubiqoin_wallet_core::descriptor::{Blocker, Delay, Descriptor, Lock};
use qubiqoin_wallet_core::psqt::SignerState;
use qubiqoin_wallet_core::send::Plan;
use qubiqoin_wallet_core::transfer::{ChunkAssembler, ObjectKind, split, split_text};
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet, WalletWarning};
use qubiqoin_wallet_core::{Psqt, WalletError};

fn keys(w: &mut Wallet, n: usize) -> Vec<ContractKey> {
    (0..n).map(|_| w.new_contract_key().unwrap()).collect()
}

fn sorted(mut k: Vec<Hash32>) -> Vec<Hash32> {
    k.sort_unstable();
    k
}

/// The unspent outputs of a contract, by outpoint.
fn outputs_of(w: &Wallet, contract: &Hash32) -> Vec<OutPoint> {
    w.contract_outputs(contract)
        .iter()
        .map(|o| o.outpoint)
        .collect()
}

fn record<'a>(w: &'a Wallet, contract: &Hash32) -> &'a qubiqoin_wallet_core::state::ContractRecord {
    w.contracts()
        .iter()
        .find(|r| r.commitment == *contract)
        .expect("the wallet knows the contract")
}

fn sign(w: &Wallet, psqt: &mut Psqt) -> usize {
    w.sign_psqt(psqt, &SignOptions::default()).unwrap().signed
}

fn consensus(m: &'static str) -> WalletError {
    WalletError::Consensus(CoreError::Invalid(m))
}

#[test]
fn every_template_is_funded_and_spent_through_every_branch() {
    let node = base().node.fork();
    let m = base().miners;
    let mut a = synced_with_gap(0, 8, &node);
    let mut b = synced_with_gap(1, 8, &node);
    let mut c = synced_with_gap(2, 8, &node);
    let tip = node.height();
    let tip_time = node.chain().tip().timestamp;

    // ---- Keys and descriptors ----
    let ka = keys(&mut a, 6);
    let kb = keys(&mut b, 4);
    let kc = keys(&mut c, 2);
    assert_eq!(ka[0].bundle.len(), 2657);
    assert_eq!(
        KeyBundle::from_bytes(&ka[0].bundle).unwrap().key_id(),
        ka[0].key_id
    );
    let lock_height = tip + 7;
    let lock_time = tip_time + 120;
    let older = 4u32;
    let refund_height = tip + 8;
    let hashlock = a.new_hashlock().unwrap();
    let inh = Policy::inheritance(ka[3].key_id, kb[1].key_id, older).unwrap();
    let htlc_policy = Policy::htlc(kb[3].key_id, ka[5].key_id, hashlock, refund_height).unwrap();
    let texts: Vec<String> = [
        Descriptor::Multi {
            k: 2,
            keys: sorted(vec![ka[0].key_id, kb[0].key_id, kc[0].key_id]),
        },
        Descriptor::Timelock {
            lock: Lock::Height(lock_height),
            k: 1,
            keys: vec![ka[1].key_id],
        },
        Descriptor::Timelock {
            lock: Lock::Time(lock_time),
            k: 1,
            keys: vec![ka[2].key_id],
        },
        Descriptor::Inherit {
            owner: ka[3].key_id,
            heir: kb[1].key_id,
            delay: Delay::Older(older),
        },
        Descriptor::Escrow {
            buyer: ka[4].key_id,
            seller: kb[2].key_id,
            arbiter: kc[1].key_id,
        },
        Descriptor::Htlc {
            recipient: kb[3].key_id,
            owner: ka[5].key_id,
            hashlock,
            refund_height,
        },
    ]
    .iter()
    .map(|d| d.encode(NET))
    .collect();
    let [t_multi, t_lock_h, t_lock_t, t_inherit, t_escrow, t_htlc] = texts.as_slice() else {
        unreachable!()
    };
    let multi = a
        .import_descriptor(t_multi, "2-of-3 with B and C", None)
        .unwrap();
    let lock_h = a
        .import_descriptor(t_lock_h, "savings until a height", None)
        .unwrap();
    let lock_t = a
        .import_descriptor(t_lock_t, "savings until a time", None)
        .unwrap();
    let inherit = a.import_descriptor(t_inherit, "inheritance", None).unwrap();
    let escrow = a.import_descriptor(t_escrow, "escrow", None).unwrap();
    let htlc = a.import_descriptor(t_htlc, "swap", None).unwrap();
    assert_eq!(inherit, inh.policy.commitment());
    assert_eq!(htlc, htlc_policy.policy.commitment());
    assert_eq!(a.export_descriptor(&multi).unwrap(), *t_multi);
    assert_eq!(a.contracts().len(), 6);
    assert!(a.contracts().iter().all(|r| r.own_keys.len() == 1));
    // Everyone computes the same address from the same descriptor.
    for (w, list) in [
        (&mut b, vec![t_multi, t_inherit, t_escrow, t_htlc]),
        (&mut c, vec![t_multi, t_escrow]),
    ] {
        for t in list {
            let commitment = w.import_descriptor(t, "", None).unwrap();
            assert_eq!(&record(w, &commitment).descriptor, t);
            assert_eq!(record(w, &commitment).own_keys.len(), 1);
        }
    }
    assert_eq!(b.import_descriptor(t_multi, "", None).unwrap(), multi);
    // A descriptor of another network, or a damaged one, is not imported.
    let testnet = Descriptor::Single { key: ka[0].key_id }.encode(qubiqoin_core::Network::Testnet);
    assert!(matches!(
        a.import_descriptor(&testnet, "", None),
        Err(WalletError::Descriptor(_))
    ));
    let damaged = t_multi.replacen("multi(2", "multi(3", 1);
    assert!(matches!(
        a.import_descriptor(&damaged, "", None),
        Err(WalletError::Descriptor(_))
    ));

    // ---- The wallet refuses to fund what it should not ----
    let refused = |r: Result<Plan, WalletError>, what: &str| match r {
        Err(WalletError::Refused(m)) => assert!(m.contains(what), "{m}"),
        other => panic!("not refused: {other:?}"),
    };
    // No backup confirmation yet.
    refused(a.fund_contract(&multi, COIN, RATE), "backed up");
    refused(a.plan_payment(&[(multi, COIN)], RATE), "backed up");
    assert!(
        a.warnings()
            .contains(&WalletWarning::ContractNotBackedUp { commitment: multi })
    );
    // A policy that cannot be parsed: garbage, a truncated policy, a
    // policy with a trailing byte, an unknown version.
    let good_policy = Policy::decode(&record(&a, &multi).policy).unwrap().encode();
    refused(a.fund_policy(&[0xde, 0xad], COIN, RATE), "cannot be parsed");
    refused(
        a.fund_policy(&good_policy[..good_policy.len() - 1], COIN, RATE),
        "cannot be parsed",
    );
    let mut trailing = good_policy.clone();
    trailing.push(0);
    refused(a.fund_policy(&trailing, COIN, RATE), "cannot be parsed");
    let mut version = good_policy.clone();
    version[0] = 2;
    refused(a.fund_policy(&version, COIN, RATE), "cannot be parsed");
    // A valid policy the wallet has no descriptor for.
    let unknown = Policy::single([0x42; 32]).unwrap().encode();
    refused(a.fund_policy(&unknown, COIN, RATE), "does not know");
    // A contract in which the wallet holds no key (C watches the
    // inheritance of A and B), even with the backup confirmed.
    let inherit_c = c.import_descriptor(t_inherit, "watched", None).unwrap();
    assert_eq!(inherit_c, inherit);
    assert!(record(&c, &inherit).own_keys.is_empty());
    c.confirm_descriptor_backup(&inherit).unwrap();
    refused(c.fund_contract(&inherit, COIN, RATE), "holds no key");
    assert!(a.confirm_descriptor_backup(&[0; 32]).is_err());

    // ---- Funding: one transaction for all contracts ----
    for contract in [multi, lock_h, lock_t, inherit, escrow, htlc] {
        a.confirm_descriptor_backup(&contract).unwrap();
    }
    assert!(a.warnings().is_empty());
    a.fund_policy(&good_policy, COIN, RATE).unwrap();
    let funding = a
        .plan_payment(
            &[
                (multi, 2 * COIN),
                (lock_h, COIN),
                (lock_t, COIN),
                (inherit, COIN),
                (inherit, COIN),
                (escrow, COIN),
                (htlc, COIN),
                (htlc, COIN),
            ],
            RATE,
        )
        .unwrap();
    let funding = run(&mut a, funding, &node);
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    let funded_at = node.height();
    assert_eq!(funded_at, tip + 1);
    assert_eq!(a.balance().locked_in_contracts, 9 * COIN);
    assert_eq!(b.balance().locked_in_contracts, 7 * COIN);
    assert_eq!(c.balance().locked_in_contracts, 5 * COIN);
    assert_eq!(outputs_of(&a, &inherit).len(), 2);
    assert_eq!(outputs_of(&b, &htlc).len(), 2);
    let out = |index: u32| OutPoint {
        txid: funding.txid(),
        index,
    };
    let (o_multi, o_lock_h, o_lock_t, o_inh_owner, o_inh_heir, o_escrow, o_claim, o_refund) = (
        out(0),
        out(1),
        out(2),
        out(3),
        out(4),
        out(5),
        out(6),
        out(7),
    );

    // ---- A watch-only wallet sees the contract and cannot sign ----
    let mut watcher =
        Wallet::create_watch_only(&a.export_watch_only(8, 3).unwrap(), options(20)).unwrap();
    watcher
        .import_descriptor(t_multi, "watched", Some(0))
        .unwrap();
    watcher.sync(&node).unwrap();
    assert_eq!(watcher.balance().locked_in_contracts, 2 * COIN);
    assert_eq!(outputs_of(&watcher, &multi), vec![o_multi]);
    let paths = watcher.spend_paths(&multi, Some(&o_multi)).unwrap();
    assert_eq!(paths[0].blockers, vec![Blocker::NoOwnKey]);
    assert!(!paths[0].can_sign());
    watcher.confirm_descriptor_backup(&multi).unwrap();
    refused(watcher.fund_contract(&multi, COIN, RATE), "holds no key");
    // C sees the inheritance it only watches, and has no branch in it.
    assert!(
        c.spend_paths(&inherit, Some(&o_inh_heir))
            .unwrap()
            .iter()
            .all(|p| p.blockers.contains(&Blocker::NoOwnKey))
    );

    // ---- The recovery bundle ----
    // The phrase alone does not bring the contracts back ...
    let mut phrase_only = wallet(0);
    phrase_only.sync(&node).unwrap();
    assert_eq!(phrase_only.balance().locked_in_contracts, 0);
    assert!(phrase_only.contracts().is_empty());
    // The wallet may keep the key bundles of the other participants; only
    // keys of the contract are accepted.
    a.add_known_bundle(&multi, &kb[0].bundle).unwrap();
    a.add_known_bundle(&multi, &kb[0].bundle).unwrap();
    assert!(a.add_known_bundle(&multi, &kb[1].bundle).is_err());
    assert!(a.add_known_bundle(&multi, &[1, 2, 3]).is_err());
    assert_eq!(
        record(&a, &multi).known_bundles,
        vec![hex::encode(&kb[0].bundle)]
    );
    // ... phrase and bundle do. The fresh wallet has a small gap limit, so
    // it finds its contract keys only through the paths in the bundle.
    let bundle = a.export_recovery_bundle(None).unwrap();
    assert!(bundle.starts_with(b"qubiqoin-recovery"));
    assert!(
        !bundle.windows(8).any(|w| w == &t_multi.as_bytes()[..8]),
        "encrypted"
    );
    let mut a2 = wallet(0);
    a2.mining_address().unwrap();
    a2.sync(&node).unwrap();
    let report = a2.import_recovery_bundle(&bundle, None).unwrap();
    assert_eq!(report.contracts, 6);
    assert_eq!(report.contracts_without_key, 0);
    assert_eq!(report.secrets, 1);
    assert_eq!(report.rescan_from, Some(tip + 1));
    assert!(a2.knows_preimage(&hashlock));
    assert_eq!(
        a2.preimage(&hashlock).unwrap(),
        a.preimage(&hashlock).unwrap()
    );
    a2.sync(&node).unwrap();
    assert_eq!(a2.balance(), a.balance());
    assert_eq!(a2.balance().locked_in_contracts, 9 * COIN);
    assert_eq!(a2.contracts().len(), 6);
    for (restored, original) in a2.contracts().iter().zip(a.contracts()) {
        assert_eq!(restored.descriptor, original.descriptor);
        assert_eq!(restored.policy, original.policy);
        assert_eq!(restored.own_keys, original.own_keys);
        assert_eq!(restored.label, original.label);
        assert_eq!(restored.known_bundles, original.known_bundles);
        assert!(restored.backup_confirmed);
    }
    // Importing twice changes nothing.
    let again = a2.import_recovery_bundle(&bundle, None).unwrap();
    assert_eq!(
        (again.contracts, again.secrets, again.rescan_from),
        (0, 0, None)
    );
    // The bundle is for the holder of the phrase: another wallet cannot
    // open it, and a damaged bundle opens for nobody.
    assert_eq!(
        b.import_recovery_bundle(&bundle, None).unwrap_err(),
        WalletError::Unlock
    );
    let mut damaged = bundle.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    assert_eq!(
        wallet(0)
            .import_recovery_bundle(&damaged, None)
            .unwrap_err(),
        WalletError::Unlock
    );
    // With its own password instead.
    let pw = "TEST password: recovery bundle 91";
    let with_pw = a
        .export_recovery_bundle(Some((pw, Argon2Params::TEST)))
        .unwrap();
    let mut a3 = wallet(0);
    assert!(a3.import_recovery_bundle(&with_pw, None).is_err());
    assert_eq!(
        a3.import_recovery_bundle(&with_pw, Some("TEST password: wrong"))
            .unwrap_err(),
        WalletError::Unlock
    );
    assert_eq!(
        a3.import_recovery_bundle(&with_pw, Some(pw))
            .unwrap()
            .contracts,
        6
    );
    // Another wallet may open a password bundle; it gets the contracts in
    // which it holds a key of its own and watches the others.
    let mut b2 = wallet_with_gap(1, 8);
    let r = b2.import_recovery_bundle(&with_pw, Some(pw)).unwrap();
    assert_eq!(r.contracts, 6);
    assert_eq!(
        r.contracts_without_key, 2,
        "the two time locks are A's alone"
    );

    // ---- Spend paths, as the wallets see them now ----
    let next = funded_at + 1;
    let p = a2.spend_paths(&multi, Some(&o_multi)).unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].blockers, vec![Blocker::NeedCosigners { missing: 1 }]);
    assert!(p[0].can_sign() && !p[0].spendable_now());
    let p = a.spend_paths(&lock_h, Some(&o_lock_h)).unwrap();
    assert_eq!(p[0].blockers, vec![Blocker::LockedUntilHeight(lock_height)]);
    let p = a.spend_paths(&lock_t, Some(&o_lock_t)).unwrap();
    assert_eq!(p[0].blockers, vec![Blocker::LockedUntilTime(lock_time)]);
    let p = a2.spend_paths(&inherit, Some(&o_inh_owner)).unwrap();
    assert!(p[inh.owner_branch as usize].spendable_now());
    assert_eq!(p[inh.heir_branch as usize].blockers[0], Blocker::NoOwnKey);
    let p = b.spend_paths(&inherit, Some(&o_inh_heir)).unwrap();
    assert_eq!(
        p[inh.heir_branch as usize].blockers,
        vec![Blocker::TooYoung {
            spendable_at: funded_at + u64::from(older)
        }]
    );
    let p = b.spend_paths(&htlc, Some(&o_claim)).unwrap();
    assert_eq!(
        p[htlc_policy.claim_branch as usize].blockers,
        vec![Blocker::PreimageUnknown]
    );
    let p = a.spend_paths(&htlc, Some(&o_refund)).unwrap();
    assert_eq!(
        p[htlc_policy.refund_branch as usize].blockers,
        vec![Blocker::LockedUntilHeight(refund_height)]
    );
    assert!(next < lock_height && next < refund_height);

    // ---- Plans (nothing signed yet) ----
    let to_a = m[0];
    let to_b = m[1];
    let to_c = m[2];
    let plan_multi = a2.plan_contract_spend(&o_multi, 0, to_a, RATE).unwrap();
    assert_eq!(plan_multi.own_signatures, 1);
    let unsigned_multi = plan_multi.psqt.clone();
    let mut p_owner = a2
        .plan_contract_spend(&o_inh_owner, inh.owner_branch, to_a, RATE)
        .unwrap();
    let mut p_heir = b
        .plan_contract_spend(&o_inh_heir, inh.heir_branch, to_b, RATE)
        .unwrap();
    let mut p_lock_h = a.plan_contract_spend(&o_lock_h, 0, to_a, RATE).unwrap();
    let mut p_lock_t = a.plan_contract_spend(&o_lock_t, 0, to_a, RATE).unwrap();
    let mut p_escrow = b.plan_contract_spend(&o_escrow, 0, to_b, RATE).unwrap();
    let mut p_claim = b
        .plan_contract_spend(&o_claim, htlc_policy.claim_branch, to_b, RATE)
        .unwrap();
    let mut p_refund = a
        .plan_contract_spend(&o_refund, htlc_policy.refund_branch, to_a, RATE)
        .unwrap();
    // Sizes are known now: the base, one witness with its policy, the
    // preimage where there is one, and k authorizations of 37,078 bytes.
    let size = |policy_len: usize, k: usize, preimage: bool| {
        6 + 36 + 41 + 2 + policy_len + 3 + if preimage { 32 } else { 0 } + k * 37_078
    };
    assert_eq!(plan_multi.size, size(2 + 3 + 96, 2, false));
    assert_eq!(p_owner.size, size(2 + 2 * 35 + 4, 1, false));
    assert_eq!(p_heir.size, p_owner.size);
    assert_eq!(p_lock_h.size, size(2 + 35 + 8, 1, false));
    assert_eq!(p_lock_t.size, p_lock_h.size);
    assert_eq!(p_escrow.size, plan_multi.size);
    assert_eq!(p_claim.size, size(2 + 35 + 32 + 35 + 8, 1, true));
    assert_eq!(p_refund.size, size(2 + 35 + 32 + 35 + 8, 1, false));
    for p in [
        &plan_multi,
        &p_owner,
        &p_heir,
        &p_lock_h,
        &p_escrow,
        &p_claim,
        &p_refund,
    ] {
        assert_eq!(p.fee, qubiqoin_wallet_core::send::fee_for(p.size, RATE));
        assert_eq!(
            p.psqt.tx.outputs[0].value(),
            p.psqt.inputs[0].spent.value() - p.fee
        );
    }

    // ---- The 2-of-3 travels to B as chunks of text ----
    let chunks = split_text(ObjectKind::Psqt, &unsigned_multi.to_bytes(), 100).unwrap();
    assert!(chunks.len() >= 3);
    let mut asm = ChunkAssembler::new();
    // A chunk of another PSQT does not mix in.
    let other_chunks = split(ObjectKind::Psqt, &p_escrow.psqt.to_bytes(), 100).unwrap();
    asm.add_text(&chunks[1]).unwrap();
    assert!(asm.add(&other_chunks[0]).is_err());
    for ch in &chunks {
        asm.add_text(ch).unwrap();
    }
    let (kind, bytes) = asm.finish().unwrap();
    assert_eq!(kind, ObjectKind::Psqt);
    let mut multi_at_b = Psqt::from_bytes(&bytes).unwrap();
    assert_eq!(multi_at_b, unsigned_multi);
    let mut multi_at_a = unsigned_multi.clone();
    // What B is shown before signing.
    let shown = multi_at_b.inspect().unwrap();
    assert_eq!(shown.network, Some(NET));
    assert_eq!(shown.inputs[0].value, 2 * COIN);
    assert_eq!((shown.inputs[0].required, shown.inputs[0].keys), (2, 3));
    assert_eq!(shown.fee, Some(plan_multi.fee));
    assert_eq!(shown.final_size, Some(plan_multi.size));
    assert_eq!(shown.outputs[0].value, 2 * COIN - plan_multi.fee);
    assert!(!shown.complete);
    let review = b.review_psqt(&multi_at_b).unwrap();
    assert_eq!(review.own_inputs, vec![0]);
    assert_eq!(review.signable_inputs, vec![0]);
    assert!(review.mismatched_inputs.is_empty());
    assert_eq!(
        review.spent_from_wallet, 0,
        "a contract output is not B's own coin"
    );

    // A forged copy: it claims the input holds 3 QBQ. B knows the output
    // and refuses; a signer without any view of the chain signs, but only
    // for the output as shown.
    let mut forged = unsigned_multi.clone();
    forged.inputs[0].spent = TxOut::Pay {
        value: 3 * COIN,
        commitment: multi,
    };
    forged.check().unwrap();
    assert_eq!(b.review_psqt(&forged).unwrap().mismatched_inputs, vec![0]);
    let err = b
        .sign_psqt(&mut forged.clone(), &SignOptions::default())
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("not the real one")),
        "{err}"
    );
    let c_offline = wallet_with_gap(2, 8);
    let err = c_offline
        .sign_psqt(
            &mut forged.clone(),
            &SignOptions {
                source: Some(&node),
                ..SignOptions::default()
            },
        )
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("not the real one")),
        "{err}"
    );
    let mut forged_at_c = forged.clone();

    // ---- All signatures that can be made now, in parallel ----
    let (n_a, n_b, n_c, n_owner, n_heir, n_lh, n_lt, n_escrow, n_claim, n_refund) =
        std::thread::scope(|s| {
            let h1 = s.spawn(|| sign(&a2, &mut multi_at_a));
            let h2 = s.spawn(|| sign(&b, &mut multi_at_b));
            let h3 = s.spawn(|| {
                let r = c_offline
                    .sign_psqt(&mut forged_at_c, &SignOptions::default())
                    .unwrap();
                assert_eq!(r.unverified_inputs, vec![0]);
                r.signed
            });
            let h4 = s.spawn(|| sign(&a2, &mut p_owner.psqt));
            let h5 = s.spawn(|| sign(&b, &mut p_heir.psqt));
            let h6 = s.spawn(|| sign(&a, &mut p_lock_h.psqt));
            let h7 = s.spawn(|| sign(&a, &mut p_lock_t.psqt));
            let h8 = s.spawn(|| sign(&b, &mut p_escrow.psqt));
            let h9 = s.spawn(|| sign(&b, &mut p_claim.psqt));
            let h10 = s.spawn(|| sign(&a, &mut p_refund.psqt));
            (
                h1.join().unwrap(),
                h2.join().unwrap(),
                h3.join().unwrap(),
                h4.join().unwrap(),
                h5.join().unwrap(),
                h6.join().unwrap(),
                h7.join().unwrap(),
                h8.join().unwrap(),
                h9.join().unwrap(),
                h10.join().unwrap(),
            )
        });
    assert_eq!(
        (
            n_a, n_b, n_c, n_owner, n_heir, n_lh, n_lt, n_escrow, n_claim, n_refund
        ),
        (1, 1, 1, 1, 1, 1, 1, 1, 1, 1)
    );

    // ---- 2-of-3: two wallets, two copies, one transaction ----
    // One signature of two is not enough.
    let err = a2
        .finalize_psqt(&mut multi_at_a.clone(), &node, None)
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("1 of 2 required")),
        "{err}"
    );
    // The watch-only wallet and a wallet without a key add nothing.
    assert_eq!(
        watcher
            .sign_psqt(&mut multi_at_a.clone(), &SignOptions::default())
            .unwrap_err(),
        WalletError::WatchOnly
    );
    assert_eq!(
        sign(&wallet_with_gap(44, 1), &mut unsigned_multi.clone()),
        0
    );
    // Combining a copy of another transaction, or the forged copy, fails.
    let other_tx = a2.plan_contract_spend(&o_multi, 0, to_c, RATE).unwrap();
    let err = multi_at_a.clone().combine(&other_tx.psqt).unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("different transactions")),
        "{err}"
    );
    let err = multi_at_a.clone().combine(&forged_at_c).unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("different outputs")),
        "{err}"
    );
    // The signature C made for the forged output is not a signature for
    // the real one.
    let forged_auth = &forged_at_c.inputs[0].auths[0];
    let err = multi_at_a
        .clone()
        .add_signature(
            0,
            forged_auth.key_index,
            SighashFlag::All,
            &KeyBundle::from_bytes(forged_auth.key_bundle.as_ref()).unwrap(),
            &AuthSignatures {
                ml_sig: forged_auth.ml_sig.clone().unwrap(),
                slh_sig: forged_auth.slh_sig.clone().unwrap(),
            },
        )
        .unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("do not verify")),
        "{err}"
    );
    // And the forged PSQT cannot become a transaction even if completed:
    // B's real signature does not fit it either.
    assert!(forged_at_c.clone().combine(&multi_at_b).is_err());

    let mut combined = multi_at_a.clone();
    combined.combine(&multi_at_b).unwrap();
    let mut other_way = multi_at_b.clone();
    other_way.combine(&multi_at_a).unwrap();
    assert_eq!(combined, other_way);
    let states = combined.signer_states(0).unwrap();
    assert_eq!(states.len(), 2);
    assert!(states.iter().all(|(_, s)| *s == SignerState::Complete));
    assert!(combined.inspect().unwrap().complete);
    // A participant with only one of its two signatures is not complete.
    for strip_ml in [true, false] {
        let mut half = combined.clone();
        if strip_ml {
            half.inputs[0].auths[1].ml_sig = None;
        } else {
            half.inputs[0].auths[1].slh_sig = None;
        }
        half.check().unwrap();
        let half = Psqt::from_bytes(&half.to_bytes()).unwrap();
        let state = half.signer_states(0).unwrap()[1].1;
        assert_eq!(
            state,
            if strip_ml {
                SignerState::SlhDsaOnly
            } else {
                SignerState::MlDsaOnly
            }
        );
        assert!(!half.inspect().unwrap().complete);
        let err = a2
            .finalize_psqt(&mut half.clone(), &node, None)
            .unwrap_err();
        assert!(
            matches!(&err, WalletError::Psqt(m) if m.contains("1 of 2 required") && m.contains("only one of the two signatures")),
            "{err}"
        );
        assert!(half.extract().is_err());
        // Combining gives the missing component back.
        let mut healed = half.clone();
        healed.combine(&combined).unwrap();
        assert_eq!(healed, combined);
    }
    // The two components of two different participants do not make one.
    let mut crossed = combined.clone();
    let other_slh = crossed.inputs[0].auths[0].slh_sig.clone();
    crossed.inputs[0].auths[1].slh_sig = other_slh;
    assert_eq!(crossed.signer_states(0).unwrap()[1].1, SignerState::Invalid);
    assert!(a2.finalize_psqt(&mut crossed, &node, None).is_err());

    let tx_multi = a2.finalize_psqt(&mut combined, &node, None).unwrap();
    assert_eq!(tx_multi.size(), plan_multi.size);
    assert_eq!(tx_multi.fee(), plan_multi.fee);
    assert_eq!(tx_multi.tx().witnesses[0].auths.len(), 2);
    assert_both_components_verify(tx_multi.tx(), &combined.spent_outputs(), a2.domain());
    a2.broadcast(tx_multi, &node).unwrap();

    // ---- Inheritance, owner branch: by the wallet restored with the bundle ----
    let tx = a2.finalize_psqt(&mut p_owner.psqt, &node, None).unwrap();
    assert_eq!(tx.size(), p_owner.size);
    a2.broadcast(tx, &node).unwrap();

    // ---- Escrow: seller and arbiter, one after the other ----
    assert!(b.finalize_psqt(&mut p_escrow.psqt, &node, None).is_err());
    let mut at_c = Psqt::from_base64(&p_escrow.psqt.to_base64()).unwrap();
    assert_eq!(sign(&c, &mut at_c), 1);
    let tx = c.finalize_psqt(&mut at_c, &node, None).unwrap();
    assert_eq!(tx.size(), p_escrow.size);
    c.broadcast(tx, &node).unwrap();

    // ---- HTLC claim: only with the preimage ----
    let err = b.finalize_psqt(&mut p_claim.psqt, &node, None).unwrap_err();
    assert!(
        matches!(&err, WalletError::Psqt(m) if m.contains("preimage is missing")),
        "{err}"
    );
    assert!(p_claim.psqt.set_preimage(0, [1; 32]).is_err());
    let secret = a.preimage(&hashlock).unwrap();
    assert_eq!(b.add_preimage(&secret), hashlock);
    // Signing again fills in the preimage the wallet now knows.
    assert_eq!(sign(&b, &mut p_claim.psqt), 0);
    assert_eq!(p_claim.psqt.inputs[0].preimage, Some(*secret));
    let tx = b.finalize_psqt(&mut p_claim.psqt, &node, None).unwrap();
    assert_eq!(tx.size(), p_claim.size);
    assert_eq!(tx.tx().witnesses[0].preimage, Some(*secret));
    b.broadcast(tx, &node).unwrap();

    // ---- The locked branches are signed but not yet valid ----
    assert_eq!(
        b.finalize_psqt(&mut p_heir.psqt, &node, None).unwrap_err(),
        consensus("spent output is not old enough for this branch")
    );
    assert_eq!(
        a.finalize_psqt(&mut p_lock_h.psqt, &node, None)
            .unwrap_err(),
        consensus("branch is locked until a later height")
    );
    assert_eq!(
        a.finalize_psqt(&mut p_lock_t.psqt, &node, None)
            .unwrap_err(),
        consensus("branch is locked until a later time")
    );
    assert_eq!(
        a.finalize_psqt(&mut p_refund.psqt, &node, None)
            .unwrap_err(),
        consensus("branch is locked until a later height")
    );
    for p in [&p_heir, &p_lock_h, &p_lock_t, &p_refund] {
        assert!(p.psqt.extract().is_err());
    }

    assert_eq!(node.mempool().len(), 4);
    confirm(&node, &mut [&mut a, &mut a2, &mut b, &mut c]);
    assert_eq!(a.balance().locked_in_contracts, 4 * COIN);
    assert_eq!(a2.balance(), a.balance());
    assert!(outputs_of(&a, &multi).is_empty());
    assert!(outputs_of(&b, &escrow).is_empty());
    assert_eq!(outputs_of(&a, &inherit), vec![o_inh_heir]);
    assert_eq!(outputs_of(&a, &htlc), vec![o_refund]);

    // ---- Later: the locks open, the signatures made before are used ----
    advance(
        &node,
        refund_height - 1 - node.height(),
        &mut [&mut a, &mut b],
    );
    assert_eq!(a.next_height(), refund_height);
    assert!(a.median_time_past() >= lock_time);
    assert!(
        b.spend_paths(&inherit, Some(&o_inh_heir)).unwrap()[inh.heir_branch as usize]
            .spendable_now()
    );
    assert!(a.spend_paths(&lock_h, Some(&o_lock_h)).unwrap()[0].spendable_now());
    assert!(a.spend_paths(&lock_t, Some(&o_lock_t)).unwrap()[0].spendable_now());
    assert!(
        a.spend_paths(&htlc, Some(&o_refund)).unwrap()[htlc_policy.refund_branch as usize]
            .spendable_now()
    );
    let tx = b.finalize_psqt(&mut p_heir.psqt, &node, None).unwrap();
    assert_eq!(tx.size(), p_heir.size);
    b.broadcast(tx, &node).unwrap();
    for p in [&mut p_lock_h, &mut p_lock_t, &mut p_refund] {
        let tx = a.finalize_psqt(&mut p.psqt, &node, None).unwrap();
        assert_eq!((tx.size(), tx.fee()), (p.size, p.fee));
        assert_both_components_verify(tx.tx(), &p.psqt.spent_outputs(), a.domain());
        a.broadcast(tx, &node).unwrap();
    }
    confirm(&node, &mut [&mut a, &mut b, &mut c]);
    for w in [&a, &b, &c] {
        assert_eq!(w.balance().locked_in_contracts, 0);
        assert!(w.pending().iter().all(|p| !matches!(
            p.status,
            qubiqoin_wallet_core::state::PendingStatus::Broadcast
        )));
    }
    // Every destination was paid: the contract values less the fees.
    let paid_to = |w: &Wallet, commitment: Hash32, value: u64| {
        w.unspent_outputs().iter().any(|o| {
            !o.reward && o.output.commitment() == Some(&commitment) && o.output.value() == value
        })
    };
    assert!(paid_to(&a, to_a, 2 * COIN - plan_multi.fee));
    assert!(paid_to(&a, to_a, COIN - p_owner.fee));
    assert!(paid_to(&a, to_a, COIN - p_refund.fee));
    assert!(paid_to(&b, to_b, COIN - p_heir.fee));
    assert!(paid_to(&b, to_b, COIN - p_claim.fee));
    assert!(paid_to(&b, to_b, COIN - p_escrow.fee));
}
