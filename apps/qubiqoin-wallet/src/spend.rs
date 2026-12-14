//! From a wish to a broadcast transaction.
//!
//! Every transaction of the wallet, a payment or a Q-ID operation, takes the
//! same path:
//!
//! 1. **Plan.** wallet-core builds the unsigned transaction with its exact
//!    size and fee; the Transaction Guard looks at it. Nothing is signed.
//! 2. **Review.** The page shows the plan: full address, amount, fee, size
//!    in bytes, number of inputs, expected signing time, every warning.
//! 3. **Sign.** One signature per input, about two seconds each; progress
//!    comes from wallet-core's callback. Signing can be cancelled between
//!    batches; the plan then stays, with the signatures made so far, and can
//!    be continued or discarded.
//! 4. **Dry run and broadcast.** wallet-core validates the fully signed
//!    transaction with the consensus code and only then hands it to the
//!    network. A partially signed transaction cannot be broadcast: nothing
//!    but `finalize_psqt` produces what `broadcast` takes, and it refuses an
//!    incomplete one.

use crate::amount;
use crate::app::{App, Session};
use crate::chain::{NodeSource, clean_text};
use crate::view;
use parking_lot::Mutex;
use qubiqoin_core::Hash32;
use qubiqoin_core::address::Address;
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK, MAX_TX_BYTES};
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_wallet_core::guard::Severity;
use qubiqoin_wallet_core::relay::AdaptiveRelay;
use qubiqoin_wallet_core::send::{
    CoinStrategy, PAY_OUTPUT_BYTES, RELAY_DUST_THRESHOLD, SINGLE_OWNER_INPUT_BYTES, fee_for,
};
use qubiqoin_wallet_core::{ChainSource, Plan, PlanSpec, SignOptions, WalletError};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

/// Seconds one signature is expected to take before any was measured here
/// (`docs/benchmarks/pq-dual-v1`).
pub const DEFAULT_SIGN_SECS: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanKind {
    Payment,
    NameCommit,
    NameRegister,
    NameUpdate,
    NameTransfer,
    NameRenew,
}

impl PlanKind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Payment => "payment",
            Self::NameCommit => "name_commit",
            Self::NameRegister => "name_register",
            Self::NameUpdate => "name_update",
            Self::NameTransfer => "name_transfer",
            Self::NameRenew => "name_renew",
        }
    }
}

/// A planned transaction waiting for the owner's decision.
pub struct PendingPlan {
    pub id: String,
    pub kind: PlanKind,
    pub plan: Plan,
    pub summary: Value,
    /// The Q-ID name the payment goes to, without `.q`.
    pub paid_name: Option<String>,
    /// The guard found something that needs an explicit confirmation.
    pub danger: bool,
    /// The name of the registration this plan is the first step of.
    pub job: Option<String>,
}

/// Where a signing run stands. Read by the page while it runs.
#[derive(Default)]
pub struct Signing {
    active: AtomicBool,
    pub cancel: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    started: Mutex<Option<Instant>>,
    phase: Mutex<&'static str>,
    outcome: Mutex<Option<Value>>,
    /// What is being signed, as the page was shown it.
    summary: Mutex<Option<Value>>,
}

impl Signing {
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// The summary of the plan that is being signed, while it is.
    pub fn summary(&self) -> Option<Value> {
        if self.is_active() {
            self.summary.lock().clone()
        } else {
            None
        }
    }

    pub fn reset(&self) {
        if self.is_active() {
            return;
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.done.store(0, Ordering::SeqCst);
        self.total.store(0, Ordering::SeqCst);
        *self.started.lock() = None;
        *self.phase.lock() = "idle";
        *self.outcome.lock() = None;
    }

    fn begin(&self, total: usize) -> bool {
        if self.active.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.done.store(0, Ordering::SeqCst);
        self.total.store(total, Ordering::SeqCst);
        *self.started.lock() = Some(Instant::now());
        *self.phase.lock() = "signing";
        *self.outcome.lock() = None;
        true
    }

    fn set_phase(&self, phase: &'static str) {
        *self.phase.lock() = phase;
    }

    /// Asks the run to stop. True when it will stop without sending: the
    /// request came while signatures were still being made. Once the signed
    /// transaction is being checked and handed to the network it is too
    /// late, and the answer is false.
    pub fn request_stop(&self) -> bool {
        let phase = self.phase.lock();
        if self.is_active() && *phase == "signing" {
            self.cancel.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Leaves the signing phase for the check of the result. False when a
    /// stop was asked for in the meantime: then nothing may be sent, even if
    /// every signature exists. (The phase lock makes this and
    /// [`Signing::request_stop`] exclusive: a request is either seen here or
    /// refused there.)
    fn leave_signing(&self) -> bool {
        let mut phase = self.phase.lock();
        if self.cancel.load(Ordering::SeqCst) {
            return false;
        }
        *phase = "verifying";
        true
    }

    fn end(&self, phase: &'static str, outcome: Value) {
        *self.phase.lock() = phase;
        *self.outcome.lock() = Some(outcome);
        self.active.store(false, Ordering::SeqCst);
    }

    pub fn view(&self) -> Value {
        let phase = *self.phase.lock();
        let phase = if phase.is_empty() { "idle" } else { phase };
        let done = self.done.load(Ordering::SeqCst);
        let total = self.total.load(Ordering::SeqCst);
        json!({
            "active": self.is_active(),
            "phase": phase,
            "done": done,
            "total": total,
            // "Signing input 2 of 5": the one being worked on.
            "current": (done + 1).min(total.max(1)),
            "elapsed_ms": self.started.lock().map(|t| t.elapsed().as_millis() as u64),
            "cancel_requested": self.cancel.load(Ordering::SeqCst),
            "outcome": self.outcome.lock().clone(),
        })
    }
}

/// Signatures the wallet makes at once: half the processor's threads, at
/// most four. Between two such batches the progress is reported and a
/// request to stop is honoured, so a transaction with many inputs can be
/// interrupted and its progress is real. (All at once would be a little
/// faster for large transactions and could not be stopped.)
pub fn parallelism() -> usize {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    (threads / 2).clamp(1, 4)
}

/// Expected seconds to sign `signatures` inputs, given the seconds one
/// signature takes and how many are made at once.
pub fn expected_secs(signatures: usize, per_signature: f64, threads: usize) -> f64 {
    let batches = signatures.div_ceil(threads.max(1));
    batches as f64 * per_signature
}

/// What the page says about an amount below the smallest payment the
/// network relays.
fn dust_message(sent: Option<u64>, minimum: u64) -> String {
    let what = match sent {
        Some(v) => format!("{} is too small to send.", amount::with_unit(v)),
        None => "An output of this transaction is too small.".into(),
    };
    format!(
        "{what} The network relays no payment below {} at this fee rate: a smaller coin would cost more to spend than it is worth. Send at least {}.",
        amount::with_unit(minimum),
        amount::with_unit(minimum)
    )
}

/// The smallest output from wallet-core's dust refusal ("output 0 is dust:
/// N qubit is less than M qubit, ...").
fn dust_minimum(message: &str) -> Option<u64> {
    let (_, rest) = message.split_once(" is dust: ")?;
    let (_, rest) = rest.split_once("less than ")?;
    rest.split(' ').next()?.parse().ok()
}

fn wallet_error(e: &WalletError) -> String {
    match e {
        WalletError::InsufficientFunds { needed, available } => format!(
            "Not enough coins: {} are needed (the fee included) and {} can be spent now.",
            amount::with_unit(*needed),
            amount::with_unit(*available)
        ),
        WalletError::Invalid(m) if dust_minimum(m).is_some() => {
            dust_message(None, dust_minimum(m).unwrap_or_default())
        }
        WalletError::FeeAboveCeiling { fee, ceiling } => format!(
            "The fee would be {}, above your fee ceiling of {}. Nothing was built. Lower the fee rate, or raise the ceiling in the Advanced section if you mean it.",
            amount::with_unit(*fee),
            amount::with_unit(*ceiling)
        ),
        other => {
            let t = clean_text(&other.to_string(), 400);
            let mut c = t.chars();
            match c.next() {
                Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str().trim_end_matches('.')),
                None => t,
            }
        }
    }
}

/// What the page asked to pay.
pub struct PaymentRequest {
    pub recipient: String,
    /// The amount as typed, in QBQ. Ignored when `max` is set.
    pub amount: String,
    /// Send everything one transaction can carry.
    pub max: bool,
    /// Qubit per 1000 bytes.
    pub fee_rate: u64,
    /// Coin control: exactly these coins.
    pub coins: Option<Vec<OutPoint>>,
}

/// Runs the Transaction Guard on a recipient (and an amount, if given)
/// without building anything: the live check while the form is filled in.
pub fn check_recipient(
    session: &Session,
    source: &NodeSource,
    recipient: &str,
    amount_text: &str,
) -> Result<Value, String> {
    let recipient = recipient.trim();
    if recipient.is_empty() {
        return Err("Enter an address or a Q-ID name such as name.q.".into());
    }
    let amount = amount::parse(amount_text).unwrap_or(0);
    let check = session
        .wallet
        .check_payment(&recipient.to_ascii_lowercase(), amount, 0, source)
        .map_err(|e| wallet_error(&e))?;
    // Amount warnings need the real fee; they are made when the plan is.
    let warnings: Vec<_> = check
        .warnings
        .iter()
        .filter(|w| {
            !matches!(
                w,
                qubiqoin_wallet_core::guard::Warning::WholeBalance
                    | qubiqoin_wallet_core::guard::Warning::HighFee { .. }
            )
        })
        .cloned()
        .collect();
    Ok(json!({
        "address": check.address,
        "name": check.name,
        "is_name": check.name.is_some(),
        "worst": view::worst_word(&warnings),
        "warnings": warnings.iter().map(view::warning_json).collect::<Vec<_>>(),
        "verification": verification_note(source),
    }))
}

/// One sentence on how far a resolved name can be trusted.
pub fn verification_note(source: &NodeSource) -> &'static str {
    match source.mode() {
        crate::chain::Mode::LocalFullNode => {
            "Resolved by your own DNA, which verified every block itself."
        }
        crate::chain::Mode::RemoteLight => {
            "Light DNA: the name's record was proven to be in a block whose header this wallet verified, and the filter of every later block was checked for a change of the name. The node is trusted to have built those filters as the rules say."
        }
    }
}

pub(crate) fn summary(
    app: &App,
    kind: PlanKind,
    plan: &Plan,
    title: String,
    detail: Value,
    guard: &[qubiqoin_wallet_core::guard::Warning],
) -> Value {
    let per = {
        let m = app.settings.lock().measured_sign_secs;
        if m > 0.0 { m } else { DEFAULT_SIGN_SECS }
    };
    let measured = app.settings.lock().measured_sign_secs > 0.0;
    let threads = parallelism();
    let network = app.network;
    let outputs: Vec<Value> = plan
        .psqt
        .tx
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| {
            json!({
                "index": i,
                "kind": match o {
                    TxOut::Pay { .. } => "pay",
                    TxOut::Data { .. } => "data",
                    TxOut::NameCommit { .. } => "name_commit",
                    TxOut::Name { .. } => "name",
                },
                "value": o.value(),
                "address": o.commitment().map(|c| view::address_of(network, c)),
                "change": plan.change.is_some_and(|(at, _)| at == i),
            })
        })
        .collect();
    let inputs: Vec<Value> = plan
        .psqt
        .tx
        .inputs
        .iter()
        .zip(&plan.psqt.inputs)
        .map(|(o, meta)| {
            json!({
                "outpoint": crate::chain::format_outpoint(o),
                "value": meta.spent.value(),
            })
        })
        .collect();
    json!({
        "kind": kind.word(),
        "title": title,
        "detail": detail,
        "fee": plan.fee,
        "name_fee": plan.name_fee,
        "network_fee": plan.fee - plan.name_fee,
        "size": plan.size,
        "inputs": plan.psqt.tx.inputs.len(),
        "input_list": inputs,
        "outputs": outputs,
        "change": plan.change.map(|(_, v)| v),
        "signatures": plan.own_signatures,
        "expected_secs": expected_secs(plan.own_signatures, per, threads),
        "per_signature_secs": per,
        "measured": measured,
        "threads": threads,
        "fee_ceiling": plan.fee_ceiling,
        "guard": {
            "worst": view::worst_word(guard),
            "warnings": guard.iter().map(view::warning_json).collect::<Vec<_>>(),
        },
        "public_notice": "QUBIQOIN is a public ledger: the addresses, the amount and the time of this transaction will be visible to everyone, permanently.",
    })
}

fn new_id() -> String {
    hex::encode(rand::random::<[u8; 8]>())
}

/// The change output of a plan that was discarded can be used by the next
/// plan, so reviewing several times does not use up change keys.
fn reusable_change(app: &App, session: &Session) -> Option<Hash32> {
    let old = app.plan.lock();
    let p = old.as_ref()?;
    let (at, _) = p.plan.change?;
    let c = *p.plan.psqt.tx.outputs.get(at)?.commitment()?;
    session.wallet.is_own_key_address(&c).then_some(c)
}

/// The `dust_threshold` of the node's fee answer, if it states one. Nodes of
/// 1.0.0 and 1.0.1 state 111,468 qubit; later ones 37,156.
fn node_dust_threshold(source: &NodeSource) -> Option<u64> {
    source.get_json("/v1/fee").ok()?["dust_threshold"].as_u64()
}

/// Readies the wallet for planning: it may spend the change of its own
/// unconfirmed transactions, and it makes no output its node would refuse
/// as dust. When the node cannot be asked, the last answer stays.
pub fn prepare(session: &mut Session, source: &NodeSource) {
    session.wallet.set_spend_unconfirmed_change(true);
    refresh_change(session, source);
    if let Some(d) = node_dust_threshold(source) {
        session.wallet.set_node_dust_threshold(d);
    }
}

/// Never infer a payment can spend its parent's change just because the
/// wallet still remembers it. Relay evidence can change without a block.
pub(crate) fn refresh_change(session: &mut Session, source: &NodeSource) {
    let w = &mut session.wallet;
    let allowed = if w.pending().is_empty() {
        Default::default()
    } else {
        source
            .change_client()
            .and_then(|client| qubiqoin_client::change::eligible(w, &client).ok())
            .unwrap_or_default()
    };
    w.set_unconfirmed_change_allowlist(Some(allowed));
}

fn recheck_payment(
    session: &mut Session,
    source: &NodeSource,
    pending: &PendingPlan,
) -> Result<(), Outcome> {
    if pending.kind == PlanKind::Payment && pending.summary["detail"]["contract"] != true {
        if pending.summary["review_expires"]
            .as_u64()
            .is_some_and(|v| v <= qubiqoin_core::now())
        {
            return Err(Outcome::Failed(
                "The split review expired. Review the list again. Nothing was sent.".into(),
            ));
        }
        if pending.plan.fee > session.wallet.settings().fee_ceiling {
            return Err(Outcome::Failed(
                "The fee now exceeds your fee ceiling. Nothing was sent.".into(),
            ));
        }
        refresh_change(session, source);
        let rate = pending.summary["fee_rate"].as_u64().ok_or_else(|| {
            Outcome::Failed("Review the payment fee again. Nothing was sent.".into())
        })?;
        let updated = payment_quote(
            &pending.plan,
            session,
            source,
            rate,
            pending.summary["express"] == true,
        )
        .map_err(|e| Outcome::Failed(format!("{e} Nothing was sent.")))?;
        if !same_priority(&pending.summary["fee_estimate"], &updated) {
            return Err(Outcome::Failed(
                "The fee policy or estimated block priority changed. Review the fee again. Nothing was sent.".into(),
            ));
        }
    }
    Ok(())
}

/// Hands the wallet's unconfirmed transactions to its node again, parents
/// before the transactions that spend their change: a node that restarted
/// or followed a reorganisation may have dropped them, and one that has
/// them says so. Returns how many it took.
pub fn resend_pending(session: &Session, source: &NodeSource) -> usize {
    if session.wallet.pending_in_order().is_empty() {
        return 0;
    }
    session.wallet.rebroadcast(source)
}

/// Plans a payment and runs the guard on it with its real fee.
pub fn plan_payment(
    app: &App,
    session: &mut Session,
    source: &NodeSource,
    req: &PaymentRequest,
) -> Result<PendingPlan, String> {
    let recipient = req.recipient.trim().to_ascii_lowercase();
    if recipient.is_empty() {
        return Err("Enter an address or a Q-ID name such as name.q.".into());
    }
    validate_payment_rate(req.fee_rate)?;
    prepare(session, source);
    // Resolve first: the full address the coins go to.
    let first = session
        .wallet
        .check_payment(&recipient, 0, 0, source)
        .map_err(|e| wallet_error(&e))?;
    if session
        .wallet
        .contracts()
        .iter()
        .any(|r| r.commitment == first.commitment)
    {
        return Err(
            "Use the contract screen to check your descriptor backup before funding this address."
                .into(),
        );
    }
    let change_to = reusable_change(app, session);
    let plan = if req.max {
        let coins = sweep_coins(session, req);
        session
            .wallet
            .plan(PlanSpec {
                coins: Some(coins),
                sweep_into: Some(0),
                ..PlanSpec::pay(
                    vec![TxOut::Pay {
                        value: 0,
                        commitment: first.commitment,
                    }],
                    req.fee_rate,
                )
            })
            .map_err(|e| wallet_error(&e))?
    } else {
        let value = amount::parse(&req.amount).map_err(|e| e.to_string())?;
        let minimum = session.wallet.dust_threshold(req.fee_rate);
        if value < minimum {
            return Err(dust_message(Some(value), minimum));
        }
        session
            .wallet
            .plan(PlanSpec {
                coins: req.coins.clone(),
                change_to,
                strategy: CoinStrategy::MinInputs,
                ..PlanSpec::pay(
                    vec![TxOut::Pay {
                        value,
                        commitment: first.commitment,
                    }],
                    req.fee_rate,
                )
            })
            .map_err(|e| wallet_error(&e))?
    };
    let sent = plan.psqt.tx.outputs.first().map_or(0, TxOut::value);
    let check = session
        .wallet
        .check_payment(&recipient, sent, plan.fee, source)
        .map_err(|e| wallet_error(&e))?;
    if check.commitment != first.commitment {
        return Err("The recipient resolved to another address while the payment was planned. Check it again.".into());
    }
    let danger = check.worst() == Some(Severity::Danger);
    let detail = json!({
        "recipient_input": recipient,
        "address": check.address,
        "name": check.name,
        "amount": sent,
        "total": sent.saturating_add(plan.fee),
        "max": req.max,
        "verification": verification_note(source),
    });
    let title = match &check.name {
        Some(n) => format!("Send {} to {n}.q", amount::with_unit(sent)),
        None => format!("Send {}", amount::with_unit(sent)),
    };
    let mut s = summary(
        app,
        PlanKind::Payment,
        &plan,
        title,
        detail,
        &check.warnings,
    );
    let id = new_id();
    if let Some(o) = s.as_object_mut() {
        o.insert("id".into(), json!(id));
        o.insert("needs_acknowledgement".into(), json!(danger));
    }
    Ok(PendingPlan {
        id,
        kind: PlanKind::Payment,
        plan,
        summary: s,
        paid_name: check.name,
        danger,
        job: None,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitRow {
    address: String,
    amount: String,
}

/// One plan and one approval for all recipients. Keep each resolved output
/// bound to its original amount and run the guard again using the exact fee.
pub fn plan_split(
    app: &App,
    session: &mut Session,
    source: &NodeSource,
    rows: &[SplitRow],
    rate: u64,
) -> Result<PendingPlan, String> {
    if !(2..=qubiqoin_client::express::MAX_RECIPIENTS).contains(&rows.len()) {
        return Err("Use 2 to 1,000 recipients and a valid fee rate.".into());
    }
    validate_payment_rate(rate)?;
    prepare(session, source);
    let w = &mut session.wallet;
    let mut seen = std::collections::BTreeSet::new();
    let mut outputs = Vec::new();
    let mut amounts = Vec::new();
    let mut sent = 0u64;
    let floor = w.dust_threshold(rate);
    for r in rows {
        if r.amount.contains(',') {
            return Err("Use a decimal point without separators.".into());
        }
        let value = amount::parse(&r.amount).map_err(|e| e.to_string())?;
        if value < floor || value == 0 {
            return Err(dust_message(Some(value), floor));
        }
        sent = sent
            .checked_add(value)
            .filter(|s| *s <= qubiqoin_core::emission::MAX_SUPPLY)
            .ok_or("Invalid total.")?;
        let raw = r.address.trim();
        let address = if raw.to_ascii_lowercase().ends_with(".q") {
            raw.to_ascii_lowercase()
        } else {
            raw.to_owned()
        };
        let check = w
            .check_payment(&address, value, 0, source)
            .map_err(|e| wallet_error(&e))?;
        if !seen.insert(check.commitment) {
            return Err("Two recipients resolve to the same address.".into());
        }
        if w.contracts()
            .iter()
            .any(|r| r.commitment == check.commitment)
        {
            return Err("Use the contract screen to fund a contract.".into());
        }
        outputs.push(TxOut::Pay {
            value,
            commitment: check.commitment,
        });
        amounts.push((address, value, check.commitment));
    }
    let plan = w
        .plan(PlanSpec::pay(outputs, rate))
        .map_err(|e| wallet_error(&e))?;
    let mut items = Vec::new();
    let mut warnings = Vec::new();
    let reviewed: std::collections::BTreeSet<_> = plan
        .psqt
        .tx
        .outputs
        .iter()
        .filter_map(|o| Some((*o.commitment()?, o.value())))
        .collect();
    for (addr, value, key) in amounts {
        let check = w
            .check_payment(&addr, value, plan.fee, source)
            .map_err(|e| wallet_error(&e))?;
        if check.commitment != key || !reviewed.contains(&(key, value)) {
            return Err("A destination changed during review. Start again.".into());
        }
        items.push(json!({"address":check.address,"name":check.name,"amount":value}));
        warnings.extend(check.warnings);
    }
    warnings.extend(qubiqoin_wallet_core::guard::check_amount(
        sent,
        plan.fee,
        w.spendable_balance(),
        &w.state().settings.guard,
    ));
    let total = sent.checked_add(plan.fee).ok_or("Invalid total.")?;
    let detail = json!({"split":items,"amount":sent,"total":total});
    let mut s = summary(
        app,
        PlanKind::Payment,
        &plan,
        format!("Q-Split Â· {} recipients", rows.len()),
        detail,
        &warnings,
    );
    let id = new_id();
    s["id"] = json!(id);
    s["needs_acknowledgement"] = json!(true);
    if rows.len() > 16 {
        s["review_expires"] = json!(qubiqoin_core::now().saturating_add(20 * 60));
    }
    Ok(PendingPlan {
        id,
        kind: PlanKind::Payment,
        plan,
        summary: s,
        paid_name: None,
        danger: true,
        job: None,
    })
}

/// The coins a "send everything" payment spends: the chosen ones, or the
/// largest ones that fit into one transaction.
fn sweep_coins(session: &Session, req: &PaymentRequest) -> Vec<OutPoint> {
    if let Some(c) = &req.coins {
        return c.clone();
    }
    let worth = qubiqoin_wallet_core::send::input_cost(req.fee_rate);
    let mut coins: Vec<(u64, OutPoint)> = session
        .wallet
        .coins_for_spending()
        .iter()
        .filter(|c| c.output.value() > worth)
        .map(|c| (c.output.value(), c.outpoint))
        .collect();
    coins.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    coins
        .into_iter()
        .take(qubiqoin_wallet_core::send::max_sweep_inputs())
        .map(|(_, o)| o)
        .collect()
}

/// What "Max" would send at `fee_rate`: built and thrown away (a sweep has
/// no change, so no key is used up).
pub fn max_amount(session: &mut Session, fee_rate: u64) -> Value {
    let rate = fee_rate.max(1);
    let estimate = session.wallet.estimate_sweep(rate);
    let req = PaymentRequest {
        recipient: String::new(),
        amount: String::new(),
        max: true,
        fee_rate: rate,
        coins: None,
    };
    let coins = sweep_coins(session, &req);
    let first = session
        .wallet
        .plan(PlanSpec {
            coins: Some(coins),
            sweep_into: Some(0),
            ..PlanSpec::pay(
                vec![TxOut::Pay {
                    value: 0,
                    commitment: [0u8; 32],
                }],
                rate,
            )
        })
        .ok();
    json!({
        "amount": first.as_ref().and_then(|p| p.psqt.tx.outputs.first().map(TxOut::value)),
        "fee": first.as_ref().map(|p| p.fee),
        "inputs": first.as_ref().map(|p| p.psqt.tx.inputs.len()),
        "coins_total": estimate.inputs,
        "coins_skipped": estimate.skipped,
        "transactions_for_everything": estimate.transactions,
    })
}

/// A Q-ID operation the page asked for.
pub enum NameRequest {
    Commit { name: String },
    Update { name: String, target: String },
    Transfer { name: String, owner: String },
    Renew { name: String },
}

fn decode(app: &App, address: &str) -> Result<Hash32, String> {
    Address::decode_for(app.network, address.trim())
        .map(|a| a.commitment)
        .map_err(|e| format!("That is not an address of this network: {e}."))
}

pub fn clean_name(name: &str) -> Result<String, String> {
    let n = name.trim().to_ascii_lowercase();
    let n = n.strip_suffix(".q").unwrap_or(&n).to_string();
    if !qubiqoin_core::names::is_valid_name(n.as_bytes()) {
        return Err(
            "A name is 3 to 32 characters of a-z, 0-9 and single hyphens inside (not at either end)."
                .into(),
        );
    }
    Ok(n)
}

/// Plans a Q-ID operation.
pub fn plan_name(
    app: &App,
    session: &mut Session,
    source: &NodeSource,
    req: &NameRequest,
    fee_rate: u64,
) -> Result<PendingPlan, String> {
    let rate = fee_rate.max(1);
    let params = app.network.params();
    prepare(session, source);
    let (kind, name, plan, title, detail, job) = match req {
        NameRequest::Commit { name } => {
            let name = clean_name(name)?;
            if let Some(info) = source
                .name_record(name.as_bytes())
                .map_err(|e| e.to_string())?
                && info
                    .record
                    .is_live(session.wallet.next_height(), params.qid_grace)
            {
                return Err(format!("{name}.q is registered already."));
            }
            let plan = session
                .wallet
                .plan_name_commit(&name, rate)
                .map_err(|e| wallet_error(&e))?;
            let name_fee = qubiqoin_core::names::name_fee_for_len(name.len());
            let held = plan.psqt.tx.outputs.first().map_or(0, TxOut::value);
            let detail = json!({
                "name": name,
                "registration_fee": name_fee,
                "set_aside": held,
                "steps": [
                    "Step 1 (now): a commitment that hides the name is published and sets the coins for the registration aside.",
                    format!("Step 2 (by itself, after {} blocks): the registration reveals the name. The wallet signs and sends it for you while it is unlocked.", params.qid_commit_min),
                ],
                "fee_note": format!(
                    "Registering {name}.q costs {} (50 QBQ for 3 characters, 10 for 4, 1 for 5 or more). The registration fee is paid to miners through the reward pool, not to a company.",
                    amount::with_unit(name_fee)
                ),
            });
            (
                PlanKind::NameCommit,
                name.clone(),
                plan,
                format!("Register {name}.q (step 1 of 2)"),
                detail,
                Some(name),
            )
        }
        NameRequest::Update { name, target } => {
            let name = clean_name(name)?;
            let target_c = decode(app, target)?;
            let plan = session
                .wallet
                .plan_name_update(&name, target_c, rate)
                .map_err(|e| wallet_error(&e))?;
            let detail = json!({
                "name": name,
                "address": view::address_of(app.network, &target_c),
                "note": "From the block that confirms this, payments to the name go to this address. You stay the owner.",
            });
            (
                PlanKind::NameUpdate,
                name.clone(),
                plan,
                format!("Point {name}.q to another address"),
                detail,
                None,
            )
        }
        NameRequest::Transfer { name, owner } => {
            let name = clean_name(name)?;
            let owner_c = decode(app, owner)?;
            if session.wallet.owner_of(&owner_c).is_some() {
                return Err(
                    "That address belongs to this wallet: the name is yours already.".into(),
                );
            }
            let plan = session
                .wallet
                .plan_name_transfer(&name, owner_c, None, rate)
                .map_err(|e| wallet_error(&e))?;
            let detail = json!({
                "name": name,
                "address": view::address_of(app.network, &owner_c),
                "note": "This hands the name over. From the block that confirms it, the new owner controls the name and payments to it go to the new owner. It cannot be undone by you.",
            });
            (
                PlanKind::NameTransfer,
                name.clone(),
                plan,
                format!("Transfer {name}.q to a new owner"),
                detail,
                None,
            )
        }
        NameRequest::Renew { name } => {
            let name = clean_name(name)?;
            let plan = session
                .wallet
                .plan_name_renew(&name, rate)
                .map_err(|e| wallet_error(&e))?;
            let detail = json!({
                "name": name,
                "registration_fee": plan.name_fee,
                "note": format!(
                    "The name stays yours for {} more blocks. The renewal fee of {} is paid to miners through the reward pool.",
                    params.qid_period,
                    amount::with_unit(plan.name_fee)
                ),
            });
            (
                PlanKind::NameRenew,
                name.clone(),
                plan,
                format!("Renew {name}.q"),
                detail,
                None,
            )
        }
    };
    // Look-alikes of names this wallet paid or owns.
    let mut warnings = Vec::new();
    if kind == PlanKind::NameCommit {
        for other in confusable_with(session, &name) {
            warnings.push(qubiqoin_wallet_core::guard::Warning::NameConfusable { with: other });
        }
    }
    let mut s = summary(app, kind, &plan, title, detail, &warnings);
    let id = new_id();
    let danger = kind == PlanKind::NameTransfer;
    if let Some(o) = s.as_object_mut() {
        o.insert("id".into(), json!(id));
        o.insert("needs_acknowledgement".into(), json!(danger));
    }
    Ok(PendingPlan {
        id,
        kind,
        plan,
        summary: s,
        paid_name: None,
        danger,
        job,
    })
}

/// Names this wallet owns or paid that `name` could be taken for.
pub fn confusable_with(session: &Session, name: &str) -> Vec<String> {
    let mut out: Vec<String> = session
        .wallet
        .state()
        .paid_names
        .iter()
        .cloned()
        .chain(session.wallet.names().into_iter().map(|n| n.name))
        .filter(|other| qubiqoin_wallet_core::guard::names_confusable(name, other))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// How a signing run ended.
#[derive(Debug)]
pub enum Outcome {
    Sent {
        txid: Hash32,
        fee: u64,
        size: usize,
    },
    /// Signing was cancelled. The plan stays with what was signed.
    Interrupted {
        done: usize,
        total: usize,
    },
    /// Nothing was sent, for certain.
    Failed(String),
    /// The node did not say whether it took the transaction.
    Unknown(String),
}

/// Signs `pending`, validates the result and broadcasts it. On an
/// interruption or a failure before the dry run the plan is handed back.
pub fn sign_and_send(
    app: &App,
    session: &mut Session,
    source: &NodeSource,
    mut pending: PendingPlan,
) -> (Outcome, Option<PendingPlan>) {
    // Only the desktop's native policy review supplies a saved contract
    // address. Other contract flows retain their devnet-only gate.
    let native = pending.summary["detail"]["contract"] == true
        && pending.summary["detail"]["contract_address"].is_string();
    if native {
        let checked = (|| -> anyhow::Result<()> {
            anyhow::ensure!(
                source.mode() == crate::chain::Mode::LocalFullNode,
                "Use Full DNA for contract payments."
            );
            source.refresh_for_spend()?;
            session.wallet.sync(source)?;
            crate::plans::check_at_sign(app, session, source, &pending)
        })();
        if let Err(e) = checked {
            return (Outcome::Failed(format!("{e} Nothing was sent.")), None);
        }
    } else if pending.summary["detail"]["contract"] == true
        && (!app.devnet() || source.mode() != crate::chain::Mode::LocalFullNode)
    {
        return (
            Outcome::Failed(
                "Use Full DNA on devnet for contract transactions. Nothing was sent.".into(),
            ),
            Some(pending),
        );
    }
    if source.mode() == crate::chain::Mode::RemoteLight
        && let Err(e) = source.refresh_for_spend()
    {
        return (
            Outcome::Failed(format!(
                "Cannot verify the light node: {e}. Nothing was sent."
            )),
            None,
        );
    }
    if let Err(e) = recheck_payment(session, source, &pending) {
        return (e, None);
    }
    // The salt of a name pre-commitment must be on disk before anything
    // leaves the wallet.
    if let Err(e) = session.wallet.save() {
        return (
            Outcome::Failed(format!(
                "The wallet file could not be written: {e}. Nothing was sent."
            )),
            Some(pending),
        );
    }
    let threads = parallelism();
    let started = Instant::now();
    let signing = &app.signing;
    let progress = |done: usize, total: usize| {
        signing.done.store(done, Ordering::SeqCst);
        signing.total.store(total, Ordering::SeqCst);
    };
    let opts = SignOptions {
        progress: Some(&progress),
        cancel: Some(&signing.cancel),
        batch: Some(threads),
        source: Some(source),
        ..SignOptions::default()
    };
    match session.wallet.sign_psqt(&mut pending.plan.psqt, &opts) {
        Ok(report) => {
            if report.signed > 0 {
                let batches = report.signed.div_ceil(threads.max(1));
                let per = started.elapsed().as_secs_f64() / batches as f64;
                let mut s = app.settings.lock();
                s.measured_sign_secs = if s.measured_sign_secs > 0.0 {
                    (s.measured_sign_secs + per) / 2.0
                } else {
                    per
                };
                let _ = crate::settings::save(&app.dir, &s);
            }
        }
        Err(WalletError::SigningInterrupted { done, total }) => {
            return (Outcome::Interrupted { done, total }, Some(pending));
        }
        Err(e) => {
            return (
                Outcome::Failed(format!("{} Nothing was sent.", wallet_error(&e))),
                Some(pending),
            );
        }
    }
    // A request to stop that came while the last signatures were being made:
    // they all exist now, but stopping means that nothing is sent. The plan
    // stays, fully signed; continuing only checks and sends it.
    if !signing.leave_signing() {
        let total = signing.total.load(Ordering::SeqCst);
        signing.done.store(total, Ordering::SeqCst);
        return (Outcome::Interrupted { done: total, total }, Some(pending));
    }
    // Every signature exists (also when a continued run found them all made).
    signing
        .done
        .store(signing.total.load(Ordering::SeqCst), Ordering::SeqCst);
    let ceiling = pending.plan.fee_ceiling;
    // The dry run is made against the chain as it is now: blocks that
    // arrived while the signatures were made are scanned first. If one of
    // them spent an input, the dry run says so and nothing is sent.
    let mut tries = 0;
    let tx = loop {
        if let Err(e) = source.refresh_for_spend() {
            return (
                Outcome::Failed(format!("Chain verification failed: {e}. Nothing was sent.")),
                None,
            );
        }
        if let Err(e) = session.wallet.sync(source) {
            return (
                Outcome::Failed(format!(
                    "Wallet sync failed: {} Nothing was sent.",
                    wallet_error(&e)
                )),
                None,
            );
        }
        if native && let Err(e) = crate::plans::check_at_sign(app, session, source, &pending) {
            return (Outcome::Failed(format!("{e} Nothing was sent.")), None);
        }
        match session
            .wallet
            .finalize_psqt(&mut pending.plan.psqt, source, Some(ceiling))
        {
            Ok(tx) => break tx,
            // A block arrived between the scan and the dry run.
            Err(WalletError::Refused(m)) if m.contains("not synchronised") && tries < 5 => {
                tries += 1;
            }
            Err(e) => {
                return (
                    Outcome::Failed(format!(
                        "The signed transaction did not pass the wallet's own check of the consensus rules: {} Nothing was sent.",
                        wallet_error(&e)
                    )),
                    None,
                );
            }
        }
    };
    if tx.fee() != pending.plan.fee || tx.size() != pending.plan.size {
        return (
            Outcome::Failed(
                "The signed transaction differs from what was reviewed. Nothing was sent.".into(),
            ),
            None,
        );
    }
    if let Some(name) = &pending.paid_name {
        let live = session
            .wallet
            .check_payment(&format!("{name}.q"), 0, 0, source);
        if !live.is_ok_and(|r| pending.summary["detail"]["address"] == r.address) {
            return (
                Outcome::Failed(
                    "The Q-ID changed or could not be verified. Nothing was sent.".into(),
                ),
                None,
            );
        }
    }
    if let Some(recipients) = pending.summary["detail"]["split"].as_array() {
        for entry in recipients {
            if let Some(name) = entry["name"].as_str() {
                let live = session
                    .wallet
                    .check_payment(&format!("{name}.q"), 0, 0, source);
                if !live.is_ok_and(|r| entry["address"] == r.address) {
                    return (
                        Outcome::Failed(
                            "A Q-ID changed or could not be verified. Nothing was sent.".into(),
                        ),
                        None,
                    );
                }
            }
        }
    }
    if let Err(e) = recheck_payment(session, source, &pending) {
        return (e, None);
    }
    if pending.summary["invoice_expires"]
        .as_u64()
        .is_some_and(|end| end <= qubiqoin_core::now())
    {
        return (
            Outcome::Failed("The invoice expired during signing. Nothing was sent.".into()),
            None,
        );
    }
    signing.set_phase("broadcasting");
    let (fee, size) = (tx.fee(), tx.size());
    match session.wallet.broadcast(tx, source) {
        Ok(txid) => {
            refresh_change(session, source);
            if let Some(rows) = pending.summary["detail"]["split"].as_array() {
                for name in rows.iter().filter_map(|r| r["name"].as_str()) {
                    session.wallet.note_paid_name(name);
                }
            }
            if let Some(name) = &pending.paid_name {
                session.wallet.note_paid_name(name);
            }
            if let Some(name) = &pending.job {
                crate::qidjobs::commit_sent(app, &session.id, name, &txid);
            }
            let _ = session.wallet.save();
            (Outcome::Sent { txid, fee, size }, None)
        }
        Err(WalletError::Source(text)) if text.starts_with("rejected") => (
            Outcome::Failed(format!(
                "The network refused the transaction ({}). Nothing was sent.",
                clean_text(&text, 300)
            )),
            None,
        ),
        Err(e) => (
            Outcome::Unknown(format!(
                "The node did not confirm that it took the transaction ({}). It may or may not have been sent: look at History before you send again.",
                clean_text(&e.to_string(), 300)
            )),
            None,
        ),
    }
}

/// Starts signing the pending plan on its own thread. Returns at once.
pub fn start(app: &Arc<App>, plan_id: &str, acknowledged: bool) -> Result<(), String> {
    let pending = {
        let mut slot = app.plan.lock();
        match slot.as_ref() {
            None => return Err("There is nothing to sign. Review the payment again.".into()),
            Some(p) if p.id != plan_id => {
                return Err("This review is out of date. Review the payment again.".into());
            }
            Some(p)
                if p.summary["review_expires"]
                    .as_u64()
                    .is_some_and(|v| v <= qubiqoin_core::now()) =>
            {
                return Err(
                    "This Q-Split review expired. Discard it and review the list again.".into(),
                );
            }
            Some(p)
                if p.summary["invoice_expires"]
                    .as_u64()
                    .is_some_and(|v| v <= qubiqoin_core::now()) =>
            {
                return Err(
                    "This invoice has expired. Discard this review and request a new invoice."
                        .into(),
                );
            }
            Some(p) if p.danger && !acknowledged => {
                return Err("Confirm that you have checked the warning before signing.".into());
            }
            Some(_) => {}
        }
        slot.take()
    };
    let Some(pending) = pending else {
        return Err("There is nothing to sign.".into());
    };
    if !app.signing.begin(pending.plan.own_signatures) {
        *app.plan.lock() = Some(pending);
        return Err("The wallet is signing already.".into());
    }
    *app.signing.summary.lock() = Some(pending.summary.clone());
    let app = app.clone();
    std::thread::spawn(move || {
        let run = || -> (Outcome, Option<PendingPlan>) {
            let source = match app.source() {
                Ok(s) => s,
                Err(e) => {
                    return (
                        Outcome::Failed(format!("{e} Nothing was sent.")),
                        Some(pending),
                    );
                }
            };
            let mut guard = app.session.lock();
            let Some(session) = guard.as_mut() else {
                return (
                    Outcome::Failed("The wallet is locked. Nothing was sent.".into()),
                    None,
                );
            };
            let result = sign_and_send(&app, session, &source, pending);
            *app.snapshot.lock() = Some(app.snapshot_of(session));
            result
        };
        let (outcome, back) = run();
        if let Some(p) = back {
            *app.plan.lock() = Some(p);
        }
        let (phase, value) = match &outcome {
            Outcome::Sent { txid, fee, size } => {
                app.log.line(
                    "transaction_sent",
                    &[("txid", &hex::encode(txid)), ("fee", fee), ("size", size)],
                );
                (
                    "done",
                    json!({"result": "sent", "txid": hex::encode(txid), "fee": fee, "size": size}),
                )
            }
            Outcome::Interrupted { done, total } => (
                "interrupted",
                json!({"result": "interrupted", "done": done, "total": total,
                "message": if done >= total {
                    format!("Signing was stopped when all {total} signatures had been made. Nothing was sent. Continue to have the payment checked and sent, or discard it.")
                } else {
                    format!("Signing was stopped after {done} of {total} signatures. Nothing was sent. You can continue or discard the payment.")
                }}),
            ),
            Outcome::Failed(m) => {
                app.log.line("transaction_failed", &[("why", m)]);
                ("failed", json!({"result": "failed", "message": m}))
            }
            Outcome::Unknown(m) => {
                app.log.line("transaction_unknown", &[("why", m)]);
                ("unknown", json!({"result": "unknown", "message": m}))
            }
        };
        app.signing.end(phase, value);
        app.touch();
    });
    Ok(())
}

// The standard queue policy of qubiqoind. In particular, the default
// absolute fee ceiling of 1 QBQ is never a suggested transaction fee.
pub(crate) const RELAY_RATE: u64 = 1_000;
const ECONOMY_RATE: u64 = 1;
const STANDARD_RATE: u64 = 10;
const MAX_POOL_BYTES: u64 = 16_384 * 1024 * 1024;
const TYPICAL_SIZE: usize = 6 + SINGLE_OWNER_INPUT_BYTES + 2 * PAY_OUTPUT_BYTES;
const REFERENCE_SIZE: usize = TYPICAL_SIZE - PAY_OUTPUT_BYTES;
const MAX_LISTED: usize = 500;

fn validate_payment_rate(rate: u64) -> Result<(), String> {
    if !(ECONOMY_RATE..=2 * STANDARD_RATE).contains(&rate)
        && !(RELAY_RATE..=2 * RELAY_RATE).contains(&rate)
    {
        return Err("Use a quoted payment rate for this transaction size.".into());
    }
    Ok(())
}

// Mirror Node::template_tx_room, which reserves the header and every share
// slot. Each transaction then occupies its serialized length plus a u32.
fn template_room() -> usize {
    MAX_BLOCK_BYTES - qubiqoin_core::types::block_len(MAX_SHARES_PER_BLOCK, std::iter::empty())
}

// The opt-in extension only changes ordinary payment quotes. Old clients,
// name operations and contracts continue using the legacy top-level rates.
#[derive(Clone, Copy, Debug)]
struct RelayPolicy {
    adaptive: Option<AdaptiveRelay>,
    dust: u64,
}

fn tier(rate: u64) -> &'static str {
    match rate {
        ECONOMY_RATE => "economy",
        STANDARD_RATE => "standard",
        RELAY_RATE => "legacy",
        _ => "priority",
    }
}

impl RelayPolicy {
    fn parse(raw: &Value) -> Option<Self> {
        let adaptive = AdaptiveRelay::from_response(raw).ok()?;
        if raw["min_relay"] != RELAY_RATE {
            return None;
        }
        let dust = match raw.get("dust_threshold") {
            Some(v) => v.as_u64()?,
            None => RELAY_DUST_THRESHOLD,
        };
        matches!(dust, RELAY_DUST_THRESHOLD | 111_468).then_some(Self { adaptive, dust })
    }

    // The two GETs can straddle a queue change. Do not price from
    // conflicting pressure tiers or infer an earlier block from stale rows.
    fn check_queue(self, queue: &Queue, size: usize) -> Result<(u64, bool), String> {
        let Some(policy) = self.adaptive else {
            return Ok((RELAY_RATE, true));
        };
        let floor = policy.floor(size)?;
        let observed = match queue {
            Queue::Complete { rows, bytes } => *bytes + rows.len() as u64 * 4,
            Queue::Partial { count, bytes } => *bytes + *count * 4,
            Queue::Unavailable | Queue::Unreliable => {
                if floor > ECONOMY_RATE {
                    return Err("Cannot verify the higher relay minimum. Refresh the queue.".into());
                }
                return Ok((floor, false));
            }
        };
        let from_queue = AdaptiveRelay {
            used_bytes: observed,
            ..policy
        };
        if from_queue.floor(size)? != floor {
            return Err("The relay minimum changed. Refresh the fee and review again.".into());
        }
        Ok((floor, policy.used_bytes == observed))
    }
}

#[derive(Clone, Debug)]
struct Queued {
    id: Hash32,
    size: usize,
    fee: u64,
    dependent: bool,
}

impl Queued {
    // qubiqoind orders by exact fee/size, then arrival. Every existing
    // transaction wins a tie with a new payment.
    fn precedes(&self, size: usize, fee: u64) -> bool {
        u128::from(self.fee) * size as u128 >= u128::from(fee) * self.size as u128
    }

    // Smallest integer r for which ceil(r * size / 1000) beats this
    // transaction. The displayed, truncated fee_per_kb loses precision.
    fn overtake_rate(&self, size: usize) -> u64 {
        let tied_fee = u128::from(self.fee) * size as u128 / self.size as u128;
        u64::try_from(tied_fee * 1000 / size as u128 + 1).unwrap_or(u64::MAX)
    }
}

#[derive(Debug)]
enum Queue {
    Unavailable,
    Unreliable,
    Partial { count: u64, bytes: u64 },
    Complete { rows: Vec<Queued>, bytes: u64 },
}

impl Queue {
    fn from_node(source: &NodeSource, minimum: u64) -> Self {
        match source.get_json("/v1/mempool") {
            Ok(v) => Self::parse(&v, minimum, qubiqoin_core::now()).unwrap_or(Self::Unreliable),
            Err(_) => Self::Unavailable,
        }
    }

    // Treat this as a claim even on Light DNA. A malformed entry invalidates
    // the snapshot. Silently dropping it would make paid priority look useful.
    fn parse(v: &Value, minimum: u64, now: u64) -> Option<Self> {
        let count = v["count"].as_u64()?;
        let bytes = v["bytes"].as_u64()?;
        let txs = v["txs"].as_array()?;
        if txs.len() > MAX_LISTED || count < txs.len() as u64 || bytes > MAX_POOL_BYTES {
            return None;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut rows: Vec<Queued> = Vec::with_capacity(txs.len());
        let mut listed = 0u64;
        for t in txs {
            let id = crate::chain::parse_hash(t["txid"].as_str()?)?;
            let size = usize::try_from(t["size"].as_u64()?).ok()?;
            let fee = t["fee"].as_u64()?;
            let depth = t["depth"].as_u64()?;
            let added = t["added"].as_u64()?;
            if !ids.insert(id)
                || !(SINGLE_OWNER_INPUT_BYTES..=MAX_TX_BYTES).contains(&size)
                || fee < fee_for(size, minimum)
                || fee > qubiqoin_core::emission::MAX_SUPPLY
                || u128::from(t["fee_per_kb"].as_u64()?) != u128::from(fee) * 1000 / size as u128
                || !(1..=8).contains(&depth)
                || added > now.saturating_add(qubiqoin_core::params::MAX_FUTURE_DRIFT)
                || now.saturating_sub(added) > 72 * 3600
                || rows.last().is_some_and(|p| !p.precedes(size, fee))
            {
                return None;
            }
            listed += size as u64;
            rows.push(Queued {
                id,
                size,
                fee,
                dependent: depth > 1,
            });
        }
        let missing = count - rows.len() as u64;
        let rest = bytes.checked_sub(listed)?;
        if rest < missing.checked_mul(SINGLE_OWNER_INPUT_BYTES as u64)?
            || rest > missing.checked_mul(MAX_TX_BYTES as u64)?
        {
            return None;
        }
        Some(if missing == 0 {
            Self::Complete { rows, bytes }
        } else {
            Self::Partial { count, bytes }
        })
    }

    fn summary(&self) -> Value {
        match self {
            Self::Complete { rows, bytes } => json!({"count":rows.len(),"bytes":bytes}),
            Self::Partial { count, bytes } => json!({"count":count,"bytes":bytes}),
            _ => Value::Null,
        }
    }

    // The wallet already verifies each ancestor individually via /v1/tx.
    // A complete listing must not contradict that fresh per-outpoint check.
    fn check_parents(&self, parents: &[OutPoint]) -> Result<(), String> {
        if let Self::Complete { rows, .. } = self
            && parents
                .iter()
                .any(|parent| !rows.iter().any(|r| r.id == parent.txid))
        {
            return Err("A parent payment left the queue. Refresh and review again.".into());
        }
        Ok(())
    }

    fn evidence(&self, size: usize, inputs: &[OutPoint]) -> (&'static str, Option<&[Queued]>) {
        match self {
            Self::Unavailable => ("unavailable", None),
            Self::Unreliable => ("unreliable", None),
            Self::Partial { .. } => ("partial", None),
            Self::Complete { rows, bytes } => {
                // A pool row has a depth, but no parent list. When the
                // entire set fits, dependencies cannot improve its position.
                // Otherwise don't sell a fee increase on a guessed package.
                let fits =
                    *bytes + 4 * rows.len() as u64 + size as u64 + 4 <= template_room() as u64;
                if !fits
                    && rows
                        .iter()
                        .any(|r| r.dependent || inputs.iter().any(|i| i.txid == r.id))
                {
                    ("unreliable", None)
                } else {
                    ("complete", Some(rows))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position {
    blocks: u64,
    bytes_ahead: u64,
}

// For independent transactions Mempool::select skips a row if it won't
// fit, trying smaller rows below it. Placing each row in the earliest block
// it fits gives the same result as repeatedly mining the remaining queue.
#[derive(Default)]
struct TemplateQueue {
    rooms: Vec<usize>,
    bytes: u64,
    next: usize,
}

impl TemplateQueue {
    // Call with successively cheaper rates to reuse the already packed prefix.
    fn position(&mut self, rows: &[Queued], size: usize, fee: u64) -> Position {
        for tx in &rows[self.next..] {
            if !tx.precedes(size, fee) {
                break;
            }
            let need = tx.size + 4;
            if let Some(room) = self.rooms.iter_mut().find(|r| **r >= need) {
                *room -= need;
            } else {
                self.rooms.push(template_room() - need);
            }
            self.bytes += need as u64;
            self.next += 1;
        }
        let ahead = self
            .rooms
            .iter()
            .position(|room| *room >= size + 4)
            .unwrap_or(self.rooms.len());
        Position {
            blocks: ahead as u64 + 1,
            bytes_ahead: self.bytes,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct FeeStep {
    rate: u64,
    fee: u64,
    position: Option<Position>,
}

impl FeeStep {
    fn json(self, mark: Option<&str>) -> Value {
        let blocks = self.position.map(|p| p.blocks);
        json!({
            "rate":self.rate, "fee":self.fee, "blocks":blocks,
            "tier":tier(self.rate),
            "secs":null,
            "bytes_ahead":self.position.map(|p|p.bytes_ahead),
            "upper_bound":false, "mark":mark,
        })
    }
}

// Always retain the named relay choices. Additional priority steps must
// be the cheapest rate for an earlier block and at most twice their base.
fn fee_steps(rows: Option<&[Queued]>, size: usize, minimum: u64, ceiling: u64) -> Vec<FeeStep> {
    let mut rates = vec![minimum];
    if minimum < RELAY_RATE {
        rates.extend([STANDARD_RATE, RELAY_RATE]);
    }
    let base = minimum.max(STANDARD_RATE);
    if let Some(queue) = rows {
        rates.extend(
            queue
                .iter()
                .map(|r| r.overtake_rate(size))
                .filter(|r| *r > base && *r <= 2 * base),
        );
    }
    rates.sort_unstable();
    rates.dedup();
    let mut packed = TemplateQueue::default();
    let mut steps: Vec<FeeStep> = vec![];
    for rate in rates.into_iter().rev() {
        let fee = fee_for(size, rate);
        if fee > ceiling {
            continue;
        }
        let position = rows.map(|queue| packed.position(queue, size, fee));
        if steps.last().is_some_and(|s| {
            tier(s.rate) == "priority" && s.position.map(|p| p.blocks) == position.map(|p| p.blocks)
        }) {
            steps.pop();
        }
        steps.push(FeeStep {
            rate,
            fee,
            position,
        });
    }
    steps.reverse();
    steps
}

struct FeeMenu {
    size: usize,
    minimum: u64,
    policy: RelayPolicy,
    pool_state: &'static str,
    pool: Value,
    steps: Vec<FeeStep>,
    express: Option<u64>,
}

impl FeeMenu {
    fn load(
        source: &NodeSource,
        size: usize,
        ceiling: u64,
        inputs: &[OutPoint],
        parents: &[OutPoint],
    ) -> Result<Self, String> {
        let raw = source.get_json("/v1/fee").map_err(|e| e.to_string())?;
        let policy = RelayPolicy::parse(&raw)
            .ok_or("Invalid relay policy. Refresh the node and review the payment again.")?;
        // Earlier admissions can remain in the pool after the floor rises.
        let queue = Queue::from_node(
            source,
            if policy.adaptive.is_some() {
                ECONOMY_RATE
            } else {
                RELAY_RATE
            },
        );
        queue.check_parents(parents)?;
        Self::new(&queue, policy, size, ceiling, inputs)
    }

    fn new(
        queue: &Queue,
        policy: RelayPolicy,
        size: usize,
        ceiling: u64,
        inputs: &[OutPoint],
    ) -> Result<Self, String> {
        if !(REFERENCE_SIZE..=MAX_TX_BYTES).contains(&size) {
            return Err("Check the payment size and number of inputs.".into());
        }
        let (minimum, consistent) = policy.check_queue(queue, size)?;
        let (pool_state, rows) = if consistent {
            queue.evidence(size, inputs)
        } else {
            ("unreliable", None)
        };
        let steps = fee_steps(rows, size, minimum, ceiling);
        let express = steps
            .iter()
            .rev()
            .find(|s| tier(s.rate) == "priority")
            .map(|s| s.rate);
        Ok(Self {
            size,
            minimum,
            policy,
            pool_state,
            pool: queue.summary(),
            steps,
            express,
        })
    }

    fn mark(&self, rate: u64) -> Option<&'static str> {
        if rate == self.minimum {
            Some("normal")
        } else if self.express == Some(rate) {
            Some("high")
        } else {
            None
        }
    }

    fn review(&self, rate: u64, express: bool, fee: u64, change: bool) -> Result<Value, String> {
        let step = self.steps.iter().find(|s| s.rate == rate);
        if express && self.express != Some(rate) {
            return Err("Priority no longer improves the estimated wait at the chosen rate. Refresh and review the fee again.".into());
        }
        let Some(step) = step else {
            return Err("This fee rate is unavailable or no longer improves the estimated wait. Refresh and review the fee again.".into());
        };
        // Core adds a remainder to the fee when it cannot form a non-dust
        // change output. Never let an arbitrary node dust claim turn a large
        // part of the input into a fee, or quote a premium on that surplus.
        let extra = fee
            .checked_sub(step.fee)
            .ok_or("The fee is below the quoted rate.")?;
        let dust = qubiqoin_wallet_core::send::dust_threshold(rate).max(self.policy.dust);
        let threshold = fee_for(self.size + PAY_OUTPUT_BYTES, rate) - step.fee + dust;
        if extra > 0 && (change || rate > self.minimum || extra >= threshold) {
            return Err(
                "The fee includes unexpected excess change. Use the minimum or choose different coins."
                    .into(),
            );
        }
        let mut estimate = step.json(self.mark(rate));
        estimate["size"] = json!(self.size);
        estimate["min_relay"] = json!(self.minimum);
        estimate["adaptive"] = json!(self.policy.adaptive.is_some());
        estimate["dust_floor"] = json!(self.policy.dust);
        estimate["pool_state"] = json!(self.pool_state);
        estimate["fee"] = json!(fee);
        estimate["extra_fee"] = json!(extra);
        if extra > 0 {
            // The effective rate differs from the requested rate.
            estimate["blocks"] = Value::Null;
            estimate["secs"] = Value::Null;
            estimate["bytes_ahead"] = Value::Null;
        }
        Ok(estimate)
    }
}

// The opt-in policy applies only to the exact ordinary single-owner PAY
// template. In particular, a released NAME output can be spendable but
// still require the legacy fee. Never reprice such a plan automatically.
fn ordinary_payment(plan: &Plan) -> bool {
    use qubiqoin_core::{policy::Policy, sighash::SighashFlag};
    let tx = &plan.psqt.tx;
    !tx.inputs.is_empty()
        && plan.psqt.inputs.len() == tx.inputs.len()
        && (1..=qubiqoin_client::express::MAX_RECIPIENTS + 1).contains(&tx.outputs.len())
        && tx.outputs.iter().all(|o| matches!(o, TxOut::Pay { .. }))
        && plan.psqt.inputs.iter().all(|i| {
            let TxOut::Pay { commitment, .. } = &i.spent else {
                return false;
            };
            let Ok(policy) = Policy::decode(&i.policy) else {
                return false;
            };
            let Some(owner) = policy.branch(0).and_then(|b| b.keys.first()) else {
                return false;
            };
            i.branch == 0
                && i.preimage.is_none()
                && i.sighash == SighashFlag::All.to_u8()
                && Policy::single(*owner)
                    .is_ok_and(|p| p == policy && p.commitment() == *commitment)
        })
}

fn payment_quote(
    plan: &Plan,
    session: &Session,
    source: &NodeSource,
    rate: u64,
    express: bool,
) -> Result<Value, String> {
    if plan.fee > plan.fee_ceiling {
        return Err("The payment fee exceeds your fee ceiling.".into());
    }
    if rate < RELAY_RATE && !ordinary_payment(plan) {
        return Err(
            "This input or output requires the compatible fee. Choose it and review again.".into(),
        );
    }
    let inputs = &plan.psqt.tx.inputs;
    session
        .wallet
        .check_change_inputs(inputs)
        .map_err(|e| wallet_error(&e))?;
    let parents: Vec<_> = inputs
        .iter()
        .copied()
        .filter(|p| {
            session
                .wallet
                .unconfirmed_change_allowlist()
                .is_some_and(|set| set.contains(p))
        })
        .collect();
    FeeMenu::load(source, plan.size, plan.fee_ceiling, inputs, &parents)?.review(
        rate,
        express,
        plan.fee,
        plan.change.is_some(),
    )
}

fn same_priority(reviewed: &Value, current: &Value) -> bool {
    [
        "rate",
        "fee",
        "size",
        "min_relay",
        "blocks",
        "adaptive",
        "tier",
        "dust_floor",
    ]
    .iter()
    .all(|key| reviewed[*key] == current[*key])
}

/// Check the exact plan before showing it. Neither review nor signing may
/// silently substitute the current suggested rate for an earlier selection.
pub fn review_fee(
    pending: &mut PendingPlan,
    session: &Session,
    source: &NodeSource,
    rate: u64,
    express: bool,
) -> Result<(), String> {
    let estimate = payment_quote(&pending.plan, session, source, rate, express)?;
    pending.summary["fee_estimate"] = estimate;
    pending.summary["express"] = json!(express);
    pending.summary["fee_rate"] = json!(rate);
    Ok(())
}

/// The fee rates supported by this payment size and the wallet's own limits.
pub fn options(session: &mut Session, source: &NodeSource, size: usize) -> Result<Value, String> {
    prepare(session, source);
    let ceiling = session.wallet.settings().fee_ceiling;
    let size = if size == 0 { TYPICAL_SIZE } else { size };
    let menu = FeeMenu::load(source, size, ceiling, &[], &[])?;
    let normal = menu.steps.first().map(|s| s.rate);
    let high = menu.express.or(normal);
    let supported = |rate| menu.steps.iter().find(|s| s.rate == rate).map(|s| s.rate);
    let typical = |rate| fee_for(TYPICAL_SIZE, rate);
    let balance = session.wallet.balance();
    Ok(json!({
        "min_relay": menu.minimum,
        "adaptive": menu.policy.adaptive.is_some(),
        "rates": {
            "low":normal, "normal":normal, "high":high, "express":menu.express,
            "economy":supported(ECONOMY_RATE), "standard":supported(STANDARD_RATE),
            "compatible":supported(RELAY_RATE), "priority":menu.express,
        },
        "estimate_size":size,
        "typical_size":TYPICAL_SIZE,
        "typical_fee": {"low":normal.map(typical),"normal":normal.map(typical),"high":high.map(typical)},
        "steps":menu.steps.iter().map(|s| s.json(menu.mark(s.rate))).collect::<Vec<_>>(),
        "ceiling_limited":menu.steps.is_empty(),
        "pool_state":menu.pool_state, "pool":menu.pool,
        "block_bytes": template_room(),
        "block_secs": null,
        "fee_ceiling": ceiling,
        "input_bytes": SINGLE_OWNER_INPUT_BYTES,
        "output_bytes": PAY_OUTPUT_BYTES,
        "max_bytes": MAX_TX_BYTES,
        "max_inputs": qubiqoin_wallet_core::send::max_sweep_inputs(),
        "dust_floor": menu.policy.dust,
        "available": balance.available,
        "unconfirmed": balance.unconfirmed,
        "spendable": session.wallet.spendable_balance(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_expected_signing_time_counts_batches() {
        // One signature at a time: two seconds each.
        assert_eq!(expected_secs(5, 2.0, 1), 10.0);
        // Eight at once: five inputs are one batch, nine are two.
        assert_eq!(expected_secs(5, 2.0, 8), 2.0);
        assert_eq!(expected_secs(9, 2.0, 8), 4.0);
        assert_eq!(expected_secs(0, 2.0, 8), 0.0);
        assert_eq!(expected_secs(3, 1.5, 0), 4.5, "never divides by zero");
        assert!((1..=4).contains(&parallelism()));
    }

    #[test]
    fn a_stop_during_the_last_signatures_still_means_nothing_is_sent() {
        let s = Signing::default();
        // Nothing runs: there is nothing to stop.
        assert!(!s.request_stop());
        assert!(s.begin(6));
        // Asked while signatures are being made: the run may not go on to
        // the check and the broadcast, whatever was signed meanwhile.
        assert!(s.request_stop());
        assert!(!s.leave_signing());
        assert_eq!(s.view()["phase"], "signing");
        s.end("idle", json!({"result": "interrupted"}));

        // Not asked: the run goes on, and from then on it is too late to
        // stop it, which the answer says instead of pretending.
        assert!(s.begin(6));
        assert!(s.leave_signing());
        assert_eq!(s.view()["phase"], "verifying");
        assert!(!s.request_stop());
        assert_eq!(s.view()["cancel_requested"], false);
    }

    #[test]
    fn signing_progress_names_the_input_being_worked_on() {
        let s = Signing::default();
        assert_eq!(s.view()["phase"], "idle");
        assert_eq!(s.view()["active"], false);
        assert!(s.begin(5));
        assert!(!s.begin(5), "one signing run at a time");
        let v = s.view();
        assert_eq!(v["active"], true);
        assert_eq!(v["phase"], "signing");
        assert_eq!(
            (v["current"].as_u64(), v["total"].as_u64()),
            (Some(1), Some(5))
        );
        s.done.store(1, Ordering::SeqCst);
        assert_eq!(s.view()["current"], 2, "Signing input 2 of 5");
        s.done.store(5, Ordering::SeqCst);
        assert_eq!(s.view()["current"], 5);
        s.set_phase("broadcasting");
        assert_eq!(s.view()["phase"], "broadcasting");
        s.end(
            "interrupted",
            json!({"result": "interrupted", "done": 2, "total": 5}),
        );
        let v = s.view();
        assert_eq!(v["active"], false);
        assert_eq!(v["phase"], "interrupted");
        assert_eq!(v["outcome"]["done"], 2);
        // The page returns to a state it can go on from.
        s.reset();
        assert_eq!(s.view()["phase"], "idle");
        assert!(s.view()["outcome"].is_null());
        assert!(s.begin(1));
        s.reset();
        assert!(s.is_active(), "a run in progress is not reset from outside");
    }

    #[test]
    fn names_are_normalised_or_refused() {
        assert_eq!(clean_name(" Alice.q ").unwrap(), "alice");
        assert_eq!(clean_name("bob-2").unwrap(), "bob-2");
        for bad in [
            "",
            "ab",
            "-abc",
            "abc-",
            "a--b",
            "has space",
            "Ã¼nÃ¯",
            &"x".repeat(33),
        ] {
            assert!(clean_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn errors_about_money_are_in_qbq() {
        let e = wallet_error(&WalletError::InsufficientFunds {
            needed: 150_000_000,
            available: 50_000_000,
        });
        assert!(e.contains("1.50 QBQ") && e.contains("0.50 QBQ"), "{e}");
        let e = wallet_error(&WalletError::FeeAboveCeiling {
            fee: 200_000_000,
            ceiling: 100_000_000,
        });
        assert!(e.contains("2.00 QBQ") && e.contains("fee ceiling"), "{e}");
        assert!(e.contains("Nothing was built"));
        let e = wallet_error(&WalletError::Locked);
        assert_eq!(e, "The wallet is locked.");
    }

    #[test]
    fn a_payment_below_the_relay_minimum_is_explained_in_qbq() {
        // wallet-core's refusal, as a person reads it.
        let core = WalletError::Invalid(
            "output 0 is dust: 20000 qubit is less than 111468 qubit, the smallest payment the nodes relay at this fee rate".into(),
        );
        let e = wallet_error(&core);
        assert!(e.contains("0.00111468 QBQ"), "{e}");
        assert!(!e.contains("qubit") && !e.contains("output 0"), "{e}");
        let e = dust_message(Some(20_000), 37_156);
        assert!(e.starts_with("0.0002 QBQ is too small to send."), "{e}");
        assert!(e.contains("Send at least 0.00037156 QBQ."), "{e}");
        assert_eq!(
            dust_minimum("output 1 is dust: 5 qubit is less than 37156 qubit"),
            Some(37_156)
        );
        assert_eq!(dust_minimum("something else"), None);
    }

    const NOW: u64 = 1_800_000_000;
    const CEILING: u64 = qubiqoin_core::emission::COIN;
    const LEGACY: RelayPolicy = RelayPolicy {
        adaptive: None,
        dust: RELAY_DUST_THRESHOLD,
    };

    fn row(i: usize, size: usize, rate: u64) -> Value {
        let fee = fee_for(size, rate);
        json!({"txid":format!("{i:064x}"),"size":size,"fee":fee,
            "fee_per_kb":fee*1000/size as u64,"depth":1,"added":NOW})
    }

    fn pool(rows: &[Value]) -> Value {
        let bytes: u64 = rows.iter().map(|r| r["size"].as_u64().unwrap()).sum();
        json!({"count":rows.len(),"bytes":bytes,"txs":rows})
    }

    fn parsed(rows: &[Value]) -> Queue {
        Queue::parse(&pool(rows), RELAY_RATE, NOW).unwrap()
    }

    // Four such transactions fit in a template but leave too little space
    // for a typical payment. Put the highest fee rate first.
    fn congested(rates: &[u64]) -> Queue {
        let rows: Vec<_> = rates
            .iter()
            .enumerate()
            .flat_map(|(n, &rate)| (0..4).map(move |i| row(4 * n + i, 1_028_000, rate)))
            .collect();
        parsed(&rows)
    }

    fn menu(q: &Queue) -> FeeMenu {
        FeeMenu::new(q, LEGACY, TYPICAL_SIZE, CEILING, &[]).unwrap()
    }

    fn adaptive_reply(used: u64) -> Value {
        let limit = template_room() as u64;
        let relay = AdaptiveRelay {
            used_bytes: used,
            standard_limit_bytes: limit,
        };
        let rate = relay.floor(REFERENCE_SIZE).unwrap();
        json!({
            "min_relay": 1000, "dust_threshold": 37156,
            "estimates":{"next":999999,"six":999999,"day":999999},
            "adaptive":{
                "version":1, "tier":tier(rate),"min_relay":rate,
                "economy":1,"standard":10,"legacy":1000,"incremental":1000,
                "frame_bytes":4,"used_bytes":used,
                "economy_limit_bytes":limit/2,"standard_limit_bytes":limit
            }
        })
    }

    fn adaptive_menu(q: &Queue, used: u64, size: usize) -> Result<FeeMenu, String> {
        let relay = RelayPolicy::parse(&adaptive_reply(used)).unwrap();
        FeeMenu::new(q, relay, size, CEILING, &[])
    }

    #[test]
    fn capabilities_never_invent_an_upgrade_or_a_paid_priority() {
        let empty = parsed(&[]);
        let menu = adaptive_menu(&empty, 0, TYPICAL_SIZE).unwrap();
        let prices = menu
            .steps
            .iter()
            .map(|s| (s.rate, s.fee))
            .collect::<Vec<_>>();
        assert_eq!(prices, [(1, 38), (10, 373), (1000, 37244)]);
        assert_eq!(menu.express, None);
        for (rate, fee, label) in [
            (1, 38, "economy"),
            (10, 373, "standard"),
            (1000, 37244, "legacy"),
        ] {
            let quote = menu.review(rate, false, fee, true).unwrap();
            assert_eq!(quote["tier"], label);
            assert_eq!(quote["adaptive"], true);
            assert_eq!(quote["dust_floor"], 37156);
            assert_eq!(quote["blocks"], 1);
            assert!(menu.review(rate, true, fee, true).is_err());
        }
        for unsupported in [0, 2, 9, 11, 20, 21, 999, 1001, u64::MAX] {
            assert!(
                menu.review(unsupported, false, fee_for(TYPICAL_SIZE, unsupported), true)
                    .is_err()
            );
        }
        assert!(menu.review(1, false, 37, true).is_err());
        assert!(menu.review(1, false, 39, true).is_err());
        assert!(menu.review(1, false, 38 + 37156, false).is_err());
        assert_eq!(menu.review(1, false, 39, false).unwrap()["extra_fee"], 1);
        let limited = FeeMenu::new(&empty, menu.policy, TYPICAL_SIZE, 38, &[]).unwrap();
        assert_eq!(limited.steps.len(), 1);
        assert!(limited.review(10, false, 373, true).is_err());
        let closed = FeeMenu::new(&empty, menu.policy, TYPICAL_SIZE, 37, &[]).unwrap();
        assert!(closed.steps.is_empty());
    }

    #[test]
    fn legacy_and_malformed_capabilities_cannot_promote_a_rate() {
        let mut raw = adaptive_reply(0);
        raw.as_object_mut().unwrap().remove("adaptive");
        let policy = RelayPolicy::parse(&raw).unwrap();
        assert!(policy.adaptive.is_none());
        let old = FeeMenu::new(&parsed(&[]), policy, TYPICAL_SIZE, CEILING, &[]).unwrap();
        assert_eq!(old.minimum, 1000);
        assert!(old.review(1, false, 38, true).is_err());
        assert!(old.review(10, false, 373, true).is_err());
        let old_quote = old.review(1000, false, 37244, true).unwrap();
        let new_quote = adaptive_menu(&parsed(&[]), 0, TYPICAL_SIZE)
            .unwrap()
            .review(1000, false, 37244, true)
            .unwrap();
        assert!(!same_priority(&old_quote, &new_quote));
        for key in ["min_relay", "dust_threshold"] {
            for n in [0, 1, 10, 1001, u64::MAX] {
                let mut bad = adaptive_reply(0);
                bad[key] = json!(n);
                assert!(RelayPolicy::parse(&bad).is_none());
                bad.as_object_mut().unwrap().remove("adaptive");
                assert!(RelayPolicy::parse(&bad).is_none());
            }
        }
        for key in [
            "economy",
            "standard",
            "version",
            "min_relay",
            "frame_bytes",
            "tier",
            "used_bytes",
            "incremental",
        ] {
            let mut bad = adaptive_reply(0);
            bad["adaptive"][key] = json!(u64::MAX);
            assert!(RelayPolicy::parse(&bad).is_none());
        }
    }

    #[test]
    fn adaptive_minimum_includes_actual_size_and_matches_queue_pressure() {
        for (limit, before, after) in [(template_room() / 2, 1, 10), (template_room(), 10, 1000)] {
            let used = limit - TYPICAL_SIZE - 4;
            let q = Queue::Partial {
                bytes: used as u64 - 4 * 40,
                count: 40,
            };
            let at = adaptive_menu(&q, used as u64, TYPICAL_SIZE).unwrap();
            assert_eq!(at.minimum, before);
            let over = adaptive_menu(&q, used as u64, TYPICAL_SIZE + 1).unwrap();
            assert_eq!(over.minimum, after);
            assert!(
                over.review(before, false, fee_for(TYPICAL_SIZE + 1, before), true)
                    .is_err()
            );
            assert!(over.express.is_none());
            assert!(adaptive_menu(&parsed(&[]), used as u64, TYPICAL_SIZE + 1).is_err());
            assert!(adaptive_menu(&Queue::Unavailable, used as u64, TYPICAL_SIZE + 1).is_err());
            assert!(adaptive_menu(&q, 0, TYPICAL_SIZE + 1).is_err());
        }
        let absent = adaptive_menu(&Queue::Unavailable, 0, TYPICAL_SIZE).unwrap();
        assert!(absent.express.is_none());
        assert!(absent.review(1, false, 38, true).unwrap()["blocks"].is_null());
    }

    #[test]
    fn pressure_does_not_reprice_existing_parents_or_create_a_fake_premium() {
        let rows = (0..4).map(|i| row(i, 1_028_000, 1)).collect::<Vec<_>>();
        let used = 4 * (1_028_000 + 4);
        let q = Queue::parse(&pool(&rows), 1, NOW).unwrap();
        let menu = adaptive_menu(&q, used, TYPICAL_SIZE).unwrap();
        assert_eq!(menu.minimum, 1000);
        assert!(menu.express.is_none());
        assert!(menu.review(1000, false, 37244, true).is_ok());
        let parent = OutPoint {
            txid: [0; 32],
            index: 1,
        };
        assert!(q.check_parents(&[parent]).is_ok());
        assert!(parsed(&[]).check_parents(&[parent]).is_err());
        let busy = adaptive_menu(&congested(&[1000]), used, TYPICAL_SIZE).unwrap();
        assert_eq!(busy.express, Some(1001));
        assert_eq!(busy.review(1001, true, 37282, true).unwrap()["blocks"], 1);
        let capped = adaptive_menu(&congested(&[2000]), used, TYPICAL_SIZE).unwrap();
        assert!(capped.express.is_none());
    }

    #[test]
    fn empty_and_small_queues_offer_exactly_one_standard_rate() {
        assert_eq!(TYPICAL_SIZE, 37_244);
        for q in [
            parsed(&[]),
            parsed(&[row(0, 40_000, 5000), row(1, 40_000, 1000)]),
        ] {
            let m = menu(&q);
            assert_eq!(m.pool_state, "complete");
            assert_eq!(m.steps.len(), 1);
            assert_eq!(m.express, None);
            let reviewed = m.review(1_000, false, 37_244, true).unwrap();
            assert_eq!(reviewed["fee"], 37_244);
            assert_eq!(reviewed["size"], 37_244);
            assert_eq!(reviewed["blocks"], 1);
            assert!(reviewed["secs"].is_null());
            for rate in [999, 1001, 1250, 10_000, 100_000, 1_000_000, u64::MAX] {
                assert!(
                    m.review(rate, false, fee_for(TYPICAL_SIZE, rate), false)
                        .is_err()
                );
                assert!(
                    m.review(rate, true, fee_for(TYPICAL_SIZE, rate), false)
                        .is_err()
                );
            }
        }
        assert!(validate_payment_rate(999).is_err());
        assert!(validate_payment_rate(1_000).is_ok());
        assert!(validate_payment_rate(10_001).is_err());
    }

    #[test]
    fn a_single_byte_and_the_four_byte_frames_can_change_the_next_block() {
        let room = template_room();
        assert!(room < MAX_BLOCK_BYTES);
        // Exactly fill the template, including the candidate's length field.
        let total = room - (TYPICAL_SIZE + 4) - 4 * 4;
        let mut rows: Vec<_> = (0..4).map(|i| row(i, total / 4, 1000)).collect();
        rows[3] = row(3, total / 4 + total % 4, 1000);
        let q = parsed(&rows);
        let fits = menu(&q);
        assert_eq!(fits.steps.len(), 1);
        assert_eq!(
            fits.steps[0].position.unwrap().bytes_ahead,
            (room - TYPICAL_SIZE - 4) as u64
        );
        let bigger = FeeMenu::new(&q, LEGACY, TYPICAL_SIZE + 1, CEILING, &[]).unwrap();
        assert_eq!(bigger.steps.len(), 2);
        assert_eq!(bigger.steps[0].position.unwrap().blocks, 2);
        assert_eq!(bigger.express, Some(1001));
        let priority = bigger
            .review(1001, true, fee_for(TYPICAL_SIZE + 1, 1001), true)
            .unwrap();
        assert_eq!(priority["blocks"], 1);
        assert!(priority["secs"].is_null());
        assert_eq!(priority["bytes_ahead"], 0);
    }

    #[test]
    fn exact_ratios_and_rounding_decide_the_cheapest_increment() {
        // Even though fee_per_kb equals 1,001, a 37,244 byte candidate
        // paying 1,001 rounds up to 37,282 and actually beats this row.
        let q = Queued {
            id: [0; 32],
            size: 1_000_000,
            fee: 1_001_001,
            dependent: false,
        };
        assert_eq!(q.overtake_rate(TYPICAL_SIZE), 1001);
        assert!(!q.precedes(TYPICAL_SIZE, fee_for(TYPICAL_SIZE, 1001)));
        let equal = Queued {
            size: TYPICAL_SIZE,
            fee: 37_282,
            ..q
        };
        assert!(equal.precedes(TYPICAL_SIZE, fee_for(TYPICAL_SIZE, 1001)));
        assert_eq!(equal.overtake_rate(TYPICAL_SIZE), 1002);
    }

    #[test]
    fn every_paid_step_is_cheapest_for_its_block_and_express_has_a_cap() {
        let q = congested(&[3000, 1500, 1000]);
        let m = menu(&q);
        let rates: Vec<_> = m
            .steps
            .iter()
            .map(|s| (s.rate, s.position.unwrap().blocks))
            .collect();
        assert_eq!(rates, vec![(1000, 4), (1001, 3), (1501, 2)]);
        assert_eq!(m.express, Some(1501));
        assert!(
            m.review(3001, true, fee_for(TYPICAL_SIZE, 3001), true)
                .is_err()
        );
        assert!(
            m.review(3001, false, fee_for(TYPICAL_SIZE, 3001), true)
                .is_err()
        );
        assert!(
            m.review(1250, false, fee_for(TYPICAL_SIZE, 1250), true)
                .is_err()
        );
        assert_eq!(menu(&congested(&[2000])).express, None);
        assert_eq!(menu(&congested(&[10_000])).steps.len(), 1);
        // The normal rate stays the relay floor even beyond six blocks.
        assert_eq!(menu(&congested(&[1000; 8])).steps[0].rate, 1000);
    }

    #[test]
    fn ceiling_is_checked_for_the_whole_estimated_payment() {
        let q = congested(&[3000, 1500, 1000]);
        let size = 2 * TYPICAL_SIZE;
        let m = FeeMenu::new(&q, LEGACY, size, fee_for(size, 1501) - 1, &[]).unwrap();
        assert_eq!(m.express, Some(1001));
        assert_eq!(m.steps.len(), 2);
        assert!(m.steps.iter().all(|s| s.fee < fee_for(size, 1501)));
        let low = FeeMenu::new(&q, LEGACY, size, size as u64 - 1, &[]).unwrap();
        assert!(low.steps.is_empty());
        assert!(low.express.is_none());
        for invalid in [1, MAX_TX_BYTES + 1, usize::MAX] {
            assert!(FeeMenu::new(&q, LEGACY, invalid, CEILING, &[]).is_err());
        }
    }

    #[test]
    fn missing_partial_and_dependent_queues_never_sell_priority() {
        let mut partial = pool(&(0..500).map(|i| row(i, 41000, 1000)).collect::<Vec<_>>());
        partial["count"] = json!(501);
        partial["bytes"] = json!(501 * 41000);
        let mut child = (0..4).map(|i| row(i, 1_028_000, 1000)).collect::<Vec<_>>();
        child[2]["depth"] = json!(2);
        for (q, status) in [
            (Queue::parse(&partial, 1000, NOW).unwrap(), "partial"),
            (Queue::Unavailable, "unavailable"),
            (Queue::Unreliable, "unreliable"),
            (parsed(&child), "unreliable"),
        ] {
            let m = menu(&q);
            assert_eq!(m.pool_state, status);
            assert_eq!(m.steps.len(), 1);
            assert_eq!(m.express, None);
            let reviewed = m.review(1000, false, 37_244, true).unwrap();
            for key in ["blocks", "secs", "bytes_ahead"] {
                assert!(reviewed.get(key).unwrap().is_null());
            }
            assert!(m.review(1001, true, 37_282, true).is_err());
        }
        // A payment spending an unconfirmed parent's change cannot
        // claim a better block just by overtaking its own parent.
        let parent = OutPoint {
            txid: [0; 32],
            index: 0,
        };
        let m = FeeMenu::new(
            &congested(&[1000]),
            LEGACY,
            TYPICAL_SIZE,
            CEILING,
            &[parent],
        )
        .unwrap();
        assert_eq!(m.pool_state, "unreliable");
        assert!(m.express.is_none());
    }

    #[test]
    fn bad_pool_data_cannot_create_a_fake_next_block_or_premium() {
        let valid = pool(&[row(1, 41_000, 1500), row(2, 41_000, 1000)]);
        assert!(Queue::parse(&valid, 1000, NOW).is_some());
        for (key, value) in [
            ("txid", json!("broken")),
            ("txid", json!(format!("{:064x}", 2))),
            ("size", json!(0)),
            ("size", json!(MAX_TX_BYTES + 1)),
            ("fee", json!(0)),
            ("fee", json!(u64::MAX)),
            ("fee_per_kb", json!(1499)),
            ("depth", json!(0)),
            ("depth", json!(9)),
            ("added", json!(0)),
            ("added", json!(u64::MAX)),
        ] {
            let mut bad = valid.clone();
            bad["txs"][0][key] = value;
            assert!(Queue::parse(&bad, 1000, NOW).is_none(), "{key}");
        }
        for (key, value) in [
            ("bytes", json!(82001)),
            ("bytes", json!(u64::MAX)),
            ("count", json!(1)),
            ("count", json!(u64::MAX)),
            ("bytes", Value::Null),
            ("txs", Value::Null),
        ] {
            let mut bad = valid.clone();
            bad[key] = value;
            assert!(Queue::parse(&bad, 1000, NOW).is_none(), "{key}");
        }
        let unsorted = pool(&[row(1, 41_000, 1000), row(2, 41_000, 1500)]);
        assert!(Queue::parse(&unsorted, 1000, NOW).is_none());
    }

    #[test]
    fn stale_or_inflated_priority_is_rejected_without_repricing() {
        let busy = menu(&congested(&[1000]));
        let current = busy.review(1001, true, 37_282, true).unwrap();
        let changed = menu(&congested(&[2000, 1000]))
            .review(1001, true, 37_282, true)
            .unwrap();
        assert!(!same_priority(&current, &changed));
        assert!(same_priority(&current, &current));
        assert!(menu(&parsed(&[])).review(1001, true, 37_282, true).is_err());
        assert!(busy.review(1001, true, 37_283, false).is_err());
        assert!(busy.review(1000, false, CEILING, false).is_err());
        assert!(busy.review(1000, false, 37_245, true).is_err());
        assert!(busy.review(1000, false, 37_243, false).is_err());
        let dust = busy.review(1000, false, 37_245, false).unwrap();
        assert_eq!(dust["extra_fee"], 1);
        assert_eq!(dust["fee"], 37_245);
        assert!(dust["blocks"].is_null());
    }
}
