//! Reuse the wallet's in-memory devnet node and public TEST wallets.
#[path = "../../qubiqoin-wallet-core/tests/common/mod.rs"]
mod common;
mod regtest;

use bitcoin::absolute::LockTime;
use bitcoin::consensus::encode::serialize_hex;
use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Secp256k1, SecretKey};
use bitcoin::{
    Amount, FeeRate, OutPoint as BtcPoint, Transaction as BtcTx, TxIn, TxOut as BtcOutput,
};
use qubiqoin_core::consensus::{TxContext, TxOverlay, check_tx_full};
use qubiqoin_core::{OutPoint, Transaction, TxOut};
use qubiqoin_swap::*;
use qubiqoin_wallet_core::{Psqt, SignOptions};

fn public(k: &SecretKey) -> String {
    k.public_key(&Secp256k1::signing_only()).to_string()
}

fn terms() -> Terms {
    Terms {
        qbq_qubits: common::COIN,
        btc_sats: 100_000,
        listed_at: 1_796_500_000,
        hashlock: hex::encode([3; 32]),
        seller_qbq: hex::encode([4; 32]),
        buyer_qbq: hex::encode([5; 32]),
        seller_btc: public(&SecretKey::from_slice(&[1; 32]).unwrap()),
        buyer_btc: public(&SecretKey::from_slice(&[2; 32]).unwrap()),
    }
}

#[test]
fn canonical_public_terms_and_lock_schedule() {
    let mut t = terms();
    let p = preview(&t).unwrap();
    assert!(p.qbq_address.starts_with("dqbq1"));
    assert!(p.btc_address.starts_with("bcrt1"));
    assert_eq!(p.qbq_claim_at, t.listed_at + 4_233_600);
    assert_eq!(p.qbq_refund_at, p.qbq_claim_at + DAY);
    assert_eq!(p.btc_refund_at, t.listed_at + DAY);
    assert_eq!(p.btc_claim_before, p.btc_refund_at - 21_600);
    assert!(check_deposits(&t, "ff", 0, "", 0).is_err());
    t.buyer_qbq = t.seller_qbq.clone();
    assert!(preview(&t).is_err());
    t = terms();
    t.buyer_btc = t.seller_btc.clone();
    assert!(preview(&t).is_err());
    t = terms();
    t.listed_at = u64::MAX;
    assert!(preview(&t).is_err());
    t = terms();
    t.hashlock = "00".repeat(32);
    assert!(preview(&t).is_err());
    t = terms();
    t.btc_sats = MIN_BTC_SATS - 1;
    assert!(preview(&t).is_err());
    t.btc_sats = MIN_BTC_SATS;
    assert!(preview(&t).is_ok());
    t = terms();
    t.qbq_qubits = 0;
    assert!(preview(&t).is_err());
    t = terms();
    t.seller_btc = "04".repeat(65);
    assert!(preview(&t).is_err());
    let mut json = serde_json::to_value(terms()).unwrap();
    json["secret"] = "malformed".into();
    assert!(serde_json::from_value::<Terms>(json).is_err());
}

/// Exercise the refund gate directly with the parent block's median time past.
#[test]
fn bitcoin_refund_requires_exact_unspent_output_depth_and_strict_mtp() {
    let t = terms();
    let contract = Contract::new(&t).unwrap();
    let deadline = t.listed_at + DAY;
    let output = BtcOutput {
        script_pubkey: bitcoin::ScriptBuf::from_hex(&contract.preview().btc_script)
            .unwrap()
            .to_p2wsh(),
        value: Amount::from_sat(t.btc_sats),
    };
    let unspent = |confirmations| Observation::Unspent {
        output: output.clone(),
        confirmations,
    };
    let ready = unspent(6);
    for mtp in [deadline - 1, deadline] {
        assert!(contract.check_btc_refund(&ready, mtp).is_err());
    }
    let after = deadline + 1;
    contract.check_btc_refund(&ready, after).unwrap();
    // Losing a confirmation or the output itself must revoke eligibility.
    for stale in [unspent(0), unspent(5), Observation::Missing] {
        assert!(contract.check_btc_refund(&stale, after).is_err());
    }
    let mut wrong_amount = output.clone();
    wrong_amount.value -= Amount::ONE_SAT;
    let mut wrong_script = output.clone();
    wrong_script.script_pubkey = bitcoin::ScriptBuf::new();
    for output in [wrong_amount, wrong_script] {
        let other = Observation::Unspent {
            output,
            confirmations: 6,
        };
        assert!(matches!(
            contract.check_btc_refund(&other, after),
            Err(Error::Funding(_))
        ));
    }
    let point = BtcPoint::new(bitcoin::Txid::from_byte_array([7; 32]), 1);
    let key = SecretKey::from_slice(&[2; 32]).unwrap();
    let refund = contract
        .refund_btc(point, &key, FeeRate::from_sat_per_vb(2).unwrap())
        .unwrap();
    for confirmations in [0, 1, 6] {
        let spent = Observation::Spent {
            output: output.clone(),
            spend: refund.clone(),
            confirmations,
        };
        assert!(contract.check_btc_refund(&spent, after).is_err());
    }
}

struct View {
    now: u64,
    qtime: u64,
    btime: u64,
    qpoint: OutPoint,
    bpoint: BtcPoint,
    qdepth: u32,
    bdepth: u32,
    qout: TxOut,
    bout: BtcOutput,
    qspend: Option<Transaction>,
    bspend: Option<BtcTx>,
}

impl ChainView for View {
    fn qbq_mtp(&self) -> Result<u64> {
        Ok(self.qtime)
    }
    fn btc_mtp(&self) -> Result<u64> {
        Ok(self.btime)
    }
    fn now(&self) -> u64 {
        self.now
    }
    fn qbq(&self, point: OutPoint) -> Result<Observation<TxOut, Transaction>> {
        let output = self.qout.clone();
        let confirmations = self.qdepth;
        Ok(if point != self.qpoint {
            Observation::Missing
        } else if let Some(spend) = self.qspend.clone() {
            Observation::Spent {
                output,
                spend,
                confirmations,
            }
        } else {
            Observation::Unspent {
                output,
                confirmations,
            }
        })
    }
    fn btc(&self, point: BtcPoint) -> Result<Observation<BtcOutput, BtcTx>> {
        let output = self.bout.clone();
        let confirmations = self.bdepth;
        Ok(if point != self.bpoint {
            Observation::Missing
        } else if let Some(spend) = self.bspend.clone() {
            Observation::Spent {
                output,
                spend,
                confirmations,
            }
        } else {
            Observation::Unspent {
                output,
                confirmations,
            }
        })
    }
}

#[test]
fn two_wallets_prefund_settle_and_recover_with_consensus_checks() {
    exercise(None);
}

#[test]
#[ignore = "requires a local Bitcoin Core bin directory in QBQ_REGTEST_BIN"]
fn bitcoin_core_regtest() {
    exercise(Some(false));
    exercise(Some(true));
}

fn exercise(regtest_cancel: Option<bool>) {
    let node = common::base().node.fork();
    let mut seller = common::synced(0, &node);
    let mut buyer = common::synced(1, &node);
    let btc_seller = SecretKey::from_slice(&[1; 32]).unwrap();
    let btc_buyer = SecretKey::from_slice(&[2; 32]).unwrap();
    let time = seller.median_time_past();
    let t = Terms {
        listed_at: time + 3600,
        seller_qbq: hex::encode(seller.new_contract_key().unwrap().key_id),
        buyer_qbq: hex::encode(buyer.new_contract_key().unwrap().key_id),
        hashlock: hex::encode(seller.new_hashlock().unwrap()),
        ..terms()
    };
    let c = Contract::new(&t).unwrap();
    let p = c.preview();
    let id = seller
        .import_descriptor(&p.qbq_descriptor, "Exchange", None)
        .unwrap();
    assert_eq!(
        id,
        buyer
            .import_descriptor(&p.qbq_descriptor, "Exchange", None)
            .unwrap()
    );
    let rate = common::RATE;
    assert!(c.plan_qbq_deposit(&mut seller, time, rate).is_err()); // backup missing
    seller.confirm_descriptor_backup(&id).unwrap();
    assert!(c.plan_qbq_deposit(&mut buyer, time, rate).is_err());
    assert!(
        c.plan_qbq_deposit(&mut seller, t.listed_at + 1, rate)
            .is_err()
    );
    let plan = c.plan_qbq_deposit(&mut seller, time, rate).unwrap();
    let funded = common::run(&mut seller, plan, &node);
    assert!(c.plan_qbq_deposit(&mut seller, time, rate).is_err()); // payment pending
    common::confirm(&node, &mut [&mut seller, &mut buyer]);
    common::advance(&node, 5, &mut [&mut seller, &mut buyer]);
    let coin = seller.contract_outputs(&id)[0];
    let point = coin.outpoint;
    let mut view = View {
        now: t.listed_at,
        qtime: seller.median_time_past(),
        btime: t.listed_at,
        qpoint: point,
        bpoint: BtcPoint::null(),
        qdepth: 5,
        bdepth: 5,
        qout: coin.output.clone(),
        bout: BtcOutput {
            value: Amount::ZERO,
            script_pubkey: bitcoin::ScriptBuf::new(),
        },
        qspend: None,
        bspend: None,
    };
    assert!(c.admit(&view, point).is_err());
    assert!(c.bitcoin_deposit(&view, point).is_err());
    view.qdepth = 6;
    c.admit(&view, point).unwrap();
    assert!(c.bitcoin_deposit(&view, point).is_err()); // no new deposit at T
    assert!(c.plan_qbq_deposit(&mut seller, time, rate).is_err()); // already funded
    view.now += 1;
    assert!(c.admit(&view, point).is_err()); // no backdating
    assert!(c.bitcoin_deposit(&view, point).is_err()); // too late for admission
    view.now = t.listed_at - 60;
    view.btime = view.now - 7201;
    assert!(c.bitcoin_deposit(&view, point).is_err()); // stale Bitcoin tip
    view.btime = t.listed_at;
    view.bout = c.bitcoin_deposit(&view, point).unwrap();
    let core = regtest_cancel.map(|_| regtest::Regtest::start(t.listed_at));
    let btc_funding = if let Some(core) = &core {
        core.fund(&p.btc_address, t.btc_sats)
    } else {
        BtcTx {
            version: bitcoin::transaction::Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![TxIn {
                previous_output: BtcPoint::new(bitcoin::Txid::from_byte_array([7; 32]), 0),
                ..Default::default()
            }],
            output: vec![view.bout.clone()],
        }
    };
    let vout = btc_funding
        .output
        .iter()
        .position(|o| o == &view.bout)
        .unwrap() as u32;
    view.bpoint = BtcPoint::new(btc_funding.compute_txid(), vout);
    let qhex = hex::encode(funded.tx().to_bytes());
    let bhex = serialize_hex(&btc_funding);
    let ids = check_deposits(&t, &qhex, point.index, &bhex, vout).unwrap();
    assert_eq!(ids.qbq_point().unwrap(), point);
    assert_eq!(ids.btc_point().unwrap(), view.bpoint);
    for btc_txid in ["00".repeat(32), "AA".repeat(32), "ff".repeat(31)] {
        let bad = Deposits {
            btc_txid,
            ..ids.clone()
        };
        assert!(bad.btc_point().is_err());
    }
    assert!(check_deposits(&t, &qhex, point.index, &bhex, vout + 1).is_err());
    let mut tampered = t.clone();
    tampered.btc_sats -= 1;
    assert!(check_deposits(&tampered, &qhex, point.index, &bhex, vout).is_err());
    tampered = t.clone();
    tampered.qbq_qubits += 1;
    assert!(check_deposits(&tampered, &qhex, point.index, &bhex, vout).is_err());
    tampered = t.clone();
    tampered.listed_at -= 1;
    assert!(check_deposits(&tampered, &qhex, point.index, &bhex, vout).is_err());

    let fee = FeeRate::from_sat_per_vb(2).unwrap();
    assert!(c.claim_btc(&view, &ids, &btc_seller, &seller, fee).is_err());
    view.bdepth = 6;
    assert!(!c.progress(&view, &ids).unwrap().can_claim_btc);
    view.now = t.listed_at;
    assert!(c.progress(&view, &ids).unwrap().can_claim_btc);
    assert!(c.claim_btc(&view, &ids, &btc_buyer, &seller, fee).is_err());
    let missing = Deposits {
        qbq_index: point.index + 1,
        ..ids.clone()
    };
    assert!(!c.progress(&view, &missing).unwrap().can_claim_btc);
    assert!(
        c.claim_btc(&view, &missing, &btc_seller, &seller, fee)
            .is_err()
    );
    let amount = view.bout.value;
    view.bout.value = Amount::from_sat(t.btc_sats - 1);
    assert!(c.claim_btc(&view, &ids, &btc_seller, &seller, fee).is_err());
    view.bout.value = amount;
    let destination = core.as_ref().map(|node| node.payout()).unwrap_or_else(|| {
        bitcoin::Address::p2wpkh(
            &bitcoin::CompressedPublicKey(btc_seller.public_key(&Secp256k1::signing_only())),
            bitcoin::Network::Regtest,
        )
    });
    let mut take = c
        .claim_btc_to(&view, &ids, &btc_seller, &seller, fee, &destination)
        .unwrap();
    let mut back = c
        .refund_btc_to(view.bpoint, &btc_buyer, fee, &destination)
        .unwrap();
    assert_eq!(back.lock_time.to_consensus_u32() as u64, p.btc_refund_at);
    assert!(c.refund_btc(view.bpoint, &btc_seller, fee).is_err());
    let prev = |o: &BtcPoint| (*o == view.bpoint).then(|| view.bout.clone());
    take.verify(prev).unwrap();
    back.verify(prev).unwrap();
    let mut bad = back.clone();
    bad.lock_time = LockTime::ZERO;
    assert!(bad.verify(prev).is_err());
    let mut bad = take.clone();
    let mut witness = bad.input[0].witness.to_vec();
    witness[1][0] ^= 1;
    bad.input[0].witness = bitcoin::Witness::from_slice(&witness);
    assert!(bad.verify(prev).is_err());
    assert_eq!(take.output[0].script_pubkey, destination.script_pubkey());
    if let Some(core) = &core {
        let cancel = regtest_cancel.unwrap();
        let mined = core.exercise(&take, &back, cancel);
        if cancel {
            back = mined;
        } else {
            take = mined;
        }
    }

    view.now = p.btc_claim_before;
    view.qtime = view.now;
    view.btime = view.now;
    assert!(c.claim_btc(&view, &ids, &btc_seller, &seller, fee).is_err());
    view.btime = p.btc_refund_at;
    assert!(!c.progress(&view, &ids).unwrap().can_refund_btc);
    let btc_utxo = view.btc(view.bpoint).unwrap();
    assert!(c.check_btc_refund(&btc_utxo, view.btime).is_err());
    view.btime += 1;
    assert!(c.progress(&view, &ids).unwrap().can_refund_btc);
    c.check_btc_refund(&btc_utxo, view.btime).unwrap();
    assert!(
        c.check_btc_refund(&Observation::Missing, view.btime)
            .is_err()
    );
    for (value, confirmations) in [(t.btc_sats, 5), (t.btc_sats + 1, 6)] {
        let mut output = view.bout.clone();
        output.value = Amount::from_sat(value);
        let bad = Observation::Unspent {
            output,
            confirmations,
        };
        assert!(c.check_btc_refund(&bad, view.btime).is_err());
    }
    assert!(c.claim_btc(&view, &ids, &btc_seller, &seller, fee).is_err());
    assert!(c.plan_qbq_claim(&mut buyer, &view, &ids, rate).is_err());
    view.bspend = Some(back);
    assert!(
        c.check_btc_refund(&view.btc(view.bpoint).unwrap(), view.btime)
            .is_err()
    );
    let state = c.progress(&view, &ids).unwrap();
    assert_eq!(state.btc, Leg::Refunded);
    assert!(!state.settled && !state.can_refund_qbq && !state.can_claim_btc);
    assert!(c.plan_qbq_claim(&mut buyer, &view, &ids, rate).is_err());
    view.bspend = Some(take);
    view.bdepth = 1;
    assert!(c.plan_qbq_claim(&mut buyer, &view, &ids, rate).is_err());
    view.bdepth = 6;

    // Sign the two alternative spends now. Finalize at synthetic median
    // times on the real devnet UTXO set instead of waiting fifty days.
    let mut receive = c
        .plan_qbq_claim(&mut buyer, &view, &ids, rate)
        .unwrap()
        .psqt;
    let mut refund = c.plan_qbq_refund(&mut seller, point, rate).unwrap().psqt;
    assert!(c.plan_qbq_refund(&mut buyer, point, rate).is_err());
    buyer
        .sign_psqt(&mut receive, &SignOptions::default())
        .unwrap();
    seller
        .sign_psqt(&mut refund, &SignOptions::default())
        .unwrap();
    let chain = node.chain();
    let validate = |tx: &mut Psqt, mtp| {
        let ctx = TxContext::new(&chain.params, chain.height() + 1, mtp);
        tx.finalize(&ctx, &chain).ok()?;
        let built = tx.extract().unwrap();
        check_tx_full(&ctx, &chain, &TxOverlay::new(), &built).unwrap();
        Some(built)
    };
    assert!(validate(&mut receive, p.qbq_claim_at - 1).is_none());
    assert!(validate(&mut refund, p.qbq_refund_at - 1).is_none());
    let claim = validate(&mut receive, p.qbq_claim_at).unwrap();
    let refund = validate(&mut refund, p.qbq_refund_at).unwrap();
    // Release gate: both conflicting spends are valid against the same
    // unspent output on day 50, even after BTC paid the seller. A local
    // refusal to plan the refund cannot bind a different client.
    view.qtime = p.qbq_refund_at;
    let paid = c.progress(&view, &ids).unwrap();
    assert_eq!(paid.btc, Leg::Claimed);
    assert!(paid.can_claim_qbq && !paid.can_refund_qbq);
    let late = TxContext::new(&chain.params, chain.height() + 1, p.qbq_refund_at);
    assert_eq!(claim.inputs, refund.inputs);
    check_tx_full(&late, &chain, &TxOverlay::new(), &claim).unwrap();
    check_tx_full(&late, &chain, &TxOverlay::new(), &refund).unwrap();
    view.qspend = Some(refund.clone());
    let missed = c.progress(&view, &ids).unwrap();
    assert_eq!((missed.btc, missed.qbq), (Leg::Claimed, Leg::Refunded));
    assert!(!missed.settled && !missed.can_claim_qbq);
    view.qspend = None;
    view.qtime = p.qbq_claim_at;
    assert!(c.progress(&view, &ids).unwrap().can_claim_qbq);
    view.qspend = Some(claim);
    assert!(c.progress(&view, &ids).unwrap().settled);
    // A disconnected claim no longer counts. A disconnected BTC
    // deposit must not enable revealing the secret.
    view.qspend = None;
    view.bspend = None;
    view.qtime = p.qbq_refund_at;
    assert!(c.progress(&view, &ids).unwrap().can_refund_qbq);
    let lost = Deposits {
        btc_index: vout + 1,
        ..ids.clone()
    };
    assert!(!c.progress(&view, &lost).unwrap().can_refund_qbq);
    view.bdepth = 5;
    assert!(!c.progress(&view, &ids).unwrap().can_refund_qbq);
    view.bdepth = 6;
    view.qspend = Some(refund);
    let state = c.progress(&view, &ids).unwrap();
    assert_eq!(state.qbq, Leg::Refunded);
    assert!(!state.settled);
}
