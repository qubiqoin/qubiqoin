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

fn wallet_error(e: &WalletError) -> String {
    match e {
        WalletError::InsufficientFunds { needed, available } => format!(
            "Not enough coins: {} are needed (the fee included) and {} can be spent now.",
            amount::with_unit(*needed),
            amount::with_unit(*available)
        ),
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

fn summary(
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
    // Resolve first: the full address the coins go to.
    let first = session
        .wallet
        .check_payment(&recipient, 0, 0, source)
        .map_err(|e| wallet_error(&e))?;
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

/// The coins a "send everything" payment spends: the chosen ones, or the
/// largest ones that fit into one transaction.
fn sweep_coins(session: &Session, req: &PaymentRequest) -> Vec<OutPoint> {
    if let Some(c) = &req.coins {
        return c.clone();
    }
    let worth = qubiqoin_wallet_core::send::dust_threshold(req.fee_rate);
    let mut coins: Vec<(u64, OutPoint)> = session
        .wallet
        .spendable_coins()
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
        let _ = source.refresh();
        let _ = session.wallet.sync(source);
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
    signing.set_phase("broadcasting");
    let (fee, size) = (tx.fee(), tx.size());
    match session.wallet.broadcast(tx, source) {
        Ok(txid) => {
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

/// The fee rates the node suggests and the wallet's own limits.
pub fn options(session: &Session, source: &NodeSource) -> Result<Value, String> {
    let f = source
        .fee_estimate()
        .map_err(|e: SourceError| e.to_string())?;
    let single = 6
        + qubiqoin_wallet_core::send::SINGLE_OWNER_INPUT_BYTES
        + 2 * qubiqoin_wallet_core::send::PAY_OUTPUT_BYTES;
    Ok(json!({
        "min_relay": f.min_relay,
        "rates": {"low": f.day.max(f.min_relay), "normal": f.six.max(f.min_relay), "high": f.next.max(f.min_relay)},
        "typical_size": single,
        "typical_fee": {
            "low": qubiqoin_wallet_core::send::fee_for(single, f.day.max(f.min_relay)),
            "normal": qubiqoin_wallet_core::send::fee_for(single, f.six.max(f.min_relay)),
            "high": qubiqoin_wallet_core::send::fee_for(single, f.next.max(f.min_relay)),
        },
        "fee_ceiling": session.wallet.settings().fee_ceiling,
        "input_bytes": qubiqoin_wallet_core::send::SINGLE_OWNER_INPUT_BYTES,
        "max_inputs": qubiqoin_wallet_core::send::max_sweep_inputs(),
        "available": session.wallet.balance().available,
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
            "ünï",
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
}
