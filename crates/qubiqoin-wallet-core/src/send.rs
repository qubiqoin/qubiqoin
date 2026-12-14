//! Building transactions: coin selection, exact sizes and fees before
//! signing, change, fee bumping and sweeping.
//!
//! Every transaction leaves this module as a [`Plan`]: an unsigned PSQT
//! with its exact final size and fee. Nothing is signed here. The path to
//! the network is always
//!
//! ```text
//! plan  ->  Wallet::sign_psqt  ->  Wallet::finalize_psqt (dry run)  ->  Wallet::broadcast
//! ```
//!
//! Sizes are deterministic (consensus fixes the length of every signature
//! and key), so the fee is known before the first signature is made, and
//! the dry run fails if the signed transaction is not exactly as large as
//! planned.
//!
//! One single-owner input adds 37,156 bytes to a transaction. Coin
//! selection therefore minimises the input count first. For ordinary
//! payments it avoids losing change to the fee at the same input count.
//! At most 28 such inputs fit into one transaction.

use crate::chain::ChainSource;
use crate::error::{Result, WalletError, invalid, refused};
use crate::keys::KeyPath;
use crate::psqt::{KeyHint, PartialAuth, Psqt, PsqtInput, PsqtOutput, witness_len};
use crate::state::{OwnedOutput, Owner, PendingStatus};
use crate::wallet::{SignOptions, VerifiedTx, Wallet};
use qubiqoin_core::Hash32;
use qubiqoin_core::names::name_fee;
use qubiqoin_core::params::MAX_TX_BYTES;
use qubiqoin_core::policy::Policy;
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::tx::{OUTPOINT_LEN, OutPoint, TX_VERSION, Transaction, TxOut};
use std::collections::BTreeSet;

/// Encoded length of a single-owner policy.
pub const SINGLE_OWNER_POLICY_LEN: usize = 37;
/// Bytes one single-owner input adds to a transaction: the outpoint and a
/// witness with one authorization.
pub const SINGLE_OWNER_INPUT_BYTES: usize = OUTPOINT_LEN + 37_120;
/// Encoded length of a PAY output.
pub const PAY_OUTPUT_BYTES: usize = 41;

const _: () = assert!(SINGLE_OWNER_INPUT_BYTES == 37_156);

/// `ceil(size * rate / 1000)`: the fee of `size` bytes at `rate` qubit per
/// 1000 bytes.
pub fn fee_for(size: usize, rate: u64) -> u64 {
    let fee = (size as u128 * u128::from(rate)).div_ceil(1000);
    u64::try_from(fee).unwrap_or(u64::MAX)
}

/// The nodes' relay rule (`DUST_THRESHOLD` of the node's pool) since 1.0.2:
/// a transaction with a PAY output below this is refused whatever its fee
/// rate. The cost of spending one input at the minimum relay fee of 1,000
/// qubit per 1000 bytes. Nodes of 1.0.0 and 1.0.1 refuse below 111,468;
/// a wallet takes the larger of this and the threshold its node reports.
pub const RELAY_DUST_THRESHOLD: u64 = SINGLE_OWNER_INPUT_BYTES as u64;

const _: () = assert!(RELAY_DUST_THRESHOLD == 37_156);

/// What it costs to spend one single-owner coin at `rate`.
pub fn input_cost(rate: u64) -> u64 {
    fee_for(SINGLE_OWNER_INPUT_BYTES, rate)
}

/// An output worth less than it costs to spend it at `rate`, or less than
/// the nodes relay, is dust.
pub fn dust_threshold(rate: u64) -> u64 {
    input_cost(rate).max(RELAY_DUST_THRESHOLD)
}

/// How coins are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CoinStrategy {
    /// As few inputs as possible (largest first). For ordinary payments
    /// prefer a lower actual fee before minimizing change at that size.
    #[default]
    MinInputs,
    /// As [`CoinStrategy::MinInputs`], then add the smallest remaining
    /// coins, up to this many inputs in all, while each is worth more than
    /// it costs to add. For times when fees are low: the next payment
    /// finds fewer, larger coins.
    Consolidate { max_inputs: usize },
}

/// An input a transaction must spend, with what a signer needs to know.
#[derive(Clone, Debug)]
pub struct InputSpec {
    pub outpoint: OutPoint,
    pub spent: TxOut,
    pub spent_height: u64,
    pub reward: bool,
    /// The policy of the spent output; empty when it is not known yet.
    pub policy: Vec<u8>,
    pub branch: u8,
    pub preimage: Option<[u8; 32]>,
    /// The flag signers are asked to use.
    pub sighash: SighashFlag,
    pub hints: Vec<KeyHint>,
    /// Signatures that exist already (a counterparty's).
    pub auths: Vec<PartialAuth>,
    /// Bytes of the final witness when the policy is not known yet.
    pub assumed_witness_len: usize,
}

impl InputSpec {
    fn witness_len(&self) -> Result<usize> {
        if self.policy.is_empty() {
            return Ok(self.assumed_witness_len);
        }
        let policy = Policy::decode(&self.policy)?;
        let Some(branch) = policy.branch(self.branch) else {
            return invalid("an input selects a branch its policy does not have");
        };
        Ok(witness_len(
            self.policy.len(),
            branch.k as usize,
            branch.hashlock.is_some(),
        ))
    }
}

/// What to build.
#[derive(Clone, Debug)]
pub struct PlanSpec {
    /// Inputs that must be spent, first in the transaction, in this order.
    pub required: Vec<InputSpec>,
    /// The outputs, in this order. Change is appended after them.
    pub outputs: Vec<TxOut>,
    /// Qubit per 1000 bytes.
    pub fee_rate: u64,
    /// The most the transaction may pay beyond a consensus name fee; the
    /// wallet's setting when `None`.
    pub fee_ceiling: Option<u64>,
    /// Whether the wallet's coins may be added to fund the transaction.
    pub fund_from_wallet: bool,
    /// Exactly these coins of the wallet, in this order, instead of a
    /// selection.
    pub coins: Option<Vec<OutPoint>>,
    pub strategy: CoinStrategy,
    /// The index of a PAY output that receives everything the inputs hold
    /// beyond the other outputs and the fee (a sweep). No change is made.
    pub sweep_into: Option<usize>,
    /// Pay change to this commitment instead of a fresh change key.
    pub change_to: Option<Hash32>,
}

impl PlanSpec {
    /// An ordinary payment of the given outputs from the wallet's coins.
    pub fn pay(outputs: Vec<TxOut>, fee_rate: u64) -> Self {
        Self {
            required: Vec::new(),
            outputs,
            fee_rate,
            fee_ceiling: None,
            fund_from_wallet: true,
            coins: None,
            strategy: CoinStrategy::MinInputs,
            sweep_into: None,
            change_to: None,
        }
    }
}

/// An unsigned transaction with its exact size and fee.
#[derive(Clone, Debug)]
pub struct Plan {
    pub psqt: Psqt,
    /// The whole fee in qubit, a consensus name fee included.
    pub fee: u64,
    /// The part of the fee consensus demands for a name operation.
    pub name_fee: u64,
    /// Size of the signed transaction in bytes.
    pub size: usize,
    /// Index and value of the change output, if there is one.
    pub change: Option<(usize, u64)>,
    /// Signatures this wallet will have to make (about two seconds each,
    /// in parallel).
    pub own_signatures: usize,
    /// The ceiling the plan was checked against.
    pub fee_ceiling: u64,
}

/// The cost of moving every spendable coin to one address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepEstimate {
    /// Coins worth sweeping at the given rate.
    pub inputs: usize,
    /// Coins left out because they are worth less than their own fee.
    pub skipped: usize,
    pub transactions: usize,
    /// Total size in bytes of all transactions.
    pub size: usize,
    /// Total fee in qubit.
    pub fee: u64,
    /// What arrives at the destination.
    pub output: u64,
}

/// Single-owner inputs that fit into one transaction next to one output.
pub fn max_sweep_inputs() -> usize {
    (MAX_TX_BYTES - 6 - PAY_OUTPUT_BYTES) / SINGLE_OWNER_INPUT_BYTES
}

/// Maximum PAY outputs, including change, that fit in one standard
/// single-owner transaction. Zero means the input count is invalid.
pub const fn max_pay_outputs(inputs: usize) -> usize {
    if inputs == 0 || inputs > (MAX_TX_BYTES - 6) / SINGLE_OWNER_INPUT_BYTES {
        return 0;
    }
    (MAX_TX_BYTES - 6 - inputs * SINGLE_OWNER_INPUT_BYTES) / PAY_OUTPUT_BYTES
}

fn base_len(n_in: usize, outputs: &[TxOut], extra_pay: bool) -> usize {
    6 + OUTPOINT_LEN * n_in
        + outputs.iter().map(TxOut::encoded_len).sum::<usize>()
        + if extra_pay { PAY_OUTPUT_BYTES } else { 0 }
}

/// Largest first; equal values in outpoint order, so that the choice is
/// deterministic.
fn largest_first(a: &&OwnedOutput, b: &&OwnedOutput) -> core::cmp::Ordering {
    b.output
        .value()
        .cmp(&a.output.value())
        .then(a.outpoint.cmp(&b.outpoint))
}

/// What coin selection must pay for, besides the coins it adds.
struct Selection<'s> {
    /// Inputs the transaction spends anyway.
    n_required: usize,
    /// Witness bytes of those inputs.
    witness_bytes: usize,
    /// Their value.
    value_in: u64,
    /// The outputs other than change, and a consensus name fee.
    fixed_out: u64,
    rate: u64,
    outputs: &'s [TxOut],
    strategy: CoinStrategy,
    ceiling: u64,
    dust: u64,
}

/// Chooses coins of `pool` (largest first) to fund `s`. Coins
/// listed in `unconfirmed` (the wallet's own unconfirmed change) never
/// replace a confirmed coin and are never added for consolidation.
fn select_coins<'a>(
    s: &Selection,
    pool: &[&'a OwnedOutput],
    unconfirmed: &[OutPoint],
) -> Result<Vec<&'a OwnedOutput>> {
    let single_witness = SINGLE_OWNER_INPUT_BYTES - OUTPOINT_LEN;
    // A large batch can contain thousands of outputs. Their contribution
    // is fixed throughout selection, even if the wallet is fragmented.
    let fixed_bytes = base_len(0, s.outputs, false);
    let size_of = |n_in: usize, witness: usize, change: bool| {
        fixed_bytes + OUTPOINT_LEN * n_in + witness + usize::from(change) * PAY_OUTPUT_BYTES
    };
    let pending: BTreeSet<_> = unconfirmed.iter().copied().collect();
    let is_unconfirmed = |c: &OwnedOutput| pending.contains(&c.outpoint);
    let available: u64 = pool
        .iter()
        .map(|c| c.output.value())
        .fold(s.value_in, u64::saturating_add);
    let mut selected: Vec<&'a OwnedOutput> = Vec::new();
    // As few inputs as possible.
    let mut it = pool.iter();
    loop {
        let n = s.n_required + selected.len();
        let witness = s.witness_bytes + single_witness * selected.len();
        if size_of(n, witness, false) > MAX_TX_BYTES {
            return invalid(
                "the payment needs too many inputs or outputs: use fewer recipients or consolidate first",
            );
        }
        let need = s
            .fixed_out
            .saturating_add(fee_for(size_of(n, witness, false), s.rate));
        let have = selected
            .iter()
            .map(|c| c.output.value())
            .fold(s.value_in, u64::saturating_add);
        if have >= need {
            break;
        }
        match it.next() {
            Some(c) => selected.push(*c),
            None => {
                return Err(WalletError::InsufficientFunds {
                    needed: need,
                    available,
                });
            }
        }
    }
    // Tighten the selection for an exact payment or the smallest surplus.
    let n = s.n_required + selected.len();
    let witness = s.witness_bytes + single_witness * selected.len();
    let plain_fee = fee_for(size_of(n, witness, false), s.rate);
    let need = s.fixed_out.saturating_add(plain_fee);
    tighten(&mut selected, pool, &pending, s.value_in, need);

    // A small surplus is paid as fee. If this costs more than an extra
    // output, try the same number of inputs with room for spendable change.
    // Manual coin control and sweeps bypass selection entirely.
    if s.strategy == CoinStrategy::MinInputs
        && s.n_required == 0
        && s.outputs.iter().all(|o| matches!(o, TxOut::Pay { .. }))
        && size_of(n, witness, true) <= MAX_TX_BYTES
    {
        let change_fee = fee_for(size_of(n, witness, true), s.rate);
        let extra = change_fee - plain_fee;
        let sum = |coins: &[&OwnedOutput]| {
            coins
                .iter()
                .map(|c| c.output.value())
                .fold(0_u64, u64::saturating_add)
        };
        let surplus = sum(&selected).saturating_sub(need);
        if extra < surplus
            && surplus < extra.saturating_add(s.dust)
            && change_fee <= s.ceiling
            && let Some(required) = s
                .fixed_out
                .checked_add(change_fee)
                .and_then(|v| v.checked_add(s.dust))
            && sum(&pool[..n]) >= required
        {
            // One more bounded pass over the sorted pool, no pair search.
            let mut alternative = pool[..n].to_vec();
            tighten(&mut alternative, pool, &pending, 0, required);
            let pending_count =
                |coins: &[&OwnedOutput]| coins.iter().filter(|c| is_unconfirmed(c)).count();
            if pending_count(&alternative) <= pending_count(&selected) {
                selected = alternative;
            }
        }
    }
    if let CoinStrategy::Consolidate { max_inputs } = s.strategy {
        let worth = fee_for(SINGLE_OWNER_INPUT_BYTES, s.rate);
        for c in pool.iter().rev() {
            let n = s.n_required + selected.len();
            let witness = s.witness_bytes + single_witness * (selected.len() + 1);
            if n >= max_inputs || size_of(n + 1, witness, true) > MAX_TX_BYTES {
                break;
            }
            if selected.iter().any(|x| x.outpoint == c.outpoint)
                || c.output.value() <= worth
                || is_unconfirmed(c)
            {
                continue;
            }
            // Never let consolidation push the fee over the ceiling.
            if fee_for(size_of(n + 1, witness, true), s.rate) > s.ceiling {
                break;
            }
            selected.push(*c);
        }
    }
    Ok(selected)
}

// Swap each chosen coin for the smallest one that still suffices.
fn tighten<'a>(
    selected: &mut [&'a OwnedOutput],
    pool: &[&'a OwnedOutput],
    pending: &BTreeSet<OutPoint>,
    value_in: u64,
    need: u64,
) {
    let is_unconfirmed = |c: &OwnedOutput| pending.contains(&c.outpoint);
    for slot in (0..selected.len()).rev() {
        let Some(current) = selected.get(slot).copied() else {
            continue;
        };
        let others = selected
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != slot)
            .map(|(_, c)| c.output.value())
            .fold(value_in, u64::saturating_add);
        // A confirmed coin is never swapped for unconfirmed change, and
        // unconfirmed change is swapped for a confirmed coin first.
        let fits = |c: &&&'a OwnedOutput, unconfirmed_ok: bool| {
            !selected.iter().any(|x| x.outpoint == c.outpoint)
                && c.output.value() < current.output.value()
                && others.saturating_add(c.output.value()) >= need
                && (unconfirmed_ok || !is_unconfirmed(c))
        };
        let better = pool
            .iter()
            .rev()
            .find(|c| fits(c, false))
            .or_else(|| {
                is_unconfirmed(current)
                    .then(|| pool.iter().rev().find(|c| fits(c, true)))
                    .flatten()
            })
            .copied();
        if let (Some(c), Some(place)) = (better, selected.get_mut(slot)) {
            *place = c;
        }
    }
}

impl Wallet {
    /// The [`InputSpec`] of one of the wallet's own single-owner coins.
    pub(crate) fn own_input(&self, o: &OwnedOutput) -> Result<InputSpec> {
        let Owner::Key(path) = o.owner else {
            return invalid("the output is not under one of the wallet's keys");
        };
        let Some(key) = self.key_entry(&path) else {
            return invalid("the key of the output is not in the wallet");
        };
        Ok(InputSpec {
            outpoint: o.outpoint,
            spent: o.output.clone(),
            spent_height: o.height,
            reward: o.reward,
            policy: Policy::single(key.key_id)?.encode(),
            branch: 0,
            preimage: None,
            sighash: SighashFlag::All,
            hints: vec![KeyHint { key_index: 0, path }],
            auths: Vec::new(),
            assumed_witness_len: 0,
        })
    }

    /// Builds the unsigned transaction for `spec`: chooses coins, computes
    /// the exact size and fee, adds change when it is worth an output, and
    /// checks the fee ceiling. Nothing is signed.
    pub fn plan(&mut self, spec: PlanSpec) -> Result<Plan> {
        if spec.fee_rate == 0 {
            return invalid("the fee rate must be at least 1 qubit per 1000 bytes");
        }
        if spec.outputs.is_empty() {
            return invalid("a transaction needs an output");
        }
        let rate = spec.fee_rate;
        let dust = self.dust_threshold(rate);
        let ceiling = spec.fee_ceiling.unwrap_or(self.state.settings.fee_ceiling);
        if let Some(i) = spec.sweep_into
            && !matches!(spec.outputs.get(i), Some(TxOut::Pay { .. }))
        {
            return invalid("a sweep needs a PAY output to fill");
        }
        for (i, out) in spec.outputs.iter().enumerate() {
            if let TxOut::Pay { value, .. } = out
                && *value < dust
                && spec.sweep_into != Some(i)
            {
                return invalid(format!(
                    "output {i} is dust: {value} qubit is less than {dust} qubit, the smallest payment the nodes relay at this fee rate"
                ));
            }
        }
        // The fee consensus demands for a name operation among the outputs.
        let probe = Transaction {
            version: TX_VERSION,
            inputs: Vec::new(),
            outputs: spec.outputs.clone(),
            witnesses: Vec::new(),
        };
        let name_fee = name_fee(&probe);
        let fixed_out = spec
            .outputs
            .iter()
            .enumerate()
            .filter(|(i, _)| spec.sweep_into != Some(*i))
            .try_fold(0u64, |acc, (_, o)| acc.checked_add(o.value()))
            .and_then(|v| v.checked_add(name_fee))
            .ok_or_else(|| WalletError::Invalid("output values overflow".into()))?;

        let mut inputs: Vec<InputSpec> = spec.required.clone();
        let mut witness_bytes = 0usize;
        let mut value_in = 0u64;
        for i in &inputs {
            witness_bytes += i.witness_len()?;
            value_in = value_in
                .checked_add(i.spent.value())
                .ok_or_else(|| WalletError::Invalid("input values overflow".into()))?;
        }
        let size_of = |n_in: usize, witness: usize, change: bool| {
            base_len(n_in, &spec.outputs, change) + witness
        };

        // The wallet's coins that may be added: confirmed ones, and the
        // change of its own unconfirmed transactions if it spends that.
        let taken: Vec<OutPoint> = inputs.iter().map(|i| i.outpoint).collect();
        let unconfirmed: Vec<OwnedOutput> = self
            .spendable_unconfirmed_change()
            .into_iter()
            .map(|c| c.coin)
            .filter(|c| !taken.contains(&c.outpoint))
            .collect();
        let mut confirmed: Vec<&OwnedOutput> = self
            .spendable_coins()
            .into_iter()
            .filter(|c| !taken.contains(&c.outpoint))
            .collect();
        let mut selected: Vec<&OwnedOutput> = Vec::new();
        let base = Selection {
            n_required: inputs.len(),
            witness_bytes,
            value_in,
            fixed_out,
            rate,
            outputs: &spec.outputs,
            strategy: spec.strategy,
            ceiling,
            dust,
        };
        match (&spec.coins, spec.fund_from_wallet) {
            (Some(list), _) => {
                // Coin control: exactly these coins, in this order.
                for o in list {
                    let coin = confirmed
                        .iter()
                        .copied()
                        .chain(unconfirmed.iter())
                        .find(|c| c.outpoint == *o);
                    match coin {
                        Some(c) if !selected.iter().any(|x| x.outpoint == *o) => selected.push(c),
                        _ => {
                            return invalid("a chosen coin is not a spendable coin of this wallet");
                        }
                    }
                }
            }
            // A sweep uses exactly what it was given.
            _ if spec.sweep_into.is_some() => {}
            (None, true) => {
                // Confirmed coins alone first, as Bitcoin Core does; the
                // unconfirmed change only when they do not suffice.
                confirmed.sort_by(largest_first);
                selected = match select_coins(&base, &confirmed, &[]) {
                    // Confirmed coins alone may cover the value but need
                    // more inputs than fit in one transaction.
                    Err(WalletError::InsufficientFunds { .. } | WalletError::Invalid(_))
                        if !unconfirmed.is_empty() =>
                    {
                        let mut all = confirmed.clone();
                        all.extend(unconfirmed.iter());
                        all.sort_by(largest_first);
                        let change: Vec<OutPoint> =
                            unconfirmed.iter().map(|c| c.outpoint).collect();
                        select_coins(&base, &all, &change)?
                    }
                    other => other?,
                };
            }
            (None, false) => {}
        }
        for c in &selected {
            let i = self.own_input(c)?;
            witness_bytes += i.witness_len()?;
            value_in = value_in
                .checked_add(i.spent.value())
                .ok_or_else(|| WalletError::Invalid("input values overflow".into()))?;
            inputs.push(i);
        }
        if inputs.is_empty() {
            return invalid("a transaction needs an input");
        }

        // Fee, change and the final outputs.
        let n_in = inputs.len();
        let fee_plain = fee_for(size_of(n_in, witness_bytes, false), rate);
        let fee_with_change = fee_for(size_of(n_in, witness_bytes, true), rate);
        let mut outputs = spec.outputs.clone();
        let mut output_meta: Vec<PsqtOutput> = Vec::new();
        let mut change = None;
        let fee;
        if let Some(i) = spec.sweep_into {
            let left = value_in
                .checked_sub(fixed_out)
                .and_then(|v| v.checked_sub(fee_plain))
                .filter(|v| *v >= dust);
            let Some(value) = left else {
                return Err(WalletError::InsufficientFunds {
                    needed: fixed_out.saturating_add(fee_plain).saturating_add(dust),
                    available: value_in,
                });
            };
            if let Some(TxOut::Pay { value: v, .. }) = outputs.get_mut(i) {
                *v = value;
            }
            fee = fee_plain.saturating_add(name_fee);
        } else {
            let Some(surplus) = value_in
                .checked_sub(fixed_out)
                .and_then(|v| v.checked_sub(fee_plain))
            else {
                return Err(WalletError::InsufficientFunds {
                    needed: fixed_out.saturating_add(fee_plain),
                    available: value_in,
                });
            };
            let extra = fee_with_change - fee_plain;
            if surplus >= extra.saturating_add(dust) {
                if size_of(n_in, witness_bytes, true) > MAX_TX_BYTES {
                    return invalid(
                        "the payment has no room for change: use fewer recipients or consolidate first",
                    );
                }
                // Change that is worth an output.
                let value = surplus - extra;
                let (commitment, hint) = match spec.change_to {
                    Some(c) => (c, self.path_of(&c)),
                    None => {
                        let key = self.change_key()?;
                        (key.commitment, Some(key.path))
                    }
                };
                outputs.push(TxOut::Pay { value, commitment });
                change = Some((outputs.len() - 1, value, hint));
                fee = fee_with_change.saturating_add(name_fee);
            } else {
                // Too little for an output of its own: it goes to the fee.
                fee = fee_plain.saturating_add(surplus).saturating_add(name_fee);
            }
        }
        let relay_fee = fee - name_fee;
        if relay_fee > ceiling {
            return Err(WalletError::FeeAboveCeiling {
                fee: relay_fee,
                ceiling,
            });
        }
        for (i, out) in outputs.iter().enumerate() {
            let hint = match change {
                Some((at, _, hint)) if at == i => hint,
                _ => out.commitment().and_then(|c| self.path_of(c)),
            };
            output_meta.push(PsqtOutput { hint });
        }

        let tx = Transaction {
            version: TX_VERSION,
            inputs: inputs.iter().map(|i| i.outpoint).collect(),
            outputs,
            witnesses: Vec::new(),
        };
        let mut own_signatures = 0usize;
        let psqt_inputs: Vec<PsqtInput> = inputs
            .into_iter()
            .map(|i| {
                if let Ok(policy) = Policy::decode(&i.policy)
                    && let Some(branch) = policy.branch(i.branch)
                {
                    let mine = branch
                        .keys
                        .iter()
                        .filter(|k| self.key_ids.contains_key(*k))
                        .count();
                    let done = i.auths.iter().filter(|a| a.has_both()).count();
                    own_signatures += mine.min((branch.k as usize).saturating_sub(done));
                }
                PsqtInput {
                    spent: i.spent,
                    spent_height: i.spent_height,
                    reward: i.reward,
                    sighash: i.sighash.to_u8(),
                    policy: i.policy,
                    branch: i.branch,
                    preimage: i.preimage,
                    hints: i.hints,
                    auths: i.auths,
                }
            })
            .collect();
        let psqt = Psqt::create(self.domain, tx, psqt_inputs, output_meta)?;
        let size = match psqt.final_size() {
            Some(s) => s,
            // An input whose policy is not known yet: the assumed size.
            None => size_of(n_in, witness_bytes, change.is_some()),
        };
        if size > MAX_TX_BYTES {
            return invalid(format!(
                "the transaction would be {size} bytes, more than the limit of {MAX_TX_BYTES}: use fewer inputs or consolidate first"
            ));
        }
        debug_assert_eq!(size, size_of(n_in, witness_bytes, change.is_some()));
        Ok(Plan {
            psqt,
            fee,
            name_fee,
            size,
            change: change.map(|(i, v, _)| (i, v)),
            own_signatures,
            fee_ceiling: ceiling,
        })
    }

    /// The path of the key whose single-owner address `commitment` is.
    pub(crate) fn path_of(&self, commitment: &Hash32) -> Option<KeyPath> {
        match self.owners.get(commitment) {
            Some(Owner::Key(path)) => Some(*path),
            _ => None,
        }
    }

    /// Plans a payment of `amount` qubit to each `(commitment, amount)`.
    ///
    /// A recipient that is a contract this wallet knows is funded only
    /// under the rules of [`Wallet::fund_contract`].
    pub fn plan_payment(&mut self, recipients: &[(Hash32, u64)], fee_rate: u64) -> Result<Plan> {
        if recipients.is_empty() {
            return invalid("a payment needs a recipient");
        }
        if recipients.len() > max_pay_outputs(1) {
            return invalid("too many recipients for one transaction");
        }
        for (commitment, _) in recipients {
            if let Some(Owner::Contract { .. }) = self.owners.get(commitment) {
                self.check_fundable(commitment)?;
            }
        }
        let outputs = recipients
            .iter()
            .map(|(commitment, value)| TxOut::Pay {
                value: *value,
                commitment: *commitment,
            })
            .collect();
        self.plan(PlanSpec::pay(outputs, fee_rate))
    }

    /// Signs a plan, validates the result and broadcasts it: the whole path
    /// in one call. The transaction is broadcast only if every input is
    /// authorized and the consensus checks pass.
    pub fn execute(
        &mut self,
        mut plan: Plan,
        source: &dyn ChainSource,
        opts: &SignOptions,
    ) -> Result<VerifiedTx> {
        self.sign_psqt(&mut plan.psqt, opts)?;
        let tx = self.finalize_psqt(&mut plan.psqt, source, Some(plan.fee_ceiling))?;
        if tx.fee() != plan.fee || tx.size() != plan.size {
            return Err(WalletError::Psqt(
                "the signed transaction differs from the plan".into(),
            ));
        }
        self.broadcast(tx.clone(), source)?;
        Ok(tx)
    }

    /// Plans a replacement of an unconfirmed transaction of this wallet
    /// that pays a higher fee: the same inputs and the same payments, with
    /// the change reduced (and more coins added if the change does not
    /// cover the difference).
    ///
    /// There is no sequence number in a QUBIQOIN transaction; whether nodes
    /// accept the replacement is their relay policy. The wallet marks the
    /// old transaction as replaced when the new one is broadcast, and
    /// follows whichever of the two is confirmed.
    pub fn plan_fee_bump(&mut self, txid: &Hash32, new_fee_rate: u64) -> Result<Plan> {
        let Some(old) = self
            .state
            .pending
            .iter()
            .find(|p| p.txid == *txid && p.status == PendingStatus::Broadcast)
            .cloned()
        else {
            return invalid("no unconfirmed transaction of this wallet has that id");
        };
        if !self.pending_descendants(txid).is_empty() {
            return refused(
                "a later unconfirmed transaction of this wallet spends the change of this one, and a replacement would take it out of the network's pool: bump the latest one instead",
            );
        }
        let mut required = Vec::with_capacity(old.tx.inputs.len());
        for input in &old.tx.inputs {
            let coin = self
                .state
                .outputs
                .get(input)
                .cloned()
                .or_else(|| self.pending_own_output(input));
            match coin {
                Some(o) if o.spent.is_none() && matches!(o.owner, Owner::Key(_)) => {
                    required.push(self.own_input(&o)?);
                }
                _ => {
                    return refused(
                        "only transactions whose inputs are all this wallet's own coins can be bumped",
                    );
                }
            }
        }
        // The old change is the last output if it pays a change key.
        let mut outputs = old.tx.outputs.clone();
        let mut change_to = None;
        if let Some(TxOut::Pay { commitment, .. }) = outputs.last()
            && self
                .path_of(commitment)
                .is_some_and(|p| p.purpose == crate::keys::Purpose::Change)
        {
            change_to = Some(*commitment);
            outputs.pop();
        }
        if outputs.is_empty() {
            return refused("the transaction pays only this wallet: nothing to bump");
        }
        let plan = self.plan(PlanSpec {
            required,
            change_to,
            ..PlanSpec::pay(outputs, new_fee_rate)
        })?;
        if plan.fee <= old.fee {
            return invalid(format!(
                "the replacement would pay {} qubit, not more than the {} qubit of the transaction it replaces",
                plan.fee, old.fee
            ));
        }
        Ok(plan)
    }

    /// The coins a sweep would move, largest first, and those it leaves.
    fn sweep_coins(&self, fee_rate: u64) -> (Vec<OwnedOutput>, usize) {
        let worth = fee_for(SINGLE_OWNER_INPUT_BYTES, fee_rate);
        let mut coins = self.coins_for_spending();
        let all = coins.len();
        coins.retain(|c| c.output.value() > worth);
        coins.sort_by(|a, b| {
            b.output
                .value()
                .cmp(&a.output.value())
                .then(a.outpoint.cmp(&b.outpoint))
        });
        let skipped = all - coins.len();
        (coins, skipped)
    }

    /// What it would cost to move every spendable coin to one address at
    /// `fee_rate`, in how many transactions and bytes. Builds nothing.
    pub fn estimate_sweep(&self, fee_rate: u64) -> SweepEstimate {
        let (coins, skipped) = self.sweep_coins(fee_rate);
        let per_tx = max_sweep_inputs().max(1);
        let mut e = SweepEstimate {
            inputs: coins.len(),
            skipped,
            transactions: 0,
            size: 0,
            fee: 0,
            output: 0,
        };
        for batch in coins.chunks(per_tx) {
            let size = 6 + PAY_OUTPUT_BYTES + SINGLE_OWNER_INPUT_BYTES * batch.len();
            let fee = fee_for(size, fee_rate);
            let value: u64 = batch.iter().map(|c| c.output.value()).sum();
            e.transactions += 1;
            e.size += size;
            e.fee = e.fee.saturating_add(fee);
            e.output = e.output.saturating_add(value.saturating_sub(fee));
        }
        e
    }

    /// Plans the transactions that move every spendable coin to
    /// `destination` (at most 28 inputs each). To consolidate, pass one of
    /// the wallet's own addresses. Each plan states its size and fee; the
    /// sum is what [`Wallet::estimate_sweep`] reports.
    pub fn plan_sweep(
        &mut self,
        destination: Hash32,
        fee_rate: u64,
        fee_ceiling: Option<u64>,
    ) -> Result<Vec<Plan>> {
        let per_tx = max_sweep_inputs().max(1);
        let batches: Vec<Vec<OutPoint>> = {
            let (coins, _) = self.sweep_coins(fee_rate);
            coins
                .chunks(per_tx)
                .map(|b| b.iter().map(|c| c.outpoint).collect())
                .collect()
        };
        if batches.is_empty() {
            return invalid("the wallet has no coin worth sweeping at this fee rate");
        }
        batches
            .into_iter()
            .map(|coins| {
                self.plan(PlanSpec {
                    coins: Some(coins),
                    sweep_into: Some(0),
                    fee_ceiling,
                    ..PlanSpec::pay(
                        vec![TxOut::Pay {
                            value: 0,
                            commitment: destination,
                        }],
                        fee_rate,
                    )
                })
            })
            .collect()
    }
}
