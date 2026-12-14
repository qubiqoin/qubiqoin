// Derived from Genoryn Krypton (kryptond/src/mempool.rs); see NOTICE.

//! Transaction pool: fee-rate ordered, conflict tracked by outpoint and by
//! name, replaceable by fee, bounded in bytes, in age and in chain depth.
//!
//! Everything here is relay policy, not consensus: a block may contain
//! transactions this pool would refuse. Every number is explained in
//! `docs/spec/mempool-policy.md`.
//!
//! The pool never verifies a signature itself. [`Mempool::check`] performs
//! every check but that one; the node verifies the signatures off the
//! network loop and then calls [`Mempool::insert`].

use crate::chain::ChainStore;
use qubiqoin_core::consensus::{TxEffects, TxOverlay};
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{CoreError, Hash32, OutPoint, Transaction};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Legacy minimum and replacement increment in qubits per 1,000 bytes.
pub const MIN_RELAY_FEE_PER_KB: u64 = 1_000;
pub const ECONOMY_RATE: u64 = 1;
pub const STANDARD_RATE: u64 = 10;
/// Q-Split can pay 1,000 destinations and return change.
const MAX_ADAPTIVE_OUTPUTS: usize = 1_001;
/// Block encoding prefixes each transaction with a u32 length.
pub(crate) const FRAME_BYTES: usize = 4;
/// Bytes one single-signer input adds to a transaction: the outpoint (36),
/// the witness header (2 + 37-byte policy + branch + preimage flag + count)
/// and one authorization (37,078).
pub const SINGLE_SIGNER_INPUT_BYTES: u64 = 36 + 2 + 37 + 3 + 37_078;
/// Version, two counts, one single-owner input and one PAY output.
const MIN_PAY_BYTES: usize = 6 + SINGLE_SIGNER_INPUT_BYTES as usize + 41;
/// Dust stays at the legacy cost of spending a single-owner PAY output,
/// even while the queue is empty.
pub const DUST_THRESHOLD: u64 = SINGLE_SIGNER_INPUT_BYTES * MIN_RELAY_FEE_PER_KB / 1_000;
/// Bytes of transactions the pool holds at most, unless `--max-mempool`
/// says otherwise: about 28,000 ordinary transactions, four hours of full
/// blocks.
pub const MAX_POOL_BYTES: usize = 1024 * 1024 * 1024;
/// The smallest and largest `--max-mempool`, in MiB.
pub const POOL_MIB_RANGE: std::ops::RangeInclusive<u64> = 64..=16_384;
/// A transaction older than this is dropped.
pub const EXPIRY_SECS: u64 = 72 * 3600;
/// Longest chain of unconfirmed transactions (the transaction included).
pub const MAX_CHAIN_DEPTH: usize = 8;
/// Transactions one replacement may evict (conflicts and their descendants).
pub const MAX_REPLACED: usize = 100;

/// The policy numbers, so tests can run with small ones.
#[derive(Clone, Debug)]
pub struct Policy {
    /// The CLI enables this on mainnet and devnet. Embedded nodes opt in.
    pub adaptive: bool,
    pub min_relay_fee_per_kb: u64,
    pub dust_threshold: u64,
    pub max_pool_bytes: usize,
    pub expiry_secs: u64,
    pub max_chain_depth: usize,
    pub max_replaced: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            adaptive: false,
            min_relay_fee_per_kb: MIN_RELAY_FEE_PER_KB,
            dust_threshold: DUST_THRESHOLD,
            max_pool_bytes: MAX_POOL_BYTES,
            expiry_secs: EXPIRY_SECS,
            max_chain_depth: MAX_CHAIN_DEPTH,
            max_replaced: MAX_REPLACED,
        }
    }
}

impl Policy {
    /// The legacy relay fee and minimum replacement increment. The live pool
    /// can quote a lower floor for new payments while there is room.
    pub fn min_fee(&self, size: usize) -> u64 {
        fee_at(size, self.min_relay_fee_per_kb)
    }
}

fn fee_at(size: usize, rate: u64) -> u64 {
    let v = (size as u128 * rate as u128).div_ceil(1_000);
    u64::try_from(v).unwrap_or(u64::MAX)
}

/// All queued transactions count, including the ones paying legacy rates.
/// Reserve the same space for shares and transaction framing as the miner.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Adaptive {
    pub used_bytes: usize,
    pub standard_limit_bytes: usize,
}

impl Adaptive {
    pub fn economy_limit_bytes(self) -> usize {
        self.standard_limit_bytes / 2
    }

    pub fn rate_for(self, size: usize) -> u64 {
        let projected = self
            .used_bytes
            .saturating_add(size)
            .saturating_add(FRAME_BYTES);
        if projected <= self.economy_limit_bytes() {
            ECONOMY_RATE
        } else if projected <= self.standard_limit_bytes {
            STANDARD_RATE
        } else {
            MIN_RELAY_FEE_PER_KB
        }
    }

    /// The advertised floor is for the smallest ordinary payment. Clients
    /// with a larger transaction must check the projected size themselves.
    pub fn min_relay(self) -> u64 {
        self.rate_for(MIN_PAY_BYTES)
    }
}

/// Only called after consensus has checked the canonical policy, branch,
/// key indices and commitments for every input. A PAY destination is opaque
/// until spent. Name operations, DATA, nonstandard signatures and complex
/// input policies continue to pay the legacy fee.
fn ordinary_payment(tx: &Transaction, fx: &TxEffects) -> bool {
    use qubiqoin_core::policy::Policy as SpendPolicy;
    use qubiqoin_core::sighash::SighashFlag;
    tx.outputs.len() <= MAX_ADAPTIVE_OUTPUTS
        && tx.outputs.iter().all(|o| matches!(o, TxOut::Pay { .. }))
        && fx
            .spent
            .iter()
            .all(|(_, u)| matches!(u.output, TxOut::Pay { .. }))
        && tx.witnesses.iter().all(|w| {
            matches!(w.auths.as_slice(), [a] if a.flag() == Some(SighashFlag::All)
                && SpendPolicy::single(a.key_id()).is_ok_and(|p| p.encode() == w.policy))
        })
}

/// Why a transaction was not added to the pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxReject {
    /// Not acceptable now. `rule` names the rule in snake case.
    Rejected { rule: &'static str, message: String },
    /// A signature does not verify: the transaction can never be valid and
    /// checking it cost real work.
    InvalidSignature(String),
    /// This node could not judge the transaction (its storage failed).
    Internal(String),
}

impl TxReject {
    fn rule(rule: &'static str, message: impl Into<String>) -> Self {
        Self::Rejected {
            rule,
            message: message.into(),
        }
    }
    pub fn rule_name(&self) -> &'static str {
        match self {
            Self::Rejected { rule, .. } => rule,
            Self::InvalidSignature(_) => "invalid_signature",
            Self::Internal(_) => "internal",
        }
    }
}

impl std::fmt::Display for TxReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected { message, .. } => f.write_str(message),
            Self::InvalidSignature(m) | Self::Internal(m) => f.write_str(m),
        }
    }
}

pub struct Entry {
    pub tx: Arc<Transaction>,
    pub txid: Hash32,
    pub wtxid: Hash32,
    pub size: usize,
    pub fee: u64,
    /// Unix seconds when the transaction entered the pool.
    pub added: u64,
    /// Order of arrival: a parent always has a lower number than its child.
    pub seq: u64,
    pub effects: TxEffects,
    /// Pool transactions whose outputs this one spends.
    pub parents: Vec<Hash32>,
    /// 1 for a transaction with confirmed inputs only.
    pub depth: usize,
    /// The name of its NAME output, if it has one.
    pub name: Option<Vec<u8>>,
}

impl Entry {
    /// Fee per byte times 10^6, for display and ordering.
    pub fn rate(&self) -> u128 {
        self.fee as u128 * 1_000_000 / self.size.max(1) as u128
    }
    /// Fee in qubit per 1,000 bytes.
    pub fn fee_per_kb(&self) -> u64 {
        u64::try_from(self.fee as u128 * 1_000 / self.size.max(1) as u128).unwrap_or(u64::MAX)
    }
}

/// `a` pays a strictly higher fee rate than `b` (exact, no rounding).
fn higher_rate(a_fee: u64, a_size: usize, b_fee: u64, b_size: usize) -> bool {
    a_fee as u128 * b_size.max(1) as u128 > b_fee as u128 * a_size.max(1) as u128
}

/// The result of [`Mempool::check`]: everything about a transaction except
/// whether its signatures verify.
pub struct Admission {
    pub txid: Hash32,
    pub wtxid: Hash32,
    pub size: usize,
    pub fee: u64,
    /// The effects, unverified until the signatures were checked.
    pub effects: TxEffects,
    /// The signatures still to verify.
    pub pending: qubiqoin_core::consensus::PendingTx,
    /// Pool transactions this one would replace, descendants included.
    pub replaces: Vec<Hash32>,
    parents: Vec<Hash32>,
    depth: usize,
    name: Option<Vec<u8>>,
    /// Tip and pool revision the check was made against.
    tip: Hash32,
    revision: u64,
}

#[derive(Default)]
pub struct Mempool {
    policy: Policy,
    txs: HashMap<Hash32, Entry>,
    /// Outpoint -> the pool transaction that spends it.
    spent: HashMap<OutPoint, Hash32>,
    /// Name -> pool transactions with a NAME output for it.
    names: HashMap<Vec<u8>, Vec<Hash32>>,
    bytes: usize,
    seq: u64,
    /// Changes whenever the pool's content does.
    pub revision: u64,
}

fn name_of(tx: &Transaction) -> Option<Vec<u8>> {
    tx.outputs.iter().find_map(|o| match o {
        TxOut::Name { name, .. } => Some(name.clone()),
        _ => None,
    })
}

impl Mempool {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            ..Self::default()
        }
    }
    pub fn policy(&self) -> &Policy {
        &self.policy
    }
    pub fn contains(&self, id: &Hash32) -> bool {
        self.txs.contains_key(id)
    }
    pub fn get(&self, id: &Hash32) -> Option<&Entry> {
        self.txs.get(id)
    }
    pub fn len(&self) -> usize {
        self.txs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.txs.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub(crate) fn total_fee(&self) -> u64 {
        self.txs.values().fold(0u64, |a, e| a.saturating_add(e.fee))
    }
    fn framed_bytes(&self) -> usize {
        self.bytes
            .saturating_add(self.len().saturating_mul(FRAME_BYTES))
    }
    pub(crate) fn adaptive(&self) -> Option<Adaptive> {
        // Custom library policies keep their own relay and dust rules.
        (self.policy.adaptive
            && self.policy.min_relay_fee_per_kb == MIN_RELAY_FEE_PER_KB
            && self.policy.dust_threshold == DUST_THRESHOLD)
            .then(|| Adaptive {
                used_bytes: self.framed_bytes(),
                standard_limit_bytes: crate::node::Node::template_tx_room()
                    .min(self.policy.max_pool_bytes),
            })
    }
    /// The pool transaction that spends `outpoint`.
    pub fn spender(&self, outpoint: &OutPoint) -> Option<Hash32> {
        self.spent.get(outpoint).copied()
    }
    /// An output created by a pool transaction (spent in the pool or not).
    pub fn output(&self, outpoint: &OutPoint) -> Option<&TxOut> {
        self.txs
            .get(&outpoint.txid)?
            .tx
            .outputs
            .get(outpoint.index as usize)
    }
    /// Entries ordered by fee rate, highest first.
    pub fn by_rate(&self) -> Vec<&Entry> {
        let mut v: Vec<&Entry> = self.txs.values().collect();
        v.sort_by(|a, b| {
            if higher_rate(a.fee, a.size, b.fee, b.size) {
                std::cmp::Ordering::Less
            } else if higher_rate(b.fee, b.size, a.fee, a.size) {
                std::cmp::Ordering::Greater
            } else {
                a.seq.cmp(&b.seq)
            }
        });
        v
    }

    /// Pool transactions that spend outputs of `id`, transitively, `id` not
    /// included.
    fn descendants(&self, id: &Hash32) -> Vec<Hash32> {
        let mut out = Vec::new();
        let mut seen: HashSet<Hash32> = HashSet::new();
        let mut stack = vec![*id];
        while let Some(cur) = stack.pop() {
            let Some(e) = self.txs.get(&cur) else {
                continue;
            };
            for (o, _) in &e.effects.created {
                if let Some(child) = self.spent.get(o)
                    && seen.insert(*child)
                {
                    out.push(*child);
                    stack.push(*child);
                }
            }
        }
        out
    }

    /// Pool ancestors of a transaction with the given parents, parents
    /// included, in order of arrival.
    fn ancestors(&self, parents: &[Hash32]) -> Vec<&Entry> {
        let mut seen: HashSet<Hash32> = HashSet::new();
        let mut stack: Vec<Hash32> = parents.to_vec();
        let mut out = Vec::new();
        while let Some(cur) = stack.pop() {
            if !seen.insert(cur) {
                continue;
            }
            if let Some(e) = self.txs.get(&cur) {
                out.push(e);
                stack.extend(e.parents.iter().copied());
            }
        }
        out.sort_by_key(|e| e.seq);
        out
    }

    /// Every check of `tx` for the pool except its signatures: policy,
    /// conflicts and replacement, and validity for the next block on top of
    /// its unconfirmed ancestors. The pool is not changed.
    pub fn check(&self, chain: &dyn ChainStore, tx: &Transaction) -> Result<Admission, TxReject> {
        self.check_with_capacity(chain, tx, self.adaptive())
    }

    fn check_with_capacity(
        &self,
        chain: &dyn ChainStore,
        tx: &Transaction,
        capacity: Option<Adaptive>,
    ) -> Result<Admission, TxReject> {
        let ids = tx.ids();
        if self.txs.contains_key(&ids.txid) {
            return Err(TxReject::rule(
                "already_known",
                "transaction is already in the mempool",
            ));
        }
        match chain.tx_location(&ids.txid) {
            Ok(Some(_)) => {
                return Err(TxReject::rule(
                    "already_confirmed",
                    "transaction is already in a block",
                ));
            }
            Ok(None) => {}
            Err(e) => return Err(TxReject::Internal(e.to_string())),
        }
        for o in &tx.outputs {
            if let TxOut::Pay { value, .. } = o
                && *value < self.policy.dust_threshold
            {
                return Err(TxReject::rule(
                    "dust",
                    format!(
                        "a payment output of {value} qubit is below the dust threshold of {} qubit",
                        self.policy.dust_threshold
                    ),
                ));
            }
        }

        // Unconfirmed parents and direct conflicts.
        let mut parents: Vec<Hash32> = Vec::new();
        let mut direct: Vec<Hash32> = Vec::new();
        for input in &tx.inputs {
            if self.txs.contains_key(&input.txid) && !parents.contains(&input.txid) {
                parents.push(input.txid);
            }
            if let Some(other) = self.spent.get(input)
                && !direct.contains(other)
            {
                direct.push(*other);
            }
        }
        let ancestors = self.ancestors(&parents);
        let name = name_of(tx);
        if let Some(n) = &name
            && let Some(holders) = self.names.get(n)
        {
            // Another pending operation on the same name that this
            // transaction does not build on.
            for h in holders {
                if !ancestors.iter().any(|a| a.txid == *h) && !direct.contains(h) {
                    direct.push(*h);
                }
            }
        }
        if direct
            .iter()
            .any(|d| ancestors.iter().any(|a| a.txid == *d))
        {
            return Err(TxReject::rule(
                "conflict",
                "transaction conflicts with a pending transaction it also spends from",
            ));
        }

        // Validity on top of the chain and the unconfirmed ancestors.
        let mut overlay = TxOverlay::new();
        for a in &ancestors {
            overlay
                .apply(&a.effects)
                .map_err(|e| TxReject::Internal(format!("mempool overlay: {e}")))?;
        }
        let (pending, tip) = match chain.check_tx(&overlay, tx) {
            Ok(x) => x,
            Err(CoreError::MissingInput) => {
                return Err(TxReject::rule(
                    "missing_inputs",
                    "an input is missing or already spent",
                ));
            }
            Err(CoreError::DoubleSpend) => {
                return Err(TxReject::rule(
                    "conflict",
                    "an input is already spent by a pending transaction it builds on",
                ));
            }
            Err(CoreError::Storage(e)) => return Err(TxReject::Internal(e)),
            Err(e) => return Err(TxReject::rule("consensus", e.to_string())),
        };
        let fx = pending.effects_unverified();
        let increment = self.policy.min_fee(fx.size);
        let mut min = increment;
        if fx.fee < increment
            && let Some(window) = capacity
        {
            if !ordinary_payment(tx, fx) {
                return Err(TxReject::rule(
                    "fee_too_low",
                    format!(
                        "this transaction needs the legacy fee of {increment} qubit. Lower rates require single-owner PAY inputs signed ALL and at most {MAX_ADAPTIVE_OUTPUTS} PAY outputs"
                    ),
                ));
            }
            // Even a previously admitted discounted entry cannot evict
            // another transaction to get back in after a reorganization.
            if self.bytes.saturating_add(fx.size) <= self.policy.max_pool_bytes {
                min = fee_at(fx.size, window.rate_for(fx.size));
            }
        }
        if fx.fee < min {
            return Err(TxReject::rule(
                "fee_too_low",
                format!(
                    "fee of {} qubit is below the minimum relay fee of {min} qubit for {} bytes",
                    fx.fee, fx.size
                ),
            ));
        }
        let depth = 1 + parents
            .iter()
            .filter_map(|p| self.txs.get(p))
            .map(|p| p.depth)
            .max()
            .unwrap_or(0);
        if depth > self.policy.max_chain_depth {
            return Err(TxReject::rule(
                "chain_too_deep",
                format!(
                    "a chain of more than {} unconfirmed transactions",
                    self.policy.max_chain_depth
                ),
            ));
        }

        // Replacement: everything it conflicts with, and what builds on that.
        let mut replaces: Vec<Hash32> = Vec::new();
        if !direct.is_empty() {
            for d in &direct {
                if !replaces.contains(d) {
                    replaces.push(*d);
                }
                for x in self.descendants(d) {
                    if !replaces.contains(&x) {
                        replaces.push(x);
                    }
                }
            }
            if replaces.len() > self.policy.max_replaced {
                return Err(TxReject::rule(
                    "too_many_replacements",
                    format!(
                        "replacing it would evict {} transactions, more than {}",
                        replaces.len(),
                        self.policy.max_replaced
                    ),
                ));
            }
            for d in &direct {
                let Some(old) = self.txs.get(d) else { continue };
                if !higher_rate(fx.fee, fx.size, old.fee, old.size) {
                    return Err(TxReject::rule(
                        "replacement_fee_rate",
                        "a replacement must pay a higher fee rate than the transaction it replaces",
                    ));
                }
            }
            let replaced_fees: u64 = replaces
                .iter()
                .filter_map(|r| self.txs.get(r))
                .fold(0u64, |a, e| a.saturating_add(e.fee));
            // A cheap initial admission never discounts a conflict. Even
            // the first replacement must pay the full legacy increment.
            if fx.fee < replaced_fees.saturating_add(increment) {
                return Err(TxReject::rule(
                    "replacement_fee",
                    format!(
                        "a replacement must pay at least {} qubit: the {replaced_fees} qubit of what it replaces plus the incremental relay fee for its own size",
                        replaced_fees.saturating_add(increment)
                    ),
                ));
            }
        }
        Ok(Admission {
            txid: fx.txid,
            wtxid: fx.wtxid,
            size: fx.size,
            fee: fx.fee,
            effects: fx.clone(),
            pending,
            replaces,
            parents,
            depth,
            name,
            tip,
            revision: self.revision,
        })
    }

    /// Adds a transaction whose signatures were verified. If the chain or
    /// the pool changed since `adm` was made, the checks run again. Returns
    /// the transactions removed to make room (replaced or evicted).
    pub fn insert(
        &mut self,
        chain: &dyn ChainStore,
        tx: Arc<Transaction>,
        adm: Admission,
        now: u64,
    ) -> Result<Vec<Hash32>, TxReject> {
        let adm = if adm.revision != self.revision || adm.tip != chain.tip().hash {
            self.check(chain, &tx)?
        } else {
            adm
        };
        let mut removed = Vec::new();
        for r in &adm.replaces {
            if self.remove_one(r) {
                removed.push(*r);
            }
        }
        let txid = adm.txid;
        for input in &tx.inputs {
            self.spent.insert(*input, txid);
        }
        if let Some(n) = &adm.name {
            self.names.entry(n.clone()).or_default().push(txid);
        }
        self.bytes += adm.size;
        self.seq += 1;
        self.txs.insert(
            txid,
            Entry {
                tx,
                txid,
                wtxid: adm.wtxid,
                size: adm.size,
                fee: adm.fee,
                added: now,
                seq: self.seq,
                effects: adm.effects,
                parents: adm.parents,
                depth: adm.depth,
                name: adm.name,
            },
        );
        self.revision += 1;
        // Over the size cap: the lowest fee rate goes, with what builds on it.
        while self.bytes > self.policy.max_pool_bytes {
            let Some(worst) = self.by_rate().last().map(|e| e.txid) else {
                break;
            };
            removed.extend(self.remove(&worst));
        }
        if !self.txs.contains_key(&txid) {
            return Err(TxReject::rule(
                "mempool_full",
                "the mempool is full and this transaction pays the lowest fee rate",
            ));
        }
        Ok(removed)
    }

    /// Removes one entry and its index entries; its descendants stay.
    fn remove_one(&mut self, id: &Hash32) -> bool {
        let Some(e) = self.txs.remove(id) else {
            return false;
        };
        self.bytes = self.bytes.saturating_sub(e.size);
        for input in &e.tx.inputs {
            if self.spent.get(input) == Some(id) {
                self.spent.remove(input);
            }
        }
        if let Some(n) = &e.name
            && let Some(v) = self.names.get_mut(n)
        {
            v.retain(|x| x != id);
            if v.is_empty() {
                self.names.remove(n);
            }
        }
        self.revision += 1;
        true
    }

    /// Removes a transaction and everything that builds on it. Returns what
    /// was removed.
    pub fn remove(&mut self, id: &Hash32) -> Vec<Hash32> {
        let mut all = self.descendants(id);
        all.push(*id);
        all.retain(|x| self.remove_one(x));
        all
    }

    /// Drops transactions older than the expiry, with what builds on them.
    pub fn expire(&mut self, now: u64) -> Vec<Hash32> {
        let old: Vec<Hash32> = self
            .txs
            .values()
            .filter(|e| e.added.saturating_add(self.policy.expiry_secs) < now)
            .map(|e| e.txid)
            .collect();
        let mut removed = Vec::new();
        for id in old {
            removed.extend(self.remove(&id));
        }
        removed
    }

    /// Brings the pool in line with a new tip. `returned` are transactions
    /// of blocks a reorganization dropped (their signatures were verified
    /// when those blocks were validated); they are offered to the pool
    /// first. Every transaction is checked again for the next block, in
    /// order of arrival, so one that is now confirmed, conflicts with the
    /// chain or builds on something that left is dropped.
    ///
    /// Returns (kept, dropped) counts.
    pub fn rebuild(
        &mut self,
        chain: &dyn ChainStore,
        returned: Vec<Transaction>,
        now: u64,
    ) -> (usize, usize) {
        // Reserve the previous pool's space before considering disconnected
        // transactions. Otherwise a reorg could displace admitted payments
        // or add a fresh block of cheap transactions on each rebuild.
        let reserved = self.framed_bytes();
        let mut old: Vec<Entry> = std::mem::take(&mut self.txs).into_values().collect();
        old.sort_by_key(|e| e.seq);
        let reserved_inputs = if !returned.is_empty() && self.adaptive().is_some() {
            std::mem::take(&mut self.spent)
        } else {
            self.spent.clear();
            HashMap::new()
        };
        self.names.clear();
        self.bytes = 0;
        self.revision += 1;
        let mut dropped = 0;
        let candidates = returned
            .into_iter()
            .map(|t| (Arc::new(t), now, false))
            .chain(old.into_iter().map(|e| (e.tx, e.added, true)));
        for (tx, added, retained) in candidates {
            let capacity = self.adaptive().map(|mut window| {
                // An exact entry from our own verified pool keeps its
                // admission price. All non-price checks still run again.
                window.used_bytes = if retained {
                    0
                } else {
                    window.used_bytes.saturating_add(reserved)
                };
                window
            });
            let ok = match self.check_with_capacity(chain, &tx, capacity) {
                // Replaying a disconnected low-fee double spend first
                // would let it bypass the usual replacement increment.
                Ok(adm)
                    if !retained
                        && adm.fee < self.policy.min_fee(adm.size)
                        && tx.inputs.iter().any(|i| reserved_inputs.contains_key(i)) =>
                {
                    false
                }
                Ok(adm) => self.insert(chain, tx, adm, added).is_ok(),
                Err(_) => false,
            };
            if !ok {
                dropped += 1;
            }
        }
        (self.txs.len(), dropped)
    }

    /// Transactions for a block template: highest fee rate first within
    /// `max_bytes`, each after the unconfirmed transactions it spends from.
    pub fn select(&self, max_bytes: usize) -> Vec<Transaction> {
        let mut out: Vec<Transaction> = Vec::new();
        let mut taken: HashSet<Hash32> = HashSet::new();
        let mut used = 0usize;
        for e in self.by_rate() {
            if taken.contains(&e.txid) {
                continue;
            }
            // The transaction with the ancestors it still needs.
            let mut group: Vec<&Entry> = self
                .ancestors(&e.parents)
                .into_iter()
                .filter(|a| !taken.contains(&a.txid))
                .collect();
            group.push(e);
            let need: usize = group.iter().map(|g| g.size + FRAME_BYTES).sum();
            if used + need > max_bytes {
                continue;
            }
            used += need;
            for g in group {
                taken.insert(g.txid);
                out.push(g.tx.as_ref().clone());
            }
        }
        out
    }

    /// Fee per 1,000 bytes that should get a transaction mined within
    /// `blocks` blocks: the floor while the pool fits, otherwise just above
    /// the rate at that depth of the backlog.
    pub fn fee_per_kb_within(&self, blocks: usize, block_bytes: usize) -> u64 {
        self.legacy_estimates([blocks], block_bytes)[0]
    }

    /// Reuse the sort for all targets. No sort is needed when the whole
    /// queue fits, including every case eligible for the adaptive discount.
    pub(crate) fn legacy_estimates<const N: usize>(
        &self,
        targets: [usize; N],
        block_bytes: usize,
    ) -> [u64; N] {
        let mut ordered = None;
        let min = self.policy.min_relay_fee_per_kb;
        targets.map(|blocks| {
            let room = blocks.saturating_mul(block_bytes);
            if self.framed_bytes() <= room {
                return min;
            }
            let mut used = 0usize;
            for e in ordered.get_or_insert_with(|| self.by_rate()).iter() {
                used = used.saturating_add(e.size + FRAME_BYTES);
                if used > room {
                    return e.fee_per_kb().saturating_add(1).max(min);
                }
            }
            min
        })
    }

    /// Unconfirmed value arriving at and leaving `commitment`.
    pub fn pending_for(&self, commitment: &Hash32) -> (u64, u64) {
        let mut incoming = 0u64;
        let mut outgoing = 0u64;
        for e in self.txs.values() {
            for (_, u) in &e.effects.created {
                if u.output.commitment() == Some(commitment) {
                    incoming = incoming.saturating_add(u.output.value());
                }
            }
            for (_, u) in &e.effects.spent {
                if u.output.commitment() == Some(commitment) {
                    outgoing = outgoing.saturating_add(u.output.value());
                }
            }
        }
        (incoming, outgoing)
    }
}

#[cfg(test)]
mod adaptive_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minimum_fee_is_one_qubit_per_byte_rounded_up() {
        let p = Policy::default();
        assert_eq!(p.min_fee(0), 0);
        assert_eq!(p.min_fee(1), 1);
        assert_eq!(p.min_fee(1_000), 1_000);
        assert_eq!(p.min_fee(37_250), 37_250);
        let q = Policy {
            min_relay_fee_per_kb: 1_500,
            ..Policy::default()
        };
        assert_eq!(q.min_fee(1), 2);
        assert_eq!(q.min_fee(1_000), 1_500);
    }

    #[test]
    fn the_dust_threshold_is_three_times_the_cost_of_spending() {
        assert_eq!(SINGLE_SIGNER_INPUT_BYTES, 37_156);
        assert_eq!(DUST_THRESHOLD, 37_156);
    }

    #[test]
    fn fee_rates_compare_exactly() {
        assert!(higher_rate(2, 1, 1, 1));
        assert!(!higher_rate(1, 1, 1, 1));
        // 1000/37000 against 1001/37037: cross products decide.
        assert!(!higher_rate(1000, 37_000, 1001, 37_037));
        assert!(higher_rate(1002, 37_037, 1000, 37_000));
    }

    #[test]
    fn an_empty_pool_suggests_the_floor() {
        let m = Mempool::default();
        assert_eq!(m.fee_per_kb_within(1, 1 << 20), MIN_RELAY_FEE_PER_KB);
        assert!(m.select(1 << 22).is_empty());
    }
}
