//! Offline disposable keys and synthetic ChainView snapshots. Real Bitcoin
//! signatures and scripts are checked by libbitcoinconsensus. No node is
//! started and no block is mined, submitted or accepted here.

use bitcoin::{
    Address, Amount, BlockHash, CompressedPublicKey, FeeRate, Network, OutPoint, Transaction,
    TxOut, Txid,
    hashes::Hash,
    secp256k1::{Secp256k1, SecretKey},
};
use qubiqoin_core::{
    Hash32, Network as QBQ, OutPoint as QPoint, Transaction as QTx, TxOut as QOut,
    consensus::{TxContext, TxOverlay, check_tx_full},
    policy::Policy,
    sighash::SighashFlag,
    tx::TX_VERSION,
};
use qubiqoin_swap::{
    ChainView, DAY, Deposits, Error, HOLD, Observation, Result, Terms,
    bid::{Earmark, Listing, Matched},
    escrow::{OrderStatus, ReservationJournal, State, assess},
    v3::{Agreement, BuyerClaim, Listing as Sell, NetworkPair, Prelock, Trade, View},
};
use qubiqoin_wallet_core::{
    Psqt, RecoveryPhrase, Wallet, WalletOptions,
    descriptor::parse,
    psqt::{PsqtInput, PsqtOutput},
};

const LAB: NetworkPair = NetworkPair::DevnetRegtest;
const OPEN: u64 = 1_900_000_000;
const HEIGHT: u64 = 100_000;

fn secret(n: u8) -> SecretKey {
    SecretKey::from_slice(&[n; 32]).unwrap()
}
fn public(n: u8) -> CompressedPublicKey {
    CompressedPublicKey(secret(n).public_key(&Secp256k1::signing_only()))
}
fn rate() -> FeeRate {
    FeeRate::from_sat_per_vb(2).unwrap()
}
fn order() -> Listing {
    Listing {
        request_id: [1; 32],
        buyer_qbq: [2; 32],
        buyer_btc: public(3),
        qbq_qubits: 100_000_000,
        btc_sats: 100_000,
        reserve_sats: 1_000,
        starts_at: OPEN - 3600,
        expires_at: OPEN + DAY,
    }
}

#[derive(Clone)]
struct Snapshot {
    now: u64,
    bitcoin: BlockHash,
    native: Option<Hash32>,
    btc: Vec<(OutPoint, Observation<TxOut, Transaction>)>,
    qbq: Vec<(QPoint, Observation<QOut, QTx>)>,
}

impl ChainView for Snapshot {
    fn now(&self) -> u64 {
        self.now
    }
    fn qbq_mtp(&self) -> Result<u64> {
        self.qbq_genesis().map(|_| self.now)
    }
    fn btc_mtp(&self) -> Result<u64> {
        Ok(self.now)
    }
    fn qbq(&self, point: QPoint) -> Result<Observation<QOut, QTx>> {
        Ok(self
            .qbq
            .iter()
            .find(|(p, _)| *p == point)
            .map_or(Observation::Missing, |(_, o)| o.clone()))
    }
    fn btc(&self, point: OutPoint) -> Result<Observation<TxOut, Transaction>> {
        Ok(self
            .btc
            .iter()
            .find(|(p, _)| *p == point)
            .map_or(Observation::Missing, |(_, o)| o.clone()))
    }
}

impl View for Snapshot {
    fn qbq_height(&self) -> Result<u64> {
        self.qbq_genesis().map(|_| HEIGHT)
    }
    fn btc_genesis(&self) -> Result<BlockHash> {
        Ok(self.bitcoin)
    }
    fn qbq_genesis(&self) -> Result<Hash32> {
        self.native.ok_or(Error::State("QBQ offline"))
    }
    fn prelock_sixth_mtp(&self, _: QPoint) -> Result<u64> {
        Ok(OPEN - HOLD)
    }
    fn bitcoin_deposits(&self, expected: &TxOut) -> Result<Vec<OutPoint>> {
        Ok(self
            .btc
            .iter()
            .filter_map(|(p, o)| match o {
                Observation::Unspent { output, .. } | Observation::Spent { output, .. }
                    if output == expected =>
                {
                    Some(*p)
                }
                _ => None,
            })
            .collect())
    }
}

fn fixture() -> (Snapshot, OutPoint, TxOut) {
    let source = OutPoint::new(Txid::from_byte_array([8; 32]), 1);
    let coin = TxOut {
        value: Amount::from_sat(200_000),
        script_pubkey: Address::p2wpkh(&public(3), Network::Regtest).script_pubkey(),
    };
    let view = Snapshot {
        now: OPEN + 60,
        bitcoin: LAB.btc_genesis(),
        native: Some(LAB.qbq_genesis()),
        btc: vec![(
            source,
            Observation::Unspent {
                output: coin.clone(),
                confirmations: 6,
            },
        )],
        qbq: vec![],
    };
    (view, source, coin)
}

fn fund(bid: &Earmark) -> (Snapshot, OutPoint) {
    let (mut view, source, coin) = fixture();
    let tx = bid.fund(&view, source, &secret(3), rate()).unwrap();
    tx.verify(|p| (*p == source).then(|| coin.clone())).unwrap();
    assert_eq!(tx.output[0], bid.expected_btc());
    assert_eq!(tx.output[1].script_pubkey, coin.script_pubkey);
    let point = OutPoint::new(tx.compute_txid(), 0);
    assert!(bid.verify_funding(&view, point).is_err());
    view.btc[0].1 = Observation::Spent {
        output: coin,
        spend: tx,
        confirmations: 6,
    };
    view.btc.push((
        point,
        Observation::Unspent {
            output: bid.expected_btc(),
            confirmations: 6,
        },
    ));
    bid.verify_funding(&view, point).unwrap();
    (view, point)
}

#[test]
fn order_specific_funding_rejects_bad_source_fee_and_mainnet() {
    let (mut view, source, _) = fixture();
    let bid = Earmark::new(order()).unwrap();
    assert!(bid.address().to_string().starts_with("bcrt1"));
    assert_eq!(bid.expected_btc().value.to_sat(), 101_000);
    assert!(bid.expected_btc().script_pubkey.is_p2wsh());
    assert!(bid.fund(&view, source, &secret(2), rate()).is_err());
    for n in [0, 1000] {
        assert!(
            bid.fund(
                &view,
                source,
                &secret(3),
                FeeRate::from_sat_per_vb(n).unwrap()
            )
            .is_err()
        );
    }
    for bad in [
        Listing {
            request_id: [0; 32],
            ..order()
        },
        Listing {
            btc_sats: u64::MAX,
            ..order()
        },
        Listing {
            reserve_sats: 1,
            ..order()
        },
        Listing {
            expires_at: OPEN + 31 * DAY,
            ..order()
        },
        Listing {
            expires_at: OPEN - 4000,
            ..order()
        },
    ] {
        assert!(Earmark::new(bad).is_err());
    }
    view.bitcoin = NetworkPair::MainnetBitcoin.btc_genesis();
    assert!(bid.fund(&view, source, &secret(3), rate()).is_err());
    view.bitcoin = LAB.btc_genesis();
    view.native = Some(NetworkPair::MainnetBitcoin.qbq_genesis());
    assert!(bid.fund(&view, source, &secret(3), rate()).is_err());
}

#[test]
fn cancellation_survives_expiry_and_duplicate_history_but_never_spends_a_different_coin() {
    let bid = Earmark::new(order()).unwrap();
    let (mut view, p) = fund(&bid);
    for changed in [
        Listing {
            request_id: [9; 32],
            ..order()
        },
        Listing {
            buyer_qbq: [9; 32],
            ..order()
        },
        Listing {
            buyer_btc: public(9),
            ..order()
        },
        Listing {
            qbq_qubits: 200_000_000,
            ..order()
        },
        Listing {
            btc_sats: 99_999,
            reserve_sats: 1_001,
            ..order()
        },
        Listing {
            expires_at: OPEN + DAY + 1,
            ..order()
        },
    ] {
        let other = Earmark::new(changed).unwrap();
        assert_ne!(other.address(), bid.address());
        assert!(other.verify_funding(&view, p).is_err());
        assert!(other.cancel(&view, p, &secret(3), rate()).is_err());
    }
    assert!(bid.cancel(&view, p, &secret(5), rate()).is_err());
    let mut pending = view.clone();
    pending.btc[1].1 = Observation::Unspent {
        output: bid.expected_btc(),
        confirmations: 5,
    };
    assert!(bid.verify_funding(&pending, p).is_err());
    assert!(bid.cancel(&pending, p, &secret(3), rate()).is_err());
    let mut main = view.clone();
    main.bitcoin = NetworkPair::MainnetBitcoin.btc_genesis();
    assert!(bid.cancel(&main, p, &secret(3), rate()).is_err());
    view.btc
        .push((OutPoint::new(p.txid, 2), view.btc[1].1.clone()));
    assert!(bid.verify_funding(&view, p).is_err());
    view.now = order().expires_at;
    view.native = None;
    let back = bid.cancel(&view, p, &secret(3), rate()).unwrap();
    assert_eq!(back.output.len(), 1);
    assert_eq!(back.output[0].script_pubkey, fixture().2.script_pubkey);
    let prev = |point: &OutPoint| (*point == p).then(|| bid.expected_btc());
    back.verify(prev).unwrap();
    let mut tampered = back.clone();
    tampered.output[0].script_pubkey = bid.address().script_pubkey();
    assert!(tampered.verify(prev).is_err());
    view.btc[1].1 = Observation::Spent {
        output: bid.expected_btc(),
        spend: back,
        confirmations: 0,
    };
    assert!(bid.cancel(&view, p, &secret(3), rate()).is_err());
}

struct Funded {
    view: Snapshot,
    bid: Earmark,
    ids: Deposits,
    order: Listing,
    agreement: Agreement,
    claim: BuyerClaim,
    seller: Wallet,
}

// The mock V3 view supplies the original seller output and the observed
// heights. Both QBQ spends use real authorizations and consensus checks.
// No buyer wallet, seed or signing key escapes this setup function.
fn matched() -> Funded {
    let phrase = RecoveryPhrase::from_entropy(&[7; 48]);
    let net = QBQ::Devnet;
    let options = WalletOptions {
        account: 0,
        birthday: 0,
        gap_limit: 2,
    };
    let mut wallet = Wallet::create(net, &phrase, "", options).unwrap();
    let record = wallet.new_contract_key().unwrap();
    let order = Listing {
        buyer_qbq: record.key_id,
        ..order()
    };
    let bid = Earmark::new(order.clone()).unwrap();
    let (mut view, p) = fund(&bid);
    let seller_phrase = RecoveryPhrase::from_entropy(&[13; 48]);
    let mut seller = Wallet::create(net, &seller_phrase, "", options).unwrap();
    let pre_key = seller.new_contract_key().unwrap();
    let listing = Sell::devnet(pre_key.key_id, OPEN - HOLD, order.qbq_qubits + 50_000);
    let prelock = Prelock::new(&listing).unwrap();
    let pre = QPoint {
        txid: [11; 32],
        index: 0,
    };
    let agreement = Agreement {
        listing,
        prelock_txid: hex::encode(pre.txid),
        prelock_index: pre.index,
        swap: Terms {
            listed_at: OPEN,
            qbq_qubits: order.qbq_qubits,
            btc_sats: order.btc_sats,
            hashlock: hex::encode(seller.add_preimage(&[12; 32])),
            seller_qbq: hex::encode(seller.new_contract_key().unwrap().key_id),
            buyer_qbq: hex::encode(order.buyer_qbq),
            seller_btc: public(14).to_string(),
            buyer_btc: order.buyer_btc.to_string(),
        },
    };
    let trade = Trade::for_pair(LAB, &agreement).unwrap();
    let q = trade.expected_rollover();
    let id = wallet
        .import_descriptor(&trade.descriptor(), "test", None)
        .unwrap();
    wallet.confirm_descriptor_backup(&id).unwrap();
    assert_eq!(
        seller
            .import_descriptor(&trade.descriptor(), "test seller", None)
            .unwrap(),
        id
    );
    seller.confirm_descriptor_backup(&id).unwrap();
    let hold = parse(&prelock.descriptor()).unwrap().1.policy().unwrap();
    let sale = QOut::Pay {
        value: order.qbq_qubits,
        commitment: id,
    };
    let rolled = QTx {
        version: TX_VERSION,
        inputs: vec![pre],
        outputs: vec![sale.clone()],
        witnesses: vec![],
    };
    let pre_output = QOut::Pay {
        value: agreement.listing.gross_qubits,
        commitment: hold.commitment(),
    };
    let params = net.params();
    let mut sweep = Psqt::create(
        params.domain(),
        rolled,
        vec![PsqtInput::new(
            pre_output.clone(),
            1,
            false,
            hold.encode(),
            0,
        )],
        vec![PsqtOutput::default()],
    )
    .unwrap();
    let pre_signer = seller_phrase
        .master_seed("")
        .secret_bundle(net, &pre_key.path);
    let flag = SighashFlag::All;
    let auth = pre_signer
        .sign_auth(&sweep.auth_message(0, 0, flag).unwrap())
        .unwrap();
    sweep
        .add_signature(0, 0, flag, &pre_signer.public(), &auth)
        .unwrap();
    let source = sweep.clone();
    let height = HEIGHT - 5;
    assert!(
        sweep
            .finalize(
                &TxContext::new(&params, height, OPEN - 1),
                &source.self_view()
            )
            .is_err()
    );
    sweep
        .finalize(&TxContext::new(&params, height, OPEN), &source.self_view())
        .unwrap();
    let rolled = sweep.extract().unwrap();
    assert_eq!(rolled.txid(), q.txid);
    view.qbq.push((
        pre,
        Observation::Spent {
            output: pre_output,
            spend: rolled,
            confirmations: 6,
        },
    ));
    let mut plan = trade.claim_plan(q, 1000).unwrap();
    let signer = phrase.master_seed("").secret_bundle(net, &record.path);
    let message = plan.auth_message(0, 0, flag).unwrap();
    let sig = signer.sign_auth(&message).unwrap();
    plan.add_signature(0, 0, flag, &signer.public(), &sig)
        .unwrap();
    let claim: BuyerClaim = serde_json::from_value(serde_json::json!({
        "version": 1, "fee_rate": 1000, "psqt": plan.to_base64()
    }))
    .unwrap();
    trade.verify_claim(q, &claim).unwrap();

    let pay = |v: &Snapshot, a: &Agreement, k: u8| {
        let matched = Matched {
            agreement: a,
            buyer: &wallet,
            claim: &claim,
        };
        bid.rollover(v, p, matched, &secret(k), rate())
    };
    assert!(pay(&view, &agreement, 3).is_err());
    view.qbq.push((
        q,
        Observation::Unspent {
            output: sale.clone(),
            confirmations: 5,
        },
    ));
    assert!(pay(&view, &agreement, 3).is_err());
    view.qbq[1].1 = Observation::Unspent {
        output: sale,
        confirmations: 6,
    };
    assert!(pay(&view, &agreement, 4).is_err());
    let mut changed = agreement.clone();
    changed.swap.btc_sats += 1;
    assert!(pay(&view, &changed, 3).is_err());
    changed = agreement.clone();
    changed.swap.seller_btc = public(15).to_string();
    assert!(pay(&view, &changed, 3).is_err());
    let mut stale = view.clone();
    stale.now = trade.schedule().fund_btc_before;
    assert!(pay(&stale, &agreement, 3).is_err());
    let tx = pay(&view, &agreement, 3).unwrap();
    tx.verify(|point| (*point == p).then(|| bid.expected_btc()))
        .unwrap();
    assert_eq!(tx.output[0], trade.observation_output(q).unwrap());
    assert_eq!(tx.output[0].value.to_sat(), order.btc_sats);
    assert_eq!(tx.output[1].script_pubkey, fixture().2.script_pubkey);
    assert!(tx.output[1].value.to_sat() < order.reserve_sats);
    let htlc = OutPoint::new(tx.compute_txid(), 0);
    let locked = tx.output[0].clone();
    view.btc.push((
        htlc,
        Observation::Unspent {
            output: tx.output[0].clone(),
            confirmations: 0,
        },
    ));
    assert!(pay(&view, &agreement, 3).is_err());
    view.btc[1].1 = Observation::Spent {
        output: bid.expected_btc(),
        spend: tx,
        confirmations: 0,
    };
    assert!(bid.verify_funding(&view, p).is_err());
    assert!(bid.cancel(&view, p, &secret(3), rate()).is_err());
    let ids = Deposits {
        qbq_txid: hex::encode(q.txid),
        qbq_index: q.index,
        btc_txid: htlc.txid.to_string(),
        btc_index: htlc.vout,
    };
    let active = OrderStatus::Active {
        expires_at: order.expires_at,
    };
    let status = |v: &Snapshot, order| {
        assess(v, LAB, &agreement, &ids, Some(&claim), order, &[])
            .unwrap()
            .state
    };
    assert_eq!(status(&view, active), State::Confirming);
    view.btc[2].1 = Observation::Unspent {
        output: locked.clone(),
        confirmations: 6,
    };
    assert_eq!(status(&view, active), State::BothLocked);
    assert_eq!(status(&view, OrderStatus::Cancelled), State::Cancelled);
    Funded {
        view,
        bid,
        ids,
        order,
        agreement,
        claim,
        seller,
    }
}

#[test]
fn signed_offer_rolls_only_into_the_protected_full_lot_v3_deposit() {
    let Funded {
        mut view,
        bid,
        ids,
        agreement,
        ..
    } = matched();
    let trade = Trade::for_pair(LAB, &agreement).unwrap();
    let htlc = ids.btc_point().unwrap();
    let locked = trade.observation_output(ids.qbq_point().unwrap()).unwrap();

    // A board cancellation cannot spend the HTLC. An offline seller and
    // an unavailable QBQ node cannot block the independent BTC refund.
    assert!(bid.cancel(&view, htlc, &secret(3), rate()).is_err());
    view.native = None;
    view.now = trade.schedule().btc_refund;
    assert!(trade.refund_btc(&view, &ids, &secret(3), rate()).is_err());
    view.now += 1;
    assert!(trade.refund_btc(&view, &ids, &secret(4), rate()).is_err());
    let refund = trade.refund_btc(&view, &ids, &secret(3), rate()).unwrap();
    refund
        .verify(|o| (*o == htlc).then(|| locked.clone()))
        .unwrap();
    assert_eq!(refund.output[0].script_pubkey, fixture().2.script_pubkey);
    view.btc[2].1 = Observation::Spent {
        output: locked,
        spend: refund,
        confirmations: 0,
    };
    assert!(trade.refund_btc(&view, &ids, &secret(3), rate()).is_err());
}

#[test]
fn seller_claim_restart_and_keyless_buyer_recovery_reach_settlement() {
    let Funded {
        mut view,
        ids,
        agreement,
        claim,
        order,
        seller,
        ..
    } = matched();
    let active = OrderStatus::Active {
        expires_at: order.expires_at,
    };
    let directory = tempfile::tempdir().unwrap();
    let journal = ReservationJournal::create(directory.path()).unwrap();
    let reserve = |status| {
        journal.reserve(order.request_id, &agreement, &ids, &claim, || {
            Ok((status, view.clone()))
        })
    };
    assert!(reserve(OrderStatus::Cancelled).is_err());
    assert!(journal.reservations().unwrap().is_empty());
    assert_eq!(reserve(active).unwrap().state, State::BothLocked);
    assert!(reserve(active).is_err());

    // Only a confirmed HTLC permits disclosure. The protected path also
    // verifies the buyer's signed claim before using the seller secret.
    let trade = Trade::for_pair(LAB, &agreement).unwrap();
    let htlc = ids.btc_point().unwrap();
    let q = ids.qbq_point().unwrap();
    let output = trade.observation_output(q).unwrap();
    let reveal =
        |v: &Snapshot, k| trade.protected_claim_btc(&seller, v, &ids, &secret(k), rate(), &claim);
    let mut shallow = view.clone();
    shallow.btc[2].1 = Observation::Unspent {
        output: output.clone(),
        confirmations: 5,
    };
    assert!(reveal(&shallow, 14).is_err());
    assert!(reveal(&view, 3).is_err());
    let mut late = view.clone();
    late.now = trade.schedule().reveal_before;
    assert!(reveal(&late, 14).is_err());
    let spend = reveal(&view, 14).unwrap();
    spend
        .verify(|p| (*p == htlc).then(|| output.clone()))
        .unwrap();
    assert_eq!(spend.output.len(), 1);
    assert_eq!(
        spend.output[0].script_pubkey,
        Address::p2wpkh(&public(14), Network::Regtest).script_pubkey()
    );
    assert!(spend.output[0].value < output.value);

    // Simulated restart. The journal stores only order/outpoint history.
    // The watcher separately needs the approved agreement and buyer packet.
    let packet = serde_json::to_vec(&(&agreement, &claim)).unwrap();
    drop((agreement, claim, journal, trade, seller));
    let journal = ReservationJournal::open(directory.path()).unwrap();
    let reservations = journal.reservations().unwrap();
    assert_eq!(reservations.len(), 1);
    assert_eq!(reservations[0].order_id, order.request_id);
    assert_eq!(reservations[0].deposits, ids);
    let ids = &reservations[0].deposits;
    let (agreement, claim): (Agreement, BuyerClaim) = serde_json::from_slice(&packet).unwrap();
    let watcher = Trade::for_pair(LAB, &agreement).unwrap();
    let recover = |v: &Snapshot| watcher.complete_claim(v, ids, &claim);
    let state = |v: &Snapshot| {
        assess(v, LAB, &agreement, ids, Some(&claim), active, &[])
            .unwrap()
            .state
    };
    assert!(recover(&view).is_err());
    view.btc[2].1 = Observation::Spent {
        output: output.clone(),
        spend: spend.clone(),
        confirmations: 5,
    };
    assert!(recover(&view).is_err());
    assert_eq!(state(&view), State::Spending);
    let mut forged = spend.clone();
    forged.output[0].value = Amount::from_sat(5000);
    view.btc[2].1 = Observation::Spent {
        output: output.clone(),
        spend: forged,
        confirmations: 6,
    };
    assert!(recover(&view).is_err());
    view.btc[2].1 = Observation::Spent {
        output,
        spend,
        confirmations: 6,
    };
    // Expiry of the public order must not interfere with recovery.
    view.now = order.expires_at + 1;
    assert_eq!(state(&view), State::RecoveryRequired);
    assert!(watcher.refund_btc(&view, ids, &secret(3), rate()).is_err());
    let paid = recover(&view).unwrap();
    let mut plan = watcher.claim_plan(q, 1000).unwrap();
    plan.inputs[0].spent_height = HEIGHT - 5;
    let params = LAB.qbq().params();
    let ctx = TxContext::new(&params, HEIGHT + 1, view.now);
    check_tx_full(&ctx, &plan.self_view(), &TxOverlay::new(), &paid).unwrap();
    assert_eq!(paid.inputs, [q]);
    assert_eq!(paid.outputs, plan.tx.outputs);
    let buyer = Policy::single(order.buyer_qbq).unwrap();
    assert_eq!(paid.outputs[0].commitment(), Some(&buyer.commitment()));
    assert_eq!(paid.witnesses[0].preimage, Some([12; 32]));
    let sale = plan.inputs[0].spent.clone();
    view.qbq[1].1 = Observation::Spent {
        output: sale.clone(),
        spend: paid.clone(),
        confirmations: 5,
    };
    assert_ne!(state(&view), State::Settled);
    assert!(recover(&view).is_err());
    view.qbq[1].1 = Observation::Spent {
        output: sale,
        spend: paid,
        confirmations: 6,
    };
    assert_eq!(state(&view), State::Settled);
    assert!(recover(&view).is_err());
    assert!(
        journal
            .reserve([42; 32], &agreement, ids, &claim, || Ok((
                active,
                view.clone()
            )))
            .is_err()
    );
    assert_eq!(journal.reservations().unwrap(), reservations);
}
