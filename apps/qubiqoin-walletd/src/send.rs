//! Everything that needs the keys: unlocking, sending, Q-ID operations and
//! partially signed transactions.
//!
//! # How a send runs
//!
//! ```text
//! engine thread   look up the request id; plan: resolve destinations,
//!                 choose coins, exact fee, Transaction Guard; reserve the
//!                 coins and the request id; write the state to disk
//! signer thread   sign every input (about two seconds each, in parallel)
//! engine thread   dry run with the consensus code, record the transaction
//!                 as pending and as the request's, write the state to disk
//! blocking pool   hand the transaction to the nodes
//! engine thread   record what they answered
//! ```
//!
//! The engine is free while the signer works and while the nodes are
//! asked, so balances and lists are answered during a send. Everything
//! from the first step on runs in a task of its own: a client that hangs
//! up stops nothing and frees nothing, and its retry finds the request in
//! progress, and then its outcome.
//!
//! # What the answer of a send means
//!
//! * **A transaction id**: the payment is made as far as this daemon can
//!   tell. The transaction is recorded on disk with its coins reserved and
//!   a node has it, or no node said what it did with it (`gettransaction`
//!   then shows `"broadcast": "unknown"`); in that case the daemon keeps
//!   asking the nodes by its id and hands it to them again. Do not send
//!   the payment again.
//! * **An error**: nothing was recorded and no node holds a transaction:
//!   either none was made (a bad parameter, no funds, a locked wallet, a
//!   failure before the state was written) or every node that was asked
//!   refused it by a rule (`-26`). The coins are free.
//!
//! No answer at all (the caller's connection broke, the daemon stopped) is
//! the one case in which the caller cannot know. For that a caller gives
//! each payment a **request id** of its own. The id is reserved on disk,
//! with the digest of the payment, before anything is signed, and is bound
//! to one outcome from then on:
//!
//! * **in progress**: a send with the id is answered `-4` and starts
//!   nothing;
//! * **sent**: the transaction made for it is the answer, and nothing is
//!   built; if that transaction was refused by every node or abandoned,
//!   the next send with the id builds one that spends one of its coins,
//!   so that the two can never both be confirmed (as `bumpfee` does);
//! * **failed** before its transaction was recorded (so before any node
//!   could have it): the same error is the answer, for good.
//!
//! A daemon that stops while a request is in progress decides it at its
//! next start from what is on disk: sent if its transaction is recorded in
//! the wallet, failed otherwise ([`crate::ledger::Ledger::recover_requests`]).
//! Errors before the reservation (parameters, a locked wallet, a scan
//! that is not finished, funds, the fee, Transaction Guard) record
//! nothing: a retry with the same id is the first attempt.

use crate::engine::{Core, KeyNeeds, Planned, pause_point};
use crate::error::{
    RPC_DESERIALIZATION_ERROR, RPC_INVALID_PARAMETER, RPC_TYPE_ERROR, RPC_VERIFY_ERROR,
    RPC_WALLET_ERROR, RpcError, Rr,
};
use crate::json::{Jv, Param};
use crate::ledger::{Broadcast, NameJob, Request, RequestState, Stage};
use crate::obj;
use crate::rpc::{Args, Shared, parse_hash, resolve_destination};
use crate::signer::MAX_UNLOCK_SECS;
use qubiqoin_core::Hash32;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::{OutPoint, TxOut};
use qubiqoin_wallet_core::ChainSource;
use qubiqoin_wallet_core::guard::Severity;
use qubiqoin_wallet_core::psqt::{OutputKind, SignerState};
use qubiqoin_wallet_core::qid::NameState;
use qubiqoin_wallet_core::send::{Plan, PlanSpec};
use qubiqoin_wallet_core::state::PendingStatus;
use qubiqoin_wallet_core::wallet::Wallet;
use qubiqoin_wallet_core::{Psqt, WalletError};
use std::sync::Arc;
use std::time::Instant;
use zeroize::Zeroizing;

/// Label of the stored PSQTs that `walletcreatefundedpsqt` keeps with
/// `lockUnspents`.
const LOCKED_BY_CALLER: &str = "walletd-locked";

/// One destination of a payment.
#[derive(Clone, Debug)]
pub struct Dest {
    /// An address or `name.q`, as the caller wrote it.
    pub text: String,
    pub amount: u64,
    /// The fee is taken from this output.
    pub subtract: bool,
}

/// What a planned payment resolved a destination to.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub address: String,
    pub name: Option<String>,
}

fn planned_of(plan: &Plan) -> Planned {
    Planned {
        psqt: plan.psqt.clone(),
        fee: plan.fee,
        size: plan.size,
        ceiling: plan.fee_ceiling,
        inputs: plan.psqt.tx.inputs.len(),
    }
}

fn pay_outputs(outs: &[(Hash32, u64)]) -> Vec<TxOut> {
    outs.iter()
        .map(|(commitment, value)| TxOut::Pay {
            value: *value,
            commitment: *commitment,
        })
        .collect()
}

/// Plans a payment whose fee comes out of some of its outputs: the outputs
/// named in `subtract` are reduced by the fee (shared equally, the first
/// one takes the remainder), so that what leaves the wallet is exactly the
/// amounts asked for.
fn plan_subtracting(
    w: &mut Wallet,
    outs: &[(Hash32, u64)],
    subtract: &[usize],
    rate: u64,
    forced: &[OutPoint],
) -> Rr<(Plan, Vec<(Hash32, u64)>)> {
    let mut plan = plan_with(w, outs, rate, forced)?;
    for _ in 0..5 {
        let fee = plan.fee;
        let n = subtract.len() as u64;
        let mut next = outs.to_vec();
        for (k, i) in subtract.iter().enumerate() {
            let cut = fee / n + if k == 0 { fee % n } else { 0 };
            let Some(slot) = next.get_mut(*i) else {
                continue;
            };
            slot.1 = slot.1.checked_sub(cut).ok_or_else(|| {
                RpcError::new(
                    RPC_WALLET_ERROR,
                    "The transaction amount is too small to pay the fee",
                )
            })?;
        }
        // The same coins, and the change key the first plan took.
        let change_to = plan
            .change
            .and_then(|(i, _)| plan.psqt.tx.outputs.get(i))
            .and_then(|o| o.commitment().copied());
        let again = w.plan(PlanSpec {
            coins: Some(plan.psqt.tx.inputs.clone()),
            change_to,
            ..PlanSpec::pay(pay_outputs(&next), rate)
        })?;
        if again.fee == fee {
            return Ok((again, next));
        }
        plan = again;
    }
    Err(RpcError::wallet(
        "the fee could not be settled; nothing was sent",
    ))
}

/// Plans the payment of `outs`. With `forced` (the coins of an earlier
/// attempt at the same payment that are still unspent) the transaction
/// spends all of them, and further coins only if they do not suffice: it
/// then conflicts with the earlier attempt, and the two can never both be
/// confirmed.
fn plan_with(w: &mut Wallet, outs: &[(Hash32, u64)], rate: u64, forced: &[OutPoint]) -> Rr<Plan> {
    if forced.is_empty() {
        return Ok(w.plan_payment(outs, rate)?);
    }
    let mut coins: Vec<OutPoint> = forced.to_vec();
    let mut others: Vec<(u64, OutPoint)> = w
        .spendable_coins()
        .iter()
        .filter(|o| !coins.contains(&o.outpoint))
        .map(|o| (o.output.value(), o.outpoint))
        .collect();
    // Largest first: as few inputs as possible.
    others.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut others = others.into_iter();
    loop {
        match w.plan(PlanSpec {
            coins: Some(coins.clone()),
            ..PlanSpec::pay(pay_outputs(outs), rate)
        }) {
            Ok(plan) => return Ok(plan),
            Err(e @ WalletError::InsufficientFunds { .. }) => match others.next() {
                Some((_, more)) => coins.push(more),
                None => return Err(e.into()),
            },
            Err(e) => return Err(e.into()),
        }
    }
}

/// What a send with a request id finds recorded for it.
enum Earlier {
    /// Nothing: an ordinary send.
    Nothing,
    /// The transaction made for it is recorded and may be confirmed (or
    /// is): it is the answer.
    Made(Hash32),
    /// The transaction made for it was refused by every node or abandoned.
    /// These of its coins are unspent: the next attempt spends them.
    Dead(Vec<OutPoint>),
}

/// A request id: 1 to 64 printable ASCII characters without spaces.
fn check_request_id(id: &str) -> Rr<()> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(RpcError::param(
            "Invalid request id: 1 to 64 printable ASCII characters without spaces",
        ));
    }
    Ok(())
}

/// A hash of what a payment is: the same request id must mean the same
/// payment.
fn request_digest(dests: &[Dest]) -> String {
    let mut text = String::new();
    for d in dests {
        text.push_str(&d.text.to_ascii_lowercase());
        text.push('=');
        text.push_str(&d.amount.to_string());
        text.push(if d.subtract { '-' } else { '+' });
        text.push(';');
    }
    let mut out = [0u8; 32];
    qubiqoin_crypto::hash::shake("Qubiqoin/walletd/request/v1", text.as_bytes(), &mut out);
    hex::encode(out)
}

/// The answer to a send whose request id is being worked on.
fn in_progress(request: &Request) -> RpcError {
    RpcError::wallet(format!(
        "a send with this request id is being worked on (transaction {}, reserved at unix time {}): this call started nothing; ask again in a moment for its outcome",
        request.planned.as_deref().unwrap_or("not known yet"),
        request.created
    ))
}

/// The answer to a send whose request id failed before its transaction
/// was recorded: the same error, for good.
fn recorded_failure(request: &Request) -> RpcError {
    let (code, message) = request
        .error
        .as_ref()
        .map_or((RPC_WALLET_ERROR, "the send failed"), |e| {
            (e.code, e.message.as_str())
        });
    RpcError::new(
        code,
        format!(
            "the send with this request id failed before its transaction was recorded, and no node was handed one: {message}. The request id stays bound to this outcome; make the payment under a new request id"
        ),
    )
}

fn earlier_attempt(core: &Core, id: &str, digest: &str) -> Rr<Earlier> {
    let Some(request) = core.ledger.requests.get(id) else {
        return Ok(Earlier::Nothing);
    };
    if request.digest != digest {
        return Err(RpcError::param(
            "this request id was used for another payment (other destinations or amounts); nothing was sent",
        ));
    }
    match request.state {
        RequestState::InProgress => return Err(in_progress(request)),
        RequestState::Failed => return Err(recorded_failure(request)),
        RequestState::Sent => {}
    }
    let w = core.wallet_ref()?;
    let Some(last) = request
        .txids
        .last()
        .and_then(|t| parse_hash(t, "txid").ok())
    else {
        return Ok(Earlier::Nothing);
    };
    // A replacement made outside this record takes the place of the
    // transaction it replaced.
    let mut txid = last;
    for _ in 0..64 {
        match w
            .pending()
            .iter()
            .find(|p| p.txid == txid)
            .map(|p| p.status)
        {
            Some(PendingStatus::Replaced { by }) => txid = by,
            Some(PendingStatus::Broadcast | PendingStatus::Confirmed { .. }) => {
                return Ok(Earlier::Made(txid));
            }
            // A conflicting transaction is in a block: it cannot be
            // confirmed any more.
            Some(PendingStatus::Conflicted { .. }) => return Ok(Earlier::Dead(Vec::new())),
            None => break,
        }
    }
    // Not among the unconfirmed transactions: confirmed long ago, or never
    // kept (refused by the nodes, abandoned).
    if core.ledger.entries.iter().any(|e| e.txid == txid) {
        return Ok(Earlier::Made(txid));
    }
    let spendable: Vec<OutPoint> = w.spendable_coins().iter().map(|o| o.outpoint).collect();
    let mut still_ours = Vec::new();
    for text in &request.inputs {
        let Ok(outpoint) = qubiqoin_client::outpoint_from_text(text) else {
            continue;
        };
        match w.state().outputs.get(&outpoint) {
            // Spent in a block by something else: the earlier attempt can
            // never be confirmed.
            Some(o) if o.spent.is_some() => return Ok(Earlier::Dead(Vec::new())),
            Some(_) if spendable.contains(&outpoint) => still_ours.push(outpoint),
            // Unspent, and held by another unconfirmed transaction: until
            // that one is in a block the earlier attempt could still be
            // confirmed instead of it, and a new transaction without its
            // coins could be confirmed next to it.
            Some(_) => {
                return Err(RpcError::wallet(
                    "an earlier attempt at this payment was not kept, and a coin it spent is in use by another unconfirmed transaction; ask again when that transaction is in a block",
                ));
            }
            // A coin the wallet no longer knows: spent long ago.
            None => return Ok(Earlier::Dead(Vec::new())),
        }
    }
    Ok(Earlier::Dead(still_ours))
}

/// `getrequest "request_id"`: where the payment of a request id stands.
/// It reads only.
fn getrequest(core: &Core, id: &str) -> Rr<Jv> {
    check_request_id(id)?;
    let request = core.ledger.requests.get(id).ok_or_else(|| {
        RpcError::address("Unknown request id: no send with it was started, or it was forgotten")
    })?;
    let error = request
        .error
        .as_ref()
        .map(|e| obj! {"code" => e.code, "message" => e.message.clone()});
    let (state, txid, broadcast, confirmations): (&str, Option<String>, Option<&str>, i64) =
        match request.state {
            RequestState::InProgress => ("in_progress", request.planned.clone(), None, 0),
            RequestState::Failed => ("failed", None, None, 0),
            RequestState::Sent => {
                let mut current = request
                    .txids
                    .last()
                    .and_then(|t| parse_hash(t, "txid").ok());
                let pending = core.wallet.as_ref().map(Wallet::pending).unwrap_or(&[]);
                for _ in 0..64 {
                    match current
                        .and_then(|t| pending.iter().find(|p| p.txid == t))
                        .map(|p| p.status)
                    {
                        Some(PendingStatus::Replaced { by }) => current = Some(by),
                        _ => break,
                    }
                }
                let height = current.and_then(|t| {
                    core.ledger
                        .entries
                        .iter()
                        .find(|e| e.txid == t)
                        .map(|e| e.height)
                });
                let broadcast = current.and_then(|t| core.ledger.broadcast_of(&t));
                let state = if height.is_some() || broadcast == Some(&Broadcast::Accepted) {
                    "sent"
                } else {
                    "unknown"
                };
                (
                    state,
                    current.map(hex::encode),
                    broadcast.map(Broadcast::name),
                    height.map_or(0, |h| core.confirmations(h)),
                )
            }
        };
    Ok(obj! {
        "request_id" => id.to_string(),
        "state" => state,
        "txid" => txid,
        "txids" => request.txids.iter().cloned().map(Jv::from).collect::<Vec<Jv>>(),
        "broadcast" => broadcast,
        "confirmations" => confirmations,
        "error" => error,
        "created" => request.created,
    })
}

/// Plans a payment and reserves its coins and its request id (`(id,
/// digest)`), on disk, before anything is signed.
fn plan_payment(
    core: &mut Core,
    dests: &[Dest],
    forced: &[OutPoint],
    request: Option<&(String, String)>,
) -> Rr<(Planned, Vec<Resolved>)> {
    core.require_synced()?;
    if dests.is_empty() {
        return Err(RpcError::param("Invalid parameter, no destination"));
    }
    let mut outs: Vec<(Hash32, u64)> = Vec::with_capacity(dests.len());
    let mut resolved: Vec<Resolved> = Vec::with_capacity(dests.len());
    for d in dests {
        let (commitment, address, name) = resolve_destination(core, &d.text)?;
        if d.amount == 0 {
            return Err(RpcError::new(RPC_TYPE_ERROR, "Invalid amount for send"));
        }
        if outs.iter().any(|(c, _)| *c == commitment) {
            return Err(RpcError::param(format!(
                "Invalid parameter, duplicated address: {address}"
            )));
        }
        outs.push((commitment, d.amount));
        resolved.push(Resolved { address, name });
    }
    let rate = core.fee_rate()?;
    let source = core.source.clone();
    let subtract: Vec<usize> = dests
        .iter()
        .enumerate()
        .filter(|(_, d)| d.subtract)
        .map(|(i, _)| i)
        .collect();
    let mut forced = forced.to_vec();
    for coin in core.released_coins() {
        if !forced.contains(&coin) {
            forced.push(coin);
        }
    }
    let w = core.wallet_mut()?;
    let (plan, outs) = if subtract.is_empty() {
        (plan_with(w, &outs, rate, &forced)?, outs)
    } else {
        plan_subtracting(w, &outs, &subtract, rate, &forced)?
    };
    // Transaction Guard: a payment it calls dangerous is not made by a
    // program without a person to ask.
    for ((d, r), (_, amount)) in dests.iter().zip(&resolved).zip(&outs) {
        let check = w.check_payment(&d.text, *amount, plan.fee, &*source)?;
        if check.address != r.address {
            return Err(RpcError::wallet(
                "the destination resolved to two different addresses; nothing was sent",
            ));
        }
        if let Some(danger) = check
            .warnings
            .iter()
            .find(|x| x.severity() == Severity::Danger)
        {
            return Err(RpcError::wallet(format!(
                "Transaction Guard refused the payment to {}: {danger:?}",
                r.address
            )));
        }
    }
    let planned = planned_of(&plan);
    let unsigned = planned.psqt.txid();
    core.reserve(&planned.psqt)?;
    let before = request.and_then(|(id, _)| core.ledger.requests.get(id).cloned());
    if let Some((id, digest)) = request {
        core.ledger
            .reserve_request(id, digest, &unsigned, qubiqoin_core::now());
    }
    if let Err(e) = core.save() {
        // Not on disk: nothing is reserved.
        if let Some(w) = core.wallet.as_mut() {
            w.drop_psqt(&unsigned);
        }
        if let Some((id, _)) = request {
            match before {
                Some(b) => core.ledger.requests.insert(id.clone(), b),
                None => core.ledger.requests.remove(id),
            };
        }
        return Err(e);
    }
    Ok((planned, resolved))
}

/// What the first step of a send found.
enum Begun {
    /// The request id was used: its transaction is the answer.
    Answered(Hash32),
    /// Planned, with the coins and the request id reserved on disk.
    Planned(Box<Planned>, Vec<Resolved>),
}

/// The first step of a send, on the engine thread: the request id is
/// looked up and, unless that answers the send, the payment is planned
/// and reserved. The engine runs one step at a time, so two sends with
/// one id cannot both pass the lookup.
fn begin_payment(
    core: &mut Core,
    dests: &[Dest],
    request: Option<&(String, String)>,
    unlocked: bool,
) -> Rr<Begun> {
    let mut forced: Vec<OutPoint> = Vec::new();
    if let Some((id, digest)) = request {
        match earlier_attempt(core, id, digest)? {
            Earlier::Made(txid) => return Ok(Begun::Answered(txid)),
            Earlier::Dead(coins) => forced = coins,
            Earlier::Nothing => {}
        }
    }
    if !unlocked {
        return Err(RpcError::locked());
    }
    let (planned, resolved) = plan_payment(core, dests, &forced, request)?;
    Ok(Begun::Planned(Box::new(planned), resolved))
}

/// Records a signed transaction and hands it to the nodes: the second
/// half of every send. See the module documentation for what the answer
/// means.
async fn commit_and_submit(
    sh: &Arc<Shared>,
    psqt: Psqt,
    planned: Option<(u64, usize)>,
    ceiling: Option<u64>,
    comment: Option<String>,
    to: Option<String>,
    request: Option<(String, String)>,
) -> Rr<Hash32> {
    let request_id = request.as_ref().map(|(id, _)| id.clone());
    let unsigned = psqt.txid();
    let committed = sh
        .engine
        .call(move |c| {
            c.commit(psqt, planned, ceiling, comment, to, request)
                .map(|(txid, tx)| (txid, tx, c.source.clone()))
        })
        .await;
    let (txid, tx, source) = match committed {
        Ok(Ok(v)) => v,
        Ok(Err(e)) | Err(e) => {
            if request_id.is_some() {
                let failure = e.clone();
                let _ = sh
                    .engine
                    .call(move |c| c.abort_send(&unsigned, request_id.as_deref(), &failure))
                    .await;
            }
            return Err(e);
        }
    };
    pause_point(&sh.cfg, "committed");
    // The nodes are asked off the engine's thread: a node that answers
    // slowly keeps no balance query waiting.
    let outcome = tokio::task::spawn_blocking(move || source.submit_tx(&tx))
        .await
        .unwrap_or_else(|_| {
            Err(qubiqoin_wallet_core::SourceError::Unavailable(
                "the submission was interrupted".into(),
            ))
        });
    pause_point(&sh.cfg, "submitted");
    sh.engine.call(move |c| c.settle(txid, outcome)).await?
}

/// Signs a planned transaction and sends it, or releases its coins (and
/// fails its request).
async fn sign_and_send(
    sh: &Arc<Shared>,
    planned: Planned,
    comment: Option<String>,
    to: Option<String>,
    request: Option<(String, String)>,
) -> Rr<Hash32> {
    let started = Instant::now();
    let unsigned = planned.psqt.txid();
    let psqt = planned.psqt.clone();
    let signed = match sh.signer.call(move |s| s.sign(psqt, false)).await {
        Ok(Ok((p, _))) => Ok(p),
        Ok(Err(e)) | Err(e) => Err(e),
    };
    let sign_ms = started.elapsed().as_millis();
    let result = match signed {
        Ok(p) => {
            pause_point(&sh.cfg, "signed");
            commit_and_submit(
                sh,
                p,
                Some((planned.fee, planned.size)),
                Some(planned.ceiling),
                comment,
                to,
                request,
            )
            .await
        }
        Err(e) => {
            let request_id = request.map(|(id, _)| id);
            let failure = e.clone();
            let _ = sh
                .engine
                .call(move |c| c.abort_send(&unsigned, request_id.as_deref(), &failure))
                .await;
            Err(e)
        }
    };
    match &result {
        Ok(txid) => tracing::info!(
            "sent {}: {} input(s), {} bytes, signed in {sign_ms} ms, {} ms in all",
            hex::encode(txid),
            planned.inputs,
            planned.size,
            started.elapsed().as_millis()
        ),
        Err(e) => tracing::warn!("a send failed and its coins were released: {}", e.message),
    }
    result
}

/// Runs `f` in a task of its own, so that it finishes even if the client
/// that asked hangs up.
async fn detached<T: Send + 'static>(
    f: impl std::future::Future<Output = Rr<T>> + Send + 'static,
) -> Rr<T> {
    match tokio::spawn(f).await {
        Ok(r) => r,
        Err(_) => Err(RpcError::internal("the request was interrupted")),
    }
}

/// A whole send: the request id is looked up and reserved, the payment
/// planned, signed, recorded and handed to the nodes.
async fn pay(
    sh: &Arc<Shared>,
    dests: Vec<Dest>,
    comment: Option<String>,
    to: Option<String>,
    request: Option<(String, String)>,
) -> Rr<(Hash32, Vec<Resolved>)> {
    let unlocked = sh.is_unlocked();
    let r = request.clone();
    let begun = sh
        .engine
        .call(move |c| begin_payment(c, &dests, r.as_ref(), unlocked))
        .await??;
    let (planned, resolved) = match begun {
        Begun::Answered(txid) => return Ok((txid, Vec::new())),
        Begun::Planned(planned, resolved) => (*planned, resolved),
    };
    pause_point(&sh.cfg, "reserved");
    let txid = sign_and_send(sh, planned, comment, to, request).await?;
    Ok((txid, resolved))
}

async fn send(
    sh: &Arc<Shared>,
    dests: Vec<Dest>,
    comment: Option<String>,
    to: Option<String>,
    request_id: Option<String>,
) -> Rr<Jv> {
    let request = match request_id {
        Some(id) => {
            check_request_id(&id)?;
            let digest = request_digest(&dests);
            Some((id, digest))
        }
        None if sh.cfg.require_request_id => {
            return Err(RpcError::param(
                "this daemon runs with require-request-id: a send needs a request id (the sixth parameter); nothing was sent",
            ));
        }
        None => None,
    };
    let sh2 = sh.clone();
    // From its first step on, the send runs in a task of its own: a client
    // that hangs up stops nothing and frees nothing.
    let (txid, resolved) =
        detached(async move { pay(&sh2, dests, comment, to, request).await }).await?;
    refill_if_low(sh).await;
    // A destination given as a name: the result says what it resolved to.
    let named: Vec<Jv> = resolved
        .iter()
        .filter_map(|r| {
            r.name.as_ref().map(|n| {
                obj! {"name" => format!("{n}.q"), "address" => r.address.clone()}
            })
        })
        .collect();
    if named.is_empty() {
        return Ok(hex::encode(txid).into());
    }
    let mut out = obj! {"txid" => hex::encode(txid)};
    if let ([only], [Jv::Obj(fields)]) = (resolved.as_slice(), named.as_slice()) {
        let _ = only;
        for (k, v) in fields {
            out = out.with(k, v.clone());
        }
    } else {
        out = out.with("resolved", named);
    }
    Ok(out)
}

/// Runs a wallet operation that is one transaction of the wallet's own
/// (a Q-ID operation): plan on the engine, sign, send.
async fn own_transaction(
    sh: &Arc<Shared>,
    plan: impl FnOnce(&mut Core, u64) -> Rr<Plan> + Send + 'static,
) -> Rr<Hash32> {
    sh.require_unlocked()?;
    let sh2 = sh.clone();
    let txid = detached(async move {
        let planned = sh2
            .engine
            .call(move |c| -> Rr<Planned> {
                c.require_synced()?;
                let rate = c.fee_rate()?;
                let plan = plan(c, rate)?;
                let planned = planned_of(&plan);
                c.reserve(&planned.psqt)?;
                // A name pre-commitment's salt must be on disk before the
                // transaction is.
                c.save()?;
                Ok(planned)
            })
            .await??;
        sign_and_send(&sh2, planned, None, None, None).await
    })
    .await?;
    refill_if_low(sh).await;
    Ok(txid)
}

/// Tops the key pool up if it is low and the wallet is unlocked.
pub async fn refill_if_low(sh: &Arc<Shared>) {
    if !sh.is_unlocked() {
        return;
    }
    let Ok(needs) = sh.engine.call(|c| c.key_needs()).await else {
        return;
    };
    if needs.refill {
        let _ = refill(sh, needs).await;
    }
}

async fn refill(sh: &Arc<Shared>, needs: KeyNeeds) -> Rr<usize> {
    let export = sh.signer.call(move |s| s.export(needs)).await??;
    sh.engine.call(move |c| c.apply_keys(&export, 0, 0)).await?
}

async fn walletpassphrase(sh: &Arc<Shared>, a: &Args<'_>) -> Rr<Jv> {
    a.max(2, "walletpassphrase")?;
    let passphrase = Zeroizing::new(a.str(0, "passphrase")?);
    if passphrase.is_empty() {
        return Err(RpcError::param("passphrase cannot be empty"));
    }
    let Some(seconds) = a.get(1).and_then(Param::i64) else {
        return Err(RpcError::type_error(
            "timeout is required and must be a whole number of seconds",
        ));
    };
    if seconds < 0 {
        return Err(RpcError::param("Timeout cannot be negative."));
    }
    let seconds = (seconds as u64).min(MAX_UNLOCK_SECS);
    let (mut needs, wallet_id) = sh
        .engine
        .call(|c| (c.key_needs(), c.wallet.as_ref().map(Wallet::wallet_id)))
        .await?;
    // An unlock always brings the pool to its full size.
    needs.refill = true;
    let unlocked = sh
        .signer
        .call(move |s| s.unlock(passphrase, seconds, needs, wallet_id))
        .await??;
    if let Some(export) = unlocked.export {
        let (birthday, gap) = (unlocked.birthday, unlocked.gap_limit);
        sh.engine
            .call(move |c| c.apply_keys(&export, birthday, gap))
            .await??;
    }
    Ok(Jv::Null)
}

/// The request id of a send. It stands where Bitcoin Core has
/// `replaceable`, a boolean that means nothing here (every transaction can
/// be replaced) and is accepted and ignored; a string there is the id.
fn request_id_param(a: &Args<'_>, i: usize) -> Rr<Option<String>> {
    match a.get(i) {
        None => Ok(None),
        Some(p) if p.bool().is_some() => Ok(None),
        Some(p) => p.str().map(Some).ok_or_else(|| {
            RpcError::type_error("the request id must be a string (a boolean there is ignored)")
        }),
    }
}

/// `bumpfee "txid" ( {"fee_rate": rate} )`: replaces an unconfirmed
/// transaction of the wallet by one that pays a higher fee.
async fn bumpfee(sh: &Arc<Shared>, a: &Args<'_>) -> Rr<Jv> {
    a.max(2, "bumpfee")?;
    let txid = a.hash(0, "txid")?;
    let mut rate: Option<u64> = None;
    if let Some(p) = a.get(1) {
        let fields = p
            .object()
            .ok_or_else(|| RpcError::type_error("options must be an object"))?;
        for (key, value) in fields {
            match key.as_str() {
                "fee_rate" | "feeRate" => {
                    rate = Some(value.amount().ok().filter(|r| *r > 0).ok_or_else(|| {
                        RpcError::type_error("fee_rate must be an amount in QBQ per 1000 bytes")
                    })?);
                }
                other => {
                    return Err(RpcError::param(format!(
                        "Unexpected key {other}: this daemon knows fee_rate"
                    )));
                }
            }
        }
    }
    let old = sh
        .engine
        .call(move |c| -> Rr<(u64, u64)> {
            let w = c.wallet_ref()?;
            let p = w
                .pending()
                .iter()
                .find(|p| p.txid == txid && p.status == PendingStatus::Broadcast)
                .ok_or_else(|| {
                    RpcError::new(
                        crate::error::RPC_INVALID_ADDRESS_OR_KEY,
                        "Invalid or non-wallet transaction id, or the transaction is not unconfirmed",
                    )
                })?;
            Ok((p.fee, p.tx.encoded_len() as u64))
        })
        .await??;
    let (old_fee, old_size) = old;
    let new_txid = own_transaction(sh, move |c, current| {
        // Without a rate: what the daemon would pay now, and at least the
        // old rate plus the relay minimum.
        let old_rate = old_fee.saturating_mul(1000) / old_size.max(1);
        let rate = rate.unwrap_or_else(|| {
            current.max(old_rate.saturating_add(crate::config::DEFAULT_RELAY_FEE_RATE))
        });
        if rate > c.cfg.max_fee_rate {
            return Err(RpcError::param(format!(
                "the fee rate ({}) is above maxfeerate ({})",
                Jv::amount(rate).to_json_string(),
                Jv::amount(c.cfg.max_fee_rate).to_json_string()
            )));
        }
        Ok(c.wallet_mut()?.plan_fee_bump(&txid, rate)?)
    })
    .await?;
    let fee = sh
        .engine
        .call(move |c| {
            c.wallet
                .as_ref()
                .and_then(|w| w.pending().iter().find(|p| p.txid == new_txid))
                .map_or(0, |p| p.fee)
        })
        .await?;
    Ok(obj! {
        "txid" => hex::encode(new_txid),
        "origfee" => Jv::amount(old_fee),
        "fee" => Jv::amount(fee),
        "errors" => Vec::<Jv>::new(),
    })
}

fn decode_psqt(text: &str) -> Rr<Psqt> {
    Wallet::decode_psqt(text.trim().as_bytes()).map_err(|e| {
        RpcError::new(
            RPC_DESERIALIZATION_ERROR,
            format!("PSQT decode failed: {e}"),
        )
    })
}

fn psqt_param(a: &Args<'_>, i: usize) -> Rr<Psqt> {
    decode_psqt(&a.str(i, "psqt")?)
}

fn signer_state(s: SignerState) -> &'static str {
    match s {
        SignerState::Complete => "complete",
        SignerState::MlDsaOnly => "ml_dsa_only",
        SignerState::SlhDsaOnly => "slh_dsa_only",
        SignerState::Invalid => "invalid",
    }
}

fn decodepsqt(psqt: &Psqt) -> Rr<Jv> {
    let s = psqt.inspect()?;
    let inputs: Vec<Jv> = s
        .inputs
        .iter()
        .map(|i| {
            obj! {
                "txid" => hex::encode(i.outpoint.txid),
                "vout" => i.outpoint.index,
                "amount" => Jv::amount(i.value),
                "address" => i.address.clone(),
                "generated" => i.reward,
                "height" => i.spent_height,
                "policy_known" => i.policy_known,
                "branch" => u32::from(i.branch),
                "required" => u32::from(i.required),
                "keys" => u32::from(i.keys),
                "signers" => i.signers.iter().map(|(k, st)| obj! {
                    "key_index" => u32::from(*k),
                    "state" => signer_state(*st),
                }).collect::<Vec<Jv>>(),
                "complete" => i.complete,
                "sighash" => u32::from(i.sighash),
                "after_height" => i.after_height,
                "after_time" => i.after_time,
                "older" => i.older,
                "needs_preimage" => i.needs_preimage,
                "has_preimage" => i.has_preimage,
            }
        })
        .collect();
    let outputs: Vec<Jv> = s
        .outputs
        .iter()
        .map(|o| {
            obj! {
                "n" => o.index,
                "type" => match o.kind {
                    OutputKind::Pay => "policy",
                    OutputKind::Data => "nulldata",
                    OutputKind::NameCommit => "name_commit",
                    OutputKind::Name => "name",
                },
                "amount" => Jv::amount(o.value),
                "address" => o.address.clone(),
                "name" => o.name.clone(),
                "name_op" => o.name_op.map(u32::from),
                "target" => o.target.clone(),
                "data" => o.data.as_ref().map(hex::encode),
            }
        })
        .collect();
    Ok(obj! {
        "txid" => hex::encode(s.txid),
        "network" => s.network.map(|n| n.as_str()),
        "inputs" => inputs,
        "outputs" => outputs,
        "total_in" => Jv::amount(s.total_in),
        "total_out" => Jv::amount(s.total_out),
        "fee" => s.fee.map(Jv::amount),
        "name_fee" => Jv::amount(s.name_fee),
        "size" => s.final_size,
        "complete" => s.complete,
    })
}

/// The outputs of `walletcreatefundedpsqt`: an object or an array of
/// one-field objects, `{"address": amount}` or `{"data": "hex"}`.
fn funded_outputs(core: &Core, p: &Param) -> Rr<Vec<TxOut>> {
    let fields: Vec<(String, Param)> = match (p.array(), p.object()) {
        (Some(items), _) => {
            let mut all = Vec::new();
            for item in items {
                all.extend(item.object().ok_or_else(|| {
                    RpcError::type_error("outputs must be an array of objects or an object")
                })?);
            }
            all
        }
        (None, Some(fields)) => fields,
        _ => {
            return Err(RpcError::type_error(
                "outputs must be an array of objects or an object",
            ));
        }
    };
    let mut outs = Vec::with_capacity(fields.len());
    let mut seen: Vec<Hash32> = Vec::new();
    for (key, value) in fields {
        if key == "data" {
            let payload = value
                .str()
                .and_then(|s| hex::decode(s).ok())
                .ok_or_else(|| RpcError::param("data must be a hexadecimal string"))?;
            outs.push(TxOut::Data { payload });
            continue;
        }
        let (commitment, address, _) = resolve_destination(core, &key)?;
        if seen.contains(&commitment) {
            return Err(RpcError::param(format!(
                "Invalid parameter, duplicated address: {address}"
            )));
        }
        seen.push(commitment);
        let amount = value
            .amount()
            .map_err(|e| RpcError::type_error(format!("Invalid amount for {key}: {e}")))?;
        outs.push(TxOut::Pay {
            value: amount,
            commitment,
        });
    }
    if outs.is_empty() {
        return Err(RpcError::param("Invalid parameter, no output"));
    }
    Ok(outs)
}

struct FundOptions {
    rate: Option<u64>,
    change: Option<String>,
    lock: bool,
}

fn fund_options(p: Option<&Param>) -> Rr<FundOptions> {
    let mut o = FundOptions {
        rate: None,
        change: None,
        lock: false,
    };
    let Some(p) = p else {
        return Ok(o);
    };
    let fields = p
        .object()
        .ok_or_else(|| RpcError::type_error("options must be an object"))?;
    for (key, value) in fields {
        match key.as_str() {
            "feeRate" => {
                o.rate = Some(value.amount().ok().filter(|r| *r > 0).ok_or_else(|| {
                    RpcError::type_error("feeRate must be an amount in QBQ per 1000 bytes")
                })?);
            }
            "changeAddress" => {
                o.change = Some(
                    value
                        .str()
                        .ok_or_else(|| RpcError::type_error("changeAddress must be a string"))?,
                );
            }
            "lockUnspents" => {
                o.lock = value
                    .bool()
                    .ok_or_else(|| RpcError::type_error("lockUnspents must be true or false"))?;
            }
            other => {
                return Err(RpcError::param(format!(
                    "Unexpected key {other}: this daemon knows feeRate, changeAddress and lockUnspents"
                )));
            }
        }
    }
    Ok(o)
}

fn walletcreatefundedpsqt(core: &mut Core, a: &[Param]) -> Rr<Jv> {
    let a = Args(a);
    a.max(5, "walletcreatefundedpsqt")?;
    core.require_synced()?;
    let mut coins: Vec<OutPoint> = Vec::new();
    if let Some(p) = a.get(0) {
        let items = p
            .array()
            .ok_or_else(|| RpcError::type_error("inputs must be an array"))?;
        for item in items {
            let fields = item
                .object()
                .ok_or_else(|| RpcError::type_error("an input is an object with txid and vout"))?;
            let txid = fields
                .iter()
                .find(|(k, _)| k == "txid")
                .and_then(|(_, v)| v.str())
                .ok_or_else(|| RpcError::param("Invalid parameter, missing txid key"))?;
            let vout = fields
                .iter()
                .find(|(k, _)| k == "vout")
                .and_then(|(_, v)| v.u64())
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| RpcError::param("Invalid parameter, missing vout key"))?;
            coins.push(OutPoint {
                txid: parse_hash(&txid, "txid")?,
                index: vout,
            });
        }
    }
    let Some(outputs) = a.get(1) else {
        return Err(RpcError::type_error("outputs are required"));
    };
    let outputs = funded_outputs(core, outputs)?;
    if a.opt_u64(2, "locktime")?.is_some_and(|l| l != 0) {
        return Err(RpcError::param(
            "Invalid parameter, a QUBIQOIN transaction has no lock time: time conditions live in policies",
        ));
    }
    let options = fund_options(a.get(3))?;
    let rate = match options.rate {
        Some(r) if r > core.cfg.max_fee_rate => {
            return Err(RpcError::param(format!(
                "feeRate ({}) is above maxfeerate ({})",
                Jv::amount(r).to_json_string(),
                Jv::amount(core.cfg.max_fee_rate).to_json_string()
            )));
        }
        Some(r) => r,
        None => core.fee_rate()?,
    };
    let change_to = match options.change {
        Some(text) => Some(resolve_destination(core, &text)?.0),
        None => None,
    };
    let w = core.wallet_mut()?;
    let plan = w.plan(PlanSpec {
        coins: (!coins.is_empty()).then_some(coins),
        change_to,
        ..PlanSpec::pay(outputs, rate)
    })?;
    if options.lock {
        w.store_psqt(&plan.psqt, LOCKED_BY_CALLER);
    }
    core.save()?;
    Ok(obj! {
        "psqt" => plan.psqt.to_base64(),
        "fee" => Jv::amount(plan.fee),
        "changepos" => match plan.change {
            Some((i, _)) => Jv::Int(i as i128),
            None => Jv::Int(-1),
        },
    })
}

/// What the watch-only wallet says about a PSQT before it is signed:
/// whether every input is a known output of the wallet, shown as recorded.
fn review_for_signing(core: &Core, psqt: &Psqt) -> Rr<bool> {
    let w = core.wallet_ref()?;
    let review = w.review_psqt(psqt)?;
    if let Some(i) = review.mismatched_inputs.first() {
        return Err(RpcError::new(
            RPC_VERIFY_ERROR,
            format!(
                "input {i} shows another output than the wallet has recorded for that outpoint"
            ),
        ));
    }
    Ok(review.own_inputs.len() == psqt.tx.inputs.len())
}

async fn walletprocesspsqt(sh: &Arc<Shared>, a: &Args<'_>) -> Rr<Jv> {
    a.max(5, "walletprocesspsqt")?;
    let psqt = psqt_param(a, 0)?;
    let sign = a.opt_bool(1, "sign")?.unwrap_or(true);
    if let Some(t) = a.opt_str(2, "sighashtype")?
        && t != "ALL"
        && t != "DEFAULT"
    {
        return Err(RpcError::param(
            "the daemon signs with ALL only: a signature under another flag lets others change the transaction",
        ));
    }
    let checked = psqt.clone();
    let all_known = sh
        .engine
        .call(move |c| review_for_signing(c, &checked))
        .await??;
    let psqt = if sign {
        sh.require_unlocked()?;
        // Inputs the wallet does not know are compared with the chain.
        let (signed, _) = sh.signer.call(move |s| s.sign(psqt, !all_known)).await??;
        signed
    } else {
        psqt
    };
    let complete = psqt.inspect()?.complete;
    Ok(obj! {"psqt" => psqt.to_base64(), "complete" => complete})
}

fn finalizepsqt(core: &mut Core, mut psqt: Psqt, extract: bool) -> Rr<Jv> {
    let source = core.source.clone();
    let w = core.wallet_ref()?;
    // The dry run: the consensus code over the fully signed transaction.
    let verified = w.finalize_psqt(&mut psqt, &*source, None)?;
    if extract {
        Ok(obj! {"hex" => hex::encode(verified.tx().to_bytes()), "complete" => true})
    } else {
        Ok(obj! {"psqt" => psqt.to_base64(), "complete" => true})
    }
}

fn combinepsqt(a: &Args<'_>) -> Rr<Jv> {
    a.max(1, "combinepsqt")?;
    let items = a
        .get(0)
        .and_then(Param::array)
        .ok_or_else(|| RpcError::type_error("txs must be an array of PSQT strings"))?;
    let mut all = Vec::with_capacity(items.len());
    for item in items {
        let text = item
            .str()
            .ok_or_else(|| RpcError::type_error("txs must be an array of PSQT strings"))?;
        all.push(decode_psqt(&text)?);
    }
    let Some((first, rest)) = all.split_first_mut() else {
        return Err(RpcError::param("Invalid parameter, no PSQT"));
    };
    for other in rest.iter() {
        first.combine(other)?;
    }
    Ok(first.to_base64().into())
}

fn clean_name(text: &str) -> Rr<String> {
    let name = text.strip_suffix(".q").unwrap_or(text);
    if !qubiqoin_core::names::is_valid_name(name.as_bytes()) {
        return Err(RpcError::param(
            "Invalid name: 3 to 32 characters of a-z, 0-9 and single hyphens inside",
        ));
    }
    Ok(name.to_string())
}

fn job_json(core: &Core, job: &NameJob) -> Jv {
    let open = core.wallet.as_ref().and_then(|w| {
        w.open_commits()
            .into_iter()
            .find(|c| c.name == job.name && Some(hex::encode(c.outpoint.txid)) == job.commit_txid)
    });
    let next = core.wallet.as_ref().map_or(0, Wallet::next_height);
    let stage = match job.stage {
        Stage::Committed if open.as_ref().is_some_and(|c| c.confirmed_height.is_some()) => {
            "waiting_for_maturity"
        }
        Stage::Committed => "commit_broadcast",
        Stage::RegisterBroadcast => "register_broadcast",
        Stage::Registered => "registered",
        Stage::Failed => "failed",
    };
    obj! {
        "name" => format!("{}.q", job.name),
        "stage" => stage,
        "commit_txid" => job.commit_txid.clone(),
        "commit_height" => open.as_ref().and_then(|c| c.confirmed_height),
        "register_from_height" => open.as_ref().and_then(|c| c.register_from),
        "blocks_left" => open
            .as_ref()
            .and_then(|c| c.register_from)
            .filter(|_| job.stage == Stage::Committed)
            .map(|from| from.saturating_sub(next)),
        "register_txid" => job.register_txid.clone(),
        "target" => job.target.clone(),
        "waiting" => job.waiting.clone(),
        "error" => job.error.clone(),
    }
}

async fn name_register(sh: &Arc<Shared>, a: &Args<'_>) -> Rr<Jv> {
    a.max(2, "name_register")?;
    let name = clean_name(&a.str(0, "name")?)?;
    let target = a.opt_str(1, "target")?;
    // An unfinished registration of the same name is reported, not doubled.
    let n = name.clone();
    let existing = sh
        .engine
        .call(move |c| {
            c.ledger
                .name_jobs
                .iter()
                .find(|j| j.name == n && !matches!(j.stage, Stage::Failed | Stage::Registered))
                .map(|j| job_json(c, j))
        })
        .await?;
    if let Some(job) = existing {
        return Ok(job);
    }
    let (n, t) = (name.clone(), target.clone());
    let commit = own_transaction(sh, move |c, rate| {
        // The pre-commitment binds the address the name will resolve to.
        let target = match &t {
            Some(t) => Some(resolve_destination(c, t)?.0),
            None => None,
        };
        let state = c
            .source
            .resolve_name(n.as_bytes())
            .map_err(|e| RpcError::wallet(format!("cannot look the name up: {e}")))?;
        if matches!(
            state.state,
            qubiqoin_client::NameStatus::Active | qubiqoin_client::NameStatus::Grace
        ) {
            return Err(RpcError::param("the name is registered already"));
        }
        Ok(c.wallet_mut()?.plan_name_commit_for(&n, target, rate)?)
    })
    .await?;
    let n = name.clone();
    sh.engine
        .call(move |c| {
            let rate = c.fee_rate().unwrap_or(1_000);
            let target = match target {
                Some(t) => Some(resolve_destination(c, &t)?.1),
                None => None,
            };
            c.ledger.name_jobs.retain(|j| j.name != n);
            let job = NameJob {
                name: n,
                target,
                stage: Stage::Committed,
                commit_txid: Some(hex::encode(commit)),
                register_txid: None,
                error: None,
                waiting: None,
                fee_rate: rate,
                started: qubiqoin_core::now(),
            };
            let out = job_json(c, &job);
            c.ledger.name_jobs.push(job);
            c.save()?;
            Ok(out)
        })
        .await?
}

/// The registrations whose pre-commitment is old enough: `(name, plan)`.
/// Jobs that cannot go on are marked failed here.
fn due_registrations(core: &mut Core, unlocked: bool) -> Vec<(String, Planned)> {
    let mut due = Vec::new();
    if core.wallet.is_none() || core.require_synced().is_err() {
        return due;
    }
    let source = core.source.clone();
    let mut changed = false;
    let jobs = core.ledger.name_jobs.clone();
    for (i, job) in jobs.iter().enumerate() {
        let mut update = job.clone();
        match job.stage {
            Stage::Committed => {
                let Some(w) = core.wallet.as_mut() else {
                    continue;
                };
                let next = w.next_height();
                let open = w.open_commits().into_iter().find(|c| {
                    c.name == job.name && Some(hex::encode(c.outpoint.txid)) == job.commit_txid
                });
                let Some(open) = open else {
                    update.stage = Stage::Failed;
                    update.error = Some("the pre-commitment is gone".into());
                    continue_with(core, i, update, &mut changed);
                    continue;
                };
                let (Some(from), Some(until)) = (open.register_from, open.register_until) else {
                    continue;
                };
                if next > until {
                    update.stage = Stage::Failed;
                    update.error = Some("the pre-commitment is too old: register again".into());
                } else if next >= from {
                    if !unlocked {
                        update.waiting = Some(
                            "the wallet is locked: unlock it with walletpassphrase to finish the registration".into(),
                        );
                    } else {
                        let target = job
                            .target
                            .as_deref()
                            .and_then(|t| Address::decode_for(core.cfg.network, t).ok())
                            .map(|a| a.commitment);
                        let Some(w) = core.wallet.as_mut() else {
                            continue;
                        };
                        match w.plan_name_register(&job.name, target, job.fee_rate, &*source) {
                            Ok(plan) => {
                                let planned = planned_of(&plan);
                                w.store_psqt(&planned.psqt, crate::engine::SEND_RESERVATION);
                                update.waiting = None;
                                due.push((job.name.clone(), planned));
                            }
                            Err(WalletError::Name(m)) if m.contains("registered already") => {
                                update.stage = Stage::Failed;
                                update.error =
                                    Some("someone else registered the name first".into());
                            }
                            // A pre-commitment from before the rule bound
                            // the target can never be used.
                            Err(WalletError::Name(m)) if m.contains("earlier rule") => {
                                update.stage = Stage::Failed;
                                update.error = Some(m);
                            }
                            Err(e) => update.waiting = Some(e.to_string()),
                        }
                    }
                }
            }
            Stage::RegisterBroadcast => {
                let Some(w) = core.wallet.as_ref() else {
                    continue;
                };
                if w.names().iter().any(|n| n.name == job.name) {
                    update.stage = Stage::Registered;
                    update.waiting = None;
                }
            }
            Stage::Registered | Stage::Failed => {}
        }
        continue_with(core, i, update, &mut changed);
    }
    if changed || !due.is_empty() {
        let _ = core.save();
    }
    due
}

fn continue_with(core: &mut Core, i: usize, update: NameJob, changed: &mut bool) {
    if let Some(slot) = core.ledger.name_jobs.get_mut(i)
        && *slot != update
    {
        *slot = update;
        *changed = true;
    }
}

/// One round of the background work of `name_register`: registers every
/// name whose pre-commitment has matured.
pub async fn advance_registrations(sh: &Arc<Shared>) {
    let unlocked = sh.is_unlocked();
    let Ok(due) = sh
        .engine
        .call(move |c| due_registrations(c, unlocked))
        .await
    else {
        return;
    };
    for (name, planned) in due {
        let result = sign_and_send(sh, planned, None, None, None).await;
        let _ = sh
            .engine
            .call(move |c| {
                if let Some(job) = c.ledger.name_jobs.iter_mut().find(|j| j.name == name) {
                    match result {
                        Ok(txid) => {
                            job.stage = Stage::RegisterBroadcast;
                            job.register_txid = Some(hex::encode(txid));
                            job.waiting = None;
                        }
                        Err(e) if e.code == crate::error::RPC_WALLET_UNLOCK_NEEDED => {
                            job.waiting = Some(
                                "the wallet is locked: unlock it with walletpassphrase to finish the registration".into(),
                            );
                        }
                        Err(e) => job.waiting = Some(e.message),
                    }
                }
                let _ = c.save();
            })
            .await;
    }
}

fn name_list(core: &Core) -> Jv {
    let Some(w) = &core.wallet else {
        return Jv::Arr(Vec::new());
    };
    let network = core.cfg.network;
    Jv::Arr(
        w.names()
            .iter()
            .map(|n| {
                obj! {
                    "name" => format!("{}.q", n.name),
                    "address" => Address::new(network, n.owner).encode(),
                    "target" => Address::new(network, n.target).encode(),
                    "amount" => Jv::amount(n.value),
                    "txid" => hex::encode(n.outpoint.txid),
                    "vout" => n.outpoint.index,
                    "registered" => n.registered,
                    "expiry" => n.expiry,
                    "state" => match n.state {
                        NameState::Active => "active",
                        NameState::Grace => "grace",
                        NameState::Expired => "expired",
                        NameState::Unknown => "unknown",
                    },
                    "verified" => n.verified,
                }
            })
            .collect(),
    )
}

/// The methods of this module.
pub async fn dispatch(sh: &Arc<Shared>, method: &str, a: &Args<'_>) -> Rr<Jv> {
    match method {
        "walletpassphrase" => walletpassphrase(sh, a).await,
        "walletlock" => {
            a.max(0, method)?;
            sh.signer.call(|s| s.lock()).await?;
            Ok(Jv::Null)
        }
        "keypoolrefill" => {
            a.max(1, method)?;
            sh.require_unlocked()?;
            let size = a
                .opt_u64(0, "newsize")?
                .map(|s| u32::try_from(s.clamp(1, 100_000)).unwrap_or(100_000));
            let needs = sh
                .engine
                .call(move |c| c.key_needs_for(size.unwrap_or(c.cfg.keypool)))
                .await?;
            refill(sh, needs).await?;
            Ok(Jv::Null)
        }
        "sendtoaddress" => {
            a.max(10, method)?;
            let dest = Dest {
                text: a.str(0, "address")?,
                amount: a.amount(1, "amount")?,
                subtract: a.opt_bool(4, "subtractfeefromamount")?.unwrap_or(false),
            };
            let comment = a.opt_str(2, "comment")?;
            let to = a.opt_str(3, "comment_to")?;
            send(sh, vec![dest], comment, to, request_id_param(a, 5)?).await
        }
        "sendmany" => {
            a.max(9, method)?;
            if let Some(d) = a.opt_str(0, "dummy")?
                && !d.is_empty()
            {
                return Err(RpcError::param("Dummy value must be set to \"\""));
            }
            let fields = a.get(1).and_then(Param::object).ok_or_else(|| {
                RpcError::type_error("amounts must be an object of address: amount")
            })?;
            let subtract: Vec<String> = match a.get(4) {
                None => Vec::new(),
                Some(p) => p
                    .array()
                    .and_then(|items| items.iter().map(Param::str).collect::<Option<Vec<_>>>())
                    .ok_or_else(|| {
                        RpcError::type_error("subtractfeefrom must be an array of addresses")
                    })?,
            };
            let mut dests = Vec::with_capacity(fields.len());
            for (address, value) in fields {
                if dests.iter().any(|d: &Dest| d.text == address) {
                    return Err(RpcError::param(format!(
                        "Invalid parameter, duplicated address: {address}"
                    )));
                }
                let amount = value.amount().map_err(|e| {
                    RpcError::type_error(format!("Invalid amount for {address}: {e}"))
                })?;
                dests.push(Dest {
                    subtract: subtract.contains(&address),
                    text: address,
                    amount,
                });
            }
            if let Some(unknown) = subtract
                .iter()
                .find(|s| !dests.iter().any(|d| d.text == **s))
            {
                return Err(RpcError::param(format!(
                    "Invalid parameter, unknown address in subtractfeefrom: {unknown}"
                )));
            }
            let comment = a.opt_str(3, "comment")?;
            send(sh, dests, comment, None, request_id_param(a, 5)?).await
        }
        "getrequest" => {
            a.max(1, method)?;
            let id = a.str(0, "request_id")?;
            sh.engine.call(move |c| getrequest(c, &id)).await?
        }
        "walletcreatefundedpsqt" => {
            let params: Vec<Param> = a.0.to_vec();
            sh.engine
                .call(move |c| walletcreatefundedpsqt(c, &params))
                .await?
        }
        "walletprocesspsqt" => walletprocesspsqt(sh, a).await,
        "finalizepsqt" => {
            a.max(3, method)?;
            let psqt = psqt_param(a, 0)?;
            let extract = a.opt_bool(1, "extract")?.unwrap_or(true);
            let broadcast = a.opt_bool(2, "broadcast")?.unwrap_or(false);
            if !psqt.inspect()?.complete {
                return Ok(obj! {"psqt" => psqt.to_base64(), "complete" => false});
            }
            let sh2 = sh.clone();
            detached(async move {
                if broadcast {
                    let txid = commit_and_submit(&sh2, psqt, None, None, None, None, None).await?;
                    return Ok(obj! {"txid" => hex::encode(txid), "complete" => true});
                }
                sh2.engine
                    .call(move |c| finalizepsqt(c, psqt, extract))
                    .await?
            })
            .await
        }
        "combinepsqt" => combinepsqt(a),
        "decodepsqt" => {
            a.max(1, method)?;
            decodepsqt(&psqt_param(a, 0)?)
        }
        "lockunspent" => {
            a.max(1, method)?;
            if a.opt_bool(0, "unlock")? != Some(true) {
                return Err(RpcError::new(
                    RPC_INVALID_PARAMETER,
                    "this daemon only releases: call lockunspent true to free the coins kept by walletcreatefundedpsqt with lockUnspents",
                ));
            }
            sh.engine
                .call(|c| -> Rr<Jv> {
                    let w = c.wallet_mut()?;
                    let held: Vec<Hash32> = w
                        .state()
                        .psqt_sessions
                        .iter()
                        .filter(|s| s.label == LOCKED_BY_CALLER)
                        .filter_map(|s| Psqt::from_base64(&s.psqt).ok())
                        .map(|p| p.txid())
                        .collect();
                    for txid in held {
                        w.drop_psqt(&txid);
                    }
                    c.save()?;
                    Ok(true.into())
                })
                .await?
        }
        "bumpfee" => bumpfee(sh, a).await,
        "abandontransaction" => {
            a.max(1, method)?;
            let txid = a.hash(0, "txid")?;
            // The nodes are asked: not on a thread that answers requests.
            sh.engine.call(move |c| c.abandon(&txid)).await??;
            Ok(Jv::Null)
        }
        "name_register" => name_register(sh, a).await,
        "name_pending" => {
            a.max(0, method)?;
            sh.engine
                .call(|c| Jv::Arr(c.ledger.name_jobs.iter().map(|j| job_json(c, j)).collect()))
                .await
        }
        "name_update" => {
            a.max(2, method)?;
            let name = clean_name(&a.str(0, "name")?)?;
            let target = a.str(1, "target")?;
            let txid = own_transaction(sh, move |c, rate| {
                let (commitment, _, _) = resolve_destination(c, &target)?;
                Ok(c.wallet_mut()?.plan_name_update(&name, commitment, rate)?)
            })
            .await?;
            Ok(hex::encode(txid).into())
        }
        "name_transfer" => {
            a.max(2, method)?;
            let name = clean_name(&a.str(0, "name")?)?;
            let address = a.str(1, "address")?;
            let txid = own_transaction(sh, move |c, rate| {
                let (commitment, _, _) = resolve_destination(c, &address)?;
                Ok(c.wallet_mut()?
                    .plan_name_transfer(&name, commitment, None, rate)?)
            })
            .await?;
            Ok(hex::encode(txid).into())
        }
        "name_renew" => {
            a.max(1, method)?;
            let name = clean_name(&a.str(0, "name")?)?;
            let txid = own_transaction(sh, move |c, rate| {
                Ok(c.wallet_mut()?.plan_name_renew(&name, rate)?)
            })
            .await?;
            Ok(hex::encode(txid).into())
        }
        "name_list" => {
            a.max(0, method)?;
            sh.engine.call(|c| name_list(c)).await
        }
        _ => Err(RpcError::new(
            crate::error::RPC_METHOD_NOT_FOUND,
            "Method not found",
        )),
    }
}
