//! Regression tests for the fixes of the audit of 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`): what the auditor's own tests
//! in `audit_wallet_core.rs` do not cover.
//!
//! * QBQ-W-1: a transaction is recorded before it is handed to the network;
//!   an outcome that is not known keeps it, a refusal takes it back.
//! * QBQ-W-2: a restore finds addresses that were paid out of order.
//! * QBQ-W-7: a forged entry in the place of another signer does not stop a
//!   PSQT that has enough valid signatures, and the holder of the key can
//!   sign over a forged entry in its own place.
//!
//! The chain is the in-memory devnet of `tests/common`. TEST phrases only.

mod common;

use common::{COIN, NET, RATE, TestNode, base, synced, synced_with_gap, wallet, wallet_with_gap};
use qubiqoin_core::Hash32;
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::policy::Policy;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::{OutPoint, Transaction};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, ML_SIG_LEN, SLH_SIG_LEN};
use qubiqoin_wallet_core::chain::{
    ChainSource, ChainTip, FeeEstimate, NameInfo, SourceError, SourceResult,
};
use qubiqoin_wallet_core::descriptor::Descriptor;
use qubiqoin_wallet_core::keys::{KeyPath, Purpose};
use qubiqoin_wallet_core::psqt::{PartialAuth, SignerState};
use qubiqoin_wallet_core::state::PendingStatus;
use qubiqoin_wallet_core::wallet::{SignOptions, Submission, VerifiedTx, Wallet};
use qubiqoin_wallet_core::{Psqt, WalletError};
use std::cell::Cell;

/// What the way to the node does to a submission.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The node takes the transaction; the answer is lost.
    LostAnswer,
    /// The transaction never reaches the node.
    Down,
    /// The node refuses the transaction by a rule.
    Refused,
}

/// A node behind a connection that can fail.
struct Faulty<'a> {
    node: &'a TestNode,
    fault: Cell<Fault>,
}

impl ChainSource for Faulty<'_> {
    fn tip(&self) -> SourceResult<ChainTip> {
        self.node.tip()
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        self.node.header(height)
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        self.node.filter(height)
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        self.node.block(height)
    }
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        self.node.payouts(height)
    }
    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>> {
        self.node.utxo(outpoint)
    }
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        match self.fault.get() {
            Fault::None => self.node.submit_tx(tx),
            Fault::LostAnswer => {
                self.node.submit_tx(tx)?;
                Err(SourceError::Unavailable("TEST: the answer was lost".into()))
            }
            Fault::Down => Err(SourceError::Unavailable(
                "TEST: the node cannot be reached".into(),
            )),
            Fault::Refused => Err(SourceError::Rejected("fee_too_low: TEST refusal".into())),
        }
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        self.node.fee_estimate()
    }
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        self.node.name_record(name)
    }
}

fn signed_payment(w: &mut Wallet, node: &TestNode, to: Hash32, value: u64) -> VerifiedTx {
    let mut plan = w.plan_payment(&[(to, value)], RATE).unwrap();
    w.sign_psqt(&mut plan.psqt, &SignOptions::default())
        .unwrap();
    w.finalize_psqt(&mut plan.psqt, node, Some(plan.fee_ceiling))
        .unwrap()
}

fn status_of(w: &Wallet, txid: &Hash32) -> Option<PendingStatus> {
    w.pending()
        .iter()
        .find(|p| p.txid == *txid)
        .map(|p| p.status)
}

/// QBQ-W-1.
#[test]
fn a_transaction_is_recorded_before_it_is_broadcast_and_only_a_refusal_takes_it_back() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    let to = wallet(60).new_address(None).unwrap();
    let line = Faulty {
        node: &node,
        fault: Cell::new(Fault::LostAnswer),
    };
    let start = a.balance().available;
    let coins_at_start = a.spendable_coins().len();

    // ---- The node takes the transaction; the answer is lost ----
    let tx = signed_payment(&mut a, &node, to.commitment, COIN);
    let (fee, inputs) = (tx.fee(), tx.tx().inputs.clone());
    let sent = a.broadcast_tracked(tx, &line).unwrap();
    assert!(
        matches!(&sent.submission, Submission::Unknown(why) if why.contains("lost")),
        "{:?}",
        sent.submission
    );
    // The wallet has not forgotten it: it is pending and its coins are not
    // used for anything else.
    assert_eq!(status_of(&a, &sent.txid), Some(PendingStatus::Broadcast));
    assert!(
        a.spendable_coins()
            .iter()
            .all(|c| !inputs.contains(&c.outpoint))
    );
    assert_eq!(node.mempool().len(), 1, "the node has it");
    let b = a.balance();
    assert_eq!(b.available + b.unconfirmed, start - COIN - fee);
    // A second payment does not conflict with the first.
    let second = signed_payment(&mut a, &node, to.commitment, COIN / 2);
    assert!(second.tx().inputs.iter().all(|i| !inputs.contains(i)));
    drop(second);
    // Handing it over again is harmless, and it is confirmed once.
    assert_eq!(a.rebroadcast(&node), 1);
    assert_eq!(node.mempool().len(), 1);
    node.mine(base().miners[1]);
    a.sync(&node).unwrap();
    assert!(matches!(
        status_of(&a, &sent.txid),
        Some(PendingStatus::Confirmed { .. })
    ));
    assert_eq!(a.balance().unconfirmed, 0);

    // ---- The node cannot be reached at all ----
    line.fault.set(Fault::Down);
    let tx = signed_payment(&mut a, &node, to.commitment, COIN / 4);
    // `broadcast` reports the same outcome as success: the wallet has made
    // the payment and will hand it over again.
    let txid = a.broadcast(tx, &line).unwrap();
    assert_eq!(status_of(&a, &txid), Some(PendingStatus::Broadcast));
    assert!(node.mempool().is_empty(), "the node never saw it");
    assert_eq!(a.rebroadcast(&node), 1);
    assert_eq!(node.mempool().len(), 1);
    node.mine(base().miners[1]);
    a.sync(&node).unwrap();
    assert!(matches!(
        status_of(&a, &txid),
        Some(PendingStatus::Confirmed { .. })
    ));

    // ---- The node refuses the transaction ----
    line.fault.set(Fault::Refused);
    let stranger = wallet(61).new_address(None).unwrap();
    let before = (
        a.balance(),
        a.spendable_coins().len(),
        a.pending().len(),
        a.state().paid_addresses.clone(),
    );
    let tx = signed_payment(&mut a, &node, stranger.commitment, COIN / 4);
    let refused = tx.txid();
    let e = a.broadcast_tracked(tx, &line).unwrap_err();
    assert!(
        matches!(&e, WalletError::Source(m) if m.starts_with("rejected") && m.contains("fee_too_low")),
        "{e}"
    );
    // Nothing of it is left: not the transaction, not a reservation, not
    // the address in the list of addresses that were paid.
    assert_eq!(status_of(&a, &refused), None);
    assert_eq!(
        (
            a.balance(),
            a.spendable_coins().len(),
            a.pending().len(),
            a.state().paid_addresses.clone()
        ),
        before
    );
    assert!(!a.state().paid_addresses.contains(&stranger.encode()));

    // ---- A refused replacement leaves the transaction it would have replaced ----
    line.fault.set(Fault::None);
    let tx = signed_payment(&mut a, &node, to.commitment, COIN / 8);
    let first = a.broadcast(tx, &line).unwrap();
    line.fault.set(Fault::Refused);
    let mut bump = a.plan_fee_bump(&first, RATE * 3).unwrap();
    a.sign_psqt(&mut bump.psqt, &SignOptions::default())
        .unwrap();
    let replacement = a
        .finalize_psqt(&mut bump.psqt, &node, Some(bump.fee_ceiling))
        .unwrap();
    assert!(a.broadcast_tracked(replacement.clone(), &line).is_err());
    assert_eq!(status_of(&a, &first), Some(PendingStatus::Broadcast));
    assert_eq!(status_of(&a, &replacement.txid()), None);
    // The same replacement with a node that takes it.
    line.fault.set(Fault::None);
    let sent = a.broadcast_tracked(replacement, &line).unwrap();
    assert_eq!(sent.submission, Submission::Accepted);
    assert_eq!(
        status_of(&a, &first),
        Some(PendingStatus::Replaced { by: sent.txid })
    );

    // ---- Commit and take back, step by step ----
    let c = wallet(62).new_address(None).unwrap();
    node.mine(base().miners[1]);
    a.sync(&node).unwrap();
    let coins = a.spendable_coins().len();
    let tx = signed_payment(&mut a, &node, c.commitment, COIN / 8);
    let committed = a.commit(tx);
    assert_eq!(
        status_of(&a, &committed.txid),
        Some(PendingStatus::Broadcast)
    );
    assert!(a.spendable_coins().len() < coins);
    a.uncommit(&committed);
    assert_eq!(status_of(&a, &committed.txid), None);
    assert_eq!(a.spendable_coins().len(), coins);
    assert!(coins_at_start > 0);
}

/// QBQ-W-2. Addresses up to the tenth are handed out (by another program:
/// this wallet never hands out more than its gap limit in a row), and the
/// tenth is paid before the third.
#[test]
fn a_restore_finds_addresses_that_were_paid_out_of_order() {
    let node = base().node.fork();
    let mut payer = synced(1, &node);
    // The wallet that knows every address it ever handed out.
    let mut original = synced_with_gap(63, 8, &node);
    let tenth = original
        .key(KeyPath::new(0, Purpose::Receive, 9))
        .unwrap()
        .commitment;
    let third = original
        .key(KeyPath::new(0, Purpose::Receive, 2))
        .unwrap()
        .commitment;
    for (to, value) in [(tenth, 3 * COIN), (third, 2 * COIN)] {
        let plan = payer.plan_payment(&[(to, value)], RATE).unwrap();
        payer.execute(plan, &node, &SignOptions::default()).unwrap();
        node.mine(base().miners[2]);
        payer.sync(&node).unwrap();
    }
    original.sync(&node).unwrap();
    assert_eq!(original.balance().available, 5 * COIN);

    // The ordinary synchronisation of a new wallet (what the desktop wallet
    // and `qubiqoin-wallet-cli sync` call after a restore): its first pass
    // scans the block that pays the tenth address while it watches eight,
    // and the first scan repeats until a pass adds no key.
    let mut plain = wallet_with_gap(63, 8);
    plain.sync(&node).unwrap();
    assert_eq!(plain.balance(), original.balance());
    assert_eq!(plain.state().outputs, original.state().outputs);
    assert!(plain.state().scan.first_scan_done);
    // Once the first scan is done, a sync is one pass again.
    let keys = plain.state().keys.len();
    node.mine(base().miners[2]);
    let report = plain.sync(&node).unwrap();
    assert_eq!(report.scanned_from + 1, report.scanned_until);
    assert_eq!(plain.state().keys.len(), keys);

    // A wallet file written before its first scan was done (the scan was
    // interrupted) finishes it after it is opened again.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("TEST-restored.qbq");
    let mut fresh = wallet_with_gap(63, 8);
    fresh
        .save_as(
            &path,
            "TEST-password",
            qubiqoin_crypto::kdf::Argon2Params::TEST,
        )
        .unwrap();
    drop(fresh);
    let mut reopened = Wallet::open(&path, "TEST-password", None).unwrap();
    assert!(!reopened.state().scan.first_scan_done);
    reopened.sync(&node).unwrap();
    assert!(reopened.state().scan.first_scan_done);
    assert_eq!(reopened.balance(), plain.balance());

    // The restore scan repeats until a pass adds no key.
    let mut restored = wallet_with_gap(63, 8);
    let report = restored.sync_restore(&node).unwrap();
    assert_eq!(restored.balance(), original.balance());
    assert_eq!(restored.state().outputs, original.state().outputs);
    assert_eq!(report.scanned_until, node.height() + 1);
    // Sixteen keys beyond the last paid one are watched now, and a further
    // restore scan changes nothing.
    assert!(
        restored
            .state()
            .keys
            .iter()
            .filter(|k| k.path.purpose == Purpose::Receive)
            .count()
            >= 18
    );
    let keys = restored.state().keys.len();
    restored.sync_restore(&node).unwrap();
    assert_eq!(restored.state().keys.len(), keys);
    assert_eq!(restored.balance(), original.balance());
}

fn forged(key_index: u8, bundle: &[u8]) -> PartialAuth {
    let bundle: [u8; KEY_BUNDLE_LEN] = bundle.try_into().expect("bundle length");
    PartialAuth {
        key_index,
        sighash_flag: 0x01,
        key_bundle: Box::new(bundle),
        ml_sig: Some(Box::new([0x11; ML_SIG_LEN])),
        slh_sig: Some(Box::new([0x22; SLH_SIG_LEN])),
    }
}

/// QBQ-W-7, with three signers.
#[test]
fn a_forged_entry_of_one_signer_does_not_stop_the_others() {
    let node = base().node.fork();
    let mut funder = synced(2, &node);
    let mut holders: Vec<Wallet> = (64..67).map(|i| synced(i, &node)).collect();
    let keys: Vec<_> = holders
        .iter_mut()
        .map(|w| w.new_contract_key().unwrap())
        .collect();
    let mut ids: Vec<Hash32> = keys.iter().map(|k| k.key_id).collect();
    ids.sort();
    let descriptor = Descriptor::Multi { k: 2, keys: ids }.encode(NET);
    let mut commitment = [0u8; 32];
    for w in holders.iter_mut() {
        commitment = w
            .import_descriptor(&descriptor, "TEST 2-of-3", None)
            .unwrap();
        w.confirm_descriptor_backup(&commitment).unwrap();
    }
    let plan = funder
        .plan_payment(&[(commitment, 2 * COIN)], RATE)
        .unwrap();
    funder
        .execute(plan, &node, &SignOptions::default())
        .unwrap();
    node.mine(base().miners[1]);
    for w in holders.iter_mut() {
        w.sync(&node).unwrap();
    }
    let outpoint = holders[0].contract_outputs(&commitment)[0].outpoint;
    let to = wallet(67).new_address(None).unwrap().commitment;
    let plan = holders[0]
        .plan_contract_spend(&outpoint, 0, to, RATE)
        .unwrap();
    let unsigned = plan.psqt;
    let policy = Policy::decode(&unsigned.inputs[0].policy).unwrap();
    let branch = policy.branch(0).unwrap();
    // Where each holder's key stands in the policy.
    let index_of = |i: usize| {
        branch
            .keys
            .iter()
            .position(|k| *k == keys[i].key_id)
            .map(|p| p as u8)
            .unwrap()
    };

    // The third holder's place is filled with a pair somebody made up; the
    // first two sign. Two valid authorizations are enough.
    let mut psqt = unsigned.clone();
    psqt.inputs[0]
        .auths
        .push(forged(index_of(2), &keys[2].bundle));
    psqt.inputs[0].auths.sort_by_key(|a| a.key_index);
    let mut psqt = Psqt::from_bytes(&psqt.to_bytes()).unwrap();
    for w in &holders[..2] {
        let report = w.sign_psqt(&mut psqt, &SignOptions::default()).unwrap();
        assert_eq!(report.signed, 1);
        assert!(report.invalid_replaced.is_empty());
    }
    let states = psqt.signer_states(0).unwrap();
    assert_eq!(
        states
            .iter()
            .filter(|(_, s)| *s == SignerState::Complete)
            .count(),
        2
    );
    assert!(states.contains(&(index_of(2), SignerState::Invalid)));
    assert!(psqt.inspect().unwrap().complete);
    // The forged entry is left out; the transaction passes the consensus
    // check and is taken by the node.
    let tx = holders[0].finalize_psqt(&mut psqt, &node, None).unwrap();
    assert_eq!(tx.tx().witnesses[0].auths.len(), 2);
    holders[0].broadcast(tx, &node).unwrap();

    // The forged entry in the place of a holder who is needed: that holder
    // signs over it, and the report says so.
    let mut psqt = unsigned.clone();
    psqt.inputs[0]
        .auths
        .push(forged(index_of(1), &keys[1].bundle));
    let mut psqt = Psqt::from_bytes(&psqt.to_bytes()).unwrap();
    holders[0]
        .sign_psqt(&mut psqt, &SignOptions::default())
        .unwrap();
    assert!(!psqt.inspect().unwrap().complete, "one valid signature");
    let review = holders[1].review_psqt(&psqt).unwrap();
    assert_eq!(
        review.signable_inputs,
        vec![0],
        "the wallet still has to sign"
    );
    let report = holders[1]
        .sign_psqt(&mut psqt, &SignOptions::default())
        .unwrap();
    assert_eq!(report.signed, 1);
    assert_eq!(report.invalid_replaced, vec![(0, index_of(1))]);
    assert!(psqt.inspect().unwrap().complete);
    // With one valid signature and one forged entry nothing is finalized,
    // and the error names the key.
    let mut short = unsigned.clone();
    short.inputs[0]
        .auths
        .push(forged(index_of(2), &keys[2].bundle));
    let mut short = Psqt::from_bytes(&short.to_bytes()).unwrap();
    holders[0]
        .sign_psqt(&mut short, &SignOptions::default())
        .unwrap();
    // The first holder signed; the second place it could fill is not its
    // own, so the PSQT stays one short.
    let e = holders[0]
        .finalize_psqt(&mut short, &node, None)
        .unwrap_err();
    assert!(
        matches!(&e, WalletError::Psqt(m) if m.contains("do not verify")),
        "{e}"
    );
}
