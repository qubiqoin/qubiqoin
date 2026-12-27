//! Disposable devnet wallets and optional isolated Bitcoin Core histories.
//! Every key in this test is public. No existing wallet or network is used.
#[path = "../../qubiqoin-wallet-core/tests/common/mod.rs"]
mod common;
#[allow(dead_code)]
mod regtest;

use bitcoin::{
    Address, Amount, BlockHash, FeeRate, Network as Bitcoin, OutPoint as BPoint,
    Transaction as BTx, TxIn, TxOut as BOutput, Txid,
    absolute::LockTime,
    blockdata::constants::genesis_block,
    hashes::Hash,
    secp256k1::{Secp256k1, SecretKey},
};
use qubiqoin_core::{
    Hash32, Network, OutPoint, Transaction, TxOut,
    consensus::{TxContext, TxOverlay, Utxo, check_tx_full},
    reward::Payout,
    testutil::MemChain,
    types::{Block, BlockHeader},
};
use qubiqoin_swap::{
    ChainView, DAY, Deposits, Error, HOLD, Leg, Observation, Result, Terms,
    v3::{Agreement, BuyerClaim, Listing, NetworkPair, Prelock, Trade, View},
};
use qubiqoin_wallet_core::{
    ChainSource, ChainTip, Plan, Psqt, SignOptions, Wallet,
    chain::{FeeEstimate, NameInfo, SourceError, SourceResult},
};

/// Retain the validated wallet fixture history but advance timestamps
/// independently of height. Every new block still undergoes PoW and full
/// state transition checks, including the median-time and payout rules.
struct Chain {
    chain: MemChain,
    blocks: Vec<Block>,
    filters: Vec<Vec<u8>>,
    payouts: Vec<Vec<Payout>>,
}

impl Chain {
    fn new(node: &common::TestNode) -> Self {
        let heights = 0..=node.height();
        Self {
            chain: node.chain(),
            blocks: heights.clone().map(|h| node.block_at(h)).collect(),
            filters: heights.clone().map(|h| node.filter_at(h)).collect(),
            payouts: heights.map(|h| node.payouts_at(h)).collect(),
        }
    }

    fn mine(&mut self, time: u64, tx: Option<Transaction>) {
        let expected = usize::from(tx.is_some());
        let mut block = self
            .chain
            .template([0x88; 32], vec![], tx.into_iter().collect(), time)
            .unwrap();
        assert_eq!(block.txs.len(), expected);
        self.chain.mine(&mut block.header);
        let fx = self.chain.accept(&block).unwrap();
        self.chain.check_supply().unwrap();
        self.blocks.push(block);
        self.filters.push(fx.filter);
        self.payouts.push(fx.reward.payouts);
    }

    fn advance_to(&mut self, mtp: u64) {
        for i in 0..11 {
            self.mine(mtp - 300 + 60 * i, None);
        }
        assert_eq!(self.chain.mtp(), mtp);
    }

    fn mine_six(&mut self, tx: &Transaction) {
        self.mine(self.chain.next_timestamp(), Some(tx.clone()));
        for _ in 1..6 {
            self.mine(self.chain.next_timestamp(), None);
        }
        assert!(self.chain.utxos.keys().any(|p| p.txid == tx.txid()));
    }

    fn signed(&self, w: &mut Wallet, plan: Plan) -> Transaction {
        let mut psqt = plan.psqt;
        w.sign_psqt(&mut psqt, &SignOptions::default()).unwrap();
        psqt.finalize(&self.chain.tx_context(), &self.chain)
            .unwrap();
        let tx = psqt.extract().unwrap();
        check_tx_full(
            &self.chain.tx_context(),
            &self.chain,
            &TxOverlay::new(),
            &tx,
        )
        .unwrap();
        tx
    }
}

impl ChainSource for Chain {
    fn tip(&self) -> SourceResult<ChainTip> {
        Ok(ChainTip {
            height: self.chain.height(),
            hash: self.chain.tip().hash(),
        })
    }
    fn header(&self, h: u64) -> SourceResult<Option<BlockHeader>> {
        Ok(self.chain.headers.get(h as usize).cloned())
    }
    fn filter(&self, h: u64) -> SourceResult<Option<Vec<u8>>> {
        Ok(self.filters.get(h as usize).cloned())
    }
    fn block(&self, h: u64) -> SourceResult<Option<Block>> {
        Ok(self.blocks.get(h as usize).cloned())
    }
    fn payouts(&self, h: u64) -> SourceResult<Option<Vec<Payout>>> {
        Ok(self.payouts.get(h as usize).cloned())
    }
    fn utxo(&self, p: &OutPoint) -> SourceResult<Option<Utxo>> {
        Ok(self.chain.utxos.get(p).cloned())
    }
    fn submit_tx(&self, _: &Transaction) -> SourceResult<Hash32> {
        Err(SourceError::Rejected("test fixture".into()))
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        common::base().node.fee_estimate()
    }
    fn name_record(&self, _: &[u8]) -> SourceResult<Option<NameInfo>> {
        Ok(None)
    }
}

type Q = Observation<TxOut, Transaction>;
type B = Observation<BOutput, BTx>;

#[derive(Clone)]
struct Snapshot {
    height: u64,
    now: u64,
    q: u64,
    b: u64,
    genesis: Hash32,
    bitcoin: BlockHash,
    admitted: u64,
    hold: (OutPoint, Q),
    swap: Option<(OutPoint, Q)>,
    btc: Option<(BPoint, B)>,
    history: Option<Vec<BPoint>>,
}

impl ChainView for Snapshot {
    fn now(&self) -> u64 {
        self.now
    }
    fn qbq_mtp(&self) -> Result<u64> {
        Ok(self.q)
    }
    fn btc_mtp(&self) -> Result<u64> {
        Ok(self.b)
    }
    fn qbq(&self, point: OutPoint) -> Result<Q> {
        if point == self.hold.0 {
            return Ok(self.hold.1.clone());
        }
        Ok(self
            .swap
            .as_ref()
            .filter(|p| p.0 == point)
            .map_or(Observation::Missing, |p| p.1.clone()))
    }
    fn btc(&self, point: BPoint) -> Result<B> {
        Ok(self
            .btc
            .as_ref()
            .filter(|p| p.0 == point)
            .map_or(Observation::Missing, |p| p.1.clone()))
    }
}
impl View for Snapshot {
    fn qbq_height(&self) -> Result<u64> {
        Ok(self.height)
    }
    fn qbq_genesis(&self) -> Result<Hash32> {
        Ok(self.genesis)
    }
    fn btc_genesis(&self) -> Result<BlockHash> {
        Ok(self.bitcoin)
    }
    fn prelock_sixth_mtp(&self, point: OutPoint) -> Result<u64> {
        assert_eq!(point, self.hold.0);
        Ok(self.admitted)
    }
    fn bitcoin_deposits(&self, _: &BOutput) -> Result<Vec<BPoint>> {
        self.history.clone().ok_or(Error::State("history offline"))
    }
}

#[test]
fn canonical_version_and_chain_ids() {
    let listing = Listing::devnet([1; 32], 1_800_000_000, common::COIN);
    let mut json = serde_json::to_value(&listing).unwrap();
    json["secret"] = "do not serialize".into();
    assert!(serde_json::from_value::<Listing>(json).is_err());
    for bad in [
        Listing {
            version: 1,
            ..listing.clone()
        },
        Listing {
            start: u64::MAX,
            ..listing.clone()
        },
        Listing {
            qbq_genesis: hex::encode(Network::Mainnet.params().genesis_hash()),
            ..listing.clone()
        },
        Listing {
            btc_genesis: genesis_block(Bitcoin::Bitcoin).block_hash().to_string(),
            ..listing.clone()
        },
        Listing {
            gross_qubits: 0,
            ..listing.clone()
        },
    ] {
        assert!(Prelock::new(&bad).is_err());
    }
}

/// After restoring the public agreement and outpoints, the buyer can use
/// their refund key to recover BTC even if the QBQ node and relay are down.
/// This fixture uses no wallet, node, blocks or network connections.
#[test]
fn bitcoin_refund_after_restart_without_qbq_rechecks_the_current_tip() {
    let pair = NetworkPair::DevnetRegtest;
    let start = 1_800_000_000;
    let opens = start + HOLD;
    let key = SecretKey::from_slice(&[2; 32]).unwrap();
    let seller = SecretKey::from_slice(&[1; 32]).unwrap();
    let secp = Secp256k1::signing_only();
    let agreement = Agreement {
        listing: Listing::devnet([3; 32], start, 2_000_000),
        prelock_txid: "04".repeat(32),
        prelock_index: 1,
        swap: Terms {
            listed_at: opens,
            qbq_qubits: 1_950_000,
            btc_sats: 100_000,
            seller_qbq: "05".repeat(32),
            buyer_qbq: "06".repeat(32),
            hashlock: "07".repeat(32),
            seller_btc: seller.public_key(&secp).to_string(),
            buyer_btc: key.public_key(&secp).to_string(),
        },
    };
    let point = Trade::for_pair(pair, &agreement)
        .unwrap()
        .expected_rollover();
    let ids = Deposits {
        qbq_txid: hex::encode(point.txid),
        qbq_index: point.index,
        btc_txid: "08".repeat(32),
        btc_index: 2,
    };
    let saved = serde_json::to_vec(&(agreement, ids)).unwrap();
    let (agreement, ids): (Agreement, Deposits) = serde_json::from_slice(&saved).unwrap();
    let trade = Trade::for_pair(pair, &agreement).unwrap();
    let output = trade.observation_output(ids.qbq_point().unwrap()).unwrap();
    let btc = ids.btc_point().unwrap();
    let deadline = opens + DAY;
    let mut view = Snapshot {
        height: 0,
        now: deadline + DAY,
        q: 0,
        b: deadline,
        genesis: [0; 32],
        bitcoin: pair.btc_genesis(),
        admitted: 0,
        hold: (
            OutPoint {
                txid: [4; 32],
                index: agreement.prelock_index,
            },
            Observation::Missing,
        ),
        swap: None,
        history: None,
        btc: Some((
            btc,
            Observation::Unspent {
                output: output.clone(),
                confirmations: 6,
            },
        )),
    };
    let fee = FeeRate::from_sat_per_vb(2).unwrap();
    let recover = |snapshot: &Snapshot| trade.refund_btc(snapshot, &ids, &key, fee);
    assert!(recover(&view).is_err()); // Wall time alone cannot open a refund.
    view.b += 1;
    assert!(trade.refund_btc(&view, &ids, &seller, fee).is_err());
    let refund = recover(&view).unwrap();
    assert_eq!(u64::from(refund.lock_time.to_consensus_u32()), deadline);
    assert_eq!(refund.input.len(), 1);
    assert!(refund.input[0].enables_lock_time());
    assert_eq!(refund.input[0].previous_output, btc);
    let buyer = bitcoin::CompressedPublicKey(key.public_key(&secp));
    assert_eq!(refund.output.len(), 1);
    assert_eq!(
        refund.output[0].script_pubkey,
        Address::p2wpkh(&buyer, Bitcoin::Regtest).script_pubkey()
    );
    refund
        .verify(|p| (*p == btc).then(|| output.clone()))
        .unwrap();

    // A successful earlier preview cannot authorize a retry after a change
    // of chain, a reorg or a competing pending spend.
    view.bitcoin = NetworkPair::MainnetBitcoin.btc_genesis();
    assert!(recover(&view).is_err());
    view.bitcoin = pair.btc_genesis();
    view.b = deadline;
    assert!(recover(&view).is_err());
    view.b += 1;
    view.btc = None;
    assert!(recover(&view).is_err());
    view.btc = Some((
        btc,
        Observation::Spent {
            output,
            spend: refund,
            confirmations: 0,
        },
    ));
    assert!(recover(&view).is_err());
}

#[test]
fn v3_devnet_stranger_completes_presigned_claim_after_buyer_shutdown() {
    exercise(None);
}

#[test]
#[ignore = "isolated Bitcoin Core required in QBQ_REGTEST_BIN"]
fn v3_core_settlement_and_refunds() {
    exercise(Some(false));
    exercise(Some(true));
}

fn exercise(cancel: Option<bool>) {
    let node = common::base().node.fork();
    let mut seller = common::synced(0, &node);
    let mut buyer = common::synced(1, &node);
    let rate = common::RATE;
    let now = seller.median_time_past();
    let listing = Listing::devnet(
        seller.new_contract_key().unwrap().key_id,
        now + 3600,
        common::COIN,
    );
    let lock = Prelock::new(&listing).unwrap();
    assert_eq!(lock.maturity(), listing.start + HOLD);
    let commitment = seller
        .import_descriptor(&lock.descriptor(), "test hold", None)
        .unwrap();
    assert!(lock.fund(&mut seller, now, rate).is_err());
    seller.confirm_descriptor_backup(&commitment).unwrap();
    assert!(lock.fund(&mut buyer, now, rate).is_err());
    assert!(lock.fund(&mut seller, listing.start, rate).is_err());
    let plan = lock.fund(&mut seller, now, rate).unwrap();
    common::run(&mut seller, plan, &node);
    assert!(lock.fund(&mut seller, now, rate).is_err());
    common::confirm(&node, &mut [&mut seller, &mut buyer]);
    common::advance(&node, 5, &mut [&mut seller, &mut buyer]);
    let deposit = seller.contract_outputs(&commitment)[0].clone();
    let pre = deposit.outpoint;
    let admitted = seller.median_time_past();
    assert!(admitted < listing.start);
    assert!(lock.recover(&mut seller, pre, rate).is_err());
    // Bypass planning as an adversarial holder could. Consensus must still
    // refuse the seller's valid signature when the prelock is immature.
    let mut early = seller
        .plan_contract_spend(&pre, 0, [0x33; 32], rate)
        .unwrap()
        .psqt;
    seller
        .sign_psqt(&mut early, &SignOptions::default())
        .unwrap();
    let mut node = Chain::new(&node);
    assert!(
        early
            .finalize(&node.chain.tx_context(), &node.chain)
            .is_err()
    );
    node.advance_to(lock.maturity());
    seller.sync(&node).unwrap();
    buyer.sync(&node).unwrap();
    let recovery = lock.recover(&mut seller, pre, rate).unwrap();
    let net = recovery.psqt.tx.outputs[0].value();
    assert_eq!(net + recovery.fee, common::COIN);
    let unfilled = node.signed(&mut seller, recovery);
    assert_eq!(unfilled.inputs, [pre]);
    let sell_key = SecretKey::from_slice(&[1; 32]).unwrap();
    let buy_key = SecretKey::from_slice(&[2; 32]).unwrap();
    let pk = |k: &SecretKey| k.public_key(&Secp256k1::signing_only()).to_string();
    let terms = Terms {
        listed_at: lock.maturity(),
        qbq_qubits: net,
        btc_sats: 100_000,
        hashlock: hex::encode(seller.new_hashlock().unwrap()),
        seller_qbq: hex::encode(seller.new_contract_key().unwrap().key_id),
        buyer_qbq: hex::encode(buyer.new_contract_key().unwrap().key_id),
        seller_btc: pk(&sell_key),
        buyer_btc: pk(&buy_key),
    };
    let offer = Agreement {
        listing,
        prelock_txid: hex::encode(pre.txid),
        prelock_index: pre.index,
        swap: terms.clone(),
    };
    for bad in [
        Terms {
            listed_at: terms.listed_at - 1,
            ..terms.clone()
        },
        Terms {
            seller_qbq: offer.listing.seller_key.clone(),
            ..terms.clone()
        },
        Terms {
            qbq_qubits: common::COIN,
            ..terms.clone()
        },
        Terms {
            qbq_qubits: common::COIN / 4,
            ..terms.clone()
        },
        Terms {
            buyer_btc: terms.seller_btc.clone(),
            ..terms.clone()
        },
    ] {
        assert!(
            Trade::new(&Agreement {
                swap: bad,
                ..offer.clone()
            })
            .is_err()
        );
    }
    let trade =
        Trade::new(&serde_json::from_slice(&serde_json::to_vec(&offer).unwrap()).unwrap()).unwrap();
    let active = Trade::for_pair(NetworkPair::DevnetRegtest, &offer).unwrap();
    assert_eq!(trade.descriptor(), active.descriptor());
    assert!(Trade::for_pair(NetworkPair::MainnetBitcoin, &offer).is_err());
    let mut mainnet = offer.clone();
    mainnet.listing = Listing::for_pair(
        NetworkPair::MainnetBitcoin,
        hex::decode(&offer.listing.seller_key)
            .unwrap()
            .try_into()
            .unwrap(),
        offer.listing.start,
        offer.listing.gross_qubits,
    );
    assert!(Trade::new(&mainnet).is_err());
    let offline = Trade::for_pair(NetworkPair::MainnetBitcoin, &mainnet).unwrap();
    let offline_hold = Prelock::for_pair(NetworkPair::MainnetBitcoin, &mainnet.listing).unwrap();
    assert_ne!(offline.descriptor(), active.descriptor());
    assert_ne!(lock.descriptor(), offline_hold.descriptor());
    let times = trade.schedule();
    assert_eq!(times.qbq_refund - times.btc_refund, 2 * DAY);
    let id = seller
        .import_descriptor(&trade.descriptor(), "test sale", None)
        .unwrap();
    assert_eq!(
        buyer
            .import_descriptor(&trade.descriptor(), "test sale", None)
            .unwrap(),
        id
    );
    let mut v = Snapshot {
        height: node.chain.height(),
        genesis: node.chain.params.genesis_hash(),
        bitcoin: genesis_block(Bitcoin::Regtest).block_hash(),
        now: times.opens + 60,
        q: node.chain.mtp(),
        b: times.opens + 60,
        admitted,
        hold: (
            pre,
            Observation::Unspent {
                output: deposit.output.clone(),
                confirmations: 17,
            },
        ),
        swap: None,
        btc: None,
        history: Some(vec![]),
    };
    assert!(trade.rollover(&mut seller, &v, rate).is_err());
    seller.confirm_descriptor_backup(&id).unwrap();
    assert!(offline_hold.fund(&mut seller, now, rate).is_err());
    assert!(offline_hold.recover(&mut seller, pre, rate).is_err());
    assert!(offline.rollover(&mut seller, &v, rate).is_err());
    for bad in [
        Snapshot {
            q: times.opens - 1,
            ..v.clone()
        },
        Snapshot {
            b: times.opens,
            ..v.clone()
        },
        Snapshot {
            genesis: [0; 32],
            ..v.clone()
        },
        Snapshot {
            bitcoin: genesis_block(Bitcoin::Bitcoin).block_hash(),
            ..v.clone()
        },
        Snapshot {
            now: times.rollover_before,
            ..v.clone()
        },
        Snapshot {
            admitted: offer.listing.start + 1,
            ..v.clone()
        },
    ] {
        assert!(trade.rollover(&mut seller, &bad, rate).is_err());
    }
    assert!(trade.rollover(&mut buyer, &v, rate).is_err());
    assert!(trade.rollover(&mut seller, &v, rate + 1).is_err());
    assert!(trade.bitcoin_deposit(&buyer, &v, pre, &buy_key).is_err());
    let plan = trade.rollover(&mut seller, &v, rate).unwrap();
    let rolled = node.signed(&mut seller, plan);
    let qpoint = OutPoint {
        txid: rolled.txid(),
        index: 0,
    };
    assert_eq!(rolled.inputs, [pre]);
    assert_eq!(
        rolled.outputs,
        [TxOut::Pay {
            value: net,
            commitment: id
        }]
    );
    node.mine_six(&rolled);
    assert!(!node.chain.utxos.contains_key(&pre));
    assert!(
        check_tx_full(
            &node.chain.tx_context(),
            &node.chain,
            &TxOverlay::new(),
            &unfilled
        )
        .is_err()
    );
    seller.sync(&node).unwrap();
    buyer.sync(&node).unwrap();
    v.q = node.chain.mtp();
    v.height = node.chain.height();
    v.now = v.q;
    v.b = v.now;
    v.hold.1 = Observation::Spent {
        output: deposit.output.clone(),
        spend: rolled.clone(),
        confirmations: 6,
    };
    v.swap = Some((
        qpoint,
        Observation::Unspent {
            output: rolled.outputs[0].clone(),
            confirmations: 6,
        },
    ));
    assert!(trade.bitcoin_deposit(&buyer, &v, qpoint, &buy_key).is_err());
    assert!(active.presign_claim(&mut buyer, &v, qpoint, rate).is_err());
    buyer.confirm_descriptor_backup(&id).unwrap();
    assert!(
        trade
            .bitcoin_deposit(&buyer, &v, qpoint, &sell_key)
            .is_err()
    );
    for bad in [
        Snapshot {
            history: None,
            ..v.clone()
        },
        Snapshot {
            swap: None,
            ..v.clone()
        },
        Snapshot {
            now: times.fund_btc_before,
            q: times.fund_btc_before,
            b: times.fund_btc_before,
            ..v.clone()
        },
        Snapshot {
            b: v.now + 7201,
            ..v.clone()
        },
        Snapshot {
            hold: (
                pre,
                Observation::Spent {
                    output: deposit.output.clone(),
                    spend: rolled.clone(),
                    confirmations: 5,
                },
            ),
            ..v.clone()
        },
        Snapshot {
            hold: (
                pre,
                Observation::Spent {
                    output: deposit.output,
                    spend: unfilled,
                    confirmations: 6,
                },
            ),
            ..v.clone()
        },
        Snapshot {
            swap: Some((
                qpoint,
                Observation::Unspent {
                    output: rolled.outputs[0].clone(),
                    confirmations: 5,
                },
            )),
            ..v.clone()
        },
    ] {
        assert!(
            trade
                .bitcoin_deposit(&buyer, &bad, qpoint, &buy_key)
                .is_err()
        );
    }
    let output = trade.bitcoin_deposit(&buyer, &v, qpoint, &buy_key).unwrap();
    assert_eq!(active.expected_rollover(), qpoint);
    assert_eq!(active.observation_output(qpoint).unwrap(), output);
    assert!(active.observation_output(pre).is_err());
    assert!(
        offline
            .observation_output(offline.expected_rollover())
            .is_err()
    );
    assert!(
        active
            .bitcoin_deposit(&buyer, &v, qpoint, &buy_key)
            .is_err()
    );
    assert!(active.presign_claim(&mut seller, &v, qpoint, rate).is_err());
    assert!(active.presign_claim(&mut buyer, &v, qpoint, 0).is_err());
    assert!(
        active
            .presign_claim(&mut buyer, &v, qpoint, u64::MAX)
            .is_err()
    );
    assert!(offline.presign_claim(&mut buyer, &v, qpoint, rate).is_err());
    let mut stranger = common::wallet(2);
    stranger
        .import_descriptor(&trade.descriptor(), "not a participant", None)
        .unwrap();
    stranger.sync(&node).unwrap();
    assert!(
        active
            .presign_claim(&mut stranger, &v, qpoint, rate)
            .is_err()
    );

    let proof = active.presign_claim(&mut buyer, &v, qpoint, rate).unwrap();
    active.verify_claim(qpoint, &proof).unwrap();
    let offline_plan = offline.claim_plan(qpoint, rate).unwrap();
    assert_eq!(offline_plan.network(), Some(Network::Mainnet));
    assert_eq!(
        active.claim_plan(qpoint, rate).unwrap().network(),
        Some(Network::Devnet)
    );
    assert!(offline.verify_claim(qpoint, &proof).is_err());
    assert!(
        offline
            .protected_bitcoin_deposit(&buyer, &v, qpoint, &buy_key, &proof)
            .is_err()
    );
    assert_eq!(
        active
            .protected_bitcoin_deposit(&buyer, &v, qpoint, &buy_key, &proof)
            .unwrap(),
        output
    );
    let other = Trade::for_pair(
        NetworkPair::DevnetRegtest,
        &Agreement {
            swap: Terms {
                buyer_qbq: hex::encode(stranger.new_contract_key().unwrap().key_id),
                ..terms.clone()
            },
            ..offer.clone()
        },
    )
    .unwrap();
    assert!(other.verify_claim(qpoint, &proof).is_err());
    assert!(
        active
            .verify_claim(
                OutPoint {
                    txid: [0x77; 32],
                    index: 0
                },
                &proof
            )
            .is_err()
    );
    let forged = reject_forged(&active, qpoint, &proof);
    assert!(
        active
            .protected_bitcoin_deposit(&buyer, &v, qpoint, &buy_key, &forged)
            .is_err()
    );
    // A different BTC quote still describes the same native output but
    // necessarily commits to a different Bitcoin script.
    let changed = Trade::new(&Agreement {
        swap: Terms {
            btc_sats: terms.btc_sats + 1,
            ..terms.clone()
        },
        ..offer.clone()
    })
    .unwrap();
    assert_ne!(
        changed
            .bitcoin_deposit(&buyer, &v, qpoint, &buy_key)
            .unwrap()
            .script_pubkey,
        output.script_pubkey
    );
    assert!(changed.verify_claim(qpoint, &proof).is_err());
    let duplicate = Snapshot {
        history: Some(vec![BPoint::new(Txid::from_byte_array([11; 32]), 0)]),
        ..v.clone()
    };
    assert!(
        trade
            .bitcoin_deposit(&buyer, &duplicate, qpoint, &buy_key)
            .is_err()
    );
    assert!(
        active
            .protected_bitcoin_deposit(&buyer, &duplicate, qpoint, &buy_key, &proof)
            .is_err()
    );
    // Shut down the buyer before funding in every history. Only public
    // information is available to the watcher when the seller signs.
    let persisted = serde_json::to_vec(&(&offer, &proof)).unwrap();
    drop((buyer, proof));
    let (saved, proof): (Agreement, BuyerClaim) = serde_json::from_slice(&persisted).unwrap();
    let watcher = Trade::for_pair(NetworkPair::DevnetRegtest, &saved).unwrap();
    watcher.verify_claim(qpoint, &proof).unwrap();
    let dest = Address::from_script(&output.script_pubkey, Bitcoin::Regtest).unwrap();
    assert_eq!(output.value, Amount::from_sat(terms.btc_sats));
    assert_ne!(
        dest.to_string(),
        qubiqoin_swap::preview(&terms).unwrap().btc_address
    );
    let core = cancel.map(|_| regtest::Regtest::start(v.now));
    let funding = if let Some(core) = &core {
        core.fund(&dest.to_string(), terms.btc_sats)
    } else {
        BTx {
            version: bitcoin::transaction::Version::TWO,
            lock_time: LockTime::ZERO,
            input: vec![TxIn {
                previous_output: BPoint::new(Txid::from_byte_array([8; 32]), 0),
                ..Default::default()
            }],
            output: vec![output.clone()],
        }
    };
    let bp = BPoint::new(
        funding.compute_txid(),
        funding.output.iter().position(|o| *o == output).unwrap() as u32,
    );
    let ids = Deposits {
        qbq_txid: hex::encode(qpoint.txid),
        qbq_index: 0,
        btc_txid: bp.txid.to_string(),
        btc_index: bp.vout,
    };
    let fee = FeeRate::from_sat_per_vb(2).unwrap();
    v.history = Some(vec![bp]);
    assert!(trade.claim_btc(&seller, &v, &ids, &sell_key, fee).is_err());
    for (sats, confirmations) in [(terms.btc_sats - 1, 6), (terms.btc_sats, 5)] {
        v.btc = Some((
            bp,
            Observation::Unspent {
                output: BOutput {
                    value: Amount::from_sat(sats),
                    ..output.clone()
                },
                confirmations,
            },
        ));
        assert!(trade.claim_btc(&seller, &v, &ids, &sell_key, fee).is_err());
    }
    v.btc = Some((
        bp,
        Observation::Unspent {
            output: output.clone(),
            confirmations: 6,
        },
    ));
    for bad in [
        Snapshot {
            now: times.reveal_before,
            b: times.reveal_before,
            q: times.reveal_before,
            ..v.clone()
        },
        Snapshot {
            history: Some(vec![bp, bp]),
            ..v.clone()
        },
        Snapshot {
            swap: None,
            ..v.clone()
        },
    ] {
        assert!(
            trade
                .claim_btc(&seller, &bad, &ids, &sell_key, fee)
                .is_err()
        );
    }
    assert!(trade.claim_btc(&seller, &v, &ids, &buy_key, fee).is_err());
    assert!(active.claim_btc(&seller, &v, &ids, &sell_key, fee).is_err());
    assert!(
        active
            .protected_claim_btc(&seller, &v, &ids, &sell_key, fee, &forged)
            .is_err()
    );
    assert!(
        offline
            .protected_claim_btc(&seller, &v, &ids, &sell_key, fee, &proof)
            .is_err()
    );
    let claim = active
        .protected_claim_btc(&seller, &v, &ids, &sell_key, fee, &proof)
        .unwrap();
    assert_eq!(
        claim,
        trade.claim_btc(&seller, &v, &ids, &sell_key, fee).unwrap()
    );
    assert!(watcher.complete_claim(&v, &ids, &proof).is_err());
    assert_eq!(trade.legs(&v, &ids).unwrap(), (Leg::Locked, Leg::Locked));
    assert!(
        changed
            .claim_btc(&seller, &v, &ids, &sell_key, fee)
            .is_err()
    );
    let mut after = Snapshot {
        b: times.btc_refund,
        ..v.clone()
    };
    assert!(trade.refund_btc(&after, &ids, &buy_key, fee).is_err());
    after.b += 1;
    // Refund works without QBQ observations.
    after.genesis = [0; 32];
    after.swap = None;
    let refund = trade.refund_btc(&after, &ids, &buy_key, fee).unwrap();
    let lookup = |p: &BPoint| (*p == bp).then(|| output.clone());
    claim.verify(lookup).unwrap();
    refund.verify(lookup).unwrap();
    assert_eq!(u64::from(claim.lock_time.to_consensus_u32()), times.opens);
    assert_eq!(
        u64::from(refund.lock_time.to_consensus_u32()),
        times.btc_refund
    );
    let mut broken = claim.clone();
    let mut witness = broken.input[0].witness.to_vec();
    witness[1][0] ^= 1;
    broken.input[0].witness = bitcoin::Witness::from_slice(&witness);
    assert!(broken.verify(lookup).is_err());
    let spent = match &core {
        Some(core) => core.exercise(&claim, &refund, cancel.unwrap()),
        None => claim,
    };
    v.btc = Some((
        bp,
        Observation::Spent {
            output: output.clone(),
            spend: spent.clone(),
            confirmations: 1,
        },
    ));
    assert!(watcher.complete_claim(&v, &ids, &proof).is_err());
    assert!(trade.refund_qbq(&mut seller, &v, qpoint, rate).is_err());
    v.btc = Some((
        bp,
        Observation::Spent {
            output,
            spend: spent,
            confirmations: 6,
        },
    ));
    let (native_spend, outcome) = if cancel == Some(true) {
        assert!(watcher.complete_claim(&v, &ids, &proof).is_err());
        node.advance_to(times.qbq_refund);
        seller.sync(&node).unwrap();
        v.q = node.chain.mtp();
        v.b = times.btc_refund + 600;
        let plan = trade.refund_qbq(&mut seller, &v, qpoint, rate).unwrap();
        let refund = node.signed(&mut seller, plan);
        (refund, Leg::Refunded)
    } else {
        assert!(watcher.complete_claim(&v, &ids, &forged).is_err());
        assert!(offline.complete_claim(&v, &ids, &proof).is_err());
        assert!(other.complete_claim(&v, &ids, &proof).is_err());
        for bad in [
            Snapshot {
                genesis: NetworkPair::MainnetBitcoin.qbq_genesis(),
                ..v.clone()
            },
            Snapshot {
                bitcoin: NetworkPair::MainnetBitcoin.btc_genesis(),
                ..v.clone()
            },
            Snapshot {
                btc: None,
                ..v.clone()
            },
            Snapshot {
                swap: None,
                ..v.clone()
            },
            Snapshot {
                height: 0,
                ..v.clone()
            },
        ] {
            assert!(watcher.complete_claim(&bad, &ids, &proof).is_err());
        }
        // A real preimage in a fake seller spend is insufficient.
        let mut fake = v.clone();
        if let Some((_, Observation::Spent { spend, .. })) = &mut fake.btc {
            spend.output[0].value = Amount::ONE_SAT;
        }
        assert!(watcher.complete_claim(&fake, &ids, &proof).is_err());
        let paid = watcher.complete_claim(&v, &ids, &proof).unwrap();
        assert_eq!(paid.txid(), active.claim_plan(qpoint, rate).unwrap().txid());
        let buyer_key = hex::decode(&terms.buyer_qbq).unwrap().try_into().unwrap();
        let payout = qubiqoin_core::policy::Policy::single(buyer_key)
            .unwrap()
            .commitment();
        assert_eq!(paid.outputs[0].commitment(), Some(&payout));
        assert!(matches!(&paid.outputs[1],TxOut::Data{payload} if payload.len()==32));
        assert_eq!(paid.outputs.len(), 2);
        if cancel == Some(false) {
            // Older V3 tickets lacking a signed packet retain manual
            // recovery after restoring the wallet and its descriptor.
            let mut restored = common::wallet(1);
            restored.mining_address().unwrap();
            assert_eq!(restored.new_contract_key().unwrap().key_id, buyer_key);
            restored
                .import_descriptor(&trade.descriptor(), "legacy recovery", Some(0))
                .unwrap();
            restored.sync(&node).unwrap();
            let plan = trade.claim_qbq(&mut restored, &v, &ids, rate).unwrap();
            node.signed(&mut restored, plan);
        }
        // The buyer need not wait another 49 days or for a refund window.
        assert!(node.chain.mtp() < times.btc_refund);
        let late = Snapshot {
            q: times.qbq_refund,
            ..v.clone()
        };
        assert_eq!(watcher.complete_claim(&late, &ids, &proof).unwrap(), paid);
        assert!(trade.refund_qbq(&mut seller, &late, qpoint, rate).is_err());
        // An unfilled trade can be recovered if the local BTC history is
        // complete. A malicious seller can also build this transaction
        // regardless of a confirmed BTC claim. It conflicts with the buyer.
        let no_btc = Snapshot {
            history: Some(vec![]),
            btc: None,
            ..late
        };
        let mut competing = trade
            .refund_qbq(&mut seller, &no_btc, qpoint, rate)
            .unwrap()
            .psqt;
        seller
            .sign_psqt(&mut competing, &SignOptions::default())
            .unwrap();
        let context = |t| TxContext::new(&node.chain.params, node.chain.height() + 1, t);
        assert!(
            competing
                .finalize(&context(times.qbq_refund - 1), &node.chain)
                .is_err()
        );
        let at_refund = context(times.qbq_refund);
        competing.finalize(&at_refund, &node.chain).unwrap();
        let refund = competing.extract().unwrap();
        assert_eq!(paid.inputs, refund.inputs);
        for tx in [&paid, &refund] {
            check_tx_full(&at_refund, &node.chain, &TxOverlay::new(), tx).unwrap();
        }
        (paid, Leg::Claimed)
    };
    node.mine_six(&native_spend);
    assert!(!node.chain.utxos.contains_key(&qpoint));
    if outcome == Leg::Claimed {
        let mut restored = common::wallet(1);
        restored.sync(&node).unwrap();
        assert!(restored.spendable_coins().iter().any(|o| o.outpoint
            == OutPoint {
                txid: native_spend.txid(),
                index: 0
            }
            && o.output == native_spend.outputs[0]));
    }
    v.swap = Some((
        qpoint,
        Observation::Spent {
            output: rolled.outputs[0].clone(),
            spend: native_spend,
            confirmations: 6,
        },
    ));
    assert_eq!(trade.legs(&v, &ids).unwrap(), (outcome, outcome));
    assert!(watcher.complete_claim(&v, &ids, &proof).is_err());
    v.btc = None;
    assert_eq!(trade.legs(&v, &ids).unwrap(), (outcome, Leg::Missing));
}

fn reject_forged(trade: &Trade, point: OutPoint, proof: &BuyerClaim) -> BuyerClaim {
    let encoded = serde_json::to_value(proof).unwrap();
    let mut missing = encoded.clone();
    missing.as_object_mut().unwrap().remove("psqt");
    assert!(serde_json::from_value::<BuyerClaim>(missing).is_err());
    let mut rewrapped = encoded.clone();
    rewrapped["fee_rate"] = (encoded["fee_rate"].as_u64().unwrap() + 1).into();
    assert!(
        trade
            .verify_claim(point, &serde_json::from_value(rewrapped).unwrap())
            .is_err()
    );
    let mut large = encoded.clone();
    large["psqt"] = "a".repeat(80_000).into();
    assert!(serde_json::from_value::<BuyerClaim>(large).is_err());
    let signed = Psqt::from_base64(encoded["psqt"].as_str().unwrap()).unwrap();
    assert!(signed.inputs[0].preimage.is_none() && signed.inputs[0].hints.is_empty());
    assert!(signed.outputs.iter().all(|o| o.hint.is_none()));
    let check = |edit: fn(&mut Psqt)| {
        let mut candidate = signed.clone();
        edit(&mut candidate);
        let mut json = encoded.clone();
        json["psqt"] = candidate.to_base64().into();
        let bad: BuyerClaim = serde_json::from_value(json).unwrap();
        assert!(trade.verify_claim(point, &bad).is_err());
        bad
    };
    check(|p| p.inputs[0].auths.clear());
    check(|p| p.inputs[0].auths[0].ml_sig = None);
    check(|p| p.inputs[0].auths[0].slh_sig = None);
    check(|p| p.inputs[0].auths[0].sighash_flag = 0x81);
    check(|p| p.inputs[0].spent_height = 7);
    check(|p| {
        p.tx.outputs[0] = TxOut::Pay {
            value: p.tx.outputs[0].value(),
            commitment: [0xa5; 32],
        }
    });
    check(|p| p.tx.outputs.truncate(1));
    check(|p| p.inputs[0].auths[0].slh_sig.as_mut().unwrap()[0] ^= 1)
}
