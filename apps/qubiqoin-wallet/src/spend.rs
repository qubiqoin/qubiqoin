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
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_wallet_core::chain::SourceError;
use qubiqoin_wallet_core::guard::Severity;
use qubiqoin_wallet_core::send::CoinStrategy;
use qubiqoin_wallet_core::{ChainSource, FeeEstimate, Plan, PlanSpec, SignOptions, WalletError};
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
        if pending.summary["express"] == true {
            check_express(
                source,
                pending.summary["fee_rate"].as_u64().unwrap_or_default(),
            )
            .map_err(|e| Outcome::Failed(format!("{e} Nothing was sent.")))?;
        }
        refresh_change(session, source);
        session
            .wallet
            .check_change_inputs(&pending.plan.psqt.tx.inputs)
            .map_err(|e| Outcome::Failed(format!("{} Nothing was sent.", wallet_error(&e))))?;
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
    if req.fee_rate == 0 {
        return Err("The fee rate must be at least 1 qubit per 1000 bytes.".into());
    }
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
    if !(2..=qubiqoin_client::express::MAX_RECIPIENTS).contains(&rows.len())
        || !(1..=1_000_000).contains(&rate)
    {
        return Err("Use 2 to 1,000 recipients and a valid fee rate.".into());
    }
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

/// The node's pool as the fee estimate needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PoolView {
    /// `(qubit per 1000 bytes, bytes)` of the transactions the node listed
    /// (the highest rates first, at most 500).
    pub listed: Vec<(u64, u64)>,
    /// Transactions in the pool, listed or not.
    pub count: u64,
    /// Bytes of all of them.
    pub bytes: u64,
}

impl PoolView {
    /// `GET /v1/mempool` of the node; an empty pool when it cannot be read.
    fn from_node(source: &NodeSource) -> Option<Self> {
        let v = source.get_json("/v1/mempool").ok()?;
        let listed: Vec<(u64, u64)> = v["txs"]
            .as_array()?
            .iter()
            .take(1_000)
            .filter_map(|t| Some((t["fee_per_kb"].as_u64()?, t["size"].as_u64()?)))
            .collect();
        Some(Self {
            count: v["count"].as_u64().unwrap_or(listed.len() as u64),
            bytes: v["bytes"]
                .as_u64()
                .unwrap_or_else(|| listed.iter().map(|t| t.1).sum()),
            listed,
        })
    }

    /// Bytes that a transaction paying `rate` waits behind, and whether
    /// that is only an upper bound. A transaction paying the same rate came
    /// first and counts as ahead. Transactions the node did not list pay
    /// no more than the lowest listed rate: below that rate they count as
    /// ahead, and the number is an upper bound.
    pub fn bytes_ahead(&self, rate: u64) -> (u64, bool) {
        let ahead: u64 = self
            .listed
            .iter()
            .filter(|(r, _)| *r >= rate)
            .map(|(_, size)| *size)
            .sum();
        let listed_bytes: u64 = self.listed.iter().map(|t| t.1).sum();
        let unlisted = self.bytes.saturating_sub(listed_bytes);
        let lowest = self.listed.iter().map(|t| t.0).min().unwrap_or(0);
        if (self.count as usize) > self.listed.len() && unlisted > 0 && rate <= lowest {
            (ahead.saturating_add(unlisted), true)
        } else {
            (ahead, false)
        }
    }
}

/// The steps of the fee control: rates from the node's minimum upward, the
/// node's three estimates among them, each with how long a payment at that
/// rate is expected to wait. A block holds
/// [`qubiqoin_core::params::MAX_BLOCK_BYTES`]; whatever pays at least as
/// much fills blocks ahead of it, one every
/// [`qubiqoin_core::difficulty::TARGET_SPACING`] seconds.
pub fn fee_steps(f: &FeeEstimate, pool: &PoolView, max_rate: u64) -> Vec<Value> {
    let min = f.min_relay.max(1);
    let (low, normal, high) = (f.day.max(min), f.six.max(min), f.next.max(min));
    // From the minimum to a hundred times it, roughly evenly on a log scale.
    const STEPS_PERMILLE: [u64; 21] = [
        1000, 1250, 1500, 2000, 2500, 3000, 4000, 5000, 6000, 8000, 10_000, 12_000, 15_000, 20_000,
        25_000, 30_000, 40_000, 50_000, 60_000, 80_000, 100_000,
    ];
    let top = max_rate.max(min);
    let mut rates: Vec<u64> = STEPS_PERMILLE
        .iter()
        .map(|p| min.saturating_mul(*p) / 1000)
        .chain([low, normal, high])
        .chain(qubiqoin_client::express::rate(f.six, f.next, f.min_relay))
        .filter(|r| *r <= top)
        .collect();
    rates.sort_unstable();
    rates.dedup();
    let block = qubiqoin_core::params::MAX_BLOCK_BYTES as u64;
    rates
        .into_iter()
        .map(|rate| {
            let (ahead, upper_bound) = pool.bytes_ahead(rate);
            let blocks = ahead / block + 1;
            json!({
                "rate": rate,
                "blocks": blocks,
                "secs": blocks.saturating_mul(qubiqoin_core::difficulty::TARGET_SPACING),
                "bytes_ahead": ahead,
                "upper_bound": upper_bound,
                "mark": if rate == high { Some("high") } else if rate == normal { Some("normal") } else if rate == low { Some("low") } else { None },
            })
        })
        .collect()
}

/// Do not silently reprice a Q-Express request after the user chose a rate.
pub fn check_express(source: &NodeSource, rate: u64) -> Result<(), String> {
    let f = source.fee_estimate().map_err(|e| e.to_string())?;
    if qubiqoin_client::express::rate(f.six, f.next, f.min_relay) != Some(rate) {
        return Err("Q-Express fees changed. Refresh the fee estimate and review again.".into());
    }
    Ok(())
}

/// The fee rates the node suggests and the wallet's own limits.
pub fn options(session: &mut Session, source: &NodeSource) -> Result<Value, String> {
    prepare(session, source);
    let f = source
        .fee_estimate()
        .map_err(|e: SourceError| e.to_string())?;
    let single = 6
        + qubiqoin_wallet_core::send::SINGLE_OWNER_INPUT_BYTES
        + 2 * qubiqoin_wallet_core::send::PAY_OUTPUT_BYTES;
    let ceiling = session.wallet.settings().fee_ceiling;
    // The fee of a one-input payment at the top rate stays under the
    // ceiling, so that every step can be used for an ordinary payment.
    let max_rate = (u128::from(ceiling) * 1000 / single as u128).min(u128::from(u64::MAX)) as u64;
    let pool = PoolView::from_node(source);
    let balance = session.wallet.balance();
    Ok(json!({
        "min_relay": f.min_relay,
        "rates": {"low": f.day.max(f.min_relay), "normal": f.six.max(f.min_relay), "high": f.next.max(f.min_relay),
                  "express": qubiqoin_client::express::rate(f.six, f.next, f.min_relay).filter(|r| *r <= max_rate)},
        "typical_size": single,
        "typical_fee": {
            "low": qubiqoin_wallet_core::send::fee_for(single, f.day.max(f.min_relay)),
            "normal": qubiqoin_wallet_core::send::fee_for(single, f.six.max(f.min_relay)),
            "high": qubiqoin_wallet_core::send::fee_for(single, f.next.max(f.min_relay)),
        },
        "steps": fee_steps(&f, &pool.clone().unwrap_or_default(), max_rate),
        "pool": pool.as_ref().map(|p| json!({"count": p.count, "bytes": p.bytes})),
        "block_bytes": qubiqoin_core::params::MAX_BLOCK_BYTES,
        "block_secs": qubiqoin_core::difficulty::TARGET_SPACING,
        "fee_ceiling": ceiling,
        "input_bytes": qubiqoin_wallet_core::send::SINGLE_OWNER_INPUT_BYTES,
        "output_bytes": qubiqoin_wallet_core::send::PAY_OUTPUT_BYTES,
        "max_inputs": qubiqoin_wallet_core::send::max_sweep_inputs(),
        // The smallest payment: the larger of the relay rule of this
        // software, the node's own rule and (per rate) the cost of an input.
        "dust_floor": session.wallet.dust_threshold(1),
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

    const BLOCK: u64 = qubiqoin_core::params::MAX_BLOCK_BYTES as u64;

    fn estimate() -> FeeEstimate {
        FeeEstimate {
            min_relay: 1_000,
            next: 1_000,
            six: 1_000,
            day: 1_000,
        }
    }

    #[test]
    fn express_quote_is_a_slider_step_only_within_the_total_fee_limit() {
        let mut f = estimate();
        f.next = 1_791;
        let steps = fee_steps(&f, &PoolView::default(), 1_800);
        assert!(steps.iter().any(|s| s["rate"] == 1_791));
        let lower = fee_steps(&f, &PoolView::default(), 1_500);
        assert!(lower.iter().all(|s| s["rate"].as_u64().unwrap() <= 1_500));
    }

    #[test]
    fn an_empty_pool_means_the_next_block_at_any_fee() {
        let steps = fee_steps(&estimate(), &PoolView::default(), 50_000);
        assert!(steps.len() > 10);
        assert_eq!(steps[0]["rate"], 1_000, "from the node's minimum");
        for s in &steps {
            assert_eq!(
                (s["blocks"].as_u64(), s["secs"].as_u64()),
                (Some(1), Some(60))
            );
            assert_eq!(s["upper_bound"], false);
        }
        let rates: Vec<u64> = steps.iter().map(|s| s["rate"].as_u64().unwrap()).collect();
        assert!(
            rates.windows(2).all(|w| w[0] < w[1]),
            "ascending, no repeats"
        );
        assert_eq!(
            *rates.last().unwrap(),
            50_000,
            "never above the ceiling's rate"
        );
        assert_eq!(
            steps[0]["mark"], "high",
            "the three estimates are the minimum"
        );
    }

    #[test]
    fn the_wait_counts_full_blocks_of_transactions_that_pay_at_least_as_much() {
        // Three blocks' worth at 5,000 and half a block at 2,000.
        let pool = PoolView {
            listed: vec![(5_000, 3 * BLOCK), (2_000, BLOCK / 2)],
            count: 2,
            bytes: 3 * BLOCK + BLOCK / 2,
        };
        assert_eq!(pool.bytes_ahead(6_000), (0, false));
        assert_eq!(
            pool.bytes_ahead(5_000),
            (3 * BLOCK, false),
            "the same rate came first"
        );
        assert_eq!(pool.bytes_ahead(1_000), (3 * BLOCK + BLOCK / 2, false));
        let f = FeeEstimate {
            min_relay: 1_000,
            next: 5_001,
            six: 2_001,
            day: 1_000,
        };
        let steps = fee_steps(&f, &pool, 100_000);
        let at = |rate: u64| {
            steps
                .iter()
                .find(|s| s["rate"] == rate)
                .unwrap_or_else(|| panic!("no step at {rate}"))
                .clone()
        };
        assert_eq!(at(1_000)["blocks"], 4);
        assert_eq!(at(1_000)["secs"], 240);
        assert_eq!(at(2_001)["blocks"], 4, "behind three full blocks");
        assert_eq!(at(2_001)["mark"], "normal");
        assert_eq!(at(5_001)["blocks"], 1, "next block");
        assert_eq!(at(5_001)["mark"], "high");
    }

    #[test]
    fn transactions_the_node_did_not_list_make_the_wait_an_upper_bound() {
        // 500 listed at 3,000 and more; another 2 MiB not listed.
        let pool = PoolView {
            listed: vec![(9_000, 1_000_000), (3_000, 1_000_000)],
            count: 900,
            bytes: 2_000_000 + 2 * 1024 * 1024,
        };
        assert_eq!(pool.bytes_ahead(4_000), (1_000_000, false));
        let (ahead, upper) = pool.bytes_ahead(1_000);
        assert_eq!((ahead, upper), (2_000_000 + 2 * 1024 * 1024, true));
    }
}
