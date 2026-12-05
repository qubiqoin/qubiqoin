//! Q-ID names: pre-commit, register, update, renew, transfer, and the
//! atomic sale in both directions.

use crate::common::*;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::{NameOp, TxOut};
use qubiqoin_wallet_core::chain::ChainSource;
use qubiqoin_wallet_core::guard::Warning;
use qubiqoin_wallet_core::psqt::SignerState;
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::state::HistoryKind;
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet};
use qubiqoin_wallet_core::{Psqt, WalletError};

const NAME: &str = "alice-test";
/// Devnet: registration period and grace period in blocks.
const PERIOD: u64 = 60;

fn name_err(r: Result<impl std::fmt::Debug, WalletError>, what: &str) {
    match r {
        Err(WalletError::Name(m)) => assert!(m.contains(what), "{m}"),
        other => panic!("expected a name error with {what:?}: {other:?}"),
    }
}

fn refused(r: Result<impl std::fmt::Debug, WalletError>, what: &str) {
    match r {
        Err(WalletError::Refused(m)) => assert!(m.contains(what), "{m}"),
        other => panic!("expected a refusal with {what:?}: {other:?}"),
    }
}

/// The value of the unspent non-reward outputs paying `commitment`.
fn received(w: &Wallet, commitment: &[u8; 32]) -> u64 {
    w.unspent_outputs()
        .iter()
        .filter(|o| !o.reward && o.output.commitment() == Some(commitment))
        .map(|o| o.output.value())
        .sum()
}

#[test]
fn names_are_registered_changed_sold_and_bought() {
    let node = base().node.fork();
    let mut a = synced(0, &node);
    let mut b = synced(1, &node);
    let name_value = a.settings().name_value;

    // ---- Pre-commitment ----
    name_err(a.plan_name_commit("Alice", RATE), "not a valid name");
    name_err(a.plan_name_commit("a--b", RATE), "not a valid name");
    name_err(
        a.plan_name_register(NAME, None, RATE, &node),
        "no confirmed pre-commitment",
    );
    // The pre-commitment binds what the name will resolve to.
    let target_1 = a.new_address(None).unwrap().commitment;
    let plan = a.plan_name_commit_for(NAME, Some(target_1), RATE).unwrap();
    assert!(matches!(plan.psqt.tx.outputs[0], TxOut::NameCommit { .. }));
    assert_eq!(plan.name_fee, 0, "a pre-commitment pays no name fee");
    // The salt and the record are in the wallet before anything is signed;
    // the salt is not in the readable state.
    assert_eq!(a.state().name_commits.len(), 1);
    assert_eq!(a.state().name_commits[0].name, NAME);
    assert_eq!(a.open_commits().len(), 1);
    assert_eq!(a.open_commits()[0].confirmed_height, None);
    let commit = run(&mut a, plan, &node);
    name_err(
        a.plan_name_register(NAME, None, RATE, &node),
        "no confirmed pre-commitment",
    );
    confirm(&node, &mut [&mut a, &mut b]);
    let committed_at = node.height();
    let open = a.open_commits();
    assert_eq!(open[0].confirmed_height, Some(committed_at));
    assert_eq!(open[0].register_from, Some(committed_at + 2));
    assert_eq!(open[0].register_until, Some(committed_at + 4_320));
    assert!(a.balance().names >= COIN, "held for the registration");
    // The pre-commitment is not spent as a coin by an ordinary payment.
    let pay = a.plan_payment(&[([0x31; 32], COIN)], RATE).unwrap();
    assert!(!pay.psqt.tx.inputs.contains(&open[0].outpoint));
    assert_eq!(open[0].outpoint.txid, commit.txid());

    // ---- Registration: only once the pre-commitment has matured ----
    name_err(
        a.plan_name_register(NAME, None, RATE, &node),
        "matures in 1 more",
    );
    advance(&node, 1, &mut [&mut a, &mut b]);
    // Another target than the one the pre-commitment was made for is
    // refused by the wallet (consensus would refuse the transaction).
    name_err(
        a.plan_name_register(NAME, Some([0x32; 32]), RATE, &node),
        "another target address",
    );
    let plan = a
        .plan_name_register(NAME, Some(target_1), RATE, &node)
        .unwrap();
    // Not naming the target gives the same registration.
    assert_eq!(
        a.plan_name_register(NAME, None, RATE, &node)
            .unwrap()
            .psqt
            .tx
            .outputs[0],
        plan.psqt.tx.outputs[0]
    );
    assert_eq!(plan.name_fee, COIN, "ten letters cost 1 QBQ");
    assert_eq!(plan.psqt.inspect().unwrap().name_fee, COIN);
    assert_eq!(
        plan.psqt.tx.inputs,
        vec![a.open_commits()[0].outpoint],
        "the pre-commitment pays for the registration"
    );
    let register = run(&mut a, plan, &node);
    assert!(register.fee() >= COIN);
    confirm(&node, &mut [&mut a, &mut b]);
    let registered_at = node.height();
    assert_eq!(registered_at, committed_at + 2);
    assert!(a.open_commits().is_empty());
    let names = a.names();
    assert_eq!(names.len(), 1);
    let n = &names[0];
    assert_eq!(n.name, NAME);
    assert_eq!(n.state, NameState::Active);
    assert_eq!(n.target, target_1);
    assert_eq!(n.value, name_value);
    assert_eq!(n.registered, Some(registered_at));
    assert_eq!(n.expiry, Some(registered_at + PERIOD));
    assert!(n.verified);
    assert_eq!(a.balance().names, name_value);
    // The chain agrees.
    let info = node.name_record(NAME.as_bytes()).unwrap().unwrap();
    assert_eq!(info.record.outpoint, n.outpoint);
    assert_eq!(info.record.expiry, registered_at + PERIOD);
    // The record is not spent as a coin by an ordinary payment.
    let pay = a.plan_payment(&[([0x31; 32], COIN)], RATE).unwrap();
    assert!(!pay.psqt.tx.inputs.contains(&n.outpoint));
    // The guard resolves the name and returns the full address.
    let check = b
        .check_payment(&format!("{NAME}.q"), COIN, 40_000, &node)
        .unwrap();
    assert_eq!(check.address, Address::new(NET, target_1).encode());
    assert_eq!(check.commitment, target_1);
    assert_eq!(check.name.as_deref(), Some(NAME));
    assert!(check.warnings.contains(&Warning::NeverSeenBefore));
    assert!(!check.warnings.iter().any(|w| matches!(
        w,
        Warning::NameNotActive
            | Warning::NameInGrace { .. }
            | Warning::NameOwnerChangedRecently { .. }
    )));
    name_err(
        b.check_payment("no-such-name.q", COIN, 1, &node),
        "no live record",
    );

    // ---- Update: a new target, the same expiry ----
    name_err(
        a.plan_name_update("other-name", target_1, RATE),
        "does not own",
    );
    let target_2 = a.new_address(None).unwrap().commitment;
    let plan = a.plan_name_update(NAME, target_2, RATE).unwrap();
    assert_eq!(plan.name_fee, 0);
    assert_eq!(plan.psqt.tx.inputs[0], n.outpoint);
    assert!(matches!(
        &plan.psqt.tx.outputs[0],
        TxOut::Name { op: NameOp::Update, value, .. } if *value == name_value
    ));
    run(&mut a, plan, &node);
    confirm(&node, &mut [&mut a, &mut b]);
    let n = a.names().remove(0);
    assert_eq!(n.target, target_2);
    assert_eq!(n.expiry, Some(registered_at + PERIOD));
    assert_eq!(n.registered, Some(registered_at));
    assert!(n.verified);
    // The guard notices the fresh change of target.
    let check = b
        .check_payment(&format!("{NAME}.q"), COIN, 40_000, &node)
        .unwrap();
    assert_eq!(check.commitment, target_2);
    assert!(
        check
            .warnings
            .contains(&Warning::NameTargetChangedRecently {
                height: node.height()
            })
    );

    // ---- Renew: one period further, for the name fee ----
    let plan = a.plan_name_renew(NAME, RATE).unwrap();
    assert_eq!(plan.name_fee, COIN);
    let renew = run(&mut a, plan, &node);
    assert!(renew.fee() >= COIN);
    confirm(&node, &mut [&mut a, &mut b]);
    let n = a.names().remove(0);
    assert_eq!(n.expiry, Some(registered_at + 2 * PERIOD));
    assert_eq!(n.target, target_2);
    assert!(n.verified);
    assert_eq!(
        node.name_record(NAME.as_bytes())
            .unwrap()
            .unwrap()
            .record
            .expiry,
        registered_at + 2 * PERIOD
    );
    // A second renewal would go beyond what the rules allow.
    name_err(a.plan_name_renew(NAME, RATE), "as far ahead");

    // ---- Transfer to B ----
    let b_owner = b.new_address(None).unwrap().commitment;
    let plan = a.plan_name_transfer(NAME, b_owner, None, RATE).unwrap();
    run(&mut a, plan, &node);
    confirm(&node, &mut [&mut a, &mut b]);
    let transferred_at = node.height();
    assert!(a.names().is_empty());
    assert_eq!(a.balance().names, 0);
    let n = b.names().remove(0);
    assert_eq!(n.name, NAME);
    assert_eq!((n.owner, n.target), (b_owner, b_owner));
    assert_eq!(n.state, NameState::Active);
    // B did not see the registration in its own outputs: the heights come
    // from the chain source and are marked as such.
    assert_eq!(n.expiry, Some(registered_at + 2 * PERIOD));
    assert_eq!(n.registered, Some(registered_at));
    assert!(!n.verified);
    assert_eq!(b.balance().names, name_value);
    assert!(
        a.state()
            .history
            .iter()
            .any(|e| e.kind == HistoryKind::Name)
    );
    // The guard notices the fresh change of owner.
    let check = a
        .check_payment(&format!("{NAME}.q"), COIN, 40_000, &node)
        .unwrap();
    assert!(check.warnings.contains(&Warning::NameOwnerChangedRecently {
        height: transferred_at
    }));
    // Without name history the guard says that it could not check.
    node.serve_name_history(false);
    let check = a
        .check_payment(&format!("{NAME}.q"), COIN, 40_000, &node)
        .unwrap();
    assert!(check.warnings.contains(&Warning::NameHistoryUnknown));
    node.serve_name_history(true);

    // ---- Atomic sale: B offers, A buys ----
    let price = 3 * COIN;
    refused(
        a.accept_name_sale(
            &b.plan_payment(&[([0x31; 32], COIN)], RATE).unwrap().psqt,
            price,
            None,
            RATE,
            &node,
        ),
        "exactly one input",
    );
    let offer = b
        .offer_name_sale(NAME, price, &SignOptions::default())
        .unwrap();
    // One input, one output, the seller's signature under SINGLE|ANYONECANPAY.
    assert_eq!((offer.tx.inputs.len(), offer.tx.outputs.len()), (1, 1));
    assert_eq!(offer.tx.inputs[0], n.outpoint);
    assert_eq!(offer.tx.outputs[0].value(), price);
    assert_eq!(offer.inputs[0].auths[0].sighash_flag, 0x83);
    assert_eq!(
        offer.signer_states(0).unwrap(),
        vec![(0, SignerState::Complete)]
    );
    let seller_address = *offer.tx.outputs[0].commitment().unwrap();
    assert!(b.is_own_key_address(&seller_address));
    // The offer alone is no transaction: its output exceeds its input.
    let shown = offer.inspect().unwrap();
    assert_eq!(shown.fee, None);
    assert!(b.finalize_psqt(&mut offer.clone(), &node, None).is_err());
    // The seller's wallet keeps the offer; its balance is unchanged.
    assert_eq!(b.stored_psqt(&offer.txid()).unwrap(), offer);
    assert_eq!(b.balance().names, name_value);
    let text = offer.to_base64();

    // The buyer's side. Tampered offers first: none of them gets a
    // signature of the buyer.
    let received_offer = Psqt::from_base64(&text).unwrap();
    assert_eq!(received_offer, offer);
    let pending_before = a.pending().len();
    // (1) The price lowered.
    let mut cheaper = received_offer.clone();
    cheaper.tx.outputs[0] = TxOut::Pay {
        value: price - COIN,
        commitment: seller_address,
    };
    refused(
        a.accept_name_sale(&cheaper, price, None, RATE, &node),
        "seller's signature does not verify",
    );
    // (2) The payment redirected.
    let mut redirected = received_offer.clone();
    redirected.tx.outputs[0] = TxOut::Pay {
        value: price,
        commitment: [0x66; 32],
    };
    refused(
        a.accept_name_sale(&redirected, price, None, RATE, &node),
        "seller's signature does not verify",
    );
    // (3) The spent output shown with another value.
    let mut inflated = received_offer.clone();
    if let TxOut::Name { value, .. } = &mut inflated.inputs[0].spent {
        *value += 1;
    }
    refused(
        a.accept_name_sale(&inflated, price, None, RATE, &node),
        "another output than the chain holds",
    );
    // (4) The signature made under ALL instead: claimed by the flag byte.
    let mut reflagged = received_offer.clone();
    reflagged.inputs[0].auths[0].sighash_flag = 0x01;
    refused(
        a.accept_name_sale(&reflagged, price, None, RATE, &node),
        "seller's signature does not verify",
    );
    // (5) More than the buyer agreed to pay.
    refused(
        a.accept_name_sale(&received_offer, price - 1, None, RATE, &node),
        "more than",
    );
    assert_eq!(a.pending().len(), pending_before);
    assert!(node.mempool().is_empty());

    // The honest offer.
    let a_before = a.balance();
    let b_before = b.balance();
    let plan = a
        .accept_name_sale(&received_offer, price, None, RATE, &node)
        .unwrap();
    assert_eq!(plan.psqt.tx.inputs[0], n.outpoint);
    assert_eq!(plan.psqt.tx.outputs[0], offer.tx.outputs[0]);
    assert!(matches!(
        &plan.psqt.tx.outputs[1],
        TxOut::Name { op: NameOp::Update, name, .. } if name.as_slice() == NAME.as_bytes()
    ));
    assert_eq!(
        plan.psqt.inputs[0].auths, offer.inputs[0].auths,
        "carried over"
    );
    assert_eq!(plan.name_fee, 0);
    let buy = run(&mut a, plan, &node);
    assert_eq!(buy.tx().witnesses[0].auths[0].sighash_flag, 0x83);
    assert!(
        buy.tx().witnesses[1..]
            .iter()
            .all(|w| w.auths[0].sighash_flag == 0x01)
    );
    confirm(&node, &mut [&mut a, &mut b]);
    // The name is the buyer's, the price is the seller's, in one block.
    assert!(b.names().is_empty());
    let bought = a.names().remove(0);
    assert_eq!(bought.name, NAME);
    assert_eq!(bought.state, NameState::Active);
    assert_eq!(bought.expiry, Some(registered_at + 2 * PERIOD));
    assert_eq!(received(&b, &seller_address), price);
    assert_eq!(b.balance().names, 0);
    assert!(
        b.stored_psqt(&offer.txid()).is_err(),
        "the spent offer is dropped"
    );
    // The seller gave up the record and its value and got the price; the
    // buyer paid the price and the fee and holds the record's value. (Both
    // balances also grew by any mining payout of the new block.)
    let payout = |miner: [u8; 32]| -> u64 {
        node.payouts_at(node.height())
            .iter()
            .filter(|p| p.owner == miner)
            .map(|p| p.value)
            .sum()
    };
    assert_eq!(
        b.balance().total(),
        b_before.total() + price - name_value + payout(base().miners[1])
    );
    assert_eq!(
        a.balance().total(),
        a_before.total() - price - buy.fee() + name_value + payout(base().miners[0])
    );
    // The offer is spent: it cannot be accepted twice.
    refused(
        a.accept_name_sale(&received_offer, price, None, RATE, &node),
        "not the record of the name",
    );

    // ---- Bid: B wants the name back and bids for it; A accepts ----
    let bid_price = 2 * COIN;
    name_err(
        a.plan_name_bid(NAME, bid_price, None, RATE, &node),
        "owns this name already",
    );
    name_err(
        b.plan_name_bid("no-such-name", bid_price, None, RATE, &node),
        "not registered",
    );
    let mut bid = b.plan_name_bid(NAME, bid_price, None, RATE, &node).unwrap();
    assert_eq!(bid.psqt.tx.inputs[0], bought.outpoint);
    assert_eq!(
        bid.psqt.tx.outputs[0],
        TxOut::Pay {
            value: bid_price,
            commitment: bought.owner
        }
    );
    assert!(
        bid.psqt.inputs[0].policy.is_empty(),
        "the owner's policy is not public"
    );
    let signed = b.sign_psqt(&mut bid.psqt, &SignOptions::default()).unwrap();
    assert_eq!(signed.signed, bid.psqt.tx.inputs.len() - 1);
    // The bidder cannot complete it alone.
    assert!(b.finalize_psqt(&mut bid.psqt.clone(), &node, None).is_err());
    let bid_text = bid.psqt.to_base64();

    let received_bid = Psqt::from_base64(&bid_text).unwrap();
    // The owner refuses a bid below its price, and a bid whose payment
    // goes elsewhere.
    refused(
        a.accept_name_bid(&received_bid, bid_price + 1, &node, &SignOptions::default()),
        "agreed price",
    );
    let mut elsewhere = received_bid.clone();
    elsewhere.tx.outputs[0] = TxOut::Pay {
        value: bid_price,
        commitment: [0x66; 32],
    };
    refused(
        a.accept_name_bid(&elsewhere, bid_price, &node, &SignOptions::default()),
        "agreed price",
    );
    // A bid that also lists a coin of the owner as an input: the owner's
    // wallet signs the record and nothing else, and refuses such a bid.
    let coin = a.spendable_coins()[0].clone();
    let mut greedy = received_bid.clone();
    greedy.tx.inputs.push(coin.outpoint);
    greedy
        .inputs
        .push(qubiqoin_wallet_core::psqt::PsqtInput::new(
            coin.output.clone(),
            coin.height,
            coin.reward,
            Vec::new(),
            0,
        ));
    greedy.check().unwrap();
    refused(
        a.accept_name_bid(&greedy, bid_price, &node, &SignOptions::default()),
        "other outputs of this wallet",
    );
    // A bid for a name of another wallet.
    refused(
        b.accept_name_bid(&received_bid, bid_price, &node, &SignOptions::default()),
        "not a name of this wallet",
    );
    let mut accepted = a
        .accept_name_bid(&received_bid, bid_price, &node, &SignOptions::default())
        .unwrap();
    assert!(accepted.inspect().unwrap().complete);
    let sale = a.finalize_psqt(&mut accepted, &node, None).unwrap();
    // The bidder assumed a single-owner policy for the record: the size
    // and the fee are exactly as planned.
    assert_eq!((sale.size(), sale.fee()), (bid.size, bid.fee));
    a.broadcast(sale, &node).unwrap();
    confirm(&node, &mut [&mut a, &mut b]);
    assert!(a.names().is_empty());
    let back = b.names().remove(0);
    assert_eq!(back.name, NAME);
    assert_eq!(back.expiry, Some(registered_at + 2 * PERIOD));
    assert_eq!(received(&a, &bought.owner), bid_price);
    // The whole story is in the name's history, newest first.
    let history = node.name_history(NAME.as_bytes(), 32).unwrap().unwrap();
    let ops: Vec<u8> = history.iter().map(|e| e.op).collect();
    assert_eq!(ops, vec![1, 1, 1, 2, 1, 0]);
    assert_eq!(history[0].owner, back.owner);
}
