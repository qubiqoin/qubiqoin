//! Shared fixture of the block-level tests: a devnet chain mined to height
//! 41 whose block 41 funds outputs under every standard policy, and one
//! pre-signed transaction for every spend the tests need.
//!
//! Signing takes seconds per authorization, so everything is signed once
//! (in parallel) and reused: a test clones the chain, mines the blocks it
//! needs and offers them to `check_block`.

#![allow(dead_code)]

use qubiqoin_core::consensus::BlockEffects;
use qubiqoin_core::policy::{Branch, Htlc, Inheritance, Policy};
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::testutil::{
    MemChain, SpendInput, TestWallet, auth_message_for, build_signed_tx, pay, sign_witness,
    unsigned_tx, wallet,
};
use qubiqoin_core::tx::{Auth, OutPoint, Transaction, TxOut, Witness};
use qubiqoin_core::{CoreError, Hash32, Network};
use qubiqoin_crypto::hash::sha256;
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const COIN: u64 = 100_000_000;
/// Fee of the fixture transactions: 0.1 QBQ.
pub const FEE: u64 = COIN / 10;

pub fn miner() -> &'static TestWallet {
    wallet(0)
}
pub fn alice() -> &'static TestWallet {
    wallet(1)
}
pub fn bob() -> &'static TestWallet {
    wallet(2)
}
pub fn carol() -> &'static TestWallet {
    wallet(3)
}
pub fn dave() -> &'static TestWallet {
    wallet(4)
}

pub fn inv<T>(m: &'static str) -> Result<T, CoreError> {
    Err(CoreError::Invalid(m))
}

/// An authorization with the wallet's real key bundle and all-zero
/// signatures: it passes every check except signature verification.
pub fn unsigned_auth(w: &TestWallet, key_index: u8, flag: u8) -> Auth {
    Auth {
        key_index,
        sighash_flag: flag,
        key_bundle: Box::new(w.bundle.to_bytes()),
        ml_sig: vec![0u8; 4627].into_boxed_slice().try_into().unwrap(),
        slh_sig: vec![0u8; 29792].into_boxed_slice().try_into().unwrap(),
    }
}

/// A witness for `branch` of `policy` whose authorizations carry the right
/// key bundles and no valid signatures.
pub fn unsigned_witness(policy: &Policy, branch: u8, signers: &[&TestWallet]) -> Witness {
    let b = policy.branch(branch).unwrap();
    let mut auths: Vec<Auth> = signers
        .iter()
        .map(|w| unsigned_auth(w, b.key_index(&w.key_id).unwrap(), 0x01))
        .collect();
    auths.sort_by_key(|a| a.key_index);
    Witness {
        policy: policy.encode(),
        branch,
        preimage: None,
        auths,
    }
}

/// Mines a block holding exactly `txs` on `chain` and requires
/// `check_block` to reject it with `err`, both as a block in memory and as
/// bytes from the network, leaving the state untouched.
pub fn reject(chain: &MemChain, txs: Vec<Transaction>, err: CoreError) {
    let digest = chain.state_digest();
    let block = chain.mine_block_unchecked(miner().commitment(), txs);
    assert_eq!(chain.check(&block), Err(err.clone()));
    assert_eq!(chain.state_digest(), digest, "validation changed the state");
    // As a node receives it. A block that cannot even be encoded
    // canonically fails to decode; otherwise validation gives the same error.
    let mut node = chain.clone();
    match node.submit_bytes(&block.to_bytes()) {
        Err(CoreError::Decode(_)) => {}
        Err(e) => assert_eq!(e, err),
        Ok(_) => panic!("the block was accepted from bytes"),
    }
    assert_eq!(
        node.state_digest(),
        digest,
        "a rejected block changed the state"
    );
    assert_eq!(node.height(), chain.height());
}

/// Mines a block holding exactly `txs`, submits it as bytes, requires it to
/// be accepted, and checks the supply invariant.
pub fn accept(chain: &mut MemChain, txs: Vec<Transaction>) -> BlockEffects {
    let n = txs.len();
    let block = chain.mine_block(miner().commitment(), vec![], txs);
    assert_eq!(block.txs.len(), n, "the template dropped a transaction");
    let fx = chain
        .submit_bytes(&block.to_bytes())
        .unwrap_or_else(|e| panic!("valid block rejected: {e}"));
    chain.check_supply().unwrap();
    fx
}

/// A clone of `chain` extended with empty blocks up to height `tip`.
pub fn at(chain: &MemChain, tip: u64) -> MemChain {
    let mut c = chain.clone();
    assert!(c.height() <= tip, "chain is already at {}", c.height());
    while c.height() < tip {
        c.extend(miner().commitment(), vec![]);
    }
    c
}

pub type Out = (OutPoint, TxOut);

pub struct Fixture {
    /// Tip 40: the block before the funding block.
    pub before: MemChain,
    /// Tip 41: the funding block applied.
    pub chain: MemChain,
    pub domain: Hash32,
    pub funding_height: u64,
    pub funding: Transaction,
    /// The funded outputs by role.
    pub outs: BTreeMap<&'static str, Out>,
    pub multisig: Policy,
    pub lock: Policy,
    pub lock_height: u64,
    pub time: Policy,
    pub lock_time: u64,
    pub inherit: Inheritance,
    pub older: u32,
    pub htlc: Htlc,
    pub preimage: [u8; 32],
    pub refund_height: u64,
    /// Two branches with the same key: `two_plain` has no condition,
    /// `two_locked` has `after_height = 1`.
    pub two: Policy,
    pub two_plain: u8,
    pub two_locked: u8,
    /// The miner's reward output created at height 40 (mature at 42).
    pub reward: Out,
    pub s: Signed,
}

/// Every pre-signed transaction and authorization.
pub struct Signed {
    /// alice: `a_pay` -> 6 QBQ to carol, 3.9 QBQ back to alice.
    pub single: Transaction,
    /// alice: `a_pay` -> 9.9 QBQ to bob (a conflicting spend).
    pub single2: Transaction,
    /// `single`, signed under the testnet `DOMAIN`.
    pub single_testnet: Transaction,
    /// carol: output 0 of `single` -> 5.9 QBQ to dave.
    pub dep: Transaction,
    /// The 2-of-3 spend without witnesses, and one valid authorization of
    /// each of alice, bob and carol for it.
    pub multi_base: Transaction,
    pub multi_auths: BTreeMap<&'static str, Auth>,
    /// bob's key bundle at bob's index, signed by alice (over the message
    /// for bob's key).
    pub multi_alice_as_bob: Auth,
    /// carol's signatures over the message for alice's key.
    pub multi_carol_for_alice: Auth,
    pub lock: Transaction,
    pub time: Transaction,
    pub owner: Transaction,
    pub heir: Transaction,
    pub claim: Transaction,
    pub refund: Transaction,
    /// alice's key bundle on the refund branch, signed by bob.
    pub refund_bob_as_alice: Auth,
    /// Spend of `two` signed for the branch `two_locked`.
    pub two_locked: Transaction,
    /// alice's input signed SINGLE|ANYONECANPAY, completed by bob.
    pub acp: Transaction,
    /// miner: the reward output of height 40.
    pub reward: Transaction,
}

impl Fixture {
    pub fn out(&self, name: &str) -> &Out {
        self.outs
            .get(name)
            .unwrap_or_else(|| panic!("no fixture output {name}"))
    }
    /// The 2-of-3 spend with the given authorizations, in the given order.
    pub fn multi(&self, auths: Vec<Auth>) -> Transaction {
        let mut tx = self.s.multi_base.clone();
        tx.witnesses = vec![Witness {
            policy: self.multisig.encode(),
            branch: 0,
            preimage: None,
            auths,
        }];
        tx
    }
    pub fn multi_auth(&self, who: &str) -> Auth {
        self.s.multi_auths[who].clone()
    }
    /// The 2-of-3 spend authorized by two of alice, bob and carol.
    pub fn multi_by(&self, a: &str, b: &str) -> Transaction {
        let mut auths = vec![self.multi_auth(a), self.multi_auth(b)];
        auths.sort_by_key(|x| x.key_index);
        self.multi(auths)
    }
}

pub fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(build)
}

fn build() -> Fixture {
    // Key generation for everyone, in parallel.
    (0..5u32).into_par_iter().for_each(|i| {
        wallet(i);
    });
    let m = miner().commitment();
    let (a, b, c, d) = (
        alice().commitment(),
        bob().commitment(),
        carol().commitment(),
        dave().commitment(),
    );

    // Forty blocks, each crediting a hundred shares of the miner, so that
    // most of the issuance is paid out: rewards at heights 5, 10, .., 40.
    let mut before = MemChain::new(Network::Devnet);
    for _ in 0..40 {
        let shares: Vec<_> = (0..100u64).map(|i| before.share(m, i + 1)).collect();
        let block = before.mine_block(m, shares, vec![]);
        assert_eq!(block.shares.len(), 100);
        before.accept(&block).unwrap();
        before.check_supply().unwrap();
    }
    assert_eq!(before.height(), 40);
    let domain = before.domain;
    let funding_height = 41;

    // Policies.
    let multisig = Policy::multisig(2, &[alice().key_id, bob().key_id, carol().key_id]).unwrap();
    let lock_height = funding_height + 5;
    let lock = Policy::timelock_height(1, &[alice().key_id], lock_height).unwrap();
    // The median-time-past of the tip at height 49 is the timestamp of block 44.
    let lock_time = before.params.genesis_time + 60 * 44;
    let time = Policy::timelock_time(1, &[alice().key_id], lock_time).unwrap();
    let older = 6;
    let inherit = Policy::inheritance(alice().key_id, bob().key_id, older).unwrap();
    let preimage = [0x5e; 32];
    let refund_height = funding_height + 7;
    let htlc = Policy::htlc(
        bob().key_id,
        alice().key_id,
        sha256(&preimage),
        refund_height,
    )
    .unwrap();
    let plain = Branch::threshold(1, &[alice().key_id]);
    let locked = Branch::threshold(1, &[alice().key_id]).with_after_height(1);
    let two = Policy::new(vec![plain.clone(), locked.clone()]).unwrap();
    let (two_plain, two_locked) = (
        two.branch_index(&plain).unwrap(),
        two.branch_index(&locked).unwrap(),
    );

    // The funding transaction: every mature reward of the miner.
    let rewards = before.spendable_of(&m);
    assert_eq!(rewards.len(), 7, "rewards of heights 5 to 35");
    let reward = before
        .outputs_of(&m)
        .into_iter()
        .find(|(_, u)| u.height == 40)
        .map(|(o, u)| (o, u.output))
        .expect("reward of height 40");
    let total: u64 = rewards.iter().map(|(_, u)| u.output.value()).sum();
    let plan: Vec<(&'static str, TxOut)> = vec![
        ("a_pay", pay(10 * COIN, a)),
        ("a_pay2", pay(10 * COIN, a)),
        ("a_main", pay(30 * COIN, a)),
        ("b_main", pay(20 * COIN, b)),
        ("c_main", pay(5 * COIN, c)),
        ("multisig", pay(5 * COIN, multisig.commitment())),
        ("lock", pay(5 * COIN, lock.commitment())),
        ("time", pay(5 * COIN, time.commitment())),
        ("inherit", pay(5 * COIN, inherit.policy.commitment())),
        ("htlc", pay(5 * COIN, htlc.policy.commitment())),
        ("two", pay(5 * COIN, two.commitment())),
    ];
    let planned: u64 = plan.iter().map(|(_, o)| o.value()).sum();
    assert!(
        total > planned + FEE,
        "the fixture chain paid out {total} qubit, {planned} are needed"
    );
    let mut outputs: Vec<TxOut> = plan.iter().map(|(_, o)| o.clone()).collect();
    outputs.push(pay(total - planned - FEE, m));
    let miner_policy = miner().policy();
    let inputs: Vec<SpendInput> = rewards
        .iter()
        .map(|(o, u)| SpendInput::simple(*o, u.output.clone(), &miner_policy, &[miner()]))
        .collect();
    let funding = build_signed_tx(&domain, &inputs, outputs);
    let mut chain = before.clone();
    let fx = accept(&mut chain, vec![funding.clone()]);
    assert_eq!(chain.height(), funding_height);
    assert_eq!(fx.fees, FEE);
    let txid = funding.txid();
    let outs: BTreeMap<&'static str, Out> = plan
        .iter()
        .enumerate()
        .map(|(i, (name, o))| {
            (
                *name,
                (
                    OutPoint {
                        txid,
                        index: i as u32,
                    },
                    o.clone(),
                ),
            )
        })
        .collect();
    for (o, out) in outs.values() {
        assert_eq!(chain.utxos[o].output, *out);
    }
    let out = |n: &str| outs[n].clone();

    // Everything else is signed in parallel.
    let alice_policy = alice().policy();
    let bob_policy = bob().policy();
    let carol_policy = carol().policy();
    let testnet_domain = Network::Testnet.params().domain();
    let spend = |o: &Out, p: &'static Policy, who: &[&'static TestWallet]| {
        SpendInput::simple(o.0, o.1.clone(), p, who)
    };
    // Policies must outlive the scoped threads: leak the few of them.
    let leak = |p: &Policy| -> &'static Policy { Box::leak(Box::new(p.clone())) };
    let (alice_p, bob_p, carol_p, miner_p) = (
        leak(&alice_policy),
        leak(&bob_policy),
        leak(&carol_policy),
        leak(&miner_policy),
    );
    let (lock_p, time_p, inherit_p, htlc_p, two_p) = (
        leak(&lock),
        leak(&time),
        leak(&inherit.policy),
        leak(&htlc.policy),
        leak(&two),
    );

    let single_outputs = vec![pay(6 * COIN, c), pay(4 * COIN - FEE, a)];
    let multi_base = unsigned_tx(&[out("multisig").0], vec![pay(5 * COIN - FEE, d)]);
    let multi_spent = vec![out("multisig").1];
    let multi_branch = multisig.branch(0).unwrap().clone();
    let multi_a = |key_owner: &TestWallet| {
        auth_message_for(
            &domain,
            &multi_base,
            &multi_spent,
            0,
            SighashFlag::All,
            0,
            &key_owner.key_id,
        )
    };
    let index_of = |w: &TestWallet| multi_branch.key_index(&w.key_id).unwrap();
    let refund_base = unsigned_tx(&[out("htlc").0], vec![pay(5 * COIN - FEE, a)]);
    let refund_spent = vec![out("htlc").1];

    let mut single = None;
    let mut single2 = None;
    let mut single_testnet = None;
    let mut dep = None;
    let mut multi_auths: BTreeMap<&'static str, Auth> = BTreeMap::new();
    let mut multi_alice_as_bob = None;
    let mut multi_carol_for_alice = None;
    let mut lock_tx = None;
    let mut time_tx = None;
    let mut owner = None;
    let mut heir = None;
    let mut claim = None;
    let mut refund = None;
    let mut refund_bob_as_alice = None;
    let mut two_locked_tx = None;
    let mut acp = None;
    let mut reward_tx = None;
    let mut auth_a = None;
    let mut auth_b = None;
    let mut auth_c = None;

    rayon::scope(|sc| {
        sc.spawn(|_| {
            single = Some(build_signed_tx(
                &domain,
                &[spend(&out("a_pay"), alice_p, &[alice()])],
                single_outputs.clone(),
            ));
        });
        sc.spawn(|_| {
            single2 = Some(build_signed_tx(
                &domain,
                &[spend(&out("a_pay"), alice_p, &[alice()])],
                vec![pay(10 * COIN - FEE, b)],
            ));
        });
        sc.spawn(|_| {
            single_testnet = Some(build_signed_tx(
                &testnet_domain,
                &[spend(&out("a_pay"), alice_p, &[alice()])],
                single_outputs.clone(),
            ));
        });
        sc.spawn(|_| {
            // The id of `single` does not depend on its witness.
            let parent = unsigned_tx(&[out("a_pay").0], single_outputs.clone());
            let o = (
                OutPoint {
                    txid: parent.txid(),
                    index: 0,
                },
                single_outputs[0].clone(),
            );
            dep = Some(build_signed_tx(
                &domain,
                &[spend(&o, carol_p, &[carol()])],
                vec![pay(6 * COIN - FEE, d)],
            ));
        });
        sc.spawn(|_| auth_a = Some(alice().auth(index_of(alice()), 0x01, &multi_a(alice()))));
        sc.spawn(|_| auth_b = Some(bob().auth(index_of(bob()), 0x01, &multi_a(bob()))));
        sc.spawn(|_| auth_c = Some(carol().auth(index_of(carol()), 0x01, &multi_a(carol()))));
        sc.spawn(|_| {
            // alice signs the message for bob's key; the bundle shown is bob's.
            let mut x = alice().auth(index_of(bob()), 0x01, &multi_a(bob()));
            x.key_bundle = Box::new(bob().bundle.to_bytes());
            multi_alice_as_bob = Some(x);
        });
        sc.spawn(|_| {
            // carol signs the message for alice's key.
            multi_carol_for_alice = Some(carol().auth(index_of(alice()), 0x01, &multi_a(alice())));
        });
        sc.spawn(|_| {
            lock_tx = Some(build_signed_tx(
                &domain,
                &[spend(&out("lock"), lock_p, &[alice()])],
                vec![pay(5 * COIN - FEE, a)],
            ));
        });
        sc.spawn(|_| {
            time_tx = Some(build_signed_tx(
                &domain,
                &[spend(&out("time"), time_p, &[alice()])],
                vec![pay(5 * COIN - FEE, a)],
            ));
        });
        sc.spawn(|_| {
            owner = Some(build_signed_tx(
                &domain,
                &[spend(&out("inherit"), inherit_p, &[alice()]).branch(inherit.owner_branch)],
                vec![pay(5 * COIN - FEE, a)],
            ));
        });
        sc.spawn(|_| {
            heir = Some(build_signed_tx(
                &domain,
                &[spend(&out("inherit"), inherit_p, &[bob()]).branch(inherit.heir_branch)],
                vec![pay(5 * COIN - FEE, b)],
            ));
        });
        sc.spawn(|_| {
            claim = Some(build_signed_tx(
                &domain,
                &[spend(&out("htlc"), htlc_p, &[bob()])
                    .branch(htlc.claim_branch)
                    .preimage(preimage)],
                vec![pay(5 * COIN - FEE, b)],
            ));
        });
        sc.spawn(|_| {
            let mut tx = refund_base.clone();
            tx.witnesses = vec![sign_witness(
                &domain,
                &tx,
                &refund_spent,
                0,
                &spend(&out("htlc"), htlc_p, &[alice()]).branch(htlc.refund_branch),
            )];
            refund = Some(tx);
        });
        sc.spawn(|_| {
            // bob signs the refund message for alice's key; the bundle shown is alice's.
            let a_msg = auth_message_for(
                &domain,
                &refund_base,
                &refund_spent,
                0,
                SighashFlag::All,
                htlc.refund_branch,
                &alice().key_id,
            );
            let mut x = bob().auth(0, 0x01, &a_msg);
            x.key_bundle = Box::new(alice().bundle.to_bytes());
            refund_bob_as_alice = Some(x);
        });
        sc.spawn(|_| {
            two_locked_tx = Some(build_signed_tx(
                &domain,
                &[spend(&out("two"), two_p, &[alice()]).branch(two_locked)],
                vec![pay(5 * COIN - FEE, a)],
            ));
        });
        sc.spawn(|_| {
            // alice offers her 10 QBQ output for 4 QBQ back, whoever completes
            // the transaction: SINGLE|ANYONECANPAY commits to her input and to
            // output 0 only.
            let mut tx = unsigned_tx(&[out("a_pay2").0], vec![pay(4 * COIN, a)]);
            let w_alice = sign_witness(
                &domain,
                &tx,
                &[out("a_pay2").1],
                0,
                &spend(&out("a_pay2"), alice_p, &[alice()]).flag(0x83),
            );
            // bob adds his input and his output and signs everything.
            tx.inputs.push(out("b_main").0);
            tx.outputs.push(pay(26 * COIN - FEE, b));
            let spent = vec![out("a_pay2").1, out("b_main").1];
            let w_bob = sign_witness(
                &domain,
                &tx,
                &spent,
                1,
                &spend(&out("b_main"), bob_p, &[bob()]),
            );
            tx.witnesses = vec![w_alice, w_bob];
            acp = Some(tx);
        });
        sc.spawn(|_| {
            let value = reward.1.value();
            reward_tx = Some(build_signed_tx(
                &domain,
                &[spend(&reward, miner_p, &[miner()])],
                vec![pay(value - FEE, m)],
            ));
        });
    });
    multi_auths.insert("alice", auth_a.unwrap());
    multi_auths.insert("bob", auth_b.unwrap());
    multi_auths.insert("carol", auth_c.unwrap());

    Fixture {
        before,
        chain,
        domain,
        funding_height,
        funding,
        outs,
        multisig,
        lock,
        lock_height,
        time,
        lock_time,
        inherit,
        older,
        htlc,
        preimage,
        refund_height,
        two,
        two_plain,
        two_locked,
        reward,
        s: Signed {
            single: single.unwrap(),
            single2: single2.unwrap(),
            single_testnet: single_testnet.unwrap(),
            dep: dep.unwrap(),
            multi_base,
            multi_auths,
            multi_alice_as_bob: multi_alice_as_bob.unwrap(),
            multi_carol_for_alice: multi_carol_for_alice.unwrap(),
            lock: lock_tx.unwrap(),
            time: time_tx.unwrap(),
            owner: owner.unwrap(),
            heir: heir.unwrap(),
            claim: claim.unwrap(),
            refund: refund.unwrap(),
            refund_bob_as_alice: refund_bob_as_alice.unwrap(),
            two_locked: two_locked_tx.unwrap(),
            acp: acp.unwrap(),
            reward: reward_tx.unwrap(),
        },
    }
}
