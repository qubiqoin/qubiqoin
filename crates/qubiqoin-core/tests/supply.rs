//! Supply invariant and exact undo on a randomized multi-miner devnet chain
//! (specification section 10.2).
//!
//! More than 300 blocks are mined by three miners with random shares (some
//! credited a block late). Wallets pay each other, merge outputs, attach
//! data, and commit, register, update and renew Q-ID names; names expire and
//! their outputs are spent as coins. After **every** block:
//!
//! ```text
//! issued(h) = pool + sum(account balances) + sum(values of all unspent outputs)
//! ```
//!
//! Then every block is undone in reverse and the state digest must equal
//! the digest recorded before that block, down to the genesis state; and
//! the whole chain is replayed from its serialized blocks on a fresh state,
//! which must reproduce every digest.
//!
//! The scenario is driven by a fixed seed. Hashes differ from run to run
//! (ML-DSA signing is randomized, so witness roots and block hashes are),
//! which is why nothing in the scenario's choices depends on a hash.

use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::emission;
use qubiqoin_core::names::registration_commit_hash;
use qubiqoin_core::policy::Policy;
use qubiqoin_core::testutil::{
    MemChain, SpendInput, TestRng, TestWallet, build_signed_tx, pay, unsigned_tx, wallet,
};
use qubiqoin_core::tx::{NameOp, OutPoint, Transaction, TxOut};
use qubiqoin_core::types::Block;
use qubiqoin_core::{BlockHeader, Hash32, Network};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

const BLOCKS: u64 = 320;
const _: () = assert!(BLOCKS >= 300, "the scenario must run at least 300 blocks");
const COIN: u64 = 100_000_000;
const USERS: usize = 5;
const MINERS: usize = 3;
/// Blocks between two rounds of planning and signing.
const ROUND: u64 = 20;
/// Transactions planned per round.
const BATCH: usize = 8;
/// A planned transaction must stay valid this many blocks.
const SLACK: u64 = 18;
const NAMES: [&[u8]; 6] = [
    b"delta",
    b"echo-1",
    b"foxtrot",
    b"golf-9",
    b"hotel",
    b"india-2026",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Kind {
    Pay,
    Merge,
    Data,
    Commit,
    Register,
    Update,
    Renew,
    DeadName,
}

struct Plan {
    kind: Kind,
    /// (outpoint, spent output, owner index).
    inputs: Vec<(OutPoint, TxOut, usize)>,
    outputs: Vec<TxOut>,
    /// The name a Commit or Register is about.
    name: Option<Vec<u8>>,
}

struct Commit {
    name: Vec<u8>,
    salt: [u8; 32],
    /// What the name will resolve to: fixed when the commitment is made,
    /// because the pre-commitment binds it.
    target: Hash32,
    used: bool,
}

struct Driver {
    chain: MemChain,
    rng: TestRng,
    users: Vec<&'static TestWallet>,
    policies: Vec<Policy>,
    owner_of: HashMap<Hash32, usize>,
    reserved: HashSet<OutPoint>,
    pending: VecDeque<(Transaction, Plan)>,
    commits: HashMap<OutPoint, Commit>,
    /// Names with a commitment or registration under way.
    busy_names: HashSet<Vec<u8>>,
    included: BTreeMap<Kind, usize>,
    dropped: usize,
    signatures: usize,
}

impl Driver {
    fn commitment(&self, user: usize) -> Hash32 {
        self.policies[user].commitment()
    }

    /// The outputs the wallets could spend in the next block, in an order
    /// that does not depend on any hash, then shuffled by the seeded
    /// generator.
    fn candidates(&mut self) -> Vec<(OutPoint, Utxo, usize)> {
        let next = self.chain.height() + 1;
        let mut v: Vec<(OutPoint, Utxo, usize)> = self
            .chain
            .utxos
            .iter()
            .filter(|(o, u)| {
                !self.reserved.contains(o)
                    && (!u.reward || next >= u.height + self.chain.params.reward_maturity)
            })
            .filter_map(|(o, u)| {
                let owner = *self.owner_of.get(u.output.commitment()?)?;
                Some((*o, u.clone(), owner))
            })
            .collect();
        v.sort_by_key(|(_, u, owner)| (u.height, *owner, u.output.value(), u.output.kind()));
        for i in (1..v.len()).rev() {
            let j = self.rng.below(i as u64 + 1) as usize;
            v.swap(i, j);
        }
        // Name commitments and name records first, so that the few of them
        // are not crowded out by the many plain outputs.
        v.sort_by_key(|(_, u, _)| matches!(u.output, TxOut::Pay { .. }));
        v
    }

    fn name_is_free(&self, name: &[u8], at: u64) -> bool {
        !self.busy_names.contains(name)
            && self
                .chain
                .names
                .get(name)
                .is_none_or(|r| !r.is_live(at, self.chain.params.qid_grace))
    }

    /// Decides what to do with one spendable output.
    fn plan_one(&mut self, o: OutPoint, u: &Utxo, owner: usize) -> Option<Plan> {
        let tip = self.chain.height();
        let p = self.chain.params.clone();
        let value = u.output.value();
        let me = self.commitment(owner);
        let fee = 1_000 + self.rng.below(200_000);
        let input = vec![(o, u.output.clone(), owner)];
        match &u.output {
            TxOut::NameCommit { .. } => {
                let c = self.commits.get(&o)?;
                // Age at least COMMIT_MIN at the earliest inclusion, the
                // name free for as long as the transaction may wait.
                if c.used || tip + 1 < u.height + p.qid_commit_min || tip + 1 < p.qid_open_height {
                    return None;
                }
                let name = c.name.clone();
                let salt = c.salt;
                let target = c.target;
                let free = self
                    .chain
                    .names
                    .get(&name)
                    .is_none_or(|r| !r.is_live(tip + 1, p.qid_grace));
                if !free || value < 2 * COIN {
                    return None;
                }
                Some(Plan {
                    kind: Kind::Register,
                    inputs: input,
                    outputs: vec![TxOut::Name {
                        value: value - COIN - fee,
                        commitment: me,
                        op: NameOp::Register { salt },
                        name: name.clone(),
                        target,
                    }],
                    name: Some(name),
                })
            }
            TxOut::Name { name, .. } => {
                if value <= 3 * fee {
                    return None;
                }
                let rec = self.chain.names.get(name).copied();
                let is_record = rec.is_some_and(|r| r.outpoint == o);
                let rec = rec.filter(|_| is_record);
                match rec {
                    // An ordinary coin: the record moved on or died.
                    None => Some(self.plain_payment(Kind::DeadName, input, value, me, fee)),
                    Some(r) if tip + 1 > r.expiry + p.qid_grace => {
                        Some(self.plain_payment(Kind::DeadName, input, value, me, fee))
                    }
                    Some(r) => {
                        let active_long_enough = tip + SLACK <= r.expiry;
                        let live_long_enough = tip + SLACK <= r.expiry + p.qid_grace;
                        let within_cap = r.expiry <= tip + 1 + p.qid_period;
                        let renew = value > COIN + 2 * fee && live_long_enough && within_cap;
                        if active_long_enough
                            && value > 2 * fee
                            && (!renew || self.rng.below(2) == 0)
                        {
                            // Update: new target, sometimes a new owner.
                            let new_owner = if self.rng.below(2) == 0 {
                                self.rng.below(USERS as u64) as usize
                            } else {
                                owner
                            };
                            Some(Plan {
                                kind: Kind::Update,
                                inputs: input,
                                outputs: vec![TxOut::Name {
                                    value: value - fee,
                                    commitment: self.commitment(new_owner),
                                    op: NameOp::Update,
                                    name: name.clone(),
                                    target: self.rng.bytes32(),
                                }],
                                name: None,
                            })
                        } else if renew {
                            Some(Plan {
                                kind: Kind::Renew,
                                inputs: input,
                                outputs: vec![TxOut::Name {
                                    value: value - COIN - fee,
                                    commitment: me,
                                    op: NameOp::Renew,
                                    name: name.clone(),
                                    target: self.rng.bytes32(),
                                }],
                                name: None,
                            })
                        } else {
                            // Leave the record alone until it can be acted on.
                            None
                        }
                    }
                }
            }
            TxOut::Pay { .. } => {
                if value <= 3 * fee {
                    return None;
                }
                let roll = self.rng.below(10);
                if roll < 3 && value > 5 * COIN {
                    // Commit to a free name.
                    let start = self.rng.below(NAMES.len() as u64) as usize;
                    let name = (0..NAMES.len())
                        .map(|i| NAMES[(start + i) % NAMES.len()].to_vec())
                        .find(|n| self.name_is_free(n, tip + 1))?;
                    let salt = self.rng.bytes32();
                    let target = self.rng.bytes32();
                    self.busy_names.insert(name.clone());
                    let outputs = vec![
                        TxOut::NameCommit {
                            value: 4 * COIN,
                            commitment: me,
                            commit_hash: registration_commit_hash(&name, &salt, &me, &target, &me),
                        },
                        pay(value - 4 * COIN - fee, me),
                    ];
                    let txid = unsigned_tx(&[o], outputs.clone()).txid();
                    self.commits.insert(
                        OutPoint { txid, index: 0 },
                        Commit {
                            name: name.clone(),
                            salt,
                            target,
                            used: false,
                        },
                    );
                    Some(Plan {
                        kind: Kind::Commit,
                        inputs: input,
                        outputs,
                        name: Some(name),
                    })
                } else if roll == 3 {
                    let len = self.rng.below(81) as usize;
                    let payload = self.rng.bytes32().repeat(3)[..len].to_vec();
                    Some(Plan {
                        kind: Kind::Data,
                        inputs: input,
                        outputs: vec![TxOut::Data { payload }, pay(value - fee, me)],
                        name: None,
                    })
                } else {
                    Some(self.plain_payment(Kind::Pay, input, value, me, fee))
                }
            }
            TxOut::Data { .. } => None,
        }
    }

    fn plain_payment(
        &mut self,
        kind: Kind,
        inputs: Vec<(OutPoint, TxOut, usize)>,
        value: u64,
        change_to: Hash32,
        fee: u64,
    ) -> Plan {
        let to = self.rng.below(USERS as u64) as usize;
        let amount = (value - fee) / (2 + self.rng.below(3));
        let mut outputs = vec![pay(amount, self.commitment(to))];
        // Mostly keep change; sometimes pay everything away.
        if self.rng.below(4) != 0 {
            outputs.push(pay(value - fee - amount, change_to));
        } else {
            outputs[0] = pay(value - fee, self.commitment(to));
        }
        Plan {
            kind,
            inputs,
            outputs,
            name: None,
        }
    }

    /// Plans up to `BATCH` transactions and signs them all in parallel.
    fn plan_round(&mut self) {
        let mut plans: Vec<Plan> = Vec::new();
        let candidates = self.candidates();
        let mut used: HashSet<OutPoint> = HashSet::new();
        for (i, (o, u, owner)) in candidates.iter().enumerate() {
            if plans.len() >= BATCH {
                break;
            }
            if used.contains(o) {
                continue;
            }
            // One in eight: merge this output with another plain one of the
            // same owner (two inputs, two signatures).
            if matches!(u.output, TxOut::Pay { .. }) && self.rng.below(8) == 0 {
                let partner = candidates[i + 1..].iter().find(|(o2, u2, owner2)| {
                    owner2 == owner && matches!(u2.output, TxOut::Pay { .. }) && !used.contains(o2)
                });
                if let Some((o2, u2, _)) = partner {
                    let total = u.output.value() + u2.output.value();
                    let fee = 5_000 + self.rng.below(50_000);
                    if total > fee {
                        used.insert(*o);
                        used.insert(*o2);
                        plans.push(Plan {
                            kind: Kind::Merge,
                            inputs: vec![
                                (*o, u.output.clone(), *owner),
                                (*o2, u2.output.clone(), *owner),
                            ],
                            outputs: vec![pay(total - fee, self.commitment(*owner))],
                            name: None,
                        });
                        continue;
                    }
                }
            }
            if let Some(plan) = self.plan_one(*o, u, *owner) {
                used.insert(*o);
                if plan.kind == Kind::Register {
                    let c = self.commits.get_mut(o).expect("known commitment");
                    c.used = true;
                    self.busy_names.insert(c.name.clone());
                }
                plans.push(plan);
            }
        }
        let domain = self.chain.domain;
        let (users, policies) = (&self.users, &self.policies);
        let signed: Vec<Transaction> = plans
            .par_iter()
            .map(|plan| {
                let inputs: Vec<SpendInput> = plan
                    .inputs
                    .iter()
                    .map(|(o, out, owner)| {
                        SpendInput::simple(*o, out.clone(), &policies[*owner], &[users[*owner]])
                    })
                    .collect();
                build_signed_tx(&domain, &inputs, plan.outputs.clone())
            })
            .collect();
        for (tx, plan) in signed.into_iter().zip(plans) {
            self.signatures += plan.inputs.len();
            for (o, _, _) in &plan.inputs {
                self.reserved.insert(*o);
            }
            self.pending.push_back((tx, plan));
        }
    }

    /// Bookkeeping for a transaction that left the queue.
    fn settle(&mut self, plan: &Plan, included: bool) {
        for (o, _, _) in &plan.inputs {
            self.reserved.remove(o);
        }
        if included {
            *self.included.entry(plan.kind).or_default() += 1;
            // A mined commitment keeps its name reserved until the
            // registration is mined too.
            if plan.kind == Kind::Register {
                self.busy_names.remove(plan.name.as_ref().unwrap());
            }
        } else {
            self.dropped += 1;
            match plan.kind {
                // The commitment never existed: the name is free again.
                Kind::Commit => {
                    self.busy_names.remove(plan.name.as_ref().unwrap());
                }
                // The commitment is still there: try to register again later.
                Kind::Register => {
                    if let Some(c) = self.commits.get_mut(&plan.inputs[0].0) {
                        c.used = false;
                    }
                }
                _ => {}
            }
        }
    }
}

/// The largest block: single-owner payments of 37,203 bytes each until the
/// 4 MiB limit. 112 fit, the 113th does not; all 112 signature pairs are
/// verified (in parallel) and one bad signature among them rejects the block.
#[test]
fn g_a_full_block_of_signed_transactions() {
    use qubiqoin_core::CoreError;
    use qubiqoin_core::params::MAX_BLOCK_BYTES;
    const N: usize = 113;
    let w = wallet(20);
    let policy = w.policy();
    let me = w.commitment();
    let mut chain = MemChain::new(Network::Devnet);
    for _ in 0..7 {
        let shares: Vec<_> = (0..100u64).map(|i| chain.share(me, i + 1)).collect();
        let b = chain.mine_block(me, shares, vec![]);
        chain.accept(&b).unwrap();
    }
    let (reward, utxo) = chain.spendable_of(&me).pop().expect("reward of height 5");
    let each = COIN / 10;
    let value = utxo.output.value();
    assert!(value > N as u64 * each + 1_000, "reward of {value} qubit");
    let mut outputs = vec![pay(each, me); N];
    outputs.push(pay(value - N as u64 * each - 1_000, me));
    let funding = build_signed_tx(
        &chain.domain,
        &[SpendInput::simple(
            reward,
            utxo.output.clone(),
            &policy,
            &[w],
        )],
        outputs,
    );
    chain.extend(me, vec![funding.clone()]);
    chain.check_supply().unwrap();
    let txid = funding.txid();
    let domain = chain.domain;
    let txs: Vec<Transaction> = (0..N as u32)
        .into_par_iter()
        .map(|index| {
            build_signed_tx(
                &domain,
                &[SpendInput::simple(
                    OutPoint { txid, index },
                    pay(each, me),
                    &policy,
                    &[w],
                )],
                vec![pay(each - 500, me)],
            )
        })
        .collect();
    assert!(txs.iter().all(|t| t.size() == 37_203));

    // The template takes what fits: 112 of 113.
    let block = chain.mine_block(me, vec![], txs.clone());
    assert_eq!(block.txs.len(), 112);
    let size = block.encoded_len();
    assert_eq!(size, 308 + 112 * (4 + 37_203));
    assert!(size <= MAX_BLOCK_BYTES && size + 4 + 37_203 > MAX_BLOCK_BYTES);
    let bytes = block.to_bytes();
    assert_eq!(bytes.len(), size);
    let started = std::time::Instant::now();
    let fx = chain.check(&Block::from_bytes(&bytes).unwrap()).unwrap();
    eprintln!(
        "a block of {size} bytes with 112 PQ-DUAL-v1 authorizations validated in {:?}",
        started.elapsed()
    );
    assert_eq!(fx.fees, 112 * 500);
    assert_eq!(fx.spent.len(), 112);

    // All 113: over the limit, whatever else is true of the block.
    let mut big = chain.template_unchecked(me, vec![], txs.clone(), chain.next_timestamp());
    chain.mine(&mut big.header);
    assert!(big.encoded_len() > MAX_BLOCK_BYTES);
    assert_eq!(
        chain.check(&big).map(|_| ()),
        Err(CoreError::Invalid("block too large"))
    );
    assert_eq!(
        Block::from_bytes(&big.to_bytes()),
        Err(CoreError::Decode("block too large"))
    );

    // One altered signature byte in one of the 112 transactions.
    for (victim, ml) in [(0usize, true), (77, false), (111, false)] {
        let mut bad_txs = block.txs.clone();
        let auth = &mut bad_txs[victim].witnesses[0].auths[0];
        if ml {
            auth.ml_sig[9] ^= 0x40;
        } else {
            auth.slh_sig[12_345] ^= 0x40;
        }
        let mut bad = chain.template_unchecked(me, vec![], bad_txs, chain.next_timestamp());
        chain.mine(&mut bad.header);
        let digest = chain.state_digest();
        assert_eq!(
            chain.check(&bad).map(|_| ()),
            Err(CoreError::Invalid("invalid authorization")),
            "transaction {victim}"
        );
        assert_eq!(chain.state_digest(), digest);
    }

    // Apply, check the supply, undo.
    let before = chain.state_digest();
    chain.apply(&block.header, &fx).unwrap();
    chain.check_supply().unwrap();
    assert_eq!(
        chain
            .outputs_of(&me)
            .iter()
            .filter(|(_, u)| !u.reward)
            .count(),
        112 + 2
    );
    chain.undo().unwrap();
    assert_eq!(chain.state_digest(), before);
}

#[test]
fn g_supply_invariant_and_exact_undo_on_a_randomized_chain() {
    // Key generation in parallel.
    (10..10 + USERS as u32).into_par_iter().for_each(|i| {
        wallet(i);
    });
    let users: Vec<&'static TestWallet> = (10..10 + USERS as u32).map(wallet).collect();
    let policies: Vec<Policy> = users.iter().map(|w| w.policy()).collect();
    let owner_of: HashMap<Hash32, usize> = policies
        .iter()
        .enumerate()
        .map(|(i, p)| (p.commitment(), i))
        .collect();
    let mut d = Driver {
        chain: MemChain::new(Network::Devnet),
        rng: TestRng(0x5155_4249_514f_494e),
        users,
        policies,
        owner_of,
        reserved: HashSet::new(),
        pending: VecDeque::new(),
        commits: HashMap::new(),
        busy_names: HashSet::new(),
        included: BTreeMap::new(),
        dropped: 0,
        signatures: 0,
    };
    let genesis_digest = d.chain.state_digest();
    d.chain.check_supply().unwrap();

    let mut digests = vec![genesis_digest];
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    let mut held: Vec<BlockHeader> = Vec::new();
    let mut total_fees = 0u64;
    let mut total_shares = 0usize;
    let mut late_shares = 0usize;
    let mut share_miners: HashSet<Hash32> = HashSet::new();
    let mut max_txs_in_block = 0usize;
    let mut name_events = 0usize;

    for height in 1..=BLOCKS {
        if height % ROUND == 0 && d.pending.len() < BATCH / 2 {
            d.plan_round();
        }
        // Shares found on the current tip by random miners; some are kept
        // back and credited by the next block instead.
        let n_new = d.rng.below(22) as usize;
        let mut shares = std::mem::take(&mut held);
        late_shares += shares.len();
        for i in 0..n_new {
            let who = d.rng.below(MINERS as u64) as usize;
            let s = d.chain.share(d.commitment(who), (height << 16) | i as u64);
            if d.rng.below(6) == 0 {
                held.push(s);
            } else {
                shares.push(s);
            }
        }
        let offered_shares = shares.len();
        // Up to three queued transactions.
        let take = (d.rng.below(4) as usize).min(d.pending.len());
        let offered: Vec<(Transaction, Plan)> = d.pending.drain(..take).collect();
        let txs: Vec<Transaction> = offered.iter().map(|(t, _)| t.clone()).collect();
        let miner = d.rng.below(MINERS as u64) as usize;
        let block = d.chain.mine_block(d.commitment(miner), shares, txs);
        assert_eq!(
            block.shares.len(),
            offered_shares,
            "block {height}: a share was dropped"
        );
        let in_block: HashSet<Hash32> = block.txs.iter().map(|t| t.wtxid()).collect();
        for (tx, plan) in &offered {
            d.settle(plan, in_block.contains(&tx.wtxid()));
        }
        max_txs_in_block = max_txs_in_block.max(block.txs.len());

        // As a node would: from bytes, fully validated, then applied.
        let bytes = block.to_bytes();
        let fx = d
            .chain
            .submit_bytes(&bytes)
            .unwrap_or_else(|e| panic!("block {height}: {e}"));
        assert_eq!(d.chain.height(), height);
        total_fees += fx.fees;
        total_shares += fx.shares.len();
        share_miners.extend(block.shares.iter().map(|s| s.miner));
        name_events += fx.name_changes.len();
        assert_eq!(fx.subsidy, emission::subsidy(height));

        // The supply invariant, after every block.
        d.chain
            .check_supply()
            .unwrap_or_else(|e| panic!("supply invariant broken: {e}"));
        let issued = emission::issued_through(height) as u128;
        assert_eq!(
            issued,
            d.chain.pool as u128 + d.chain.account_value() + d.chain.utxo_value(),
            "block {height}"
        );
        assert_eq!(issued, height as u128 * 5 * COIN as u128);
        digests.push(d.chain.state_digest());
        blocks.push(bytes);
    }

    // What the scenario covered.
    let count = |k: Kind| d.included.get(&k).copied().unwrap_or(0);
    let included: usize = d.included.values().sum();
    eprintln!(
        "{BLOCKS} blocks, {included} transactions ({:?}), {} dropped, {} signatures, \
         {total_shares} shares ({late_shares} a block late), fees {total_fees} qubit, \
         {} unspent outputs, {} name records, {name_events} record changes, \
         at most {max_txs_in_block} transactions in a block",
        d.included,
        d.dropped,
        d.signatures,
        d.chain.utxos.len(),
        d.chain.names.len(),
    );
    assert_eq!(d.chain.height(), BLOCKS);
    assert!(count(Kind::Pay) >= 30, "payments");
    assert!(count(Kind::Merge) >= 1, "two-input payments");
    assert!(count(Kind::Data) >= 1, "data outputs");
    assert!(count(Kind::Commit) >= 3, "name commitments");
    assert!(count(Kind::Register) >= 3, "registrations");
    assert!(count(Kind::Update) >= 1, "updates");
    assert!(count(Kind::Renew) >= 1, "renewals");
    assert!(total_fees > 3 * COIN, "fees, including name fees");
    assert!(
        d.dropped * 10 <= included,
        "too many planned transactions were not includable"
    );
    assert_eq!(
        share_miners.len(),
        MINERS,
        "every miner had shares credited"
    );
    assert!(total_shares > 1_000 && late_shares > 50);
    assert!(max_txs_in_block >= 2);
    assert!(!d.chain.names.is_empty());
    assert!(d.chain.utxos.values().any(|u| u.reward));
    assert!(d.chain.utxos.values().any(|u| !u.reward));

    // Exact undo: block by block, back to the genesis state.
    let mut c = d.chain.clone();
    for height in (1..=BLOCKS).rev() {
        assert_eq!(
            c.state_digest(),
            digests[height as usize],
            "before undoing {height}"
        );
        let header = c.undo().expect("a block to undo");
        assert_eq!(header.height, height);
        assert_eq!(
            c.state_digest(),
            digests[height as usize - 1],
            "after undoing block {height}"
        );
        c.check_supply()
            .unwrap_or_else(|e| panic!("after undoing block {height}: {e}"));
    }
    assert!(c.undo().is_none());
    assert_eq!(c.state_digest(), genesis_digest);
    assert!(c.utxos.is_empty() && c.names.is_empty() && c.accounts.is_empty());
    assert_eq!(c.pool, 0);

    // Undo part of the chain and re-apply it: the same states again.
    let mut c = d.chain.clone();
    for _ in 0..40 {
        c.undo().unwrap();
    }
    assert_eq!(c.state_digest(), digests[BLOCKS as usize - 40]);
    for height in BLOCKS - 39..=BLOCKS {
        c.submit_bytes(&blocks[height as usize - 1]).unwrap();
        assert_eq!(c.state_digest(), digests[height as usize]);
    }

    // Replay from the serialized blocks on a fresh state: every signature
    // is verified again and every digest is reproduced.
    let mut replay = MemChain::new(Network::Devnet);
    for (i, bytes) in blocks.iter().enumerate() {
        let block = Block::from_bytes(bytes).unwrap();
        assert_eq!(block.to_bytes(), *bytes);
        replay
            .accept(&block)
            .unwrap_or_else(|e| panic!("replaying block {}: {e}", i + 1));
        assert_eq!(
            replay.state_digest(),
            digests[i + 1],
            "replayed block {}",
            i + 1
        );
        replay.check_supply().unwrap();
    }
    assert_eq!(replay.state_digest(), d.chain.state_digest());
}
