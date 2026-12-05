// Derived from Genoryn Krypton (krypton-core/tests/chain.rs); see NOTICE.

//! Block-level tests of authorization and spending: every case is a real
//! mined devnet block offered to `check_block`.
//!
//! * positive paths: the block is accepted and applied, and the supply
//!   invariant holds;
//! * negative paths: the block is rejected with the expected error and the
//!   state digest is unchanged.

mod common;

// Further block-level tests that share the fixture (and so this test binary).
#[path = "chain_parts/names.rs"]
mod names;
#[path = "chain_parts/network.rs"]
mod network;
#[path = "chain_parts/vectors.rs"]
mod vectors;

use common::*;
use qubiqoin_core::consensus::{TxOverlay, check_tx, check_tx_full};
use qubiqoin_core::emission::MAX_SUPPLY;
use qubiqoin_core::mmr::{MemMmr, MmrNode};
use qubiqoin_core::reward;
use qubiqoin_core::testutil::{MemChain, pay};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::Block;
use qubiqoin_core::{CoreError, Network, emission};

const BAD_AUTH: CoreError = CoreError::Invalid("invalid authorization");

fn m() -> [u8; 32] {
    miner().commitment()
}

// ---------------------------------------------------------------------------
// The fixture itself
// ---------------------------------------------------------------------------

#[test]
fn fixture_chain_is_sound() {
    let f = fixture();
    assert_eq!(f.before.height(), 40);
    assert_eq!(f.chain.height(), 41);
    f.chain.check_supply().unwrap();
    assert_eq!(
        emission::issued_through(41) as u128,
        f.chain.pool as u128 + f.chain.account_value() + f.chain.utxo_value()
    );
    // Every funded output is in the unspent set, created at height 41.
    for (name, (o, out)) in &f.outs {
        let u = &f.chain.utxos[o];
        assert_eq!((&u.output, u.height, u.reward), (out, 41, false), "{name}");
    }
    // The chain undoes, block by block, to the genesis state.
    let genesis = MemChain::new(Network::Devnet);
    assert_eq!(genesis.domain, f.domain);
    let mut c = f.chain.clone();
    let mut digests = vec![c.state_digest()];
    while c.undo().is_some() {
        c.check_supply().unwrap();
        digests.push(c.state_digest());
    }
    assert_eq!(digests.last(), Some(&genesis.state_digest()));
    assert_eq!(digests.len(), 42);
    assert_eq!(digests[1], f.before.state_digest());
}

// ---------------------------------------------------------------------------
// E. Positive paths
// ---------------------------------------------------------------------------

#[test]
fn e_single_owner_payment() {
    let f = fixture();
    let mut c = f.chain.clone();
    let before = c.state_digest();
    let fx = accept(&mut c, vec![f.s.single.clone()]);
    assert_ne!(c.state_digest(), before);
    assert_eq!(fx.fees, FEE);
    assert_eq!(fx.spent.len(), 1);
    assert_eq!(fx.spent[0].0, f.out("a_pay").0);
    // carol and alice hold the two outputs; the spent one is gone.
    let txid = f.s.single.txid();
    assert!(!c.utxos.contains_key(&f.out("a_pay").0));
    let o0 = &c.utxos[&OutPoint { txid, index: 0 }];
    assert_eq!(o0.output, pay(6 * COIN, carol().commitment()));
    assert_eq!((o0.height, o0.reward), (42, false));
    assert_eq!(
        c.utxos[&OutPoint { txid, index: 1 }].output,
        pay(4 * COIN - FEE, alice().commitment())
    );
    // The filter finds both parties and the spent commitment.
    let filter = qubiqoin_core::filter::Filter::decode(&fx.filter).unwrap();
    let prev = c.headers[41].hash();
    for who in [alice().commitment(), carol().commitment()] {
        assert!(filter.matches(&prev, 42, &who));
    }
    assert!(!filter.matches(&prev, 42, &dave().commitment()));
    // Undo restores the state exactly.
    c.undo().unwrap();
    assert_eq!(c.state_digest(), before);
}

#[test]
fn e_multisig_two_of_three() {
    let f = fixture();
    for (a, b) in [("alice", "bob"), ("alice", "carol"), ("bob", "carol")] {
        let mut c = f.chain.clone();
        let tx = f.multi_by(a, b);
        assert_eq!(tx.witnesses[0].auths.len(), 2);
        let fx = accept(&mut c, vec![tx.clone()]);
        assert_eq!(fx.spent[0].0, f.out("multisig").0);
        assert_eq!(
            c.utxos[&OutPoint {
                txid: tx.txid(),
                index: 0
            }]
                .output,
            pay(5 * COIN - FEE, dave().commitment())
        );
    }
    // The three spends are the same transaction with different witnesses.
    let ids: Vec<_> = [("alice", "bob"), ("alice", "carol"), ("bob", "carol")]
        .iter()
        .map(|(a, b)| f.multi_by(a, b).ids())
        .collect();
    assert!(ids.iter().all(|i| i.txid == ids[0].txid));
    assert_ne!(ids[0].wtxid, ids[1].wtxid);
    assert_ne!(ids[1].wtxid, ids[2].wtxid);
}

#[test]
fn e_timelock_at_exactly_the_unlock_height() {
    let f = fixture();
    // The block at lock_height - 1 may not spend it.
    let early = at(&f.chain, f.lock_height - 2);
    reject(
        &early,
        vec![f.s.lock.clone()],
        CoreError::Invalid("branch is locked until a later height"),
    );
    // The block at exactly lock_height may.
    let mut c = at(&f.chain, f.lock_height - 1);
    accept(&mut c, vec![f.s.lock.clone()]);
    assert_eq!(c.height(), f.lock_height);
    assert!(!c.utxos.contains_key(&f.out("lock").0));
}

#[test]
fn e_timelock_by_median_time_past() {
    let f = fixture();
    // The tip at height 48 has median-time-past = timestamp of block 43.
    let early = at(&f.chain, 48);
    assert_eq!(early.mtp() + 60, f.lock_time);
    reject(
        &early,
        vec![f.s.time.clone()],
        CoreError::Invalid("branch is locked until a later time"),
    );
    let mut c = at(&f.chain, 49);
    assert_eq!(c.mtp(), f.lock_time);
    accept(&mut c, vec![f.s.time.clone()]);
    assert!(!c.utxos.contains_key(&f.out("time").0));
}

#[test]
fn e_inheritance_owner_branch_then_heir_branch() {
    let f = fixture();
    // The owner can spend at once.
    let mut c = f.chain.clone();
    accept(&mut c, vec![f.s.owner.clone()]);
    assert_eq!(
        c.utxos[&OutPoint {
            txid: f.s.owner.txid(),
            index: 0
        }]
            .output,
        pay(5 * COIN - FEE, alice().commitment())
    );
    // The heir cannot spend what the owner already spent.
    reject(&at(&c, 60), vec![f.s.heir.clone()], CoreError::MissingInput);

    // If the owner does nothing, the heir can spend once the output is
    // `older` blocks old: created at 41, so from height 47.
    let unlock = f.funding_height + f.older as u64;
    for tip in [f.funding_height, unlock - 2] {
        reject(
            &at(&f.chain, tip),
            vec![f.s.heir.clone()],
            CoreError::Invalid("spent output is not old enough for this branch"),
        );
    }
    let mut c = at(&f.chain, unlock - 1);
    accept(&mut c, vec![f.s.heir.clone()]);
    assert_eq!(c.height(), unlock);
    assert_eq!(
        c.utxos[&OutPoint {
            txid: f.s.heir.txid(),
            index: 0
        }]
            .output,
        pay(5 * COIN - FEE, bob().commitment())
    );
    // The owner branch still works later, on a chain where the heir waited.
    let mut c = at(&f.chain, unlock + 10);
    accept(&mut c, vec![f.s.owner.clone()]);
}

#[test]
fn e_htlc_claim_with_preimage_and_refund_after_timeout() {
    let f = fixture();
    // Claim: the recipient, with the preimage, at any height.
    let mut c = f.chain.clone();
    assert_eq!(f.s.claim.witnesses[0].preimage, Some(f.preimage));
    accept(&mut c, vec![f.s.claim.clone()]);
    assert_eq!(
        c.utxos[&OutPoint {
            txid: f.s.claim.txid(),
            index: 0
        }]
            .output,
        pay(5 * COIN - FEE, bob().commitment())
    );
    // After a claim there is nothing to refund.
    reject(
        &at(&c, f.refund_height),
        vec![f.s.refund.clone()],
        CoreError::MissingInput,
    );
    // Refund: the owner, from the refund height.
    let mut c = at(&f.chain, f.refund_height - 1);
    assert_eq!(f.s.refund.witnesses[0].preimage, None);
    accept(&mut c, vec![f.s.refund.clone()]);
    assert_eq!(c.height(), f.refund_height);
    // A claim is still possible after the timeout as long as no refund was made.
    let mut c = at(&f.chain, f.refund_height + 5);
    accept(&mut c, vec![f.s.claim.clone()]);
}

#[test]
fn e_single_anyonecanpay_input_completed_by_a_second_party() {
    let f = fixture();
    let tx = &f.s.acp;
    assert_eq!(tx.witnesses[0].auths[0].sighash_flag, 0x83);
    assert_eq!(tx.witnesses[1].auths[0].sighash_flag, 0x01);
    let mut c = f.chain.clone();
    let fx = accept(&mut c, vec![tx.clone()]);
    assert_eq!(fx.fees, FEE);
    assert_eq!(fx.spent.len(), 2);
    // alice signed only her input and output 0: bob may not lower output 0.
    let mut lowered = tx.clone();
    lowered.outputs[0] = pay(3 * COIN, alice().commitment());
    reject(&f.chain, vec![lowered], BAD_AUTH);
    // ... nor redirect it.
    let mut redirected = tx.clone();
    redirected.outputs[0] = pay(4 * COIN, bob().commitment());
    reject(&f.chain, vec![redirected], BAD_AUTH);
    // bob signed everything: nobody may change his output either.
    let mut changed = tx.clone();
    changed.outputs[1] = pay(26 * COIN - FEE, carol().commitment());
    reject(&f.chain, vec![changed], BAD_AUTH);
}

#[test]
fn e_spending_a_matured_reward_output() {
    let f = fixture();
    // Created at height 40, maturity 2: not in block 41, yes in block 42.
    let u = &f.before.utxos[&f.reward.0];
    assert!(u.reward);
    assert_eq!(u.height, 40);
    assert_eq!(f.before.params.reward_maturity, 2);
    reject(
        &f.before,
        vec![f.s.reward.clone()],
        CoreError::Invalid("reward output is not mature"),
    );
    let mut c = at(&f.before, 41);
    let fx = accept(&mut c, vec![f.s.reward.clone()]);
    assert_eq!(c.height(), 42);
    assert_eq!(fx.spent, vec![(f.reward.0, u.clone())]);
    // The funding transaction of the fixture spent seven matured rewards.
    assert_eq!(f.funding.inputs.len(), 7);
    for i in &f.funding.inputs {
        let r = &f.before.utxos[i];
        assert!(r.reward && r.height + 2 <= 41);
    }
}

#[test]
fn e_two_dependent_transactions_in_one_block() {
    let f = fixture();
    let mut c = f.chain.clone();
    let fx = accept(&mut c, vec![f.s.single.clone(), f.s.dep.clone()]);
    assert_eq!(fx.fees, 2 * FEE);
    // The output created and spent inside the block appears in neither list.
    let inner = OutPoint {
        txid: f.s.single.txid(),
        index: 0,
    };
    assert_eq!(fx.spent.len(), 1);
    assert_eq!(fx.spent[0].0, f.out("a_pay").0);
    assert!(fx.created.iter().all(|(o, _)| *o != inner));
    assert!(!c.utxos.contains_key(&inner));
    assert_eq!(
        c.utxos[&OutPoint {
            txid: f.s.dep.txid(),
            index: 0
        }]
            .output,
        pay(6 * COIN - FEE, dave().commitment())
    );
    // It is still a filter element: carol's commitment was paid and spent.
    let filter = qubiqoin_core::filter::Filter::decode(&fx.filter).unwrap();
    assert!(filter.matches(&c.headers[41].hash(), 42, &carol().commitment()));
    // In the other order the first transaction spends an output that does
    // not exist yet.
    reject(
        &f.chain,
        vec![f.s.dep.clone(), f.s.single.clone()],
        CoreError::MissingInput,
    );
    // The dependent transaction alone has nothing to spend.
    reject(&f.chain, vec![f.s.dep.clone()], CoreError::MissingInput);
    // Undo and redo.
    let after = c.state_digest();
    let header = c.undo().unwrap();
    assert_eq!(c.state_digest(), f.chain.state_digest());
    c.apply(&header, &fx).unwrap();
    assert_eq!(c.state_digest(), after);
}

// ---------------------------------------------------------------------------
// D. Authorization failures
// ---------------------------------------------------------------------------

#[test]
fn d_valid_ml_dsa_with_invalid_slh_dsa() {
    let f = fixture();
    for at_byte in [0usize, 31, 32, 14_000, 29_791] {
        let mut tx = f.s.single.clone();
        tx.witnesses[0].auths[0].slh_sig[at_byte] ^= 0x01;
        reject(&f.chain, vec![tx], BAD_AUTH);
    }
    // An all-zero SLH-DSA signature next to the valid ML-DSA signature.
    let mut tx = f.s.single.clone();
    tx.witnesses[0].auths[0].slh_sig.fill(0);
    reject(&f.chain, vec![tx], BAD_AUTH);
    // The ML-DSA signature (padded) in the SLH-DSA position.
    let mut tx = f.s.single.clone();
    let ml = tx.witnesses[0].auths[0].ml_sig.clone();
    tx.witnesses[0].auths[0].slh_sig[..4627].copy_from_slice(&ml[..]);
    reject(&f.chain, vec![tx], BAD_AUTH);
}

#[test]
fn d_valid_slh_dsa_with_invalid_ml_dsa() {
    let f = fixture();
    for at_byte in [0usize, 1, 2_300, 4_626] {
        let mut tx = f.s.single.clone();
        tx.witnesses[0].auths[0].ml_sig[at_byte] ^= 0x01;
        reject(&f.chain, vec![tx], BAD_AUTH);
    }
    let mut tx = f.s.single.clone();
    tx.witnesses[0].auths[0].ml_sig.fill(0);
    reject(&f.chain, vec![tx], BAD_AUTH);
    // Control: the untouched transaction is accepted.
    accept(&mut f.chain.clone(), vec![f.s.single.clone()]);
}

#[test]
fn d_signatures_made_for_a_different_transaction() {
    let f = fixture();
    // `single` and `single2` spend the same output of the same owner with
    // different outputs: the authorization of one does not fit the other.
    let mut tx = f.s.single.clone();
    tx.witnesses = f.s.single2.witnesses.clone();
    reject(&f.chain, vec![tx], BAD_AUTH);
    let mut tx = f.s.single2.clone();
    tx.witnesses = f.s.single.witnesses.clone();
    reject(&f.chain, vec![tx], BAD_AUTH);
    // The same authorization on a transaction that differs in one qubit.
    let mut tx = f.s.single.clone();
    tx.outputs[0] = pay(6 * COIN - 1, carol().commitment());
    reject(&f.chain, vec![tx], BAD_AUTH);
    // ... in the recipient.
    let mut tx = f.s.single.clone();
    tx.outputs[0] = pay(6 * COIN, dave().commitment());
    reject(&f.chain, vec![tx], BAD_AUTH);
    // ... with an output added (the fee pays for it).
    let mut tx = f.s.single.clone();
    tx.outputs.push(pay(1, alice().commitment()));
    reject(&f.chain, vec![tx], BAD_AUTH);
    // ... with a data output added.
    let mut tx = f.s.single.clone();
    tx.outputs.push(TxOut::Data { payload: vec![1] });
    reject(&f.chain, vec![tx], BAD_AUTH);
    // An authorization of the same owner for another of her outputs.
    let mut tx = f.s.single.clone();
    tx.inputs[0] = f.out("a_pay2").0;
    reject(&f.chain, vec![tx], BAD_AUTH);
}

#[test]
fn d_signatures_made_for_a_different_branch_of_the_same_policy() {
    let f = fixture();
    // Signed for the branch with `after_height = 1`; that spend is valid.
    assert_eq!(f.s.two_locked.witnesses[0].branch, f.two_locked);
    accept(&mut f.chain.clone(), vec![f.s.two_locked.clone()]);
    // The other branch has the same key and no condition, so everything but
    // the signature would pass; the message binds the branch.
    let mut tx = f.s.two_locked.clone();
    tx.witnesses[0].branch = f.two_plain;
    reject(&f.chain, vec![tx], BAD_AUTH);
}

#[test]
fn d_signatures_under_the_domain_of_another_network() {
    let f = fixture();
    // Byte for byte the same transaction, signed under the testnet DOMAIN.
    assert_eq!(f.s.single_testnet.txid(), f.s.single.txid());
    assert_ne!(f.s.single_testnet.wtxid(), f.s.single.wtxid());
    reject(&f.chain, vec![f.s.single_testnet.clone()], BAD_AUTH);
}

#[test]
fn d_signatures_of_one_participant_at_another_participants_key_index() {
    let f = fixture();
    let (a, b) = (f.multi_auth("alice"), f.multi_auth("bob"));
    assert!(a.key_index != b.key_index);
    // alice's bundle and signatures presented at bob's index: the bundle is
    // not the key the policy names there.
    let mut moved = a.clone();
    moved.key_index = b.key_index;
    let mut auths = vec![moved, f.multi_auth("carol")];
    auths.sort_by_key(|x| x.key_index);
    reject(
        &f.chain,
        vec![f.multi(auths)],
        CoreError::Invalid("key bundle does not match the policy"),
    );
    // bob's bundle at bob's index, but signed by alice (over the very
    // message bob would sign): the signatures do not verify under bob's keys.
    let mut auths = vec![f.s.multi_alice_as_bob.clone(), f.multi_auth("carol")];
    auths.sort_by_key(|x| x.key_index);
    reject(&f.chain, vec![f.multi(auths)], BAD_AUTH);
    // alice signing twice, once as herself and once as bob.
    let mut auths = vec![a, f.s.multi_alice_as_bob.clone()];
    auths.sort_by_key(|x| x.key_index);
    reject(&f.chain, vec![f.multi(auths)], BAD_AUTH);
}

#[test]
fn d_ml_dsa_signatures_of_one_set_with_slh_dsa_signatures_of_another() {
    let f = fixture();
    // ML-DSA signatures from {alice, bob}; SLH-DSA signatures from
    // {carol, bob}: at alice's index the ML-DSA half is alice's valid
    // signature and the SLH-DSA half is carol's valid signature over the
    // same message.
    let mut mixed = f.multi_auth("alice");
    mixed.slh_sig = f.s.multi_carol_for_alice.slh_sig.clone();
    let mut auths = vec![mixed, f.multi_auth("bob")];
    auths.sort_by_key(|x| x.key_index);
    reject(&f.chain, vec![f.multi(auths)], BAD_AUTH);
    // The mirror image: carol's ML-DSA half with alice's SLH-DSA half.
    let mut mixed = f.multi_auth("alice");
    mixed.ml_sig = f.s.multi_carol_for_alice.ml_sig.clone();
    let mut auths = vec![mixed, f.multi_auth("bob")];
    auths.sort_by_key(|x| x.key_index);
    reject(&f.chain, vec![f.multi(auths)], BAD_AUTH);
    // A bundle built from alice's ML-DSA key and carol's SLH-DSA key, under
    // which both halves would verify, is not a key of the policy.
    let mut hybrid = f.multi_auth("alice");
    hybrid.slh_sig = f.s.multi_carol_for_alice.slh_sig.clone();
    let carol_bundle = carol().bundle.to_bytes();
    hybrid.key_bundle[1 + 2592..].copy_from_slice(&carol_bundle[1 + 2592..]);
    let mut auths = vec![hybrid, f.multi_auth("bob")];
    auths.sort_by_key(|x| x.key_index);
    reject(
        &f.chain,
        vec![f.multi(auths)],
        CoreError::Invalid("key bundle does not match the policy"),
    );
    // Whole authorizations of two different pairs do not combine into more
    // than one spend either: each pair alone is a valid 2-of-3 (see
    // `e_multisig_two_of_three`).
}

#[test]
fn d_fewer_than_k_authorizations() {
    let f = fixture();
    for who in ["alice", "bob", "carol"] {
        reject(
            &f.chain,
            vec![f.multi(vec![f.multi_auth(who)])],
            CoreError::Invalid("wrong number of authorizations"),
        );
    }
    reject(
        &f.chain,
        vec![f.multi(vec![])],
        CoreError::Invalid("wrong number of authorizations"),
    );
}

#[test]
fn d_more_than_k_authorizations() {
    let f = fixture();
    // Three valid authorizations where the policy asks for exactly two.
    let mut auths = vec![
        f.multi_auth("alice"),
        f.multi_auth("bob"),
        f.multi_auth("carol"),
    ];
    auths.sort_by_key(|x| x.key_index);
    let tx = f.multi(auths);
    assert_eq!(Transaction::from_bytes(&tx.to_bytes()).unwrap(), tx);
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("wrong number of authorizations"),
    );
    // A single-owner spend with its authorization twice.
    let mut tx = f.s.single.clone();
    let a = tx.witnesses[0].auths[0].clone();
    tx.witnesses[0].auths.push(a);
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("wrong number of authorizations"),
    );
}

#[test]
fn d_duplicate_or_unordered_key_index() {
    let f = fixture();
    let (a, b) = (f.multi_auth("alice"), f.multi_auth("bob"));
    // The same valid authorization twice.
    reject(
        &f.chain,
        vec![f.multi(vec![a.clone(), a.clone()])],
        CoreError::Invalid("key indexes not strictly ascending"),
    );
    // Two valid authorizations in descending order.
    let (lo, hi) = if a.key_index < b.key_index {
        (a, b)
    } else {
        (b, a)
    };
    reject(
        &f.chain,
        vec![f.multi(vec![hi.clone(), lo.clone()])],
        CoreError::Invalid("key indexes not strictly ascending"),
    );
    // A key index the branch does not have.
    let mut out_of_range = hi.clone();
    out_of_range.key_index = 3;
    reject(
        &f.chain,
        vec![f.multi(vec![lo.clone(), out_of_range])],
        CoreError::Invalid("key index out of range"),
    );
    let mut far = hi;
    far.key_index = 255;
    reject(
        &f.chain,
        vec![f.multi(vec![lo, far])],
        CoreError::Invalid("key index out of range"),
    );
}

#[test]
fn d_key_bundle_with_another_profile() {
    let f = fixture();
    for profile in [0x00u8, 0x02, 0x03, 0xff] {
        let mut tx = f.s.single.clone();
        tx.witnesses[0].auths[0].key_bundle[0] = profile;
        // Refused by validation of the block in memory ...
        reject(
            &f.chain,
            vec![tx.clone()],
            CoreError::Invalid("unknown key profile"),
        );
        // ... and such a transaction does not even decode.
        assert_eq!(
            Transaction::from_bytes(&tx.to_bytes()),
            Err(CoreError::Decode("unknown key profile"))
        );
    }
}

#[test]
fn d_htlc_preimage_without_the_recipients_authorization() {
    let f = fixture();
    // The correct preimage and no authorization at all.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].auths.clear();
    // The bytes are a well-formed transaction (n_auth = 0 has an encoding) ...
    let bytes = tx.to_bytes();
    assert_eq!(Transaction::from_bytes(&bytes).unwrap(), tx);
    assert_eq!(tx.witnesses[0].preimage, Some(f.preimage));
    // ... which input validation refuses: every branch needs exactly k >= 1.
    reject(
        &f.chain,
        vec![tx.clone()],
        CoreError::Invalid("wrong number of authorizations"),
    );
    // The same through the mempool entry point.
    let ctx = f.chain.tx_context();
    assert_eq!(
        check_tx(&ctx, &f.chain, &TxOverlay::new(), &tx).map(|_| ()),
        inv("wrong number of authorizations")
    );
    // The preimage with somebody else's valid-looking key: not a key of the branch.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].auths = vec![unsigned_auth(carol(), 0, 0x01)];
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("key bundle does not match the policy"),
    );
    // The preimage with the recipient's key bundle but no valid signature.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].auths = vec![unsigned_auth(bob(), 0, 0x01)];
    reject(&f.chain, vec![tx], BAD_AUTH);
    // No policy can be written whose branch needs no signature.
    use qubiqoin_core::policy::Policy;
    let mut policy_bytes = f.htlc.policy.encode();
    // Branch 0 starts at offset 2: flags, k, n.
    policy_bytes[3] = 0;
    assert!(Policy::decode(&policy_bytes).is_err());
}

#[test]
fn d_recipient_authorization_with_a_wrong_preimage() {
    let f = fixture();
    let mut wrong = f.preimage;
    wrong[0] ^= 1;
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].preimage = Some(wrong);
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("wrong hash lock preimage"),
    );
    // The hash lock itself is not a preimage of itself.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].preimage = f.htlc.policy.branch(f.htlc.claim_branch).unwrap().hashlock;
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("wrong hash lock preimage"),
    );
    // No preimage at all.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].preimage = None;
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("missing hash lock preimage"),
    );
    // A preimage on the branch that has no hash lock.
    let mut tx = f.s.refund.clone();
    tx.witnesses[0].preimage = Some(f.preimage);
    reject(
        &at(&f.chain, f.refund_height),
        vec![tx],
        CoreError::Invalid("preimage for a branch without a hash lock"),
    );
}

#[test]
fn d_refund_branch_before_its_height() {
    let f = fixture();
    for tip in [f.funding_height, f.refund_height - 2] {
        reject(
            &at(&f.chain, tip),
            vec![f.s.refund.clone()],
            CoreError::Invalid("branch is locked until a later height"),
        );
    }
}

#[test]
fn d_refund_after_its_height_signed_by_the_wrong_party() {
    let f = fixture();
    let c = at(&f.chain, f.refund_height + 3);
    // bob's own bundle on the refund branch: not the branch's key.
    let mut tx = f.s.refund.clone();
    tx.witnesses[0].auths = vec![f.s.claim.witnesses[0].auths[0].clone()];
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("key bundle does not match the policy"),
    );
    // alice's bundle, bob's signatures over the refund message.
    let mut tx = f.s.refund.clone();
    tx.witnesses[0].auths = vec![f.s.refund_bob_as_alice.clone()];
    reject(&c, vec![tx], BAD_AUTH);
    // bob's claim authorization moved to the refund branch.
    let mut tx = f.s.claim.clone();
    tx.witnesses[0].branch = f.htlc.refund_branch;
    tx.witnesses[0].preimage = None;
    reject(
        &c,
        vec![tx],
        CoreError::Invalid("key bundle does not match the policy"),
    );
    // Control: alice's refund is valid here.
    accept(&mut c.clone(), vec![f.s.refund.clone()]);
}

#[test]
fn d_spending_the_same_outpoint_twice() {
    let f = fixture();
    // Twice in one transaction.
    let mut tx = f.s.single.clone();
    let (i, w) = (tx.inputs[0], tx.witnesses[0].clone());
    tx.inputs.push(i);
    tx.witnesses.push(w);
    reject(
        &f.chain,
        vec![tx.clone()],
        CoreError::Invalid("duplicate input"),
    );
    assert_eq!(
        Transaction::from_bytes(&tx.to_bytes()),
        Err(CoreError::Decode("duplicate input"))
    );
    // Twice in one block: the same transaction twice, and two different
    // valid transactions.
    reject(
        &f.chain,
        vec![f.s.single.clone(), f.s.single.clone()],
        CoreError::DoubleSpend,
    );
    reject(
        &f.chain,
        vec![f.s.single.clone(), f.s.single2.clone()],
        CoreError::DoubleSpend,
    );
    reject(
        &f.chain,
        vec![f.s.single2.clone(), f.s.single.clone()],
        CoreError::DoubleSpend,
    );
    // In two consecutive blocks.
    let mut c = f.chain.clone();
    accept(&mut c, vec![f.s.single.clone()]);
    reject(&c, vec![f.s.single2.clone()], CoreError::MissingInput);
    reject(&c, vec![f.s.single.clone()], CoreError::MissingInput);
    // And many blocks later.
    reject(
        &at(&c, 60),
        vec![f.s.single2.clone()],
        CoreError::MissingInput,
    );
    // Each of the two is valid on its own.
    accept(&mut f.chain.clone(), vec![f.s.single2.clone()]);
}

#[test]
fn d_outputs_exceeding_inputs_and_value_overflow() {
    let f = fixture();
    let a = alice().commitment();
    // One qubit more than the input holds.
    let mut tx = f.s.single.clone();
    tx.outputs = vec![pay(10 * COIN + 1, a)];
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("outputs exceed inputs"),
    );
    // Exactly the input value (fee 0) is not rejected for its value: the
    // signature is what fails, since the outputs changed.
    let mut tx = f.s.single.clone();
    tx.outputs = vec![pay(10 * COIN, a)];
    reject(&f.chain, vec![tx], BAD_AUTH);
    // Values above the maximum supply.
    for value in [MAX_SUPPLY + 1, u64::MAX / 2, u64::MAX] {
        let mut tx = f.s.single.clone();
        tx.outputs = vec![pay(value, a)];
        reject(
            &f.chain,
            vec![tx],
            CoreError::Invalid("output value above the maximum supply"),
        );
    }
    // A sum above the maximum supply, and a sum that wraps around u64 to a
    // small number.
    let mut tx = f.s.single.clone();
    tx.outputs = vec![pay(MAX_SUPPLY, a), pay(1, a)];
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("output values above the maximum supply"),
    );
    let mut tx = f.s.single.clone();
    tx.outputs = vec![pay(MAX_SUPPLY, a); 8_785];
    assert!(MAX_SUPPLY.checked_mul(8_785).is_none());
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("output values above the maximum supply"),
    );
    // The maximum supply itself in one output: a valid value, more than the input.
    let mut tx = f.s.single.clone();
    tx.outputs = vec![pay(MAX_SUPPLY, a)];
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("outputs exceed inputs"),
    );
}

#[test]
fn d_unknown_output_kind() {
    let f = fixture();
    // A valid block with one transaction, as bytes.
    let block = f.chain.mine_block(m(), vec![], vec![f.s.single.clone()]);
    let bytes = block.to_bytes();
    f.chain.check(&Block::from_bytes(&bytes).unwrap()).unwrap();
    // Offset of the first output's kind byte: header, two counts, the
    // transaction length, version, n_in, one input, n_out.
    let kind_at = 300 + 4 + 4 + 4 + 2 + 2 + 36 + 2;
    assert_eq!(bytes[kind_at], 0);
    let digest = f.chain.state_digest();
    for kind in [4u8, 5, 0x10, 0x80, 0xff] {
        let mut bad = bytes.clone();
        bad[kind_at] = kind;
        // Such a block cannot be represented, so it cannot reach validation.
        assert_eq!(
            Block::from_bytes(&bad),
            Err(CoreError::Decode("unknown output kind"))
        );
        let mut node = f.chain.clone();
        assert_eq!(
            node.submit_bytes(&bad).map(|_| ()),
            Err(CoreError::Decode("unknown output kind"))
        );
        assert_eq!(node.state_digest(), digest);
    }
    // The untouched bytes are accepted.
    let mut node = f.chain.clone();
    node.submit_bytes(&bytes).unwrap();
    assert_ne!(node.state_digest(), digest);
}

#[test]
fn d_single_without_a_matching_output_and_undefined_flags() {
    let f = fixture();
    // The two-input transaction with one output only: input 1 has no output
    // of its own index.
    for flag in [0x03u8, 0x83] {
        let mut tx = f.s.acp.clone();
        tx.outputs.truncate(1);
        tx.witnesses[1].auths[0].sighash_flag = flag;
        reject(
            &f.chain,
            vec![tx.clone()],
            CoreError::Invalid("SINGLE without a matching output"),
        );
        assert_eq!(
            Transaction::from_bytes(&tx.to_bytes()),
            Err(CoreError::Decode("SINGLE without a matching output"))
        );
    }
    // Undefined flag values on an otherwise valid transaction.
    for flag in [0x00u8, 0x04, 0x41, 0x80, 0x84, 0xff] {
        let mut tx = f.s.single.clone();
        tx.witnesses[0].auths[0].sighash_flag = flag;
        reject(
            &f.chain,
            vec![tx.clone()],
            CoreError::Invalid("undefined sighash flag"),
        );
        assert_eq!(
            Transaction::from_bytes(&tx.to_bytes()),
            Err(CoreError::Decode("undefined sighash flag"))
        );
    }
    // A defined flag other than the one that was signed.
    for flag in [0x02u8, 0x03, 0x81, 0x82, 0x83] {
        let mut tx = f.s.single.clone();
        tx.witnesses[0].auths[0].sighash_flag = flag;
        reject(&f.chain, vec![tx], BAD_AUTH);
    }
}

#[test]
fn d_wrong_policy_or_branch_in_the_witness() {
    let f = fixture();
    // Somebody else's policy with their own valid-looking witness.
    let mut tx = f.s.single.clone();
    tx.witnesses[0] = unsigned_witness(&bob().policy(), 0, &[bob()]);
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("witness policy does not match the spent output"),
    );
    // A branch the policy does not have.
    let mut tx = f.s.single.clone();
    tx.witnesses[0].branch = 1;
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("witness selects a branch the policy does not have"),
    );
    // Policy bytes that are not a canonical policy.
    let mut tx = f.s.single.clone();
    tx.witnesses[0].policy.push(0);
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("witness policy is not a canonical policy"),
    );
    let mut tx = f.s.single.clone();
    tx.witnesses[0].policy.clear();
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("witness policy is not a canonical policy"),
    );
    // An output that does not exist.
    let mut tx = f.s.single.clone();
    tx.inputs[0].index = 99;
    reject(&f.chain, vec![tx], CoreError::MissingInput);
    // No witness for the input.
    let mut tx = f.s.single.clone();
    tx.witnesses.clear();
    reject(
        &f.chain,
        vec![tx],
        CoreError::Invalid("transaction must have one witness per input"),
    );
}

// ---------------------------------------------------------------------------
// The mempool entry points
// ---------------------------------------------------------------------------

#[test]
fn check_tx_separates_cheap_checks_from_signature_verification() {
    let f = fixture();
    let ctx = f.chain.tx_context();
    let overlay = TxOverlay::new();
    // Cheap checks pass for a transaction with a bad signature ...
    let mut bad = f.s.single.clone();
    bad.witnesses[0].auths[0].slh_sig[100] ^= 1;
    let pending = check_tx(&ctx, &f.chain, &overlay, &bad).unwrap();
    assert_eq!(pending.signature_count(), 1);
    assert_eq!(pending.effects_unverified().fee, FEE);
    // ... and verification is what refuses it.
    assert_eq!(pending.verify_signatures(&bad), Err(BAD_AUTH));
    assert_eq!(
        check_tx_full(&ctx, &f.chain, &overlay, &bad).map(|_| ()),
        Err(BAD_AUTH)
    );
    // The valid transaction verifies, and only against itself.
    let pending = check_tx(&ctx, &f.chain, &overlay, &f.s.single).unwrap();
    assert_eq!(
        pending.clone().verify_signatures(&bad),
        inv("signatures verified against another transaction")
    );
    let fx = pending.verify_signatures(&f.s.single).unwrap();
    assert_eq!(fx.txid, f.s.single.txid());
    assert_eq!(fx.spent[0].0, f.out("a_pay").0);
    assert_eq!(fx.created.len(), 2);
    // A second transaction on top of the first, through the overlay.
    let mut overlay = TxOverlay::new();
    overlay.apply(&fx).unwrap();
    let dep = check_tx_full(&ctx, &f.chain, &overlay, &f.s.dep).unwrap();
    assert_eq!(dep.spent[0].0.txid, f.s.single.txid());
    // The overlay refuses a conflicting spend and a repeated application.
    assert_eq!(
        check_tx(&ctx, &f.chain, &overlay, &f.s.single2).map(|_| ()),
        Err(CoreError::DoubleSpend)
    );
    assert_eq!(overlay.apply(&fx), Err(CoreError::DoubleSpend));
    // Without the overlay the dependent transaction has no input.
    assert_eq!(
        check_tx(&ctx, &f.chain, &TxOverlay::new(), &f.s.dep).map(|_| ()),
        Err(CoreError::MissingInput)
    );
    // The multisig spend has two authorizations to verify.
    let p = check_tx(
        &ctx,
        &f.chain,
        &TxOverlay::new(),
        &f.multi_by("alice", "carol"),
    )
    .unwrap();
    assert_eq!(p.signature_count(), 2);
}

#[test]
fn a_storage_failure_is_neither_valid_nor_invalid() {
    let f = fixture();
    let mut broken = f.chain.clone();
    let block = f.chain.mine_block(m(), vec![], vec![f.s.single.clone()]);
    f.chain.check(&block).unwrap();
    broken.fail_storage = true;
    // The same valid block: the state cannot be read, so there is no verdict.
    let r = broken.check(&block);
    assert!(matches!(r, Err(CoreError::Storage(_))), "{r:?}");
    assert!(r.unwrap_err().is_retry_later());
    let ctx = f.chain.tx_context();
    let r = check_tx(&ctx, &broken, &TxOverlay::new(), &f.s.single).map(|_| ());
    assert!(matches!(r, Err(CoreError::Storage(_))), "{r:?}");
    // A transaction spending a missing output is not "missing" either.
    let mut tx = f.s.single.clone();
    tx.inputs[0].index = 99;
    let r = check_tx(&ctx, &broken, &TxOverlay::new(), &tx).map(|_| ());
    assert!(matches!(r, Err(CoreError::Storage(_))), "{r:?}");
    // A share needs the state too.
    let share = f.chain.share(m(), 77);
    let block = f.chain.mine_block(m(), vec![share], vec![]);
    assert_eq!(block.shares.len(), 1);
    f.chain.check(&block).unwrap();
    assert!(matches!(broken.check(&block), Err(CoreError::Storage(_))));
}

// ---------------------------------------------------------------------------
// Headers, shares and rewards (ported from upstream tests/chain.rs)
// ---------------------------------------------------------------------------

#[test]
fn proportional_rewards_on_devnet_blocks() {
    let mut chain = MemChain::new(Network::Devnet);
    let finder = [0x77; 32];
    let sharer = [0x78; 32];
    let mut mmr = MemMmr::default();
    mmr.push(MmrNode::leaf(&chain.tip().hash(), chain.tip().difficulty));
    let mut minted = 0u64;
    let mut paid: std::collections::HashMap<[u8; 32], u64> = Default::default();
    let mut leftover: Option<qubiqoin_core::BlockHeader> = None;

    for height in 1..=14u64 {
        assert_eq!(chain.mmr.root(), mmr.root());
        // The second miner finds three shares on this parent.
        let mut shares: Vec<_> = (0..3u64)
            .map(|i| chain.share(sharer, (height << 8) | i))
            .collect();
        for s in &shares {
            qubiqoin_core::consensus::check_share_pow(&chain.pow, s).unwrap();
        }
        // One share from an earlier block arrives late: still creditable in the window.
        if let Some(s) = leftover.take() {
            shares.push(s);
        }
        let block = chain.mine_block(finder, shares.clone(), vec![]);
        assert_eq!(block.shares.len(), shares.len(), "all shares includable");
        let fx = chain.check(&block).expect("valid block");

        // Tampering must fail: payouts, filter hash, share order, forged share, bad PoW.
        let rejected = |b: &Block| chain.check(b).is_err();
        let remine = |mut b: Block| {
            b.header.share_root = reward::share_root(&b.shares);
            chain.mine(&mut b.header);
            b
        };
        let mut bad = block.clone();
        bad.header.payout_digest[0] ^= 1;
        assert_eq!(chain.check(&remine(bad)), inv("wrong payouts"));
        let mut bad = block.clone();
        bad.header.filter_hash[0] ^= 1;
        assert_eq!(chain.check(&remine(bad)), inv("wrong filter hash"));
        let mut bad = block.clone();
        bad.header.tx_root[0] ^= 1;
        assert_eq!(
            chain.check(&remine(bad)),
            inv("block commitments do not match body")
        );
        let mut bad = block.clone();
        bad.header.witness_root[0] ^= 1;
        assert_eq!(
            chain.check(&remine(bad)),
            inv("block commitments do not match body")
        );
        let mut bad = block.clone();
        bad.header.mmr_root[0] ^= 1;
        assert_eq!(chain.check(&remine(bad)), inv("wrong MMR root"));
        let mut bad = block.clone();
        bad.shares.swap(0, 1);
        assert_eq!(
            chain.check(&remine(bad)),
            inv("shares must be strictly ordered by hash")
        );
        let mut bad = block.clone();
        let dup = bad.shares[0].clone();
        bad.shares.push(dup);
        assert!(rejected(&remine(bad)));
        // A share left out of the body: the share root no longer matches.
        let mut bad = block.clone();
        bad.shares.pop();
        chain.mine(&mut bad.header);
        assert_eq!(
            chain.check(&bad),
            inv("block commitments do not match body")
        );
        // Re-pointing a share to another owner voids its proof of work (devnet's share
        // target is so easy that some forgeries pass by luck; skip those).
        let mut bad = block.clone();
        bad.shares[0].miner = finder;
        while qubiqoin_core::consensus::check_share_pow(&chain.pow, &bad.shares[0]).is_ok() {
            bad.shares[0].timestamp += 1;
        }
        bad.shares.sort_by_key(|s| s.hash());
        assert!(
            rejected(&remine(bad)),
            "a share's owner is bound by its proof of work"
        );
        let mut bad = block.clone();
        bad.header.nonce = bad.header.nonce.wrapping_add(1);
        while chain.pow.verify(
            bad.header.height,
            &bad.header.pow_hash(),
            bad.header.nonce,
            bad.header.difficulty,
        ) {
            bad.header.nonce += 1;
        }
        assert_eq!(chain.check(&bad), inv("insufficient proof of work"));
        // Too far in the future: not invalid, to be tried again later.
        assert_eq!(
            chain.check_at(&block, block.header.timestamp - 10_000),
            Err(CoreError::Future)
        );
        assert!(CoreError::Future.is_retry_later());
        assert_eq!(
            chain.check_at(&block, block.header.timestamp - 301),
            Err(CoreError::Future)
        );
        assert!(chain.check_at(&block, block.header.timestamp - 300).is_ok());
        // A future timestamp does not hide another fault.
        let mut bad = block.clone();
        bad.header.nonce = bad.header.nonce.wrapping_add(1);
        while chain.pow.verify(
            bad.header.height,
            &bad.header.pow_hash(),
            bad.header.nonce,
            bad.header.difficulty,
        ) {
            bad.header.nonce += 1;
        }
        assert_eq!(
            chain.check_at(&bad, block.header.timestamp - 10_000),
            inv("insufficient proof of work")
        );

        // Keep one share of this round to be credited by the next block.
        if height % 2 == 1 {
            leftover = Some(chain.share(sharer, (height << 8) | 99));
        }

        // Apply.
        minted += emission::subsidy(height);
        for o in &fx.reward.payouts {
            *paid.entry(o.owner).or_default() += o.value;
        }
        chain.apply(&block.header, &fx).unwrap();
        mmr.push(MmrNode::leaf(&block.hash(), block.header.difficulty));
        chain.check_supply().unwrap();
        // A credited share can never be credited again.
        let mut again = chain.template_unchecked(
            finder,
            vec![block.shares[0].clone()],
            vec![],
            chain.next_timestamp(),
        );
        chain.mine(&mut again.header);
        assert_eq!(chain.check(&again), inv("share already credited"));
    }
    let unpaid = chain.pool + chain.accounts.values().map(|a| a.amount).sum::<u64>();
    let total_paid: u64 = paid.values().sum();
    assert_eq!(
        total_paid + unpaid,
        minted,
        "every minted qubit is pooled, owed or paid"
    );
    assert!(
        paid.get(&finder).copied().unwrap_or(0) > 0,
        "block finder paid"
    );
    assert!(
        paid.get(&sharer).copied().unwrap_or(0) > 0,
        "share-only miner paid"
    );
    // Every payout is an unspent reward output of its owner.
    assert_eq!(chain.utxo_value(), total_paid as u128);
    assert!(chain.utxos.values().all(|u| u.reward));
    assert_eq!(
        chain
            .outputs_of(&finder)
            .iter()
            .map(|(_, u)| u.output.value())
            .sum::<u64>(),
        paid[&finder]
    );
}

#[test]
fn share_rules() {
    let mut chain = MemChain::new(Network::Devnet);
    let (a, b) = ([1u8; 32], [2u8; 32]);
    chain.extend_empty(a, 3);
    // A share mined on the tip at height 3 (so it has height 4).
    let s4 = chain.share(b, 1);
    assert_eq!(s4.height, 4);
    // Credited by block 4 ...
    let mut c = chain.clone();
    let blk = c.mine_block(a, vec![s4.clone()], vec![]);
    assert_eq!(blk.shares.len(), 1);
    let fx = c.accept(&blk).unwrap();
    assert_eq!(fx.shares, vec![s4.hash()]);
    assert!(c.accounts.contains_key(&b));
    // ... or by any block up to height 7 (s.height + 4 > h), not by block 8.
    // The window is 4 blocks (decision 0002); upstream's was 32.
    assert_eq!(qubiqoin_core::params::SHARE_WINDOW, 4);
    let mut c = at(&chain, 6);
    let blk = c.mine_block(a, vec![s4.clone()], vec![]);
    assert_eq!(blk.shares.len(), 1);
    c.accept(&blk).unwrap();
    let c = at(&chain, 7);
    let mut blk = c.template_unchecked(a, vec![s4.clone()], vec![], c.next_timestamp());
    c.mine(&mut blk.header);
    assert_eq!(c.check(&blk), inv("share outside the inclusion window"));
    // The main-chain block itself is not a share.
    let c = at(&chain, 4);
    let main4 = c.headers[4].clone();
    let mut blk = c.template_unchecked(a, vec![main4], vec![], c.next_timestamp());
    c.mine(&mut blk.header);
    assert_eq!(c.check(&blk), inv("main-chain blocks are not shares"));
    // A share from the future, and a share of height 0.
    let mut future = s4.clone();
    future.height = 9;
    let mut blk = chain.template_unchecked(a, vec![future], vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(chain.check(&blk), inv("share outside the inclusion window"));
    let mut zero = s4.clone();
    zero.height = 0;
    let mut blk = chain.template_unchecked(a, vec![zero], vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(chain.check(&blk), inv("share outside the inclusion window"));
    // A share built on another parent.
    let mut other = s4.clone();
    other.prev[0] ^= 1;
    let mut blk = chain.template_unchecked(a, vec![other], vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(chain.check(&blk), inv("share does not build on the parent"));
    // A share with an unsupported version.
    let mut v2 = s4.clone();
    v2.version = 2;
    let mut blk = chain.template_unchecked(a, vec![v2], vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(chain.check(&blk), inv("unsupported share version"));
    assert!(Block::from_bytes(&blk.to_bytes()).is_err());
    // A header that meets the share context but has no share proof of work.
    let mut weak = s4.clone();
    loop {
        weak.nonce = weak.nonce.wrapping_add(1);
        if qubiqoin_core::consensus::check_share_pow(&chain.pow, &weak).is_err() {
            break;
        }
    }
    let mut blk = chain.template_unchecked(a, vec![weak], vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(
        chain.check(&blk),
        inv("share has insufficient proof of work")
    );
    // More than 256 shares.
    let many: Vec<_> = (0..257u64).map(|i| chain.share(b, 1000 + i)).collect();
    let mut sorted = many.clone();
    sorted.sort_by_key(|s| s.hash());
    let mut blk = chain.template_unchecked(a, sorted.clone(), vec![], chain.next_timestamp());
    chain.mine(&mut blk.header);
    assert_eq!(chain.check(&blk), inv("too many shares"));
    assert_eq!(
        Block::from_bytes(&blk.to_bytes()),
        Err(CoreError::Decode("too many shares"))
    );
    // Exactly 256 are fine; the template keeps 256 of 257.
    let mut c = chain.clone();
    let blk = c.mine_block(a, many, vec![]);
    assert_eq!(blk.shares.len(), 256);
    c.accept(&blk).unwrap();
    c.check_supply().unwrap();
}

#[test]
fn header_rules() {
    let chain = at(&MemChain::new(Network::Devnet), 15);
    let a = [1u8; 32];
    let good = chain.mine_block(a, vec![], vec![]);
    chain.check(&good).unwrap();
    let remined = |f: &dyn Fn(&mut Block)| {
        let mut b = good.clone();
        f(&mut b);
        chain.mine(&mut b.header);
        chain.check(&b)
    };
    // Version: the low 16 bits must be 1; signal bits are free.
    assert_eq!(
        remined(&|b| b.header.version = 2).map(|_| ()),
        inv("unsupported header version")
    );
    assert_eq!(
        remined(&|b| b.header.version = 0x0001_0000).map(|_| ()),
        inv("unsupported header version")
    );
    assert!(remined(&|b| b.header.version = 0xabcd_0001).is_ok());
    // Height and parent.
    assert_eq!(
        remined(&|b| b.header.height += 1).map(|_| ()),
        inv("header does not extend its parent")
    );
    assert_eq!(
        remined(&|b| b.header.prev[5] ^= 1).map(|_| ()),
        inv("header does not extend its parent")
    );
    // Timestamp: strictly after the median of the last eleven (rule 2) and
    // not below the parent's (rule 2a).
    let mtp = chain.mtp();
    let parent = chain.tip().timestamp;
    assert!(parent > mtp + 1);
    assert_eq!(
        remined(&|b| b.header.timestamp = mtp).map(|_| ()),
        inv("timestamp not after median time past")
    );
    assert_eq!(
        remined(&|b| b.header.timestamp = mtp + 1).map(|_| ()),
        inv("timestamp below the parent's")
    );
    assert_eq!(
        remined(&|b| b.header.timestamp = parent - 1).map(|_| ()),
        inv("timestamp below the parent's")
    );
    // The same timestamp as the parent's is valid (with the difficulty that
    // solve time of 0 gives the following block).
    assert!(remined(&|b| b.header.timestamp = parent).is_ok());
    // The largest timestamp is "too early" like any other future one, at any
    // realistic clock; with the clock at the end of time it is a valid block.
    let mut last = good.clone();
    last.header.timestamp = u64::MAX;
    chain.mine(&mut last.header);
    assert_eq!(
        chain.check_at(&last, good.header.timestamp).map(|_| ()),
        Err(CoreError::Future)
    );
    assert_eq!(
        chain.check_at(&last, u64::MAX - 301).map(|_| ()),
        Err(CoreError::Future)
    );
    let mut end = chain.clone();
    let fx = end.check_at(&last, u64::MAX - 300).unwrap();
    end.apply(&last.header, &fx).unwrap();
    // Its descendants can only repeat that timestamp (rule 2a; the template
    // raises the requested one), and they are valid: the difficulty reads
    // a solve time of 0, nothing overflows.
    for _ in 0..2 {
        let mut child = end
            .template(a, vec![], vec![], good.header.timestamp + 60)
            .unwrap();
        assert_eq!(child.header.timestamp, u64::MAX);
        end.mine(&mut child.header);
        let fx = end.check_at(&child, u64::MAX).unwrap();
        end.apply(&child.header, &fx).unwrap();
    }
    // Difficulty.
    assert_eq!(
        remined(&|b| b.header.difficulty -= 1).map(|_| ()),
        inv("wrong difficulty")
    );
    assert_eq!(
        remined(&|b| b.header.difficulty += 1).map(|_| ()),
        inv("wrong difficulty")
    );
    // Any 32 bytes are a miner commitment.
    assert!(remined(&|b| b.header.miner = [0xff; 32]).is_ok());
    assert!(remined(&|b| b.header.miner = [0; 32]).is_ok());
    // The miner is inside the proof of work: changing it afterwards voids it
    // (with overwhelming probability at this difficulty; skip lucky nonces).
    let mut stolen = good.clone();
    stolen.header.miner = [9; 32];
    if !chain.pow.verify(
        16,
        &stolen.header.pow_hash(),
        stolen.header.nonce,
        stolen.header.difficulty,
    ) {
        assert_eq!(
            chain.check(&stolen).map(|_| ()),
            inv("insufficient proof of work")
        );
    }
    // Block size: a block over 4 MiB is rejected before its body is looked at.
    let mut big = good.clone();
    let filler = Transaction {
        version: 1,
        inputs: vec![OutPoint {
            txid: [1; 32],
            index: 0,
        }],
        outputs: vec![
            TxOut::Data {
                payload: vec![0; 80]
            };
            12_000
        ],
        witnesses: vec![unsigned_witness(&alice().policy(), 0, &[alice()])],
    };
    big.txs = vec![filler; 5];
    assert!(big.encoded_len() > 4_194_304);
    assert_eq!(chain.check(&big).map(|_| ()), inv("block too large"));
    assert_eq!(
        Block::from_bytes(&big.to_bytes()),
        Err(CoreError::Decode("block too large"))
    );
}
