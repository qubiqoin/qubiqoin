//! Timing experiment only. Test wallets, public fixture keys and no live
//! protocol or wallet entry point. See docs/swap-v2.md for failure cases.
#[path = "../../qubiqoin-wallet-core/tests/common/mod.rs"]
mod common;
mod regtest;

use bitcoin::absolute::LockTime;
use bitcoin::hashes::Hash;
use bitcoin::opcodes::all::{
    OP_CHECKSIG, OP_CLTV, OP_DROP, OP_ELSE, OP_ENDIF, OP_EQUALVERIFY, OP_IF, OP_SHA256, OP_SIZE,
};
use bitcoin::script::Builder;
use bitcoin::secp256k1::{Message, Secp256k1, SecretKey};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::{
    Address, Amount, CompressedPublicKey, Network, OutPoint, ScriptBuf, Sequence, Transaction,
    TxIn, TxOut, Txid, Witness,
};
use qubiqoin_core::consensus::{TxContext, TxOverlay, check_tx_full};
use qubiqoin_core::policy::{Branch, Policy};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_swap::{DAY, HOLD};
use qubiqoin_wallet_core::{SignOptions, descriptor::Descriptor};

const LISTING: u64 = 1_796_500_000;
const HOUR: u64 = 3_600;
const MAX_TIP_OFFSET: u64 = 2 * HOUR;
const SATS: u64 = 100_000;
const TEST_PREIMAGE: [u8; 32] = [0x42; 32];

#[derive(Clone, Copy)]
enum Path {
    SellerClaim,
    BuyerRefund,
}
use Path::{BuyerRefund, SellerClaim};

impl Path {
    fn key(self) -> SecretKey {
        let byte = match self {
            SellerClaim => 1,
            BuyerRefund => 2,
        };
        SecretKey::from_slice(&[byte; 32]).unwrap()
    }

    fn public(self) -> CompressedPublicKey {
        CompressedPublicKey(self.key().public_key(&Secp256k1::signing_only()))
    }

    fn fixture_payout(self) -> Address {
        Address::p2wpkh(&self.public(), Network::Regtest)
    }
}

struct Schedule {
    qbq_claim: u64,
    btc_claim: u64,
    btc_refund: u64,
    qbq_refund: u64,
}

impl Schedule {
    fn new(listing: u64) -> Option<Self> {
        let qbq_claim = listing.checked_add(HOLD)?;
        let btc_claim = qbq_claim.checked_add(2 * MAX_TIP_OFFSET)?;
        let btc_refund = btc_claim.checked_add(DAY)?;
        let qbq_refund = btc_refund.checked_add(2 * DAY)?;
        if listing < 500_000_000 || qbq_refund > u64::from(u32::MAX) {
            return None;
        }
        Some(Self {
            qbq_claim,
            btc_claim,
            btc_refund,
            qbq_refund,
        })
    }

    // Illustrative local guard only. This cannot enforce a latest claim on
    // Bitcoin or prove either chain's UTXO state, depth or future liveness.
    fn reveal_window(&self, now: u64, q_mtp: u64, b_mtp: u64) -> bool {
        now.abs_diff(q_mtp) <= MAX_TIP_OFFSET
            && now.abs_diff(b_mtp) <= MAX_TIP_OFFSET
            && q_mtp >= self.qbq_claim
            && b_mtp > self.btc_claim
            && now.max(q_mtp).max(b_mtp) < self.btc_refund - 12 * HOUR
    }

    fn script(&self) -> ScriptBuf {
        Builder::new()
            .push_opcode(OP_IF)
            .push_lock_time(timestamp(self.btc_claim))
            .push_opcode(OP_CLTV)
            .push_opcode(OP_DROP)
            .push_opcode(OP_SIZE)
            .push_int(32)
            .push_opcode(OP_EQUALVERIFY)
            .push_opcode(OP_SHA256)
            .push_slice(sha256(&TEST_PREIMAGE))
            .push_opcode(OP_EQUALVERIFY)
            .push_slice(SellerClaim.public().to_bytes())
            .push_opcode(OP_ELSE)
            .push_lock_time(timestamp(self.btc_refund))
            .push_opcode(OP_CLTV)
            .push_opcode(OP_DROP)
            .push_slice(BuyerRefund.public().to_bytes())
            .push_opcode(OP_ENDIF)
            .push_opcode(OP_CHECKSIG)
            .into_script()
    }

    // Sign each adversarial transaction afresh, so a rejection cannot be
    // attributed to a stale signature after changing nLockTime or nSequence.
    fn spend(
        &self,
        point: OutPoint,
        path: Path,
        time: u64,
        sequence: Sequence,
        payout: Address,
    ) -> Transaction {
        assert!(payout.as_unchecked().is_valid_for_network(Network::Regtest));
        let script = self.script();
        let mut tx = Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: timestamp(time),
            input: vec![TxIn {
                previous_output: point,
                sequence,
                ..Default::default()
            }],
            output: vec![TxOut {
                value: Amount::from_sat(SATS - 1_000),
                script_pubkey: payout.script_pubkey(),
            }],
        };
        let sighash_type = EcdsaSighashType::All;
        let digest = SighashCache::new(&tx)
            .p2wsh_signature_hash(0, &script, Amount::from_sat(SATS), sighash_type)
            .unwrap();
        let signature = Secp256k1::signing_only()
            .sign_ecdsa(&Message::from_digest(digest.to_byte_array()), &path.key());
        let mut witness = Witness::new();
        witness.push(
            bitcoin::ecdsa::Signature {
                signature,
                sighash_type,
            }
            .to_vec(),
        );
        if matches!(path, SellerClaim) {
            witness.push(TEST_PREIMAGE);
            witness.push([1]);
        } else {
            witness.push([]);
        }
        witness.push(script.as_bytes());
        tx.input[0].witness = witness;
        tx
    }
}

fn timestamp(t: u64) -> LockTime {
    LockTime::from_time(t.try_into().unwrap()).unwrap()
}

fn fixture_point() -> OutPoint {
    OutPoint::new(Txid::from_byte_array([7; 32]), 0)
}

#[test]
fn independent_median_times_require_a_skew_bound() {
    assert!(Schedule::new(u64::MAX).is_none());
    assert!(Schedule::new(u64::from(u32::MAX) - HOLD).is_none());
    assert!(Schedule::new(499_999_999).is_none());
    let s = Schedule::new(LISTING).unwrap();
    assert_eq!(s.qbq_claim, LISTING + 49 * DAY);
    let b = s.btc_claim + 1;
    let now = b - MAX_TIP_OFFSET;
    let q = now - MAX_TIP_OFFSET;
    assert_eq!(q, s.qbq_claim + 1);
    assert!(s.reveal_window(now, q, b));
    assert!(!s.reveal_window(now, q, b - 1));
    assert!(!s.reveal_window(now, s.qbq_claim - 1, b));
    assert!(!s.reveal_window(now, q, b + 1));
    let cutoff = s.btc_refund - 12 * HOUR;
    assert!(s.reveal_window(cutoff - 1, cutoff - 1, cutoff - 1));
    assert!(!s.reveal_window(cutoff - 1, cutoff, cutoff - 1));
    assert_eq!(
        s.qbq_refund - (s.btc_refund + 2 * MAX_TIP_OFFSET),
        44 * HOUR
    );
}

#[test]
fn both_bitcoin_paths_require_their_own_lock() {
    let s = Schedule::new(LISTING).unwrap();
    let point = fixture_point();
    let prev = |o: &OutPoint| {
        (*o == point).then(|| TxOut {
            value: Amount::from_sat(SATS),
            script_pubkey: s.script().to_p2wsh(),
        })
    };
    let seq = Sequence::ENABLE_RBF_NO_LOCKTIME;
    for (path, at) in [(SellerClaim, s.btc_claim), (BuyerRefund, s.btc_refund)] {
        let spend = |t| s.spend(point, path, t, seq, path.fixture_payout());
        assert!(spend(at - 1).verify(prev).is_err());
        assert!(
            s.spend(point, path, at, Sequence::MAX, path.fixture_payout())
                .verify(prev)
                .is_err()
        );
        spend(at).verify(prev).unwrap();
        // CLTV only enforces a lower bound. A late seller and the buyer
        // can make conflicting valid spends after the BTC refund opens.
        spend(s.btc_refund + 1).verify(prev).unwrap();
    }
    let payout = SellerClaim.fixture_payout();
    let mut claim = s.spend(point, SellerClaim, s.btc_claim, seq, payout.clone());
    let wrong_signer = s.spend(point, BuyerRefund, s.btc_claim, seq, payout);
    let mut stack = claim.input[0].witness.to_vec();
    let mut wrong_key = claim.clone();
    stack[0] = wrong_signer.input[0].witness.nth(0).unwrap().to_vec();
    wrong_key.input[0].witness = Witness::from_slice(&stack);
    assert!(wrong_key.verify(prev).is_err());
    let mut stack = claim.input[0].witness.to_vec();
    stack[1][0] ^= 1;
    claim.input[0].witness = Witness::from_slice(&stack);
    assert!(claim.verify(prev).is_err());
}

#[test]
fn qbq_holds_for_49_days_then_settles_or_races_a_late_refund() {
    let node = common::base().node.fork();
    let mut seller = common::synced(0, &node);
    let mut buyer = common::synced(1, &node);
    assert_eq!(seller.network(), qubiqoin_core::Network::Devnet);
    let s = Schedule::new(seller.median_time_past() + HOUR).unwrap();
    let seller_key = seller.new_contract_key().unwrap().key_id;
    let buyer_key = buyer.new_contract_key().unwrap().key_id;
    let lock = sha256(&TEST_PREIMAGE);
    let claim_path = Branch::threshold(1, &[buyer_key])
        .with_hashlock(lock)
        .with_after_time(s.qbq_claim);
    let refund_path = Branch::threshold(1, &[seller_key]).with_after_time(s.qbq_refund);
    let policy = Policy::new(vec![claim_path.clone(), refund_path.clone()]).unwrap();
    let id = policy.commitment();
    let descriptor = Descriptor::from_policy(&policy).encode(common::NET);
    for wallet in [&mut seller, &mut buyer] {
        assert_eq!(
            wallet
                .import_descriptor(&descriptor, "TEST v2", None)
                .unwrap(),
            id
        );
        wallet.confirm_descriptor_backup(&id).unwrap();
    }
    let deposit = seller
        .fund_contract(&id, common::COIN, common::RATE)
        .unwrap();
    common::run(&mut seller, deposit, &node);
    common::confirm(&node, &mut [&mut seller, &mut buyer]);
    common::advance(&node, 5, &mut [&mut seller, &mut buyer]);
    let point = buyer.contract_outputs(&id)[0].outpoint;
    assert_eq!(seller.contract_outputs(&id)[0].outpoint, point);
    // Even an unbroadcast Bitcoin transaction exposes its witness to
    // anyone handed the signed bytes. QBQ has no Bitcoin confirmation rule.
    assert!(!buyer.knows_preimage(&lock));
    let signed = s.spend(
        fixture_point(),
        SellerClaim,
        s.btc_claim,
        Sequence::ENABLE_RBF_NO_LOCKTIME,
        SellerClaim.fixture_payout(),
    );
    let secret = signed.input[0].witness.nth(1).unwrap().try_into().unwrap();
    assert_eq!(buyer.add_preimage(secret), lock);
    let chain = node.chain();
    let ctx = |time| TxContext::new(&chain.params, chain.height() + 1, time);
    let prepare = |w: &mut qubiqoin_wallet_core::Wallet, branch: &Branch, key, at| {
        let target = Policy::single(key).unwrap().commitment();
        let mut psqt = w
            .plan_contract_spend(
                &point,
                policy.branch_index(branch).unwrap(),
                target,
                common::RATE,
            )
            .unwrap()
            .psqt;
        w.sign_psqt(&mut psqt, &SignOptions::default()).unwrap();
        psqt.finalize(&ctx(at), &chain).unwrap();
        let tx = psqt.extract().unwrap();
        assert_eq!(tx.inputs, [point]);
        assert_eq!(tx.outputs[0].commitment(), Some(&target));
        tx
    };
    let claim = prepare(&mut buyer, &claim_path, buyer_key, s.qbq_claim);
    let refund = prepare(&mut seller, &refund_path, seller_key, s.qbq_refund);
    let unspent = TxOverlay::new();
    let check = |tx, at| check_tx_full(&ctx(at), &chain, &unspent, tx);
    assert!(check(&claim, s.qbq_claim - 1).is_err());
    assert!(check(&refund, s.qbq_refund - 1).is_err());
    let mut wrong_secret = claim.clone();
    wrong_secret.witnesses[0].preimage = Some([0; 32]);
    assert!(check(&wrong_secret, s.qbq_claim).is_err());
    let mut paid = TxOverlay::new();
    paid.apply(&check(&claim, s.qbq_claim).unwrap()).unwrap();
    assert!(check_tx_full(&ctx(s.qbq_refund), &chain, &paid, &refund).is_err());
    // If the claim never landed, or was disconnected, the same chain
    // state instead accepts either alternative once the refund matures.
    check(&claim, s.qbq_refund).unwrap();
    let mut returned = TxOverlay::new();
    returned
        .apply(&check(&refund, s.qbq_refund).unwrap())
        .unwrap();
    assert!(check_tx_full(&ctx(s.qbq_refund), &chain, &returned, &claim).is_err());
}

#[test]
#[ignore = "requires local bitcoind and bitcoin-cli in QBQ_REGTEST_BIN"]
fn bitcoin_core_checks_finality_and_mines_both_alternatives() {
    let s = Schedule::new(LISTING).unwrap();
    let destination = Address::p2wsh(&s.script(), Network::Regtest).to_string();
    // Fresh temporary regtest datadirs and isolated RPC ports per history.
    for (start, refund) in [
        (LISTING, false),
        (s.btc_claim + 60, false),
        (s.btc_claim + 60, true),
        (s.qbq_refund + 60, false),
    ] {
        let core = regtest::Regtest::start(start);
        let funding = core.fund(&destination, SATS);
        let index = funding
            .output
            .iter()
            .position(|out| {
                out.script_pubkey == s.script().to_p2wsh() && out.value == Amount::from_sat(SATS)
            })
            .unwrap();
        let point = OutPoint::new(funding.compute_txid(), index.try_into().unwrap());
        let seq = Sequence::ENABLE_RBF_NO_LOCKTIME;
        let claim = s.spend(point, SellerClaim, s.btc_claim, seq, core.payout());
        let back = s.spend(point, BuyerRefund, s.btc_refund, seq, core.payout());
        if start == LISTING {
            // libbitcoinconsensus verifies a witness, but only a chain
            // context checks nLockTime against the previous median time.
            for tx in [claim, back] {
                let response = core.acceptance(&tx);
                assert_eq!(response["allowed"], false);
                assert_eq!(response["reject-reason"], "non-final");
            }
        } else if start > s.qbq_refund {
            // An unattended Bitcoin deposit is still vulnerable even
            // after the seller can recover QBQ on the other chain.
            for tx in [claim, back] {
                assert_eq!(core.acceptance(&tx)["allowed"], true);
            }
        } else {
            let mined = core.exercise(&claim, &back, refund);
            assert_eq!(mined, if refund { back } else { claim });
        }
    }
}
