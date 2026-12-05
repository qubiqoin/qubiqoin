//! Q-ID names through real blocks (specification section 9), on devnet:
//! open height 5, commit age 2..=4320, period 60, grace 20.

use crate::common::*;
use qubiqoin_core::filter::{self, Filter};
use qubiqoin_core::names::{NameChange, NameRecord, registration_commit_hash};
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::testutil::{
    MemChain, SpendInput, build_signed_tx, pay, sign_witness, unsigned_tx,
};
use qubiqoin_core::tx::{NameOp, OutPoint, Transaction, TxOut};
use qubiqoin_core::types::Block;
use qubiqoin_core::{CoreError, Hash32, Network};
use std::sync::OnceLock;

const BAD_AUTH: CoreError = CoreError::Invalid("invalid authorization");
const NAME: &[u8] = b"alice";
const SALT_A: [u8; 32] = [0xa1; 32];
const SALT_B: [u8; 32] = [0xb2; 32];
const TARGET_1: Hash32 = [0x71; 32];
const TARGET_2: Hash32 = [0x72; 32];

/// Heights of the standard story: commitments in block 42, registration in
/// block 44, so the record expires at 104 and stays live until 124.
const COMMIT_HEIGHT: u64 = 42;
const REG_HEIGHT: u64 = 44;
const EXPIRY: u64 = REG_HEIGHT + 60;
const LAST_LIVE: u64 = EXPIRY + 20;

struct Names {
    /// Tip 42: alice's and bob's commitments to "alice" are mined.
    chain: MemChain,
    commit_a: Transaction,
    commit_b: Transaction,
    /// alice registers "alice" (fee exactly 1 QBQ); output 0 is the record.
    reg_a: Transaction,
    /// The NAME output of `reg_a`.
    name_out: Out,
    /// alice updates the target (spends the record of `reg_a`).
    update_a: Transaction,
    /// alice renews (spends the record of `reg_a`).
    renew_a: Transaction,
    /// alice renews again (spends the record of `renew_a`).
    renew2_a: Transaction,
    /// alice spends the NAME output of `reg_a` to a plain payment.
    spend_a: Transaction,
    /// bob registers "alice" with his own commitment.
    reg_b: Transaction,
    /// Atomic sale: alice's record input signed SINGLE|ANYONECANPAY for an
    /// output paying her 12 QBQ, completed and signed (ALL) by bob.
    sale: Transaction,
    /// The sale with the payment lowered to 11 QBQ, re-signed by bob only.
    sale_lowered: Transaction,
}

fn names() -> &'static Names {
    static N: OnceLock<Names> = OnceLock::new();
    N.get_or_init(build_names)
}

fn name_output(value: u64, owner: Hash32, op: NameOp, target: Hash32) -> TxOut {
    TxOut::Name {
        value,
        commitment: owner,
        op,
        name: NAME.to_vec(),
        target,
    }
}

fn first_output(tx: &Transaction) -> Out {
    (
        OutPoint {
            txid: tx.txid(),
            index: 0,
        },
        tx.outputs[0].clone(),
    )
}

fn build_names() -> Names {
    let f = fixture();
    let d = f.domain;
    let (a, b) = (alice().commitment(), bob().commitment());
    let ap: &'static _ = Box::leak(Box::new(alice().policy()));
    let bp: &'static _ = Box::leak(Box::new(bob().policy()));
    let by_alice = |o: &Out| SpendInput::simple(o.0, o.1.clone(), ap, &[alice()]);
    let by_bob = |o: &Out| SpendInput::simple(o.0, o.1.clone(), bp, &[bob()]);

    // Transaction ids do not cover witnesses, so the whole story can be
    // laid out first and signed in parallel.
    let commit_a_outs = vec![
        TxOut::NameCommit {
            value: 6 * COIN,
            commitment: a,
            commit_hash: registration_commit_hash(NAME, &SALT_A, &a, &TARGET_1, &a),
        },
        pay(24 * COIN - FEE, a),
    ];
    let commit_b_outs = vec![
        TxOut::NameCommit {
            value: 6 * COIN,
            commitment: b,
            commit_hash: registration_commit_hash(NAME, &SALT_B, &b, &b, &b),
        },
        pay(14 * COIN - FEE, b),
    ];
    let commit_a_plan = unsigned_tx(&[f.out("a_main").0], commit_a_outs.clone());
    let commit_b_plan = unsigned_tx(&[f.out("b_main").0], commit_b_outs.clone());
    let commit_a_out = first_output(&commit_a_plan);
    let commit_b_out = first_output(&commit_b_plan);
    let bob_change: Out = (
        OutPoint {
            txid: commit_b_plan.txid(),
            index: 1,
        },
        commit_b_outs[1].clone(),
    );

    let reg_a_outs = vec![name_output(
        5 * COIN,
        a,
        NameOp::Register { salt: SALT_A },
        TARGET_1,
    )];
    let reg_a_plan = unsigned_tx(&[commit_a_out.0], reg_a_outs.clone());
    let name_out = first_output(&reg_a_plan);
    let renew_outs = vec![name_output(5 * COIN - 11 * FEE, a, NameOp::Renew, TARGET_1)];
    let renew_plan = unsigned_tx(&[name_out.0], renew_outs.clone());
    let renewed_out = first_output(&renew_plan);

    let mut commit_a = None;
    let mut commit_b = None;
    let mut reg_a = None;
    let mut update_a = None;
    let mut renew_a = None;
    let mut renew2_a = None;
    let mut spend_a = None;
    let mut reg_b = None;
    let mut sale = None;
    let mut sale_lowered = None;
    rayon::scope(|sc| {
        sc.spawn(|_| {
            commit_a = Some(build_signed_tx(
                &d,
                &[by_alice(f.out("a_main"))],
                commit_a_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            commit_b = Some(build_signed_tx(
                &d,
                &[by_bob(f.out("b_main"))],
                commit_b_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            reg_a = Some(build_signed_tx(
                &d,
                &[by_alice(&commit_a_out)],
                reg_a_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            update_a = Some(build_signed_tx(
                &d,
                &[by_alice(&name_out)],
                vec![name_output(5 * COIN - FEE, a, NameOp::Update, TARGET_2)],
            ));
        });
        sc.spawn(|_| {
            renew_a = Some(build_signed_tx(
                &d,
                &[by_alice(&name_out)],
                renew_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            renew2_a = Some(build_signed_tx(
                &d,
                &[by_alice(&renewed_out)],
                vec![name_output(5 * COIN - 22 * FEE, a, NameOp::Renew, TARGET_1)],
            ));
        });
        sc.spawn(|_| {
            spend_a = Some(build_signed_tx(
                &d,
                &[by_alice(&name_out)],
                vec![pay(5 * COIN - FEE, a)],
            ));
        });
        sc.spawn(|_| {
            reg_b = Some(build_signed_tx(
                &d,
                &[by_bob(&commit_b_out)],
                vec![name_output(
                    5 * COIN,
                    b,
                    NameOp::Register { salt: SALT_B },
                    b,
                )],
            ));
        });
        sc.spawn(|_| {
            // The seller: one input (the record), one output (her payment),
            // signed SINGLE|ANYONECANPAY.
            let mut tx = unsigned_tx(&[name_out.0], vec![pay(12 * COIN, a)]);
            let w_seller = sign_witness(
                &d,
                &tx,
                std::slice::from_ref(&name_out.1),
                0,
                &by_alice(&name_out).flag(SighashFlag::SingleAnyoneCanPay.to_u8()),
            );
            // The buyer: adds his funds, the NAME output naming him owner,
            // and his change; signs everything.
            tx.inputs.push(bob_change.0);
            tx.outputs.push(name_output(COIN, b, NameOp::Update, b));
            tx.outputs
                .push(pay(5 * COIN + 14 * COIN - FEE - 12 * COIN - COIN - FEE, b));
            let spent = vec![name_out.1.clone(), bob_change.1.clone()];
            let w_buyer = sign_witness(&d, &tx, &spent, 1, &by_bob(&bob_change));
            tx.witnesses = vec![w_seller.clone(), w_buyer];
            // The same sale with one QBQ less for the seller and one more
            // for the buyer; the buyer signs again, the seller's witness is
            // the one she gave.
            let mut low = tx.clone();
            low.outputs[0] = pay(11 * COIN, a);
            let change = low.outputs[2].value() + COIN;
            low.outputs[2] = pay(change, b);
            low.witnesses.clear();
            let w_buyer = sign_witness(&d, &low, &spent, 1, &by_bob(&bob_change));
            low.witnesses = vec![w_seller, w_buyer];
            sale = Some(tx);
            sale_lowered = Some(low);
        });
    });
    let commit_a = commit_a.unwrap();
    let commit_b = commit_b.unwrap();
    assert_eq!(commit_a.txid(), commit_a_plan.txid());
    let mut chain = f.chain.clone();
    let fx = accept(&mut chain, vec![commit_a.clone(), commit_b.clone()]);
    assert_eq!(chain.height(), COMMIT_HEIGHT);
    assert!(fx.name_changes.is_empty(), "a commitment is not a record");
    assert!(chain.names.is_empty());
    Names {
        chain,
        commit_a,
        commit_b,
        reg_a: reg_a.unwrap(),
        name_out,
        update_a: update_a.unwrap(),
        renew_a: renew_a.unwrap(),
        renew2_a: renew2_a.unwrap(),
        spend_a: spend_a.unwrap(),
        reg_b: reg_b.unwrap(),
        sale: sale.unwrap(),
        sale_lowered: sale_lowered.unwrap(),
    }
}

/// The chain with alice's registration mined in block 44.
fn registered() -> MemChain {
    let n = names();
    let mut c = at(&n.chain, REG_HEIGHT - 1);
    accept(&mut c, vec![n.reg_a.clone()]);
    assert_eq!(c.height(), REG_HEIGHT);
    c
}

fn record(c: &MemChain) -> NameRecord {
    c.names[NAME]
}

fn out0(tx: &Transaction) -> OutPoint {
    OutPoint {
        txid: tx.txid(),
        index: 0,
    }
}

#[test]
fn f_register_after_a_valid_commit() {
    let n = names();
    let mut c = at(&n.chain, REG_HEIGHT - 1);
    let before = c.state_digest();
    let fx = accept(&mut c, vec![n.reg_a.clone()]);
    let rec = NameRecord {
        outpoint: n.name_out.0,
        expiry: EXPIRY,
        registered: REG_HEIGHT,
    };
    assert_eq!(record(&c), rec);
    assert_eq!(
        fx.name_changes,
        vec![NameChange {
            name: NAME.to_vec(),
            old: None,
            new: rec
        }]
    );
    assert_eq!(fx.fees, COIN, "exactly the name fee of a five-byte name");
    assert_eq!(c.utxos[&n.name_out.0].output, n.name_out.1);
    assert!(rec.is_active(EXPIRY) && !rec.is_active(EXPIRY + 1));
    assert!(rec.is_live(LAST_LIVE, 20) && !rec.is_live(LAST_LIVE + 1, 20));
    // The filter leads a light client to the name, its target and its owner.
    let filter = Filter::decode(&fx.filter).unwrap();
    let prev = c.headers[REG_HEIGHT as usize - 1].hash();
    for e in [filter::name_element(NAME), TARGET_1, alice().commitment()] {
        assert!(filter.matches(&prev, REG_HEIGHT, &e));
    }
    // Undo removes the record again.
    c.undo().unwrap();
    assert_eq!(c.state_digest(), before);
    assert!(c.names.is_empty());
    // The commitment may be as old as 4,320 blocks; ages 2 and 3 work alike.
    let mut later = at(&n.chain, REG_HEIGHT);
    accept(&mut later, vec![n.reg_a.clone()]);
    assert_eq!(record(&later).expiry, REG_HEIGHT + 1 + 60);
}

#[test]
fn f_register_without_a_commit() {
    let n = names();
    let c = at(&n.chain, REG_HEIGHT - 1);
    // Spends alice's plain change output instead of a NAME_COMMIT output.
    let change = OutPoint {
        txid: n.commit_a.txid(),
        index: 1,
    };
    let tx = Transaction {
        version: 1,
        inputs: vec![change],
        outputs: vec![
            name_output(
                5 * COIN,
                alice().commitment(),
                NameOp::Register { salt: SALT_A },
                TARGET_1,
            ),
            pay(17 * COIN, alice().commitment()),
        ],
        witnesses: vec![unsigned_witness(&alice().policy(), 0, &[alice()])],
    };
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("registration without a matching name commitment"),
    );
    // With the right salt but for another name.
    let mut tx = n.reg_a.clone();
    if let TxOut::Name { name, .. } = &mut tx.outputs[0] {
        *name = b"alicf".to_vec();
    }
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("registration without a matching name commitment"),
    );
    // With another salt.
    let mut tx = n.reg_a.clone();
    if let TxOut::Name { op, .. } = &mut tx.outputs[0] {
        *op = NameOp::Register { salt: SALT_B };
    }
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("registration without a matching name commitment"),
    );
}

#[test]
fn f_register_with_a_too_young_commit() {
    let f = fixture();
    let n = names();
    // In the block right after the commitment: age 1.
    reject(
        &n.chain,
        vec![n.reg_a.clone()],
        CoreError::Invalid("name commitment is too young"),
    );
    // In the same block as the commitment: age 0.
    reject(
        &f.chain,
        vec![n.commit_a.clone(), n.reg_a.clone()],
        CoreError::Invalid("name commitment is too young"),
    );
    // Age 2 is enough.
    accept(&mut at(&n.chain, COMMIT_HEIGHT + 1), vec![n.reg_a.clone()]);
}

#[test]
fn f_register_with_a_too_old_commit() {
    let n = names();
    // 4,320 blocks after the commitment is the last chance.
    let mut c = at(&n.chain, COMMIT_HEIGHT + 4_320 - 1);
    c.check_supply().unwrap();
    let mut last = c.clone();
    accept(&mut last, vec![n.reg_a.clone()]);
    assert_eq!(last.height(), COMMIT_HEIGHT + 4_320);
    assert_eq!(record(&last).registered, COMMIT_HEIGHT + 4_320);
    // One block later the commitment is too old.
    c.extend(miner().commitment(), vec![]);
    reject(
        &c,
        vec![n.reg_a.clone()],
        CoreError::Invalid("name commitment is too old"),
    );
    // The expired commitment is still an ordinary coin of its owner.
    let spend = Transaction {
        version: 1,
        inputs: vec![out0(&n.commit_a)],
        outputs: vec![pay(6 * COIN, alice().commitment())],
        witnesses: vec![unsigned_witness(&alice().policy(), 0, &[alice()])],
    };
    reject(&c, vec![spend], BAD_AUTH);
}

#[test]
fn f_register_before_the_open_height() {
    // Devnet opens Q-ID at height 5, before any coin can exist (the first
    // reward matures at height 7). So this runs on a devnet whose only
    // difference is a later open height; that is another genesis, another
    // proof-of-work seed and another DOMAIN.
    let mut p = Network::Devnet.params();
    p.qid_open_height = 30;
    let mut c = MemChain::with_params(p);
    assert_ne!(c.domain, fixture().domain);
    assert_ne!(c.tip().hash(), fixture().chain.headers[0].hash());
    let m = miner().commitment();
    for _ in 0..7 {
        let shares: Vec<_> = (0..100u64).map(|i| c.share(m, i + 1)).collect();
        let b = c.mine_block(m, shares, vec![]);
        c.accept(&b).unwrap();
    }
    let (reward, utxo) = c.spendable_of(&m).pop().expect("reward of height 5");
    let value = utxo.output.value();
    assert!(value > 3 * COIN, "reward of {value} qubit");
    let policy = miner().policy();
    let name = b"early".to_vec();
    let salt = [3u8; 32];
    let commit = build_signed_tx(
        &c.domain,
        &[SpendInput::simple(
            reward,
            utxo.output.clone(),
            &policy,
            &[miner()],
        )],
        vec![TxOut::NameCommit {
            value: value - FEE,
            commitment: m,
            commit_hash: registration_commit_hash(&name, &salt, &m, &m, &m),
        }],
    );
    accept(&mut c, vec![commit.clone()]);
    assert_eq!(c.height(), 8);
    let reg = build_signed_tx(
        &c.domain,
        &[SpendInput::simple(
            out0(&commit),
            commit.outputs[0].clone(),
            &policy,
            &[miner()],
        )],
        vec![TxOut::Name {
            value: value - FEE - COIN,
            commitment: m,
            op: NameOp::Register { salt },
            name: name.clone(),
            target: m,
        }],
    );
    // Commit age 2 at height 10, but registration opens at 30.
    for tip in [9u64, 20, 28] {
        reject(
            &at(&c, tip),
            vec![reg.clone()],
            CoreError::Invalid("name registration is not open yet"),
        );
    }
    let mut open = at(&c, 29);
    accept(&mut open, vec![reg.clone()]);
    assert_eq!(open.height(), 30);
    assert_eq!(
        open.names[&name],
        NameRecord {
            outpoint: out0(&reg),
            expiry: 90,
            registered: 30
        }
    );
    // The registration signed for this network is not valid on devnet
    // proper, where the same coin does not even exist.
    reject(&fixture().chain, vec![reg], CoreError::MissingInput);
}

#[test]
fn f_register_with_a_commit_made_for_another_owner() {
    let n = names();
    let c = at(&n.chain, REG_HEIGHT - 1);
    // alice's commitment binds alice as owner; the registration names carol.
    for other in [carol().commitment(), bob().commitment(), [0u8; 32]] {
        let mut tx = n.reg_a.clone();
        if let TxOut::Name { commitment, .. } = &mut tx.outputs[0] {
            *commitment = other;
        }
        reject(
            &c,
            vec![tx],
            CoreError::Invalid("registration without a matching name commitment"),
        );
    }
    // bob's commitment (made for owner bob) used to register for alice.
    let tx = Transaction {
        version: 1,
        inputs: vec![out0(&n.commit_b)],
        outputs: vec![name_output(
            5 * COIN,
            alice().commitment(),
            NameOp::Register { salt: SALT_B },
            TARGET_1,
        )],
        witnesses: vec![unsigned_witness(&bob().policy(), 0, &[bob()])],
    };
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("registration without a matching name commitment"),
    );
    // The target is bound by the commitment too (QBQ-C-1; until that fix it
    // was free and only alice's signature protected it). Another target is
    // refused by the name rule, before any signature is looked at ...
    let missing = CoreError::Invalid("registration without a matching name commitment");
    let mut tx = n.reg_a.clone();
    if let TxOut::Name { target, .. } = &mut tx.outputs[0] {
        *target = TARGET_2;
    }
    reject(&c, vec![tx], missing.clone());
    // ... so alice herself cannot register with another target either,
    // with a valid signature over the changed transaction. Changing the
    // target is an UPDATE of the registered name.
    let policy = alice().policy();
    let commit_out = first_output(&n.commit_a);
    let other_target = build_signed_tx(
        &fixture().domain,
        &[SpendInput::simple(
            commit_out.0,
            commit_out.1,
            &policy,
            &[alice()],
        )],
        vec![name_output(
            5 * COIN,
            alice().commitment(),
            NameOp::Register { salt: SALT_A },
            TARGET_2,
        )],
    );
    reject(&c, vec![other_target], missing);
    let mut ok = c.clone();
    accept(&mut ok, vec![n.reg_a.clone()]);
}

#[test]
fn f_register_a_name_that_is_live() {
    let n = names();
    let c = registered();
    // While active.
    reject(
        &c,
        vec![n.reg_b.clone()],
        CoreError::Invalid("name is already registered"),
    );
    // In the same block, after alice's registration.
    reject(
        &at(&n.chain, REG_HEIGHT - 1),
        vec![n.reg_a.clone(), n.reg_b.clone()],
        CoreError::Invalid("name is already registered"),
    );
    // In grace: at the last live height.
    reject(
        &at(&c, LAST_LIVE - 1),
        vec![n.reg_b.clone()],
        CoreError::Invalid("name is already registered"),
    );
    // If bob is first, alice is the one refused.
    let mut bob_first = at(&n.chain, REG_HEIGHT - 1);
    accept(&mut bob_first, vec![n.reg_b.clone()]);
    reject(
        &bob_first,
        vec![n.reg_a.clone()],
        CoreError::Invalid("name is already registered"),
    );
}

#[test]
fn f_malformed_names() {
    let n = names();
    let c = at(&n.chain, REG_HEIGHT - 1);
    let cases: [(&[u8], &str); 12] = [
        (b"Alice", "malformed name"),
        (b"ALICE", "malformed name"),
        (b"alicE", "malformed name"),
        (&[0xc3, 0xa9, b'l', b'i', b's'], "malformed name"),
        (&[0xd0, 0xb0, 0xd0, 0xbb], "malformed name"),
        (b"-alice", "malformed name"),
        (b"alice-", "malformed name"),
        (b"al--ice", "malformed name"),
        (b"al.ice", "malformed name"),
        (b"al", "name length out of range"),
        (b"a", "name length out of range"),
        (&[b'a'; 33], "name length out of range"),
    ];
    for (bad, why) in cases {
        let mut tx = n.reg_a.clone();
        if let TxOut::Name { name, .. } = &mut tx.outputs[0] {
            *name = bad.to_vec();
        }
        // Refused as a block in memory ...
        reject(&c, vec![tx.clone()], CoreError::Invalid(why));
        // ... and the transaction has no valid encoding at all.
        assert_eq!(
            Transaction::from_bytes(&tx.to_bytes()),
            Err(CoreError::Decode(why)),
            "{bad:?}"
        );
        let block = c.mine_block_unchecked(miner().commitment(), vec![tx]);
        assert_eq!(
            Block::from_bytes(&block.to_bytes()),
            Err(CoreError::Decode(why))
        );
    }
    // The boundary lengths 3 and 32 are names (their commitments do not
    // match here, which is the only reason these are refused).
    for ok in [&b"ali"[..], &[b'a'; 32]] {
        let mut tx = n.reg_a.clone();
        if let TxOut::Name { name, .. } = &mut tx.outputs[0] {
            *name = ok.to_vec();
        }
        assert!(Transaction::from_bytes(&tx.to_bytes()).is_ok());
        reject(
            &c,
            vec![tx],
            CoreError::Invalid("registration without a matching name commitment"),
        );
    }
}

#[test]
fn f_update_keeps_expiry() {
    let n = names();
    let mut c = registered();
    let old = record(&c);
    let fx = accept(&mut c, vec![n.update_a.clone()]);
    let new = NameRecord {
        outpoint: out0(&n.update_a),
        expiry: EXPIRY,
        registered: REG_HEIGHT,
    };
    assert_eq!(record(&c), new);
    assert_eq!(
        fx.name_changes,
        vec![NameChange {
            name: NAME.to_vec(),
            old: Some(old),
            new
        }]
    );
    assert_eq!(fx.fees, FEE, "an update pays no name fee");
    // The old NAME output is spent, the new one carries the new target.
    assert!(!c.utxos.contains_key(&n.name_out.0));
    assert!(matches!(
        &c.utxos[&new.outpoint].output,
        TxOut::Name { target, op: NameOp::Update, .. } if *target == TARGET_2
    ));
    // An update at the last active height works too.
    let mut late = at(&registered(), EXPIRY - 1);
    accept(&mut late, vec![n.update_a.clone()]);
    assert_eq!(late.height(), EXPIRY);
    assert_eq!(record(&late).expiry, EXPIRY);
    // Registration and update in one block.
    let mut both = at(&n.chain, REG_HEIGHT - 1);
    let fx = accept(&mut both, vec![n.reg_a.clone(), n.update_a.clone()]);
    assert_eq!(
        fx.name_changes,
        vec![NameChange {
            name: NAME.to_vec(),
            old: None,
            new
        }]
    );
    // An update of a name whose record the transaction does not spend.
    let tx = Transaction {
        version: 1,
        inputs: vec![OutPoint {
            txid: n.commit_a.txid(),
            index: 1,
        }],
        outputs: vec![name_output(
            COIN,
            alice().commitment(),
            NameOp::Update,
            TARGET_2,
        )],
        witnesses: vec![unsigned_witness(&alice().policy(), 0, &[alice()])],
    };
    reject(
        &registered(),
        vec![tx],
        CoreError::Invalid("name update without spending the name's record"),
    );
}

#[test]
fn f_update_during_grace_is_rejected_but_renew_is_accepted() {
    let n = names();
    let c = registered();
    for tip in [EXPIRY, LAST_LIVE - 1] {
        let grace = at(&c, tip);
        reject(
            &grace,
            vec![n.update_a.clone()],
            CoreError::Invalid("name update after expiry"),
        );
        let mut renewed = grace.clone();
        let fx = accept(&mut renewed, vec![n.renew_a.clone()]);
        // new_expiry = max(expiry, h) + PERIOD with h past the expiry.
        let h = tip + 1;
        assert_eq!(
            record(&renewed),
            NameRecord {
                outpoint: out0(&n.renew_a),
                expiry: h + 60,
                registered: REG_HEIGHT
            }
        );
        assert_eq!(fx.fees, 11 * FEE);
        assert_eq!(fx.name_changes[0].old, Some(record(&c)));
    }
    // After the grace period neither works: the record is gone for alice.
    let dead = at(&c, LAST_LIVE);
    reject(
        &dead,
        vec![n.update_a.clone()],
        CoreError::Invalid("name update without spending the name's record"),
    );
    reject(
        &dead,
        vec![n.renew_a.clone()],
        CoreError::Invalid("name renewal without spending the name's record"),
    );
}

#[test]
fn f_renew_beyond_the_cap() {
    let n = names();
    let mut c = registered();
    // First renewal, right after registration: expiry 104 -> 164, which is
    // 119 blocks ahead of height 45.
    accept(&mut c, vec![n.renew_a.clone()]);
    assert_eq!(record(&c).expiry, EXPIRY + 60);
    assert_eq!(record(&c).registered, REG_HEIGHT);
    // A second renewal would reach 224: allowed only from height 104 on.
    for tip in [REG_HEIGHT + 1, EXPIRY - 2] {
        reject(
            &at(&c, tip),
            vec![n.renew2_a.clone()],
            CoreError::Invalid("name renewal beyond the cap"),
        );
    }
    let mut ok = at(&c, EXPIRY - 1);
    accept(&mut ok, vec![n.renew2_a.clone()]);
    assert_eq!(ok.height(), EXPIRY);
    assert_eq!(
        record(&ok),
        NameRecord {
            outpoint: out0(&n.renew2_a),
            expiry: EXPIRY + 120,
            registered: REG_HEIGHT
        }
    );
    // Registration and renewal in one block are within the cap.
    let mut both = at(&n.chain, REG_HEIGHT - 1);
    accept(&mut both, vec![n.reg_a.clone(), n.renew_a.clone()]);
    assert_eq!(record(&both).expiry, EXPIRY + 60);
}

#[test]
fn f_spending_a_live_record_without_recreating_it() {
    let n = names();
    let c = registered();
    for tip in [REG_HEIGHT, EXPIRY, LAST_LIVE - 1] {
        reject(
            &at(&c, tip),
            vec![n.spend_a.clone()],
            CoreError::Invalid("live name record spent without a NAME output for it"),
        );
    }
    // Not even inside the registering block.
    reject(
        &at(&n.chain, REG_HEIGHT - 1),
        vec![n.reg_a.clone(), n.spend_a.clone()],
        CoreError::Invalid("live name record spent without a NAME output for it"),
    );
    // A NAME output for another name does not satisfy the rule.
    let mut tx = n.update_a.clone();
    if let TxOut::Name { name, .. } = &mut tx.outputs[0] {
        *name = b"alicia".to_vec();
    }
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("name update without spending the name's record"),
    );
}

#[test]
fn f_after_grace_the_output_is_a_coin_and_the_name_is_free() {
    let n = names();
    let c = at(&registered(), LAST_LIVE);
    // The old NAME output now spends as an ordinary coin.
    let mut spent = c.clone();
    let fx = accept(&mut spent, vec![n.spend_a.clone()]);
    assert_eq!(spent.height(), LAST_LIVE + 1);
    assert!(fx.name_changes.is_empty());
    assert!(!spent.utxos.contains_key(&n.name_out.0));
    assert_eq!(
        spent.utxos[&out0(&n.spend_a)].output,
        pay(5 * COIN - FEE, alice().commitment())
    );
    // The name can be registered by someone else (bob's commitment is 83
    // blocks old).
    let mut taken = c.clone();
    let fx = accept(&mut taken, vec![n.reg_b.clone()]);
    let new = NameRecord {
        outpoint: out0(&n.reg_b),
        expiry: LAST_LIVE + 1 + 60,
        registered: LAST_LIVE + 1,
    };
    assert_eq!(record(&taken), new);
    assert_eq!(
        fx.name_changes,
        vec![NameChange {
            name: NAME.to_vec(),
            old: Some(record(&c)),
            new
        }]
    );
    // alice's old output is no longer the record's outpoint: she can spend
    // it freely, and she cannot act on the name with it.
    reject(
        &taken,
        vec![n.update_a.clone()],
        CoreError::Invalid("name update without spending the name's record"),
    );
    reject(
        &taken,
        vec![n.renew_a.clone()],
        CoreError::Invalid("name renewal without spending the name's record"),
    );
    accept(&mut taken, vec![n.spend_a.clone()]);
    assert_eq!(record(&taken), new);
    // Both in one block, in either order.
    for txs in [
        vec![n.reg_b.clone(), n.spend_a.clone()],
        vec![n.spend_a.clone(), n.reg_b.clone()],
    ] {
        let mut both = c.clone();
        accept(&mut both, txs);
        assert_eq!(record(&both), new);
    }
    // Undoing the new registration brings alice's dead record back.
    let mut undone = c.clone();
    accept(&mut undone, vec![n.reg_b.clone()]);
    undone.undo().unwrap();
    assert_eq!(undone.state_digest(), c.state_digest());
    assert_eq!(record(&undone), record(&c));
}

#[test]
fn f_fee_below_the_name_fee() {
    let n = names();
    // Registration: the name fee of a five-byte name is 1 QBQ; one qubit less.
    let c = at(&n.chain, REG_HEIGHT - 1);
    let mut tx = n.reg_a.clone();
    if let TxOut::Name { value, .. } = &mut tx.outputs[0] {
        *value += 1;
    }
    reject(&c, vec![tx], CoreError::Invalid("fee below the name fee"));
    // Renewal: the same fee.
    let c = registered();
    let mut tx = n.renew_a.clone();
    if let TxOut::Name { value, .. } = &mut tx.outputs[0] {
        *value = 4 * COIN + 1;
    }
    reject(&c, vec![tx], CoreError::Invalid("fee below the name fee"));
    // With exactly the fee the cheap checks pass (the altered output then
    // fails the signature, which is the only thing left to fail).
    let mut tx = n.renew_a.clone();
    if let TxOut::Name { value, .. } = &mut tx.outputs[0] {
        *value = 4 * COIN;
    }
    reject(&c, vec![tx], BAD_AUTH);
    // An update needs no name fee: even a fee of zero is accepted by the
    // cheap checks.
    let mut tx = n.update_a.clone();
    if let TxOut::Name { value, .. } = &mut tx.outputs[0] {
        *value = 5 * COIN;
    }
    reject(&c, vec![tx], BAD_AUTH);
    // Shorter names cost more: 10 QBQ for four bytes, 50 QBQ for three.
    use qubiqoin_core::names::name_fee;
    let fee_of = |name: &[u8], op: NameOp| {
        name_fee(&Transaction {
            version: 1,
            inputs: vec![],
            outputs: vec![TxOut::Name {
                value: 0,
                commitment: [0; 32],
                op,
                name: name.to_vec(),
                target: [0; 32],
            }],
            witnesses: vec![],
        })
    };
    assert_eq!(fee_of(b"abc", NameOp::Renew), 50 * COIN);
    assert_eq!(
        fee_of(b"abcd", NameOp::Register { salt: [0; 32] }),
        10 * COIN
    );
    assert_eq!(fee_of(b"abcde", NameOp::Renew), COIN);
    assert_eq!(fee_of(b"abc", NameOp::Update), 0);
}

#[test]
fn f_two_name_outputs_in_one_transaction() {
    let n = names();
    let c = at(&n.chain, REG_HEIGHT - 1);
    let a = alice().commitment();
    // The registration plus a second NAME output.
    let mut tx = n.reg_a.clone();
    tx.outputs = vec![
        name_output(2 * COIN, a, NameOp::Register { salt: SALT_A }, TARGET_1),
        name_output(2 * COIN, a, NameOp::Register { salt: SALT_A }, TARGET_2),
    ];
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("more than one NAME output"),
    );
    let mut tx = n.reg_a.clone();
    tx.outputs = vec![
        name_output(2 * COIN, a, NameOp::Register { salt: SALT_A }, TARGET_1),
        TxOut::Name {
            value: COIN,
            commitment: a,
            op: NameOp::Update,
            name: b"other".to_vec(),
            target: TARGET_2,
        },
    ];
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("more than one NAME output"),
    );
    // An update and a renewal of the same record at once.
    let mut tx = n.update_a.clone();
    tx.outputs = vec![
        name_output(COIN, a, NameOp::Update, TARGET_2),
        name_output(COIN, a, NameOp::Renew, TARGET_2),
    ];
    reject(
        &registered(),
        vec![tx],
        CoreError::Invalid("more than one NAME output"),
    );
}

#[test]
fn f_atomic_sale() {
    let n = names();
    let c = registered();
    let (a, b) = (alice().commitment(), bob().commitment());
    assert_eq!(n.sale.witnesses[0].auths[0].sighash_flag, 0x83);
    assert_eq!(n.sale.witnesses[1].auths[0].sighash_flag, 0x01);
    // The whole sale in one block: the seller is paid, the buyer owns the name.
    let mut sold = c.clone();
    let fx = accept(&mut sold, vec![n.sale.clone()]);
    let txid = n.sale.txid();
    assert_eq!(
        sold.utxos[&OutPoint { txid, index: 0 }].output,
        pay(12 * COIN, a)
    );
    let rec = record(&sold);
    assert_eq!(
        rec,
        NameRecord {
            outpoint: OutPoint { txid, index: 1 },
            expiry: EXPIRY,
            registered: REG_HEIGHT
        }
    );
    assert!(matches!(
        &sold.utxos[&rec.outpoint].output,
        TxOut::Name { commitment, target, op: NameOp::Update, .. } if *commitment == b && *target == b
    ));
    assert_eq!(fx.fees, FEE);
    assert_eq!(fx.spent.len(), 2);
    assert!(!sold.utxos.contains_key(&n.name_out.0));
    // alice can no longer act on the name: her signed update spends an
    // output that is gone.
    reject(&sold, vec![n.update_a.clone()], CoreError::MissingInput);

    // The same transaction with the payment lowered: the buyer signed the
    // new transaction correctly, the seller's signature covers the output
    // she was promised, so the whole transaction is refused.
    assert_eq!(n.sale_lowered.witnesses[0], n.sale.witnesses[0]);
    assert_eq!(n.sale_lowered.outputs[0], pay(11 * COIN, a));
    reject(&c, vec![n.sale_lowered.clone()], BAD_AUTH);
    // Neither can the buyer keep his payment and take the name: without the
    // seller's input there is no record to update ...
    let mut steal = n.sale.clone();
    steal.inputs.remove(0);
    steal.witnesses.remove(0);
    steal.outputs.remove(0);
    reject(
        &c,
        vec![steal],
        CoreError::Invalid("name update without spending the name's record"),
    );
    // ... and without the buyer's part the seller's input alone is not a
    // valid transaction: it does not balance, and even if it did it would
    // spend a live record without a NAME output.
    let mut alone = n.sale.clone();
    alone.inputs.truncate(1);
    alone.witnesses.truncate(1);
    alone.outputs.truncate(1);
    reject(
        &c,
        vec![alone.clone()],
        CoreError::Invalid("outputs exceed inputs"),
    );
    alone.outputs[0] = pay(4 * COIN, a);
    reject(
        &c,
        vec![alone],
        CoreError::Invalid("live name record spent without a NAME output for it"),
    );
    // The seller's payment redirected to the buyer.
    let mut redirected = n.sale.clone();
    redirected.outputs[0] = pay(12 * COIN, b);
    reject(&c, vec![redirected], BAD_AUTH);
    // Undo gives the name back.
    sold.undo().unwrap();
    assert_eq!(sold.state_digest(), c.state_digest());
}
