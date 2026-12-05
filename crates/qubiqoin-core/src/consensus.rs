// Derived from Genoryn Krypton (krypton-core/src/consensus.rs); see NOTICE.

//! Consensus validation of headers, shares, transactions and blocks.
//!
//! The header, share and reward rules are upstream's. The transaction rules
//! are those of the transparent system (specification sections 5, 6 and 9):
//! every input names an unspent output and carries the output's policy, the
//! selected branch and exactly `k` PQ-DUAL-v1 authorizations.
//!
//! Validation is split in two so that everything cheap runs before anything
//! expensive:
//!
//! 1. [`check_tx`] performs every structural and contextual check and
//!    computes the message each authorization must have signed. It verifies
//!    no signature.
//! 2. [`PendingTx::verify_signatures`] verifies the signatures.
//!
//! [`check_block`] runs step 1 for all transactions in order and step 2 for
//! all of them in parallel at the very end, after the share proofs of work.
//!
//! A [`CoreError::Storage`] error from the state view is passed on unchanged:
//! a state that cannot be read is never treated as "not found", "unspent" or
//! "valid".

use crate::difficulty::{checked_next_difficulty, next_difficulty};
use crate::emission::{self, subsidy};
use crate::filter;
use crate::names::{self, NameChange, NameRecord};
use crate::params::*;
use crate::policy::{Branch, Policy, policy_commitment};
use crate::reward::{self, RewardEffects, RewardView};
use crate::sighash::{SighashBase, SighashCache, SighashFlag, auth_message};
use crate::tx::{OutPoint, Transaction, TxIds, TxOut, Witness};
use crate::types::*;
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::hash::sha256;
use qubiqoin_crypto::pqdual::{self, KeyBundle, PROFILE_V1};
use qubiqoin_pow::Verifier;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

/// An unspent output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utxo {
    /// The output. A reward output is a PAY output.
    pub output: TxOut,
    /// Height of the block that created it.
    pub height: u64,
    /// Whether consensus created it as a reward payout (specification
    /// section 10.1); such an output is spendable from `height + maturity`.
    pub reward: bool,
}

/// State a block is validated against (the main chain up to the block's parent).
///
/// Every method that reads the state returns a `Result`. An implementation
/// must return `Err(CoreError::Storage(..))` when it cannot read its
/// storage, never `Ok(None)` or `Ok(false)`: "could not read" and "not
/// there" are different answers and validation treats them differently.
pub trait StateView: RewardView {
    /// The unspent output at `outpoint`, if it exists and is unspent.
    fn utxo(&self, outpoint: &OutPoint) -> Result<Option<Utxo>>;
    /// The record of `name`, if the name was ever registered (the record may
    /// have expired; liveness is decided by validation).
    fn name(&self, name: &[u8]) -> Result<Option<NameRecord>>;
    /// Hash of the main-chain block at `height` (up to the parent).
    fn main_hash(&self, height: u64) -> Result<Option<Hash32>>;
    /// Whether a share with this hash was already credited on the main chain.
    fn share_seen(&self, hash: &Hash32) -> Result<bool>;
}

/// Context of the parent block.
pub struct ParentContext<'a> {
    pub parent: &'a BlockHeader,
    /// (timestamp, difficulty) of recent blocks ending with the parent, oldest first.
    /// It must hold at least the last 11 blocks (or all of them on a shorter
    /// chain); nodes hand in the last `WINDOW + 1` (`difficulty::WINDOW`).
    pub history: &'a [(u64, u128)],
    /// MMR root over all blocks up to and including the parent.
    pub mmr_root: Hash32,
}

/// The state changes of a valid block. Returned only when every check has
/// passed, signatures included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEffects {
    /// Outputs of earlier blocks that this block spends, with what they
    /// were, in spending order. To apply: remove them. To undo: put them back.
    pub spent: Vec<(OutPoint, Utxo)>,
    /// Outputs this block adds to the unspent set: transaction outputs that
    /// are not spent again inside the block, in block order, then the reward
    /// outputs (`reward = true`). An output created and spent inside the
    /// block appears in neither list.
    pub created: Vec<(OutPoint, Utxo)>,
    /// For every name the block touched: its record before the block and
    /// after it.
    pub name_changes: Vec<NameChange>,
    /// Sum of the transaction fees.
    pub fees: u64,
    pub subsidy: u64,
    pub reward: RewardEffects,
    /// Hashes of the shares this block credits (its own header excluded).
    pub shares: Vec<Hash32>,
    /// The block's compact filter (specification section 11).
    pub filter: Vec<u8>,
}

pub use crate::types::genesis_block;

/// Median of the last `min(11, len)` timestamps (the upper median: sort
/// ascending, take index `len / 2`).
pub fn median_time_past(history: &[(u64, u128)]) -> u64 {
    let n = history.len().min(MEDIAN_TIME_WINDOW);
    let mut ts: Vec<u64> = history
        .iter()
        .skip(history.len() - n)
        .map(|x| x.0)
        .collect();
    ts.sort_unstable();
    ts.get(ts.len() / 2).copied().unwrap_or(0)
}

pub fn expected_difficulty(p: &ChainParams, history: &[(u64, u128)]) -> u128 {
    next_difficulty(history, p.initial_difficulty)
}

/// Contextual header checks including proof of work (specification section 8.2).
///
/// Returns [`CoreError::Future`] for a header that passes every other rule
/// but whose timestamp is more than [`MAX_FUTURE_DRIFT`] seconds after `now`.
/// Such a header is not invalid: the caller keeps it and tries again later.
/// The future check is made last, so a header that breaks any other rule is
/// reported as invalid whatever its timestamp.
pub fn check_header(
    p: &ChainParams,
    pow: &Verifier,
    ctx: &ParentContext,
    h: &BlockHeader,
    now: u64,
) -> Result<()> {
    let bad = |m| Err(CoreError::Invalid(m));
    // Specification section 2: no header is valid under parameters that are
    // not a QUBIQOIN network (an initial difficulty below the minimum).
    p.validate()?;
    if !h.version_is_valid() {
        return bad("unsupported header version");
    }
    if ctx.parent.height.checked_add(1) != Some(h.height) || h.prev != ctx.parent.hash() {
        return bad("header does not extend its parent");
    }
    if h.timestamp <= median_time_past(ctx.history) {
        return bad("timestamp not after median time past");
    }
    // Rule 2a (decision 0004): without it timestamps could lower the difficulty.
    if h.timestamp < ctx.parent.timestamp {
        return bad("timestamp below the parent's");
    }
    // Specification section 8.4: a history whose parent is dated before the
    // grandparent is invalid (rule 2a); it is rejected rather than wrapped.
    let Some(difficulty) = checked_next_difficulty(ctx.history, p.initial_difficulty) else {
        return bad("difficulty history goes back in time");
    };
    if h.difficulty != difficulty {
        return bad("wrong difficulty");
    }
    if h.mmr_root != ctx.mmr_root {
        return bad("wrong MMR root");
    }
    // Any 32 bytes are a valid miner commitment (the upstream canonical-owner
    // check belonged to the shielded note format).
    if !pow.verify(h.height, &h.pow_hash(), h.nonce, h.difficulty) {
        return bad("insufficient proof of work");
    }
    if h.timestamp > now.saturating_add(MAX_FUTURE_DRIFT) {
        return Err(CoreError::Future);
    }
    Ok(())
}

/// Where a share would be credited: a block at `height` on top of `prev`, whose
/// difficulty is `difficulty`; `history` ends with the block at `height - 1`.
pub struct ShareContext<'a> {
    pub height: u64,
    pub prev: Hash32,
    pub difficulty: u128,
    pub block_hash: Option<Hash32>,
    pub history: &'a [(u64, u128)],
}

/// Checks that `s` may be credited in the block described by `sc` (everything but
/// proof of work; specification section 8.6). Returns the share's weight.
pub fn check_share_context(
    view: &impl StateView,
    sc: &ShareContext,
    s: &BlockHeader,
) -> Result<u128> {
    let bad = |m| Err(CoreError::Invalid(m));
    if !s.version_is_valid() {
        return bad("unsupported share version");
    }
    // 1 <= s.height <= h and s.height + SHARE_WINDOW > h.
    if s.height == 0 || s.height > sc.height || sc.height - s.height >= SHARE_WINDOW {
        return bad("share outside the inclusion window");
    }
    let hash = s.hash();
    if Some(hash) == sc.block_hash || view.share_seen(&hash)? {
        return bad("share already credited");
    }
    if s.height == sc.height {
        if s.prev != sc.prev || s.difficulty != sc.difficulty {
            return bad("share does not build on the parent");
        }
    } else {
        if view.main_hash(s.height - 1)? != Some(s.prev) {
            return bad("share does not build on the main chain");
        }
        if view.main_hash(s.height)? == Some(hash) {
            return bad("main-chain blocks are not shares");
        }
        // The difficulty the main-chain block at s.height had.
        let back = usize::try_from(sc.height - 1 - s.height)
            .map_err(|_| CoreError::Invalid("share history unavailable"))?;
        let Some(&(_, d)) = sc
            .history
            .len()
            .checked_sub(back + 1)
            .and_then(|i| sc.history.get(i))
        else {
            return bad("share history unavailable");
        };
        if s.difficulty != d {
            return bad("wrong share difficulty");
        }
    }
    Ok(s.difficulty)
}

pub fn check_share_pow(pow: &Verifier, s: &BlockHeader) -> Result<()> {
    if pow.verify(
        s.height,
        &s.pow_hash(),
        s.nonce,
        reward::share_difficulty(s.difficulty),
    ) {
        Ok(())
    } else {
        Err(CoreError::Invalid("share has insufficient proof of work"))
    }
}

// ---------------------------------------------------------------------------
// Transactions
// ---------------------------------------------------------------------------

/// Where a transaction is validated: the network, the height of the block
/// that would include it and the median-time-past of that block's parent.
#[derive(Clone, Debug)]
pub struct TxContext<'a> {
    pub params: &'a ChainParams,
    /// `DOMAIN` of the network (specification section 2).
    pub domain: Hash32,
    /// Height of the including block.
    pub height: u64,
    /// Median-time-past of the including block's parent.
    pub mtp: u64,
}

impl<'a> TxContext<'a> {
    pub fn new(params: &'a ChainParams, height: u64, mtp: u64) -> Self {
        Self {
            params,
            domain: params.domain(),
            height,
            mtp,
        }
    }
}

/// What a valid transaction does to the state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxEffects {
    pub txid: Hash32,
    pub wtxid: Hash32,
    /// Serialized size in bytes.
    pub size: usize,
    /// `sum(input values) - sum(output values)`.
    pub fee: u64,
    /// The outputs the inputs spend, in input order.
    pub spent: Vec<(OutPoint, Utxo)>,
    /// The spendable outputs created (every kind but DATA), in output order.
    pub created: Vec<(OutPoint, Utxo)>,
    /// The change to a name record, if the transaction has a NAME output.
    pub name_change: Option<NameChange>,
}

/// One authorization still to be verified.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AuthJob {
    input: usize,
    auth: usize,
    /// `A` of specification section 6.3 for this participant.
    message: Hash32,
}

/// A transaction that passed every check except signature verification.
///
/// **Its signatures have not been verified.** Nothing about it may be acted
/// on (relayed, mined, applied to a wallet or a state) until
/// [`PendingTx::verify_signatures`] has returned `Ok`. The only use of
/// [`PendingTx::effects_unverified`] is to validate later transactions of
/// the same batch before the signatures of all of them are verified together.
#[derive(Clone, Debug)]
pub struct PendingTx {
    effects: TxEffects,
    auths: Vec<AuthJob>,
}

impl PendingTx {
    /// The effects the transaction will have if its signatures are valid.
    pub fn effects_unverified(&self) -> &TxEffects {
        &self.effects
    }
    /// Number of participant authorizations (signature pairs) to verify.
    pub fn signature_count(&self) -> usize {
        self.auths.len()
    }
    /// Verifies every PQ-DUAL-v1 authorization of `tx`, which must be the
    /// transaction this value was made from, and returns the effects. Both
    /// signatures of every participant are required.
    pub fn verify_signatures(self, tx: &Transaction) -> Result<TxEffects> {
        if tx.wtxid() != self.effects.wtxid {
            return Err(CoreError::Invalid(
                "signatures verified against another transaction",
            ));
        }
        self.verify_all(tx)?;
        Ok(self.effects)
    }
    /// Verification without the identity check (the caller guarantees `tx`
    /// is the transaction this value was made from).
    fn verify_all(&self, tx: &Transaction) -> Result<()> {
        self.auths
            .par_iter()
            .try_for_each(|job| verify_auth_job(tx, job))
    }
}

fn verify_auth_job(tx: &Transaction, job: &AuthJob) -> Result<()> {
    let bad = CoreError::Invalid("invalid authorization");
    let Some(auth) = tx
        .witnesses
        .get(job.input)
        .and_then(|w| w.auths.get(job.auth))
    else {
        return Err(bad);
    };
    let Ok(bundle) = KeyBundle::from_bytes(auth.key_bundle.as_ref()) else {
        return Err(bad);
    };
    // `verify_auth` requires both the ML-DSA-87 and the SLH-DSA signature.
    if pqdual::verify_auth(&bundle, &job.message, &auth.ml_sig[..], &auth.slh_sig[..]) {
        Ok(())
    } else {
        Err(bad)
    }
}

/// Outputs created and spent by transactions validated earlier in the same
/// block (or by pending transactions a mempool has accepted), layered over a
/// [`StateView`].
#[derive(Clone, Debug, Default)]
pub struct TxOverlay {
    /// Outputs created in the overlay and not spent in it.
    unspent: HashMap<OutPoint, Utxo>,
    /// Every outpoint spent in the overlay.
    spent: HashSet<OutPoint>,
    /// Position in `name_log` of every name changed in the overlay.
    names: HashMap<Vec<u8>, usize>,
    /// (outpoint, what it was, whether the overlay itself created it).
    spent_log: Vec<(OutPoint, Utxo, bool)>,
    created_log: Vec<(OutPoint, Utxo)>,
    /// Per name: the record before the overlay and the latest record.
    name_log: Vec<NameChange>,
}

impl TxOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    /// The unspent output at `outpoint` as seen through the overlay.
    /// `Err(DoubleSpend)` if the overlay already spent it.
    pub fn utxo(&self, view: &impl StateView, outpoint: &OutPoint) -> Result<Option<Utxo>> {
        if self.spent.contains(outpoint) {
            return Err(CoreError::DoubleSpend);
        }
        if let Some(u) = self.unspent.get(outpoint) {
            return Ok(Some(u.clone()));
        }
        view.utxo(outpoint)
    }

    /// Whether `outpoint` was ever seen (unspent, or spent in the overlay).
    fn exists(&self, view: &impl StateView, outpoint: &OutPoint) -> Result<bool> {
        Ok(self.spent.contains(outpoint)
            || self.unspent.contains_key(outpoint)
            || view.utxo(outpoint)?.is_some())
    }

    /// The record of `name` as seen through the overlay.
    pub fn name(&self, view: &impl StateView, name: &[u8]) -> Result<Option<NameRecord>> {
        if let Some(i) = self.names.get(name) {
            return Ok(self.name_log.get(*i).map(|c| c.new));
        }
        view.name(name)
    }

    /// Adds the effects of a transaction that was checked against this
    /// overlay in its current state. Refuses effects that do not fit (an
    /// output spent twice, an output created twice) and then changes nothing.
    pub fn apply(&mut self, fx: &TxEffects) -> Result<()> {
        let mut seen = HashSet::new();
        for (o, _) in &fx.spent {
            if self.spent.contains(o) || !seen.insert(*o) {
                return Err(CoreError::DoubleSpend);
            }
        }
        for (o, _) in &fx.created {
            if self.spent.contains(o) || self.unspent.contains_key(o) || !seen.insert(*o) {
                return Err(CoreError::Invalid("output already exists"));
            }
        }
        for (o, u) in &fx.spent {
            let own = self.unspent.remove(o).is_some();
            self.spent.insert(*o);
            self.spent_log.push((*o, u.clone(), own));
        }
        for (o, u) in &fx.created {
            self.unspent.insert(*o, u.clone());
            self.created_log.push((*o, u.clone()));
        }
        if let Some(ch) = &fx.name_change {
            match self
                .names
                .get(&ch.name)
                .and_then(|i| self.name_log.get_mut(*i))
            {
                Some(entry) => entry.new = ch.new,
                None => {
                    self.names.insert(ch.name.clone(), self.name_log.len());
                    self.name_log.push(ch.clone());
                }
            }
        }
        Ok(())
    }
}

/// The stateless part of input validation (specification section 5.1, rules
/// 3 to 8 as far as they need no chain state): the witness's policy decodes
/// canonically, the branch exists, the preimage is present exactly when the
/// branch has a hash lock and satisfies it, there are exactly `k`
/// authorizations with strictly ascending key indexes below `n`, and every
/// authorization carries a defined sighash flag, key profile `0x01` and the
/// key bundle the policy names.
fn check_witness(
    tx: &Transaction,
    index: usize,
    w: &Witness,
) -> Result<(Branch, Vec<(SighashFlag, Hash32)>)> {
    let bad = |m| Err(CoreError::Invalid(m));
    let Ok(policy) = Policy::decode(&w.policy) else {
        return bad("witness policy is not a canonical policy");
    };
    let Some(branch) = policy.branch(w.branch) else {
        return bad("witness selects a branch the policy does not have");
    };
    match (&branch.hashlock, &w.preimage) {
        (Some(lock), Some(preimage)) => {
            if sha256(preimage) != *lock {
                return bad("wrong hash lock preimage");
            }
        }
        (None, None) => {}
        (Some(_), None) => return bad("missing hash lock preimage"),
        (None, Some(_)) => return bad("preimage for a branch without a hash lock"),
    }
    if w.auths.len() != branch.k as usize {
        return bad("wrong number of authorizations");
    }
    let mut signers = Vec::with_capacity(w.auths.len());
    let mut last: Option<u8> = None;
    for a in &w.auths {
        if last.is_some_and(|l| a.key_index <= l) {
            return bad("key indexes not strictly ascending");
        }
        last = Some(a.key_index);
        let Some(key_id) = branch.keys.get(a.key_index as usize) else {
            return bad("key index out of range");
        };
        let Some(flag) = SighashFlag::from_u8(a.sighash_flag) else {
            return bad("undefined sighash flag");
        };
        if flag.base() == SighashBase::Single && index >= tx.outputs.len() {
            return bad("SINGLE without a matching output");
        }
        if a.key_bundle.first() != Some(&PROFILE_V1) {
            return bad("unknown key profile");
        }
        if a.key_id() != *key_id {
            return bad("key bundle does not match the policy");
        }
        signers.push((flag, *key_id));
    }
    Ok((branch.clone(), signers))
}

/// Full contextual validation of one transaction (specification sections
/// 5.1, 5.2 and 9) against `view` plus `overlay`, **except signature
/// verification**. Usable by a mempool: `ctx` then describes the next block.
///
/// The overlay is not changed. To validate another transaction on top of
/// this one, pass the result's [`PendingTx::effects_unverified`] to
/// [`TxOverlay::apply`].
pub fn check_tx(
    ctx: &TxContext,
    view: &impl StateView,
    overlay: &TxOverlay,
    tx: &Transaction,
) -> Result<PendingTx> {
    check_tx_with_ids(ctx, view, overlay, tx, tx.ids())
}

/// [`check_tx`] followed by signature verification.
pub fn check_tx_full(
    ctx: &TxContext,
    view: &impl StateView,
    overlay: &TxOverlay,
    tx: &Transaction,
) -> Result<TxEffects> {
    let pending = check_tx(ctx, view, overlay, tx)?;
    pending.verify_all(tx)?;
    Ok(pending.effects)
}

fn check_tx_with_ids(
    ctx: &TxContext,
    view: &impl StateView,
    overlay: &TxOverlay,
    tx: &Transaction,
    ids: TxIds,
) -> Result<PendingTx> {
    let bad = |m| Err(CoreError::Invalid(m));
    let p = ctx.params;

    // Section 5: structure and bounds, including "no two inputs reference
    // the same outpoint" and the value bounds of the outputs.
    tx.check_bounds()?;
    let mut name_outputs = 0usize;
    for o in &tx.outputs {
        if let TxOut::Name { name, .. } = o {
            name_outputs += 1;
            if !names::is_valid_name(name) {
                return bad("malformed name");
            }
        }
    }
    if name_outputs > 1 {
        return bad("more than one NAME output");
    }

    // Section 5.1, the part that needs no state.
    let mut plans = Vec::with_capacity(tx.witnesses.len());
    for (i, w) in tx.witnesses.iter().enumerate() {
        plans.push(check_witness(tx, i, w)?);
    }

    // Section 5.1, rules 1 to 3 and 6, against the state.
    let mut spent_utxos: Vec<Utxo> = Vec::with_capacity(tx.inputs.len());
    for ((input, w), (branch, _)) in tx.inputs.iter().zip(&tx.witnesses).zip(&plans) {
        let Some(utxo) = overlay.utxo(view, input)? else {
            return Err(CoreError::MissingInput);
        };
        if utxo.reward {
            match utxo.height.checked_add(p.reward_maturity) {
                Some(mature) if ctx.height >= mature => {}
                _ => return bad("reward output is not mature"),
            }
        }
        let Some(commitment) = utxo.output.commitment() else {
            return bad("input spends an unspendable output");
        };
        if policy_commitment(&w.policy) != *commitment {
            return bad("witness policy does not match the spent output");
        }
        if branch.after_height.is_some_and(|h| ctx.height < h) {
            return bad("branch is locked until a later height");
        }
        if branch.after_time.is_some_and(|t| ctx.mtp < t) {
            return bad("branch is locked until a later time");
        }
        if let Some(older) = branch.older {
            match utxo.height.checked_add(older as u64) {
                Some(unlock) if ctx.height >= unlock => {}
                _ => return bad("spent output is not old enough for this branch"),
            }
        }
        spent_utxos.push(utxo);
    }

    // Section 5.2: value.
    let mut value_in: u64 = 0;
    for u in &spent_utxos {
        value_in = value_in
            .checked_add(u.output.value())
            .ok_or(CoreError::Invalid("input value overflow"))?;
    }
    let value_out = tx
        .output_value()
        .ok_or(CoreError::Invalid("output values above the maximum supply"))?;
    let Some(fee) = value_in.checked_sub(value_out) else {
        return bad("outputs exceed inputs");
    };

    // Section 9: names.
    let name_change =
        names::check_name_ops(p, ctx.height, &ids.txid, tx, &spent_utxos, &mut |n| {
            overlay.name(view, n)
        })?;

    // Section 5.2 and 9.4: the fee covers the name fee.
    if fee < names::name_fee(tx) {
        return bad("fee below the name fee");
    }

    // Section 6: the message every authorization must have signed.
    let spent_outputs: Vec<TxOut> = spent_utxos.iter().map(|u| u.output.clone()).collect();
    let cache = SighashCache::new(ctx.domain, tx, &spent_outputs)?;
    let mut auths = Vec::new();
    for (i, (w, (_, signers))) in tx.witnesses.iter().zip(&plans).enumerate() {
        // Participants of one input usually share the flag: hash once per flag.
        let mut messages: Vec<(SighashFlag, Hash32)> = Vec::new();
        for (a, (flag, key_id)) in signers.iter().enumerate() {
            let m = match messages.iter().find(|(f, _)| f == flag) {
                Some((_, m)) => *m,
                None => {
                    let m = cache.message(i, *flag, w.branch)?;
                    messages.push((*flag, m));
                    m
                }
            };
            auths.push(AuthJob {
                input: i,
                auth: a,
                message: auth_message(&m, key_id),
            });
        }
    }

    // The outputs that enter the unspent set.
    let mut created = Vec::new();
    for (j, out) in tx.outputs.iter().enumerate() {
        if !out.is_spendable() {
            continue;
        }
        let outpoint = OutPoint {
            txid: ids.txid,
            index: u32::try_from(j).map_err(|_| CoreError::Invalid("output index out of range"))?,
        };
        // Cannot happen without a hash collision; never overwrite an output.
        if overlay.exists(view, &outpoint)? {
            return bad("output already exists");
        }
        created.push((
            outpoint,
            Utxo {
                output: out.clone(),
                height: ctx.height,
                reward: false,
            },
        ));
    }

    let spent = tx.inputs.iter().copied().zip(spent_utxos).collect();
    Ok(PendingTx {
        effects: TxEffects {
            txid: ids.txid,
            wtxid: ids.wtxid,
            size: ids.size,
            fee,
            spent,
            created,
            name_change,
        },
        auths,
    })
}

// ---------------------------------------------------------------------------
// Blocks
// ---------------------------------------------------------------------------

/// Rewards of a block: its own header is a share of its miner, listed first.
pub fn block_rewards(
    p: &ChainParams,
    view: &impl StateView,
    h: &BlockHeader,
    weights: &[(Hash32, u128)],
    fees: u64,
) -> Result<RewardEffects> {
    let mut all = Vec::with_capacity(weights.len() + 1);
    all.push((h.miner, h.difficulty));
    all.extend_from_slice(weights);
    let inflow = subsidy(h.height)
        .checked_add(fees)
        .ok_or(CoreError::Invalid("reward overflow"))?;
    reward::apply(
        view,
        h.height,
        h.difficulty,
        inflow,
        &all,
        p.payout_interval,
    )
}

/// Checks that the body is exactly the one the header commits to (no chain state).
/// A mismatch says nothing about the header itself: its real body may be valid, so a
/// node must reject such a block without remembering the header as invalid.
pub fn check_body_commitments(b: &Block) -> Result<()> {
    if b.shares.len() > MAX_SHARES_PER_BLOCK {
        return Err(CoreError::Invalid("too many shares"));
    }
    let ids: Vec<TxIds> = b.txs.par_iter().map(Transaction::ids).collect();
    check_body_commitments_with_ids(b, &ids)
}

fn check_body_commitments_with_ids(b: &Block, ids: &[TxIds]) -> Result<()> {
    let h = &b.header;
    if b.shares.len() > MAX_SHARES_PER_BLOCK {
        return Err(CoreError::Invalid("too many shares"));
    }
    let txids: Vec<Hash32> = ids.iter().map(|i| i.txid).collect();
    let wtxids: Vec<Hash32> = ids.iter().map(|i| i.wtxid).collect();
    if h.tx_root != tx_root_from_ids(&txids)
        || h.witness_root != witness_root_from_ids(&wtxids)
        || h.share_root != reward::share_root(&b.shares)
    {
        return Err(CoreError::Invalid("block commitments do not match body"));
    }
    Ok(())
}

/// Everything a block's body does after its transactions were validated:
/// rewards, reward outputs and the compact filter.
pub(crate) struct Body {
    pub reward: RewardEffects,
    pub filter: Vec<u8>,
    pub spent: Vec<(OutPoint, Utxo)>,
    pub created: Vec<(OutPoint, Utxo)>,
    pub name_changes: Vec<NameChange>,
}

/// Issuance bound, rewards, reward outputs and filter of the block with
/// header fields `h` (height, prev, miner, difficulty), credited shares
/// `weights`, and transactions whose effects are in `overlay`.
pub(crate) fn assemble_body(
    p: &ChainParams,
    view: &impl StateView,
    h: &BlockHeader,
    weights: &[(Hash32, u128)],
    overlay: &TxOverlay,
    fees: u64,
) -> Result<Body> {
    let bad = |m| Err(CoreError::Invalid(m));
    if emission::issued_through(h.height) > emission::MAX_SUPPLY {
        return bad("supply cap exceeded");
    }
    let reward = block_rewards(p, view, h, weights, fees)?;

    // Net effect of the transactions on the unspent set.
    let spent: Vec<(OutPoint, Utxo)> = overlay
        .spent_log
        .iter()
        .filter(|(_, _, own)| !own)
        .map(|(o, u, _)| (*o, u.clone()))
        .collect();
    let mut created: Vec<(OutPoint, Utxo)> = overlay
        .created_log
        .iter()
        .filter(|(o, _)| overlay.unspent.contains_key(o))
        .cloned()
        .collect();

    // Reward outputs (specification section 10.1).
    for (j, payout) in reward.payouts.iter().enumerate() {
        let index =
            u32::try_from(j).map_err(|_| CoreError::Invalid("payout index out of range"))?;
        let outpoint = reward::payout_outpoint(&h.prev, h.height, index);
        // Cannot happen without a hash collision; never overwrite an output.
        if overlay.exists(view, &outpoint)? {
            return bad("reward output already exists");
        }
        created.push((
            outpoint,
            Utxo {
                output: TxOut::Pay {
                    value: payout.value,
                    commitment: payout.owner,
                },
                height: h.height,
                reward: true,
            },
        ));
    }

    // Compact filter (specification section 11).
    let elements = filter::block_elements(
        overlay.spent_log.iter().map(|(_, u, _)| &u.output),
        overlay.created_log.iter().map(|(_, u)| &u.output),
        reward.payouts.iter().map(|x| &x.owner),
    );
    let filter = filter::build_filter(&h.prev, h.height, &elements);

    Ok(Body {
        reward,
        filter,
        spent,
        created,
        name_changes: overlay.name_log.clone(),
    })
}

/// Full validation of a block on top of `ctx`. Returns the state changes to apply.
///
/// Order: header (with its proof of work), size, body commitments, share
/// ordering and context, transactions in order (everything but signatures),
/// issuance bound, rewards and `payout_digest`, `filter_hash`, share proofs
/// of work in parallel, signatures in parallel. On any failure an error is
/// returned and nothing else: there are no partial effects to apply.
pub fn check_block(
    p: &ChainParams,
    pow: &Verifier,
    view: &impl StateView,
    ctx: &ParentContext,
    b: &Block,
    now: u64,
) -> Result<BlockEffects> {
    check_header(p, pow, ctx, &b.header, now)?;
    check_block_body(p, pow, view, ctx, b)
}

/// Everything [`check_block`] does after the header checks. Not public: a
/// block is valid only if its header is, proof of work included. (The test
/// utilities use it to replay reference chains that carry no proof of work.)
pub(crate) fn check_block_body(
    p: &ChainParams,
    pow: &Verifier,
    view: &impl StateView,
    ctx: &ParentContext,
    b: &Block,
) -> Result<BlockEffects> {
    let bad = |m| Err(CoreError::Invalid(m));
    let h = &b.header;
    if b.shares.len() > MAX_SHARES_PER_BLOCK {
        return bad("too many shares");
    }
    if b.encoded_len() > MAX_BLOCK_BYTES {
        return bad("block too large");
    }
    let ids: Vec<TxIds> = b.txs.par_iter().map(Transaction::ids).collect();
    check_body_commitments_with_ids(b, &ids)?;

    let share_hashes: Vec<Hash32> = b.shares.iter().map(|s| s.hash()).collect();
    if share_hashes.windows(2).any(|w| match w {
        [a, b] => a >= b,
        _ => true,
    }) {
        return bad("shares must be strictly ordered by hash");
    }
    let sc = ShareContext {
        height: h.height,
        prev: h.prev,
        difficulty: h.difficulty,
        block_hash: Some(h.hash()),
        history: ctx.history,
    };
    let weights: Vec<(Hash32, u128)> = b
        .shares
        .iter()
        .map(|s| check_share_context(view, &sc, s).map(|w| (s.miner, w)))
        .collect::<Result<_>>()?;

    // Transactions in order; each sees the outputs of the ones before it.
    let tctx = TxContext::new(p, h.height, median_time_past(ctx.history));
    let mut overlay = TxOverlay::new();
    let mut pending = Vec::with_capacity(b.txs.len());
    let mut fees: u64 = 0;
    for (t, id) in b.txs.iter().zip(&ids) {
        let pt = check_tx_with_ids(&tctx, view, &overlay, t, *id)?;
        overlay.apply(&pt.effects)?;
        fees = fees
            .checked_add(pt.effects.fee)
            .ok_or(CoreError::Invalid("fee overflow"))?;
        pending.push(pt);
    }

    let body = assemble_body(p, view, h, &weights, &overlay, fees)?;
    if h.payout_digest != reward::payout_digest(&body.reward.payouts) {
        return bad("wrong payouts");
    }
    if h.filter_hash != filter::filter_hash(&body.filter) {
        return bad("wrong filter hash");
    }

    b.shares
        .par_iter()
        .try_for_each(|s| check_share_pow(pow, s))?;
    b.txs
        .par_iter()
        .zip(pending.par_iter())
        .try_for_each(|(t, pt)| pt.verify_all(t))?;

    Ok(BlockEffects {
        spent: body.spent,
        created: body.created,
        name_changes: body.name_changes,
        fees,
        subsidy: subsidy(h.height),
        reward: body.reward,
        shares: share_hashes,
        filter: body.filter,
    })
}

/// Builds an unmined block paying `miner` on top of `ctx`. Shares that are not
/// includable are dropped; the rest are deduplicated and ordered by hash.
///
/// Transactions are taken in the given order. One that fails [`check_tx`] on
/// top of the ones before it, or that no longer fits in the block, is left
/// out. **Signatures are not verified here**: pass only transactions whose
/// signatures were verified (a mempool's), or the block will be invalid.
pub fn build_template(
    p: &ChainParams,
    view: &impl StateView,
    ctx: &ParentContext,
    miner: Hash32,
    mut shares: Vec<BlockHeader>,
    txs: Vec<Transaction>,
    timestamp: u64,
) -> Result<Block> {
    let height = ctx
        .parent
        .height
        .checked_add(1)
        .ok_or(CoreError::Invalid("height overflow"))?;
    let prev = ctx.parent.hash();
    let difficulty = expected_difficulty(p, ctx.history);
    let sc = ShareContext {
        height,
        prev,
        difficulty,
        block_hash: None,
        history: ctx.history,
    };
    // With more pending shares than fit, the oldest go first so none expires uncredited;
    // the body itself is then ordered by hash, as consensus requires.
    shares.sort_by_key(|s| (s.height, s.hash()));
    shares.dedup_by_key(|s| s.hash());
    let mut picked = Vec::new();
    for s in shares {
        if picked.len() >= MAX_SHARES_PER_BLOCK {
            break;
        }
        match check_share_context(view, &sc, &s) {
            Ok(w) => picked.push((s, w)),
            Err(e @ CoreError::Storage(_)) => return Err(e),
            Err(_) => {}
        }
    }
    picked.sort_by_key(|(s, _)| s.hash());
    let weights: Vec<_> = picked.iter().map(|(s, w)| (s.miner, *w)).collect();
    let shares: Vec<BlockHeader> = picked.into_iter().map(|(s, _)| s).collect();

    let mtp = median_time_past(ctx.history);
    let tctx = TxContext::new(p, height, mtp);
    let mut overlay = TxOverlay::new();
    let mut kept = Vec::new();
    let mut ids = Vec::new();
    let mut fees: u64 = 0;
    let mut size = block_len(shares.len(), core::iter::empty());
    for t in txs {
        let id = t.ids();
        let with = size.saturating_add(4).saturating_add(id.size);
        if with > MAX_BLOCK_BYTES {
            continue;
        }
        let pt = match check_tx_with_ids(&tctx, view, &overlay, &t, id) {
            Ok(pt) => pt,
            Err(e @ CoreError::Storage(_)) => return Err(e),
            Err(_) => continue,
        };
        let Some(total) = fees.checked_add(pt.effects.fee) else {
            continue;
        };
        if overlay.apply(&pt.effects).is_err() {
            continue;
        }
        fees = total;
        size = with;
        kept.push(t);
        ids.push(id);
    }

    let txids: Vec<Hash32> = ids.iter().map(|i| i.txid).collect();
    let wtxids: Vec<Hash32> = ids.iter().map(|i| i.wtxid).collect();
    let mut header = BlockHeader {
        version: HEADER_VERSION,
        height,
        prev,
        mmr_root: ctx.mmr_root,
        tx_root: tx_root_from_ids(&txids),
        witness_root: witness_root_from_ids(&wtxids),
        share_root: reward::share_root(&shares),
        filter_hash: [0; 32],
        payout_digest: [0; 32],
        miner,
        timestamp: timestamp
            .max(mtp.saturating_add(1))
            .max(ctx.parent.timestamp),
        difficulty,
        nonce: 0,
    };
    let body = assemble_body(p, view, &header, &weights, &overlay, fees)?;
    header.payout_digest = reward::payout_digest(&body.reward.payouts);
    header.filter_hash = filter::filter_hash(&body.filter);
    Ok(Block {
        header,
        shares,
        txs: kept,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_time_past_is_the_upper_median_of_the_last_eleven() {
        let h = |ts: &[u64]| -> Vec<(u64, u128)> { ts.iter().map(|t| (*t, 1)).collect() };
        assert_eq!(median_time_past(&[]), 0);
        assert_eq!(median_time_past(&h(&[7])), 7);
        // Two entries: sorted [3, 9], index 1.
        assert_eq!(median_time_past(&h(&[9, 3])), 9);
        assert_eq!(median_time_past(&h(&[3, 9])), 9);
        assert_eq!(median_time_past(&h(&[5, 1, 9])), 5);
        assert_eq!(median_time_past(&h(&[4, 1, 9, 2])), 4);
        // Eleven entries: index 5 of the sorted list.
        let eleven: Vec<u64> = vec![50, 10, 110, 30, 90, 70, 20, 100, 40, 80, 60];
        assert_eq!(median_time_past(&h(&eleven)), 60);
        // More than eleven: only the last eleven count.
        let mut long = vec![1_000_000u64; 30];
        long.extend_from_slice(&eleven);
        assert_eq!(median_time_past(&h(&long)), 60);
        let mut long = eleven.clone();
        long.push(1_000_000);
        // Drops the first entry (50): sorted 10,20,30,40,60,70,80,90,100,110,1e6 -> 70.
        assert_eq!(median_time_past(&h(&long)), 70);
    }

    #[test]
    fn expected_difficulty_uses_the_network_initial_difficulty() {
        let p = Network::Devnet.params();
        assert_eq!(expected_difficulty(&p, &[]), 200);
        assert_eq!(expected_difficulty(&p, &[(0, 5); 2]), 200);
        // From block 3: ceil(200 * 3600 / 3540) after a solve time of 0.
        assert_eq!(expected_difficulty(&p, &[(0, 200); 6]), 204);
        let t = Network::Testnet.params();
        assert_eq!(expected_difficulty(&t, &[(0, 5); 2]), 20_000_000);
        // The floor: min(20,000,000, 1,000,000).
        assert_eq!(expected_difficulty(&t, &[(0, 5); 3]), 1_000_000);
        let regular: Vec<(u64, u128)> = (0..50u64).map(|i| (i * 60, 777)).collect();
        assert_eq!(expected_difficulty(&p, &regular), 777);
    }
}
