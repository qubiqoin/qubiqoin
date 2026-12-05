//! Security audit 2026-12-04, Q-ID names (specification section 9), through
//! real devnet blocks with real PQ-DUAL-v1 signatures.
//!
//! * `qbq_c_1_...` demonstrates finding QBQ-C-1. It failed until the fix and
//!   is enabled since: the pre-commitment now binds the target and the
//!   commitment of the NAME_COMMIT output as well (specification section
//!   9.3, decision 0003). The one change to it is the line that computes
//!   the victim's `commit_hash`, which now names her target and her
//!   committing commitment.
//! * The other tests confirm properties that hold and stay enabled.
//!
//! Devnet: Q-ID open height 5, commit age 2..=4320, period 60, grace 20.

#[path = "common/mod.rs"]
mod common;

use common::*;
use qubiqoin_core::names::registration_commit_hash;
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::testutil::{
    MemChain, SpendInput, build_signed_tx, pay, sign_witness, unsigned_tx,
};
use qubiqoin_core::tx::{NameOp, OutPoint, Transaction, TxOut};
use qubiqoin_core::{CoreError, Hash32};
use std::sync::OnceLock;

const NAME: &[u8] = b"alice";
const SALT: [u8; 32] = [0xa1; 32];
const COMMIT_HEIGHT: u64 = 42;
const REG_HEIGHT: u64 = 44;
/// Price of the name in the sale offer.
const PRICE: u64 = 3 * COIN;

struct Story {
    /// Tip 43. Block 42 holds the victim's NAME_COMMIT and the attacker's
    /// NAME_COMMIT that repeats the victim's `commit_hash`.
    chain: MemChain,
    /// alice (the victim) registers "alice" for herself, target = herself.
    reg_victim: Transaction,
    /// carol (the attacker) registers "alice" from her copied commitment:
    /// owner = alice (as the commitment demands), target = carol.
    reg_attacker: Transaction,
    /// carol tries the same with herself as owner.
    reg_attacker_as_owner: Transaction,
    /// alice's sale offer completed by bob.
    sale_bob: Transaction,
    /// The same offer (the same seller witness) completed by carol.
    sale_carol: Transaction,
}

fn out_of(tx: &Transaction, index: u32) -> Out {
    (
        OutPoint {
            txid: tx.txid(),
            index,
        },
        tx.outputs[index as usize].clone(),
    )
}

fn name_out(value: u64, owner: Hash32, op: NameOp, target: Hash32) -> TxOut {
    TxOut::Name {
        value,
        commitment: owner,
        op,
        name: NAME.to_vec(),
        target,
    }
}

fn story() -> &'static Story {
    static S: OnceLock<Story> = OnceLock::new();
    S.get_or_init(build)
}

fn build() -> Story {
    let f = fixture();
    let d = f.domain;
    let (a, b, c) = (
        alice().commitment(),
        bob().commitment(),
        carol().commitment(),
    );
    let ap: &'static _ = Box::leak(Box::new(alice().policy()));
    let bp: &'static _ = Box::leak(Box::new(bob().policy()));
    let cp: &'static _ = Box::leak(Box::new(carol().policy()));
    let by_alice = |o: &Out| SpendInput::simple(o.0, o.1.clone(), ap, &[alice()]);
    let by_bob = |o: &Out| SpendInput::simple(o.0, o.1.clone(), bp, &[bob()]);
    let by_carol = |o: &Out| SpendInput::simple(o.0, o.1.clone(), cp, &[carol()]);

    // The pre-commitment the victim publishes. Everybody can read it.
    let published = registration_commit_hash(NAME, &SALT, &a, &a, &a);

    // Transaction ids do not cover witnesses: lay everything out, then sign
    // in parallel.
    let commit_victim_outs = vec![
        TxOut::NameCommit {
            value: 6 * COIN,
            commitment: a,
            commit_hash: published,
        },
        pay(24 * COIN - FEE, a),
    ];
    // The attacker knows neither the name nor the salt. She copies the hash.
    let commit_attacker_outs = vec![
        TxOut::NameCommit {
            value: 3 * COIN,
            commitment: c,
            commit_hash: published,
        },
        pay(2 * COIN - FEE, c),
    ];
    let commit_victim_plan = unsigned_tx(&[f.out("a_main").0], commit_victim_outs.clone());
    let commit_attacker_plan = unsigned_tx(&[f.out("c_main").0], commit_attacker_outs.clone());
    let victim_commit = out_of(&commit_victim_plan, 0);
    let attacker_commit = out_of(&commit_attacker_plan, 0);
    let attacker_change = out_of(&commit_attacker_plan, 1);

    let reg_victim_outs = vec![name_out(5 * COIN, a, NameOp::Register { salt: SALT }, a)];
    let reg_victim_plan = unsigned_tx(&[victim_commit.0], reg_victim_outs.clone());
    let record = out_of(&reg_victim_plan, 0);

    let mut commit_victim = None;
    let mut commit_attacker = None;
    let mut reg_victim = None;
    let mut reg_attacker = None;
    let mut reg_attacker_as_owner = None;
    let mut sales = None;
    rayon::scope(|sc| {
        sc.spawn(|_| {
            commit_victim = Some(build_signed_tx(
                &d,
                &[by_alice(f.out("a_main"))],
                commit_victim_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            commit_attacker = Some(build_signed_tx(
                &d,
                &[by_carol(f.out("c_main"))],
                commit_attacker_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            reg_victim = Some(build_signed_tx(
                &d,
                &[by_alice(&victim_commit)],
                reg_victim_outs.clone(),
            ));
        });
        sc.spawn(|_| {
            // What the reveal of the victim tells the attacker: name, salt
            // and owner. The owner must stay alice or the hash does not
            // match. The target is free.
            reg_attacker = Some(build_signed_tx(
                &d,
                &[by_carol(&attacker_commit)],
                vec![
                    name_out(COIN, a, NameOp::Register { salt: SALT }, c),
                    pay(COIN - FEE, c),
                ],
            ));
        });
        sc.spawn(|_| {
            reg_attacker_as_owner = Some(build_signed_tx(
                &d,
                &[by_carol(&attacker_commit)],
                vec![
                    name_out(COIN, c, NameOp::Register { salt: SALT }, c),
                    pay(COIN - FEE, c),
                ],
            ));
        });
        sc.spawn(|_| {
            // The seller's offer: her record input and one output paying
            // her, signed SINGLE|ANYONECANPAY.
            let offer = unsigned_tx(&[record.0], vec![pay(PRICE, a)]);
            let w_seller = sign_witness(
                &d,
                &offer,
                std::slice::from_ref(&record.1),
                0,
                &by_alice(&record).flag(SighashFlag::SingleAnyoneCanPay.to_u8()),
            );
            // The record output carries 5 QBQ, which the buyer receives.
            let complete = |funds: &Out, who: Hash32, signer: SpendInput<'_>| {
                let mut tx = offer.clone();
                tx.inputs.push(funds.0);
                tx.outputs.push(name_out(COIN, who, NameOp::Update, who));
                tx.outputs
                    .push(pay(5 * COIN + funds.1.value() - PRICE - COIN - FEE, who));
                let spent = vec![record.1.clone(), funds.1.clone()];
                let w = sign_witness(&d, &tx, &spent, 1, &signer);
                tx.witnesses = vec![w_seller.clone(), w];
                tx
            };
            let (by_b, by_c) = rayon::join(
                || complete(f.out("b_main"), b, by_bob(f.out("b_main"))),
                || complete(&attacker_change, c, by_carol(&attacker_change)),
            );
            sales = Some((by_b, by_c));
        });
    });

    let mut chain = f.chain.clone();
    accept(
        &mut chain,
        vec![commit_victim.unwrap(), commit_attacker.unwrap()],
    );
    assert_eq!(chain.height(), COMMIT_HEIGHT);
    let chain = at(&chain, REG_HEIGHT - 1);
    let (sale_bob, sale_carol) = sales.unwrap();
    Story {
        chain,
        reg_victim: reg_victim.unwrap(),
        reg_attacker: reg_attacker.unwrap(),
        reg_attacker_as_owner: reg_attacker_as_owner.unwrap(),
        sale_bob,
        sale_carol,
    }
}

/// The target a name resolves to on `chain`, read from the record's output.
fn resolves_to(chain: &MemChain) -> Option<(Hash32, Hash32)> {
    let rec = chain.names.get(NAME)?;
    match &chain.utxos.get(&rec.outpoint)?.output {
        TxOut::Name {
            commitment, target, ..
        } => Some((*commitment, *target)),
        _ => None,
    }
}

/// QBQ-C-1. A registration must not be completable by a third party with a
/// target the registrant never chose.
///
/// The pre-commitment `HP("Qubiqoin/qid/commit/v1", name, salt, owner)` binds
/// the name, the salt and the owner, and nothing else. A NAME_COMMIT output
/// is not tied to whoever computed the hash: anyone can publish an output
/// carrying the same `commit_hash`. When the registrant reveals name and salt
/// (her registration is in the mempool), the holder of such a copy registers
/// the name first: the owner is the registrant, as the hash demands, and the
/// target is the attacker's. The registrant's own transaction is then invalid
/// ("name is already registered"), and `name.q` resolves to the attacker
/// until the registrant notices and sends an UPDATE.
///
/// Fixed means: the block below is rejected.
///
/// Fixed on 2026-12-04: the paragraphs above describe the rule as it was.
#[test]
fn qbq_c_1_a_third_party_cannot_choose_the_target_of_someone_elses_registration() {
    let s = story();
    let victim = alice().commitment();
    let attacker = carol().commitment();
    let block = s
        .chain
        .mine_block_unchecked(miner().commitment(), vec![s.reg_attacker.clone()]);
    let verdict = s.chain.check(&block);
    if let Ok(fx) = &verdict {
        // What the defect means on chain today.
        let mut c = s.chain.clone();
        c.apply(&block.header, fx).unwrap();
        let (owner, target) = resolves_to(&c).unwrap();
        eprintln!(
            "QBQ-C-1: block {} registered {:?}: owner is the victim: {}, target is the attacker: {}",
            c.height(),
            std::str::from_utf8(NAME).unwrap(),
            owner == victim,
            target == attacker
        );
        let after = c.mine_block_unchecked(miner().commitment(), vec![s.reg_victim.clone()]);
        eprintln!(
            "QBQ-C-1: the victim's own registration is now: {:?}",
            c.check(&after).map(|_| ())
        );
    }
    assert!(
        verdict.is_err(),
        "a third party registered the victim's name with a target of its own choosing"
    );
}

/// The control of QBQ-C-1: the copied commitment cannot make the attacker
/// the owner, and the victim's own registration is valid.
#[test]
fn a_copied_commitment_cannot_change_the_owner() {
    let s = story();
    reject(
        &s.chain,
        vec![s.reg_attacker_as_owner.clone()],
        CoreError::Invalid("registration without a matching name commitment"),
    );
    let mut c = s.chain.clone();
    accept(&mut c, vec![s.reg_victim.clone()]);
    assert_eq!(c.height(), REG_HEIGHT);
    assert_eq!(
        resolves_to(&c),
        Some((alice().commitment(), alice().commitment()))
    );
    // Once the name is registered, the copy is useless.
    reject(
        &c,
        vec![s.reg_attacker.clone()],
        CoreError::Invalid("name is already registered"),
    );
}

/// QBQ-C-4 (informational). Specification section 9.5 as it is: a
/// `SINGLE | ANYONECANPAY` offer names no buyer. Whoever completes it first
/// owns the name; the seller is paid exactly the output she signed either
/// way. So a sale seen in the mempool can be completed by someone else, a
/// miner included, and there is no way to sell to one chosen buyer.
#[test]
fn a_sale_offer_is_open_to_whoever_completes_it_and_always_pays_the_seller() {
    let s = story();
    let mut registered = s.chain.clone();
    accept(&mut registered, vec![s.reg_victim.clone()]);
    let seller = alice().commitment();
    let paid = |c: &MemChain, tx: &Transaction| {
        let o = OutPoint {
            txid: tx.txid(),
            index: 0,
        };
        c.utxos[&o].output == pay(PRICE, seller)
    };

    // The intended buyer.
    let mut by_bob = registered.clone();
    accept(&mut by_bob, vec![s.sale_bob.clone()]);
    assert_eq!(
        resolves_to(&by_bob),
        Some((bob().commitment(), bob().commitment()))
    );
    assert!(paid(&by_bob, &s.sale_bob));

    // Somebody else, with the seller's witness taken from bob's transaction.
    assert_eq!(s.sale_carol.witnesses[0], s.sale_bob.witnesses[0]);
    let mut by_carol = registered.clone();
    accept(&mut by_carol, vec![s.sale_carol.clone()]);
    assert_eq!(
        resolves_to(&by_carol),
        Some((carol().commitment(), carol().commitment()))
    );
    assert!(paid(&by_carol, &s.sale_carol));
    // The intended buyer's transaction is dead then; his funds are untouched.
    reject(&by_carol, vec![s.sale_bob.clone()], CoreError::MissingInput);
    assert!(by_carol.utxos.contains_key(&fixture().out("b_main").0));

    // The seller's signature covers her output: paying her one qubit less
    // voids it, whoever completes the transaction.
    let mut cheaper = s.sale_carol.clone();
    cheaper.outputs[0] = pay(PRICE - 1, seller);
    reject(
        &registered,
        vec![cheaper],
        CoreError::Invalid("invalid authorization"),
    );
}
