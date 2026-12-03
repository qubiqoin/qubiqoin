//! Test utilities: deterministic wallets, signed-transaction builders, an
//! in-memory chain state and a devnet miner.
//!
//! Compiled only for this crate's own tests and behind the cargo feature
//! `testutil`, which other crates enable for their tests. Nothing here is
//! consensus code and nothing here belongs in a node or wallet build: the
//! wallets have publicly known seeds, and the helpers panic on misuse
//! instead of returning errors.
//!
//! Producing one PQ-DUAL-v1 authorization takes about two seconds (SLH-DSA
//! signing), so [`build_signed_tx`] signs all authorizations of a transaction
//! in parallel and tests are expected to create signed fixtures once and
//! reuse them.

use crate::consensus::{
    self, BlockEffects, ParentContext, StateView, TxContext, TxOverlay, Utxo, assemble_body,
    check_block, check_share_context, check_tx, median_time_past,
};
use crate::difficulty::WINDOW;
use crate::emission;
use crate::filter;
use crate::mmr::{MemMmr, MmrNode};
use crate::names::NameRecord;
use crate::params::{ChainParams, Network};
use crate::policy::Policy;
use crate::reward::{self, Account, RewardView};
use crate::sighash::{SighashCache, SighashFlag};
use crate::tx::{Auth, OutPoint, TX_VERSION, Transaction, TxOut, Witness};
use crate::types::{Block, BlockHeader, HEADER_VERSION, genesis_block, tx_root, witness_root};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::hash::{shake, tagged};
use qubiqoin_crypto::pqdual::{KeyBundle, SEED_LEN, SecretBundle};
use qubiqoin_pow::{Dataset, Verifier};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Wallets
// ---------------------------------------------------------------------------

/// A participant with a publicly known, deterministic key. For tests only.
pub struct TestWallet {
    pub secret: SecretBundle,
    pub bundle: KeyBundle,
    /// `H("Qubiqoin/keybundle/v1", KeyBundle)`.
    pub key_id: Hash32,
}

impl TestWallet {
    /// The publicly known 128-byte seed of the wallet with index `i`:
    /// `SHAKE256("Qubiqoin/test/wallet/v1" tag, u32(i))`.
    pub fn seed_for_index(i: u32) -> [u8; SEED_LEN] {
        let mut seed = [0u8; SEED_LEN];
        shake("Qubiqoin/test/wallet/v1", &i.to_le_bytes(), &mut seed);
        seed
    }
    /// The wallet with index `i` (see [`TestWallet::seed_for_index`]).
    pub fn from_index(i: u32) -> Self {
        Self::from_seed(&Self::seed_for_index(i))
    }
    pub fn from_seed(seed: &[u8; SEED_LEN]) -> Self {
        let secret = SecretBundle::from_seed(seed);
        let bundle = secret.public();
        let key_id = bundle.key_id();
        Self {
            secret,
            bundle,
            key_id,
        }
    }
    /// The single-owner policy of this wallet.
    pub fn policy(&self) -> Policy {
        Policy::single(self.key_id).expect("single-owner policy")
    }
    /// Commitment of the single-owner policy (what an address encodes).
    pub fn commitment(&self) -> Hash32 {
        self.policy().commitment()
    }
    /// One participant authorization over the component message `a`.
    pub fn auth(&self, key_index: u8, sighash_flag: u8, a: &Hash32) -> Auth {
        let sigs = self.secret.sign_auth(a).expect("signing");
        Auth {
            key_index,
            sighash_flag,
            key_bundle: Box::new(self.bundle.to_bytes()),
            ml_sig: sigs.ml_sig,
            slh_sig: sigs.slh_sig,
        }
    }
}

/// The shared wallet with index `i`, generated on first use.
pub fn wallet(i: u32) -> &'static TestWallet {
    static WALLETS: OnceLock<Mutex<HashMap<u32, &'static TestWallet>>> = OnceLock::new();
    let map = WALLETS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(w) = map.lock().expect("wallet cache").get(&i) {
        return w;
    }
    // Key generation happens outside the lock; a racing duplicate is dropped.
    let made: &'static TestWallet = Box::leak(Box::new(TestWallet::from_index(i)));
    map.lock().expect("wallet cache").entry(i).or_insert(made)
}

// ---------------------------------------------------------------------------
// Transactions
// ---------------------------------------------------------------------------

/// One input of a transaction to build and sign.
#[derive(Clone)]
pub struct SpendInput<'a> {
    pub outpoint: OutPoint,
    /// The output being spent.
    pub spent: TxOut,
    /// The policy of the spent output.
    pub policy: &'a Policy,
    pub branch: u8,
    pub preimage: Option<[u8; 32]>,
    /// The participants that sign, each with its sighash flag byte. They
    /// must be keys of the selected branch; order does not matter.
    pub signers: Vec<(&'a TestWallet, u8)>,
}

impl<'a> SpendInput<'a> {
    /// Spends `outpoint` under a single-owner or other one-branch policy with
    /// sighash flag ALL.
    pub fn simple(
        outpoint: OutPoint,
        spent: TxOut,
        policy: &'a Policy,
        signers: &[&'a TestWallet],
    ) -> Self {
        Self {
            outpoint,
            spent,
            policy,
            branch: 0,
            preimage: None,
            signers: signers.iter().map(|w| (*w, 0x01)).collect(),
        }
    }
    pub fn branch(mut self, branch: u8) -> Self {
        self.branch = branch;
        self
    }
    pub fn preimage(mut self, preimage: [u8; 32]) -> Self {
        self.preimage = Some(preimage);
        self
    }
    pub fn flag(mut self, flag: u8) -> Self {
        for s in self.signers.iter_mut() {
            s.1 = flag;
        }
        self
    }
}

/// A transaction with the given inputs and outputs and no witnesses yet.
pub fn unsigned_tx(inputs: &[OutPoint], outputs: Vec<TxOut>) -> Transaction {
    Transaction {
        version: TX_VERSION,
        inputs: inputs.to_vec(),
        outputs,
        witnesses: vec![],
    }
}

/// The component message `A` (specification section 6.3) that the
/// participant `key_id` signs for input `index` of `tx`.
pub fn auth_message_for(
    domain: &Hash32,
    tx: &Transaction,
    spent: &[TxOut],
    index: usize,
    flag: SighashFlag,
    branch: u8,
    key_id: &Hash32,
) -> Hash32 {
    SighashCache::new(*domain, tx, spent)
        .expect("one spent output per input")
        .auth_message(index, flag, branch, key_id)
        .expect("sighash")
}

/// Builds the witness of input `index` of `tx`: signs with every signer
/// (in parallel) under `domain`. `spent` holds the spent output of every
/// input of `tx` as it is now.
///
/// # Panics
///
/// Panics if a signer is not a key of the selected branch or a flag byte is
/// undefined.
pub fn sign_witness(
    domain: &Hash32,
    tx: &Transaction,
    spent: &[TxOut],
    index: usize,
    input: &SpendInput<'_>,
) -> Witness {
    let branch = input
        .policy
        .branch(input.branch)
        .expect("branch exists in the policy");
    let cache = SighashCache::new(*domain, tx, spent).expect("one spent output per input");
    let mut jobs: Vec<(u8, u8, &TestWallet, Hash32)> = input
        .signers
        .iter()
        .map(|(w, flag)| {
            let key_index = branch
                .key_index(&w.key_id)
                .expect("signer is a key of the branch");
            let f = SighashFlag::from_u8(*flag).expect("defined sighash flag");
            let a = cache
                .auth_message(index, f, input.branch, &w.key_id)
                .expect("sighash");
            (key_index, *flag, *w, a)
        })
        .collect();
    jobs.sort_by_key(|j| j.0);
    let auths: Vec<Auth> = jobs
        .par_iter()
        .map(|(key_index, flag, w, a)| w.auth(*key_index, *flag, a))
        .collect();
    Witness {
        policy: input.policy.encode(),
        branch: input.branch,
        preimage: input.preimage,
        auths,
    }
}

/// Builds a transaction spending `inputs` into `outputs` and signs every
/// input under `domain` (all authorizations in parallel).
pub fn build_signed_tx(
    domain: &Hash32,
    inputs: &[SpendInput<'_>],
    outputs: Vec<TxOut>,
) -> Transaction {
    let outpoints: Vec<OutPoint> = inputs.iter().map(|i| i.outpoint).collect();
    let spent: Vec<TxOut> = inputs.iter().map(|i| i.spent.clone()).collect();
    let mut tx = unsigned_tx(&outpoints, outputs);
    let witnesses: Vec<Witness> = inputs
        .par_iter()
        .enumerate()
        .map(|(i, input)| sign_witness(domain, &tx, &spent, i, input))
        .collect();
    tx.witnesses = witnesses;
    tx
}

/// A PAY output.
pub fn pay(value: u64, commitment: Hash32) -> TxOut {
    TxOut::Pay { value, commitment }
}

// ---------------------------------------------------------------------------
// Deterministic randomness
// ---------------------------------------------------------------------------

/// SplitMix64: a tiny deterministic generator for randomized tests.
#[derive(Clone, Debug)]
pub struct TestRng(pub u64);

impl TestRng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (`n > 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    pub fn bytes32(&mut self) -> [u8; 32] {
        let mut b = [0u8; 32];
        for c in b.chunks_mut(8) {
            c.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        b
    }
}

// ---------------------------------------------------------------------------
// In-memory chain state
// ---------------------------------------------------------------------------

/// What is needed to undo one applied block exactly.
#[derive(Clone, Debug)]
struct Undo {
    fx: BlockEffects,
    prev_pool: u64,
    prev_accounts: Vec<(Hash32, Option<Account>)>,
}

/// The parent context of the next block, owned.
pub struct OwnedContext {
    pub parent: BlockHeader,
    pub history: Vec<(u64, u128)>,
    pub mmr_root: Hash32,
}

impl OwnedContext {
    pub fn as_ctx(&self) -> ParentContext<'_> {
        ParentContext {
            parent: &self.parent,
            history: &self.history,
            mmr_root: self.mmr_root,
        }
    }
}

/// A complete chain state in memory: unspent outputs, name records, reward
/// pool and accounts, credited shares, headers and the header MMR, with
/// exact apply and undo of [`BlockEffects`].
#[derive(Clone)]
pub struct MemChain {
    pub params: ChainParams,
    pub pow: Arc<Verifier>,
    /// `DOMAIN` of the network.
    pub domain: Hash32,
    pub utxos: BTreeMap<OutPoint, Utxo>,
    pub names: BTreeMap<Vec<u8>, NameRecord>,
    pub pool: u64,
    pub accounts: BTreeMap<Hash32, Account>,
    pub shares: BTreeSet<Hash32>,
    /// Main-chain headers, genesis first.
    pub headers: Vec<BlockHeader>,
    pub mmr: MemMmr,
    undo: Vec<Undo>,
    /// When set, every state read fails with `CoreError::Storage`.
    pub fail_storage: bool,
}

impl RewardView for MemChain {
    fn pool(&self) -> u64 {
        self.pool
    }
    fn account(&self, owner: &Hash32) -> Option<Account> {
        self.accounts.get(owner).copied()
    }
    fn due_accounts(&self, max_since: u64, limit: usize) -> Vec<(Hash32, Account)> {
        let mut v: Vec<_> = self
            .accounts
            .iter()
            .filter(|(_, a)| a.since <= max_since)
            .map(|(o, a)| (*o, *a))
            .collect();
        v.sort_by_key(|(o, a)| (a.since, *o));
        v.truncate(limit);
        v
    }
}

impl MemChain {
    fn storage(&self) -> Result<()> {
        if self.fail_storage {
            Err(CoreError::Storage("injected storage failure".into()))
        } else {
            Ok(())
        }
    }
}

impl StateView for MemChain {
    fn utxo(&self, outpoint: &OutPoint) -> Result<Option<Utxo>> {
        self.storage()?;
        Ok(self.utxos.get(outpoint).cloned())
    }
    fn name(&self, name: &[u8]) -> Result<Option<NameRecord>> {
        self.storage()?;
        Ok(self.names.get(name).copied())
    }
    fn main_hash(&self, height: u64) -> Result<Option<Hash32>> {
        self.storage()?;
        Ok(usize::try_from(height)
            .ok()
            .and_then(|h| self.headers.get(h))
            .map(|h| h.hash()))
    }
    fn share_seen(&self, hash: &Hash32) -> Result<bool> {
        self.storage()?;
        Ok(self.shares.contains(hash))
    }
}

impl MemChain {
    /// A chain holding only the genesis block of `network`.
    pub fn new(network: Network) -> Self {
        Self::with_params(network.params())
    }

    /// A chain holding only the genesis block of a network with the given
    /// parameters (for example devnet with another Q-ID open height: its
    /// genesis, proof-of-work seed and `DOMAIN` then differ from devnet's).
    pub fn with_params(params: ChainParams) -> Self {
        let genesis = genesis_block(&params);
        let pow = Arc::new(Verifier::new(params.pow, genesis.hash()));
        let mut mmr = MemMmr::default();
        mmr.push(MmrNode::leaf(&genesis.hash(), genesis.header.difficulty));
        Self {
            domain: params.domain(),
            params,
            pow,
            utxos: BTreeMap::new(),
            names: BTreeMap::new(),
            pool: 0,
            accounts: BTreeMap::new(),
            shares: BTreeSet::new(),
            headers: vec![genesis.header],
            mmr,
            undo: Vec::new(),
            fail_storage: false,
        }
    }

    pub fn tip(&self) -> &BlockHeader {
        self.headers.last().expect("genesis")
    }
    pub fn height(&self) -> u64 {
        self.tip().height
    }
    /// (timestamp, difficulty) of the last 91 blocks, oldest first.
    pub fn history(&self) -> Vec<(u64, u128)> {
        let from = self.headers.len().saturating_sub(WINDOW + 1);
        self.headers[from..]
            .iter()
            .map(|h| (h.timestamp, h.difficulty))
            .collect()
    }
    /// Parent context of the next block.
    pub fn context(&self) -> OwnedContext {
        OwnedContext {
            parent: self.tip().clone(),
            history: self.history(),
            mmr_root: self.mmr.root(),
        }
    }
    /// Median-time-past of the tip: what `after_time` conditions of the next
    /// block's transactions are compared with.
    pub fn mtp(&self) -> u64 {
        median_time_past(&self.history())
    }
    /// Transaction context of the next block.
    pub fn tx_context(&self) -> TxContext<'_> {
        TxContext {
            params: &self.params,
            domain: self.domain,
            height: self.height() + 1,
            mtp: self.mtp(),
        }
    }

    /// Full validation of `block` on top of the tip at wall-clock time `now`.
    pub fn check_at(&self, block: &Block, now: u64) -> Result<BlockEffects> {
        let ctx = self.context();
        check_block(&self.params, &self.pow, self, &ctx.as_ctx(), block, now)
    }
    /// Full validation of `block` with the clock at the block's timestamp.
    pub fn check(&self, block: &Block) -> Result<BlockEffects> {
        self.check_at(block, block.header.timestamp)
    }

    /// Applies the effects of a validated block. Refuses effects that do not
    /// fit the state (and then changes nothing).
    pub fn apply(&mut self, header: &BlockHeader, fx: &BlockEffects) -> Result<()> {
        let misfit = |m| Err(CoreError::Invalid(m));
        for (o, u) in &fx.spent {
            if self.utxos.get(o) != Some(u) {
                return misfit("effects spend an output the state does not hold");
            }
        }
        for (o, _) in &fx.created {
            if self.utxos.contains_key(o) {
                return misfit("effects create an output the state already holds");
            }
        }
        for ch in &fx.name_changes {
            if self.names.get(&ch.name).copied() != ch.old {
                return misfit("effects change a name record the state does not hold");
            }
        }
        for s in &fx.shares {
            if self.shares.contains(s) {
                return misfit("effects credit a share twice");
            }
        }
        let undo = Undo {
            fx: fx.clone(),
            prev_pool: self.pool,
            prev_accounts: fx
                .reward
                .accounts
                .iter()
                .map(|(o, _)| (*o, self.accounts.get(o).copied()))
                .collect(),
        };
        for (o, _) in &fx.spent {
            self.utxos.remove(o);
        }
        for (o, u) in &fx.created {
            self.utxos.insert(*o, u.clone());
        }
        for ch in &fx.name_changes {
            self.names.insert(ch.name.clone(), ch.new);
        }
        self.pool = fx.reward.pool;
        for (o, a) in &fx.reward.accounts {
            match a {
                Some(a) => self.accounts.insert(*o, *a),
                None => self.accounts.remove(o),
            };
        }
        self.shares.extend(fx.shares.iter().copied());
        self.mmr
            .push(MmrNode::leaf(&header.hash(), header.difficulty));
        self.headers.push(header.clone());
        self.undo.push(undo);
        Ok(())
    }

    /// Undoes the last applied block exactly. Returns its header, or `None`
    /// when only the genesis block is left.
    pub fn undo(&mut self) -> Option<BlockHeader> {
        let u = self.undo.pop()?;
        let header = self.headers.pop()?;
        self.mmr.pop();
        for s in &u.fx.shares {
            self.shares.remove(s);
        }
        for (o, a) in &u.prev_accounts {
            match a {
                Some(a) => self.accounts.insert(*o, *a),
                None => self.accounts.remove(o),
            };
        }
        self.pool = u.prev_pool;
        for ch in &u.fx.name_changes {
            match ch.old {
                Some(old) => self.names.insert(ch.name.clone(), old),
                None => self.names.remove(&ch.name),
            };
        }
        for (o, _) in &u.fx.created {
            self.utxos.remove(o);
        }
        for (o, utxo) in &u.fx.spent {
            self.utxos.insert(*o, utxo.clone());
        }
        Some(header)
    }

    /// Validates `block` (clock at its timestamp) and applies it.
    pub fn accept(&mut self, block: &Block) -> Result<BlockEffects> {
        let fx = self.check(block)?;
        self.apply(&block.header, &fx)?;
        Ok(fx)
    }

    /// Validates and applies a block that carries **no proof of work**: every
    /// check of [`check_block`] except rule 6 of specification section 8.2
    /// (the header's KryptoHash) and the wall-clock rule 3. For replaying
    /// reference chains built without mining; never a substitute for
    /// [`MemChain::accept`].
    pub fn accept_unmined(&mut self, block: &Block) -> Result<BlockEffects> {
        let ctx = self.context();
        let h = &block.header;
        let bad = |m| Err(CoreError::Invalid(m));
        if !h.version_is_valid() {
            return bad("unsupported header version");
        }
        if h.height != ctx.parent.height + 1 || h.prev != ctx.parent.hash() {
            return bad("header does not extend its parent");
        }
        if h.timestamp <= median_time_past(&ctx.history) {
            return bad("timestamp not after median time past");
        }
        if h.difficulty != consensus::expected_difficulty(&self.params, &ctx.history) {
            return bad("wrong difficulty");
        }
        if h.mmr_root != ctx.mmr_root {
            return bad("wrong MMR root");
        }
        let fx = consensus::check_block_body(&self.params, &self.pow, self, &ctx.as_ctx(), block)?;
        self.apply(h, &fx)?;
        Ok(fx)
    }

    /// What a node does with a block from the network: decode, validate,
    /// apply.
    pub fn submit_bytes(&mut self, bytes: &[u8]) -> Result<BlockEffects> {
        let block = Block::from_bytes(bytes)?;
        self.accept(&block)
    }

    /// Hash over the complete state: sorted unspent outputs, name records,
    /// pool, accounts, credited shares, the header chain and the MMR root.
    pub fn state_digest(&self) -> Hash32 {
        let mut w = crate::codec::Writer::default();
        w.u64(self.utxos.len() as u64);
        for (o, u) in &self.utxos {
            o.encode(&mut w);
            w.bytes(&u.output.to_bytes());
            w.u64(u.height).u8(u.reward as u8);
        }
        w.u64(self.names.len() as u64);
        for (name, rec) in &self.names {
            w.bytes(name);
            w.raw(&rec.to_bytes());
        }
        w.u64(self.pool);
        w.u64(self.accounts.len() as u64);
        for (owner, a) in &self.accounts {
            w.raw(owner).raw(&a.to_bytes());
        }
        w.u64(self.shares.len() as u64);
        for s in &self.shares {
            w.raw(s);
        }
        w.u64(self.headers.len() as u64);
        for h in &self.headers {
            w.raw(&h.hash());
        }
        w.raw(&self.mmr.root());
        tagged("Qubiqoin/test/state-digest/v1", &w.0)
    }

    /// Sum of the values of all unspent outputs.
    pub fn utxo_value(&self) -> u128 {
        self.utxos.values().map(|u| u.output.value() as u128).sum()
    }
    /// Sum of all account balances.
    pub fn account_value(&self) -> u128 {
        self.accounts.values().map(|a| a.amount as u128).sum()
    }
    /// The supply invariant of specification section 10.2:
    /// `issued(h) = pool + sum(account balances) + sum(unspent output values)`.
    pub fn check_supply(&self) -> core::result::Result<(), String> {
        let issued = emission::issued_through(self.height()) as u128;
        let held = self.pool as u128 + self.account_value() + self.utxo_value();
        if issued == held {
            Ok(())
        } else {
            Err(format!(
                "height {}: issued {issued}, pool {} + accounts {} + outputs {} = {held}",
                self.height(),
                self.pool,
                self.account_value(),
                self.utxo_value()
            ))
        }
    }

    /// Unspent outputs controlled by `commitment`, in outpoint order.
    pub fn outputs_of(&self, commitment: &Hash32) -> Vec<(OutPoint, Utxo)> {
        self.utxos
            .iter()
            .filter(|(_, u)| u.output.commitment() == Some(commitment))
            .map(|(o, u)| (*o, u.clone()))
            .collect()
    }
    /// Unspent outputs of `commitment` that the next block may spend
    /// (reward outputs only once mature).
    pub fn spendable_of(&self, commitment: &Hash32) -> Vec<(OutPoint, Utxo)> {
        let next = self.height() + 1;
        self.outputs_of(commitment)
            .into_iter()
            .filter(|(_, u)| !u.reward || next >= u.height + self.params.reward_maturity)
            .collect()
    }

    /// Timestamp one target spacing after the tip.
    pub fn next_timestamp(&self) -> u64 {
        self.tip().timestamp + crate::difficulty::TARGET_SPACING
    }

    /// An unmined valid block on the tip (see [`consensus::build_template`]):
    /// shares and transactions that are not includable are dropped.
    pub fn template(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> Result<Block> {
        let ctx = self.context();
        consensus::build_template(
            &self.params,
            self,
            &ctx.as_ctx(),
            miner,
            shares,
            txs,
            timestamp,
        )
    }

    /// An unmined block on the tip that contains exactly the given shares
    /// and transactions in the given order, valid or not. The header commits
    /// to the body as well as it can: `tx_root`, `witness_root` and
    /// `share_root` are always right; fees, payouts and the filter count the
    /// transactions that pass every check but signature verification. So a
    /// block whose only fault is a bad signature is rejected for that reason
    /// and no other.
    pub fn template_unchecked(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
        timestamp: u64,
    ) -> Block {
        let ctx = self.context();
        let height = self.height() + 1;
        let prev = self.tip().hash();
        let difficulty = consensus::expected_difficulty(&self.params, &ctx.history);
        let sc = consensus::ShareContext {
            height,
            prev,
            difficulty,
            block_hash: None,
            history: &ctx.history,
        };
        let weights: Vec<(Hash32, u128)> = shares
            .iter()
            .map(|s| {
                (
                    s.miner,
                    check_share_context(self, &sc, s).unwrap_or(s.difficulty),
                )
            })
            .collect();
        let tctx = TxContext {
            params: &self.params,
            domain: self.domain,
            height,
            mtp: median_time_past(&ctx.history),
        };
        let mut overlay = TxOverlay::new();
        let mut fees = 0u64;
        for t in &txs {
            if let Ok(pt) = check_tx(&tctx, self, &overlay, t) {
                let fx = pt.effects_unverified();
                if let Some(total) = fees.checked_add(fx.fee)
                    && overlay.apply(fx).is_ok()
                {
                    fees = total;
                }
            }
        }
        let mut header = BlockHeader {
            version: HEADER_VERSION,
            height,
            prev,
            mmr_root: ctx.mmr_root,
            tx_root: tx_root(&txs),
            witness_root: witness_root(&txs),
            share_root: reward::share_root(&shares),
            filter_hash: [0; 32],
            payout_digest: [0; 32],
            miner,
            timestamp,
            difficulty,
            nonce: 0,
        };
        if let Ok(body) = assemble_body(&self.params, self, &header, &weights, &overlay, fees) {
            header.payout_digest = reward::payout_digest(&body.reward.payouts);
            header.filter_hash = filter::filter_hash(&body.filter);
        }
        Block {
            header,
            shares,
            txs,
        }
    }

    /// The KryptoHash output for `header` with its current nonce, computed
    /// from the full dataset when the network's dataset is small (DEVNET
    /// parameters) and from the cache otherwise. Both give the same hash.
    fn kryptohash(&self, ds: Option<&Dataset>, pow_hash: &Hash32, header: &BlockHeader) -> Hash32 {
        match ds {
            Some(ds) => {
                qubiqoin_pow::hash_full(ds, &qubiqoin_pow::header_words(pow_hash), header.nonce)
            }
            None => self.pow.pow_hash(header.height, pow_hash, header.nonce),
        }
    }

    /// The full dataset of the epoch of `height`, generated once per process
    /// and chain, for networks with DEVNET-sized datasets only.
    fn dataset(&self, height: u64) -> Option<Arc<Dataset>> {
        const SMALL: u64 = 64 << 20;
        if self.params.pow.dataset_max_bytes > SMALL {
            return None;
        }
        /// Full datasets by (chain seed, epoch).
        type Datasets = Mutex<HashMap<(Hash32, u64), Arc<Dataset>>>;
        static DATASETS: OnceLock<Datasets> = OnceLock::new();
        let epoch = qubiqoin_pow::epoch_of(height);
        let key = (*self.pow.chain_seed(), epoch);
        let mut map = DATASETS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .expect("dataset cache");
        Some(
            map.entry(key)
                .or_insert_with(|| {
                    let cache = self.pow.cache(epoch);
                    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
                    Arc::new(Dataset::generate(&self.params.pow, &cache, threads))
                })
                .clone(),
        )
    }

    /// Searches the nonce that makes `header` a valid block header.
    pub fn mine(&self, header: &mut BlockHeader) {
        let ph = header.pow_hash();
        let ds = self.dataset(header.height);
        while !qubiqoin_pow::meets_difficulty(
            &self.kryptohash(ds.as_deref(), &ph, header),
            header.difficulty,
        ) {
            header.nonce = header.nonce.wrapping_add(1);
        }
        assert!(
            self.pow
                .verify(header.height, &ph, header.nonce, header.difficulty),
            "full-dataset and light hashes disagree"
        );
    }

    /// Searches a nonce that makes `header` a share: it meets the share
    /// target but not the block target.
    pub fn mine_share(&self, header: &mut BlockHeader) {
        let ph = header.pow_hash();
        let ds = self.dataset(header.height);
        let share_d = reward::share_difficulty(header.difficulty);
        loop {
            header.nonce = header.nonce.wrapping_add(1);
            let hash = self.kryptohash(ds.as_deref(), &ph, header);
            if qubiqoin_pow::meets_difficulty(&hash, share_d)
                && !qubiqoin_pow::meets_difficulty(&hash, header.difficulty)
            {
                return;
            }
        }
    }

    /// A header for `miner` on the current tip, mined as a share (to be
    /// credited by a later block built on the same tip or within the share
    /// window). `salt` makes different shares of the same miner differ.
    pub fn share(&self, miner: Hash32, salt: u64) -> BlockHeader {
        let mut h = self
            .template(miner, vec![], vec![], self.next_timestamp())
            .expect("template")
            .header;
        h.nonce = salt << 32;
        self.mine_share(&mut h);
        h
    }

    /// A mined valid block on the tip, one target spacing after it.
    pub fn mine_block(
        &self,
        miner: Hash32,
        shares: Vec<BlockHeader>,
        txs: Vec<Transaction>,
    ) -> Block {
        let mut b = self
            .template(miner, shares, txs, self.next_timestamp())
            .expect("template");
        self.mine(&mut b.header);
        b
    }

    /// A mined block on the tip that contains exactly `txs`, valid or not
    /// (see [`MemChain::template_unchecked`]).
    pub fn mine_block_unchecked(&self, miner: Hash32, txs: Vec<Transaction>) -> Block {
        let mut b = self.template_unchecked(miner, vec![], txs, self.next_timestamp());
        self.mine(&mut b.header);
        b
    }

    /// Mines a valid block with `txs` and applies it. Panics if a
    /// transaction was dropped by the template or the block is rejected.
    pub fn extend(&mut self, miner: Hash32, txs: Vec<Transaction>) -> Block {
        let n = txs.len();
        let b = self.mine_block(miner, vec![], txs);
        assert_eq!(b.txs.len(), n, "a transaction was not includable");
        self.accept(&b).expect("valid block");
        b
    }

    /// Mines and applies `n` empty blocks for `miner`.
    pub fn extend_empty(&mut self, miner: Hash32, n: u64) {
        for _ in 0..n {
            self.extend(miner, vec![]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallets_are_deterministic_and_distinct() {
        let a = wallet(1000);
        let b = wallet(1001);
        assert!(std::ptr::eq(a, wallet(1000)));
        assert_ne!(a.key_id, b.key_id);
        assert_eq!(TestWallet::from_index(1000).key_id, a.key_id);
        assert_eq!(a.bundle.key_id(), a.key_id);
        assert_eq!(a.policy().branches()[0].keys, vec![a.key_id]);
        assert_ne!(a.commitment(), b.commitment());
    }

    #[test]
    fn rng_is_deterministic() {
        let mut a = TestRng(7);
        let mut b = TestRng(7);
        let xs: Vec<u64> = (0..5).map(|_| a.next_u64()).collect();
        let ys: Vec<u64> = (0..5).map(|_| b.next_u64()).collect();
        assert_eq!(xs, ys);
        assert_ne!(xs[0], xs[1]);
        assert!(a.below(10) < 10);
        assert_ne!(a.bytes32(), b.bytes32());
    }

    #[test]
    fn empty_chain_mines_applies_and_undoes() {
        let mut c = MemChain::new(Network::Devnet);
        let miner = [0x42; 32];
        let d0 = c.state_digest();
        c.check_supply().unwrap();
        let mut digests = vec![d0];
        for _ in 0..12 {
            c.extend(miner, vec![]);
            c.check_supply().unwrap();
            digests.push(c.state_digest());
        }
        assert_eq!(c.height(), 12);
        // Payouts began once the first credit was `payout_interval` blocks old.
        assert!(!c.outputs_of(&miner).is_empty());
        assert!(c.outputs_of(&miner).iter().all(|(_, u)| u.reward));
        for i in (0..12).rev() {
            c.undo().unwrap();
            assert_eq!(c.state_digest(), digests[i]);
            c.check_supply().unwrap();
        }
        assert!(c.undo().is_none());
        assert_eq!(c.state_digest(), d0);
    }
}
