//! Only the native wallet talks to the public board. The HTTP client is
//! pinned to one origin and can serialize only a typed, signed market event.
//! These actions cannot prepare, authorize, or broadcast either chain's coins.
mod capacity;
mod resume;
mod snapshot;

use crate::app::App;
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Path, State},
    response::Response,
};
use qubiqoin_core::{Network, now};
use qubiqoin_wallet_core::{
    RecoveryPhrase, Wallet,
    market::{self, Action, Presence, Signed},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
const URL: &str = "https://api.qubiqoin.com/v1/market";
const OFFLINE: &str = "Market unavailable. Check your connection and refresh.";
const CHANGED: &str = "The request or wallet changed. Review again.";

struct Review {
    token: String,
    action: Action,
    identity: String,
    at: Instant,
}
impl Review {
    fn valid(&self) -> bool {
        self.at.elapsed() < Duration::from_secs(75)
    }
}

struct Sharing {
    maker: String,
    expires: u64,
    last_attempt: Option<Instant>,
    rejected: u8,
}

/// The wallet ID alone survives lock/unlock and switching away and back.
/// Reset under App::session at every change of the active session.
#[derive(Default)]
pub(crate) struct MarketSession {
    generation: u64,
    review: Option<Review>,
    approved: Option<(Ticket, Signed)>,
    btc_checked: Option<(Instant, u64)>,
    resume_done: bool,
    last_lookup: Option<Instant>,
    sharing: Option<Sharing>,
    sharing_epoch: u64,
}

impl MarketSession {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn invalidate_btc(&mut self) {
        self.btc_checked = None;
    }
    pub(crate) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.btc_checked = None;
        self.review = None;
        self.approved = None;
        self.stop_sharing();
    }

    fn stop_sharing(&mut self) {
        self.resume_done = false;
        self.last_lookup = None;
        self.sharing = None;
        self.sharing_epoch = self.sharing_epoch.wrapping_add(1);
    }

    fn share(&mut self, maker: String, expires: u64) {
        if let Some(s) = self.sharing.as_mut() {
            s.expires = s.expires.max(expires);
            s.rejected = 0;
            // The previous signal might predate a newly confirmed lot.
            s.last_attempt = None;
        } else {
            self.sharing = Some(Sharing {
                maker,
                expires,
                last_attempt: None,
                rejected: 0,
            });
        }
    }

    fn sharing_enabled(&self) -> bool {
        self.sharing.as_ref().is_some_and(|s| s.expires > now())
    }

    pub(crate) fn review_pending(&self) -> bool {
        self.review.as_ref().is_some_and(Review::valid)
    }
}

// Always lock in the same order as park_active and lock_wallet. Hold neither
// lock across a network request, wallet decryption, or signature calculation.
fn current<'a>(
    app: &'a App,
    id: &str,
    generation: Option<u64>,
) -> Result<parking_lot::MutexGuard<'a, MarketSession>> {
    let active = app.session.lock();
    let state = app.market_session.lock();
    ensure!(
        active.as_ref().is_some_and(|s| s.id == id)
            && generation.is_none_or(|g| state.generation == g)
            && !app.updating.load(Ordering::SeqCst)
            && !app.quitting.load(Ordering::SeqCst),
        CHANGED
    );
    Ok(state)
}

// The webview can retry only the exact approved action. Keep the signed
// wire message native until the publication-time capacity check succeeds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    token: String,
    action: Action,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    publish: Signed,
    matching: Option<Signed>,
    cancel: Option<Signed>,
}
#[derive(Serialize)]
#[serde(untagged)]
enum Message<'a> {
    Request(&'a Signed),
    Presence(&'a Presence),
}
fn remote(path: &str, event: Option<Message<'_>>, limit: usize) -> Result<Value> {
    ensure!(
        path.is_empty() || market::is_hex(path, 64),
        "Invalid request ID."
    );
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let req = match event {
        None => client.get(if path.is_empty() {
            URL.to_string()
        } else {
            format!("{URL}/{path}")
        }),
        Some(ref e) => client.post(URL).header("X-QBQ-Wallet", "native-v1").json(e),
    };
    let res = req.send().map_err(|_| anyhow::anyhow!(OFFLINE))?;
    match res.status().as_u16() {
        200 => {}
        400 | 409 if matches!(event, Some(Message::Presence(_))) => return Ok(Value::Null),
        409 => bail!("Request no longer available, expired or at its limit. Refresh the board."),
        404 => bail!("Request not found. Check the full ID."),
        429 => bail!("Too many market requests. Wait a minute and try again."),
        _ => bail!(OFFLINE),
    }
    let mut bytes = Vec::new();
    res.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, OFFLINE);
    serde_json::from_slice(&bytes).context(OFFLINE)
}
// Prove only what is signed. A relay may suppress a later event, and
// off-chain messages can never attest to deposits or settlement.
fn inspect(id: &str, p: &Proof, time: u64) -> Result<Value> {
    let a = &p.publish.action;
    ensure!(a.kind == "publish" && p.publish.id() == id, CHANGED);
    let maker = p.publish.verify().map_err(anyhow::Error::msg)?;
    let mut taker = None;
    let mut state = if a.expires <= time { "expired" } else { "open" };
    if let Some(m) = &p.matching {
        let who = m.verify().map_err(anyhow::Error::msg)?;
        ensure!(
            m.action.kind == "match" && m.action.follows(&p.publish) && who != maker,
            CHANGED
        );
        taker = Some(who);
        if a.expires > time {
            state = "matched";
        }
    }
    if let Some(c) = &p.cancel {
        let who = c.verify().map_err(anyhow::Error::msg)?;
        ensure!(
            c.action.kind == "cancel"
                && c.action.follows(&p.publish)
                && (who == maker || taker.as_ref() == Some(&who)),
            CHANGED
        );
        state = "cancelled";
    }
    Ok(
        json!({"id":id,"maker":maker,"taker":taker,"side":a.side,"qbq_qubits":a.qbq_qubits,
      "btc_sats":a.btc_sats,"created":a.created,"expires":a.expires,"state":state,
      "verified_signatures":true,"settlement":false}),
    )
}
fn verify_proof(action: &Action, me: &str, p: Proof) -> Result<String> {
    ensure!(action.follows(&p.publish) && p.cancel.is_none(), CHANGED);
    let result = inspect(&action.id, &p, now())?;
    let maker = result["maker"].as_str().context(CHANGED)?.to_string();
    let taker = result["taker"].as_str();
    match action.kind.as_str() {
        "match" => ensure!(
            me != maker && taker.is_none(),
            "Already matched or your own request."
        ),
        "cancel" => ensure!(
            me == maker || taker == Some(me),
            "Only a participant can cancel."
        ),
        _ => bail!(CHANGED),
    }
    Ok(maker)
}
fn active_words(app: &App, id: &str) -> Result<RecoveryPhrase> {
    let session = app.session.lock();
    let w = &session
        .as_ref()
        .filter(|s| s.id == id)
        .context(CHANGED)?
        .wallet;
    Ok(w.recovery_phrase()?)
}
fn id_for(app: &App, id: &str) -> Result<String> {
    Ok(market::identity(&active_words(app, id)?))
}
fn confirmation(app: &App, input: &mut Value) -> Result<Zeroizing<String>> {
    let mut password = Zeroizing::new(String::new());
    if let Value::String(p) = input["password"].take() {
        *password = p;
    }
    ensure!(
        input["confirmed"] == true && !password.is_empty() && !app.signing.is_active(),
        "Confirm the request with your wallet password."
    );
    Ok(password)
}
fn reopen(app: &App, id: &str, password: Zeroizing<String>) -> Result<RecoveryPhrase> {
    let path = app.vault.lock().path_of(id).context(CHANGED)?;
    let fresh = Wallet::open(&path, &password, None)
        .map_err(|_| anyhow::anyhow!("Incorrect password or wallet unavailable. Review again."))?;
    Ok(fresh.recovery_phrase()?)
}
fn send(event: &Signed) -> Result<Value> {
    let ev = event.id();
    let request_id = if event.action.kind == "publish" {
        &ev
    } else {
        &event.action.id
    };
    let result = remote("", Some(Message::Request(event)), 4096)?;
    ensure!(
        result["ok"] == true && result["id"] == ev && result["request_id"] == *request_id,
        OFFLINE
    );
    Ok(json!({"ok":true,"id":ev,"request_id":request_id}))
}

fn submit_approved(
    app: &App,
    id: &str,
    generation: u64,
    ticket: &Ticket,
    submit: impl FnOnce(&Signed) -> Result<Value>,
) -> Result<Value> {
    let event = {
        let state = current(app, id, Some(generation))?;
        let (approved, event) = state.approved.as_ref().context(CHANGED)?;
        ensure!(ticket == approved, CHANGED);
        event.action.fresh(now()).map_err(anyhow::Error::msg)?;
        event.clone()
    };
    // A missing receipt may be retried with the same signed event. The relay
    // deduplicates its ID. No response can restore a revoked authorization.
    let reply = submit(&event)?;
    if event.action.kind == "publish" {
        let maker = event.owner().map_err(anyhow::Error::msg)?;
        let mut state = current(app, id, Some(generation))?;
        state.share(maker, event.action.expires);
        drop(state);
        resume::remember(app, id, event.action.expires);
    } else if event.action.kind == "cancel" {
        // Rebuild from verified outstanding maker requests, including
        // other lots with an independent expiry. No payment is undone.
        current(app, id, Some(generation))?.stop_sharing();
    }
    Ok(reply)
}

// The WebView can suspend all page timers while minimized. Run the same
// rate-limited, session-bound check here. Never synthesize a user interaction
// and never hold an app lock on an async thread during signing or transport.
pub(crate) async fn maintain_presence(app: Arc<App>) {
    if app.network != Network::Mainnet || app.opts.fixture {
        return;
    }
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if app.quitting.load(Ordering::SeqCst) {
            return;
        }
        if app.active_id().is_none()
            || !app
                .market_session
                .try_lock()
                .is_some_and(|s| s.sharing_enabled() || !s.resume_done)
        {
            continue;
        }
        let worker = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let _ = resume::check(&worker, None);
            renew_if_due(&worker, |p| remote("", Some(Message::Presence(p)), 4096))
        })
        .await;
    }
}

fn renew_if_due(app: &App, submit: impl FnOnce(&Presence) -> Result<Value>) -> Result<()> {
    if let Some(id) = app.active_id() {
        let generation = current(app, &id, None)?.generation;
        heartbeat(app, &id, generation, submit)?;
    }
    Ok(())
}

// Only the native clock and the current wallet determine what gets signed.
// Polling cannot opt in, supply a message, change a listing, or defer idle lock.
fn heartbeat(
    app: &App,
    id: &str,
    generation: u64,
    submit: impl FnOnce(&Presence) -> Result<Value>,
) -> Result<Value> {
    let session = || current(app, id, Some(generation));
    let status = |enabled: bool| json!({"ok":true,"enabled":enabled});
    // After system sleep the lock deadline may pass before the first UI tick.
    ensure!(app.locks_in() != Some(0), CHANGED);
    let (maker, epoch) = {
        let mut state = session()?;
        let Some(s) = state.sharing.as_mut().filter(|s| s.expires > now()) else {
            return Ok(status(false));
        };
        if app.signing.is_active()
            || app.market_gate.is_locked()
            || s.last_attempt
                .is_some_and(|t| t.elapsed() < Duration::from_secs(25))
        {
            return Ok(status(true));
        }
        s.last_attempt = Some(Instant::now());
        (s.maker.clone(), state.sharing_epoch)
    };
    let words = active_words(app, id)?;
    ensure!(session()?.sharing_epoch == epoch, CHANGED);
    let pulse = Presence::sign(&words, now()).map_err(anyhow::Error::msg)?;
    drop(words);
    ensure!(pulse.verify().ok().as_ref() == Some(&maker), CHANGED);
    let deadline = pulse.deadline(now()).context(CHANGED)?;
    {
        let state = session()?;
        ensure!(
            state.sharing_epoch == epoch && state.sharing_enabled(),
            CHANGED
        );
    }
    ensure!(app.locks_in() != Some(0), CHANGED);
    let receipt = submit(&pulse)?;
    let mut state = session()?;
    ensure!(state.sharing_epoch == epoch, CHANGED);
    if receipt.is_null() {
        // A first check-in can predate the relay's publication timestamp by
        // a second. Retry under the same consent and throttle. Bound retries
        // if the last request was cancelled, or the clock is out of sync.
        let sharing = state.sharing.as_mut().context(CHANGED)?;
        sharing.rejected += 1;
        if sharing.rejected >= 3 {
            state.stop_sharing();
            bail!("Presence unavailable. Check your clock and active requests.");
        }
        bail!("Check-in delayed. Retrying while the wallet is unlocked.");
    }
    ensure!(
        receipt["ok"] == true
            && receipt["maker"] == maker
            && receipt["maker_online_until"] == deadline,
        OFFLINE
    );
    state.sharing.as_mut().context(CHANGED)?.rejected = 0;
    Ok(status(state.sharing_enabled()))
}

pub(crate) fn btc_generation(app: &App, id: &str) -> Result<u64> {
    Ok(current(app, id, None)?.generation)
}
pub(crate) use capacity::record_btc;

fn feed() -> Result<Value> {
    #[cfg(not(test))]
    let data = remote("", None, 2_000_000)?;
    #[cfg(test)]
    let data = tests::TEST_BOARD.take().context(OFFLINE)?;
    ensure!(snapshot::valid(&data, now()), OFFLINE);
    Ok(data)
}

fn handle(app: &App, op: &str, mut input: Value) -> Result<Value> {
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        "The public board requires mainnet."
    );
    let id = input["wallet"].as_str().context(CHANGED)?.to_owned();
    let generation = current(app, &id, None)?.generation;
    let session = || current(app, &id, Some(generation));
    if op == "fx" {
        let data = crate::fx::quote()?;
        drop(session()?);
        return Ok(data);
    }
    if op == "feed" {
        let data = feed()?;
        drop(session()?);
        let _ = resume::check(app, Some(&data));
        drop(session()?);
        // No untrusted HTML, errors or server-controlled links are used.
        return Ok(data);
    }
    if op == "identity" {
        let owner = id_for(app, &id)?;
        let enabled = session()?.sharing_enabled();
        return Ok(json!({"owner":owner,"enabled":enabled}));
    }
    if op == "presence" {
        ensure!(input.as_object().is_some_and(|o| o.len() == 1), CHANGED);
        return heartbeat(app, &id, generation, |p| {
            remote("", Some(Message::Presence(p)), 4096)
        });
    }
    let _guard = app
        .market_gate
        .try_lock()
        .context("Wait for the previous market action.")?;
    if op == "verify" {
        let request = input["id"].as_str().context(CHANGED)?;
        ensure!(market::is_hex(request, 64), "Enter the full request ID.");
        let p: Proof =
            serde_json::from_value(remote(request, None, 256 * 1024)?).context(CHANGED)?;
        let result = inspect(request, &p, now())?;
        drop(session()?);
        return Ok(result);
    }
    if op == "discard" {
        let mut state = session()?;
        if state
            .review
            .as_ref()
            .is_some_and(|r| input["token"] == r.token)
        {
            state.review = None;
        }
        return Ok(json!({"ok":true}));
    }
    ensure!(
        app.vault
            .lock()
            .entry(&id)
            .is_some_and(|e| e.backup_confirmed),
        "Confirm your backup in Security before posting."
    );
    if op == "review" {
        let mut action: Action =
            serde_json::from_value(input["action"].take()).context("Invalid market terms.")?;
        action.nonce = hex::encode(rand::random::<[u8; 16]>());
        action.fresh(now()).map_err(anyhow::Error::msg)?;
        let me = id_for(app, &id)?;
        let maker = if action.kind != "publish" {
            let p =
                serde_json::from_value(remote(&action.id, None, 256 * 1024)?).context(CHANGED)?;
            verify_proof(&action, &me, p)?
        } else {
            me.clone()
        };
        action.fresh(now()).map_err(anyhow::Error::msg)?;
        let token = hex::encode(rand::random::<[u8; 16]>());
        let reply = json!({"action":action,"token":token,"owner":me,"maker":maker});
        let mut state = session()?;
        state.approved = None;
        state.review = Some(Review {
            identity: me,
            action,
            token,
            at: Instant::now(),
        });
        return Ok(reply);
    }
    if op == "sign" {
        let password = confirmation(app, &mut input)?;
        let r = session()?.review.take().context(CHANGED)?;
        ensure!(input["token"] == r.token && r.valid(), CHANGED);
        r.action.fresh(now()).map_err(anyhow::Error::msg)?;
        // Both the native signer and the native publisher enforce the cap.
        // Check before opening the key file, then recheck generation and
        // deadlines after any slow work and before signing.
        let _bitcoin = capacity::before_sign(app, &id, generation, &r)?;
        ensure!(r.valid(), CHANGED);
        let words = reopen(app, &id, password)?;
        ensure!(market::identity(&words) == r.identity && r.valid(), CHANGED);
        drop(session()?);
        ensure!(
            !app.signing.is_active() && app.locks_in() != Some(0),
            CHANGED
        );
        r.action.fresh(now()).map_err(anyhow::Error::msg)?;
        let event = market::sign(&words, r.action.clone()).map_err(anyhow::Error::msg)?;
        drop(words);
        ensure!(event.verify().ok().as_ref() == Some(&r.identity), CHANGED);
        let ticket = Ticket {
            token: hex::encode(rand::random::<[u8; 32]>()),
            action: event.action.clone(),
        };
        let mut state = session()?;
        ensure!(r.valid(), CHANGED);
        event.action.fresh(now()).map_err(anyhow::Error::msg)?;
        let enabled = event.action.kind == "publish" || state.sharing_enabled();
        let event_id = event.id();
        state.approved = Some((ticket.clone(), event));
        drop(state);
        return Ok(json!({"event":ticket,"id":event_id,"enabled":enabled}));
    }
    if op == "post" {
        let ticket: Ticket = serde_json::from_value(input["event"].take()).context(CHANGED)?;
        return submit_approved(app, &id, generation, &ticket, |e| {
            capacity::send_checked(app, &id, generation, e)
        });
    }
    bail!("Unknown market action.")
}
pub async fn route(
    State(app): State<Arc<App>>,
    Path(op): Path<String>,
    Json(input): Json<Value>,
) -> Response {
    crate::echange::run(move || handle(&app, &op, input)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::tests::options, proc::testing::FakeLauncher};

    // No test contacts the real market. Every fixture passes the production
    // snapshot validator and is consumed by a single call in this thread.
    thread_local! {
        pub(super) static TEST_BOARD: std::cell::Cell<Option<Value>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn board(rows: Value) {
        TEST_BOARD.set(Some(json!({
            "version":1,"time":now(),"network":"mainnet","pair":"QBQ/BTC","settlement":false,
            "price":null,"trades":[],"orders":[],"requests":rows,"activity":rows
        })));
    }

    #[test]
    fn market_approval_cannot_follow_a_reopened_or_reactivated_wallet() {
        const PW: &str = "disposable-market-test-12345";
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let add = |name: &str| {
            let words = RecoveryPhrase::generate().unwrap();
            let (entry, wallet) = app
                .vault
                .lock()
                .add(Network::Mainnet, name, &words, PW, 0, true)
                .unwrap();
            app.open_wallet(&entry.id, wallet).unwrap();
            entry.id
        };
        let id = add("A");
        let first = current(&app, &id, None).unwrap().generation;
        let review = || {
            let t = now();
            let terms = json!({"kind":"publish","id":"","side":"buy","qbq_qubits":100_000_000,
                "btc_sats":2000,"created":t,"expires":t+3600,"nonce":""});
            handle(&app, "review", json!({"wallet":id,"action":terms})).unwrap()["token"].clone()
        };
        let sign_with = |token: Value, rows: Value| {
            board(rows);
            handle(
                &app,
                "sign",
                json!({"wallet":id,"token":token,"confirmed":true,"password":PW}),
            )
        };
        let sign = |token| sign_with(token, json!([]));
        let token = review();
        // A stale UI snapshot cannot substitute for the live wallet.
        let wallet = app.session.lock().take();
        assert_eq!(app.active_id().as_ref(), Some(&id));
        assert!(current(&app, &id, Some(first)).is_err());
        *app.session.lock() = wallet;
        add("B");
        app.activate(&id).unwrap();
        assert!(current(&app, &id, Some(first)).is_err());
        assert!(sign(token).is_err());

        let epoch = current(&app, &id, None).unwrap().generation;
        let no_pulse = |_: &Presence| -> Result<Value> { panic!("unexpected presence") };
        let disabled = || {
            assert_eq!(
                heartbeat(&app, &id, epoch, no_pulse).unwrap()["enabled"],
                false
            )
        };
        disabled();
        assert!(handle(&app, "presence", json!({"wallet":id,"confirmed":true})).is_err());
        assert!(
            handle(
                &app,
                "presence",
                json!({"wallet":id,"id":"a".repeat(64),
            "confirmed":true,"password":"wrong"})
            )
            .is_err()
        );
        disabled();
        // An unauthorised budget must not yield a signature, even if the UI
        // provided a valid password and accepted the draft.
        assert!(sign(review()).is_err());
        record_btc(&app, &id, epoch, Some(1999)).unwrap();
        assert!(sign(review()).is_err());
        record_btc(&app, &id, epoch, Some(4999)).unwrap();
        let other = json!([{"id":"a".repeat(64), "maker":id_for(&app,&id).unwrap(),"taker":null,
            "state":"open","side":"buy","btc_sats":3000,"qbq_qubits":100_000_000,
            "created":now()-20,"updated":now()-19,"expires":now()+3600}]);
        assert!(sign_with(review(), other.clone()).is_err());
        assert!(current(&app, &id, Some(epoch)).unwrap().approved.is_none());
        record_btc(&app, &id, epoch, Some(5000)).unwrap();
        let token = review();
        let reply = sign_with(token.clone(), other).unwrap();
        assert_eq!(reply["enabled"], true);
        disabled();
        assert!(sign(token).is_err());
        let ticket: Ticket = serde_json::from_value(reply["event"].clone()).unwrap();
        assert!(serde_json::from_value::<Signed>(reply["event"].clone()).is_err());
        let event = current(&app, &id, Some(epoch))
            .unwrap()
            .approved
            .as_ref()
            .unwrap()
            .1
            .clone();
        assert!(serde_json::from_value::<Ticket>(json!(&event)).is_err());
        assert_eq!(ticket.action, event.action);
        assert_eq!(reply["id"], event.id());
        let mut p = Proof {
            publish: event.clone(),
            matching: None,
            cancel: None,
        };
        assert_eq!(inspect(&event.id(), &p, now()).unwrap()["state"], "open");
        assert_eq!(
            inspect(&event.id(), &p, event.action.expires).unwrap()["state"],
            "expired"
        );
        assert!(inspect(&"0".repeat(64), &p, now()).is_err());
        p.cancel = Some(event.clone());
        assert!(inspect(&event.id(), &p, now()).is_err());
        let reject = |_: &Signed| -> Result<Value> { panic!("unapproved submission") };
        // Use only local callbacks. No request can reach a real relay.
        assert!(submit_approved(&app, &id, epoch, &ticket, |_| bail!(OFFLINE)).is_err());
        disabled();
        assert!(submit_approved(&app, &id, epoch, &ticket, |_| Ok(Value::Null)).is_ok());
        let maker = event.owner().unwrap();
        // A single stale receipt does not revoke sharing. A native tick can
        // renew without the UI, even if the first WebView check-in failed.
        assert!(renew_if_due(&app, |_| Ok(Value::Null)).is_err());
        let due = || {
            let mut state = current(&app, &id, Some(epoch)).unwrap();
            let sharing = state.sharing.as_mut().unwrap();
            sharing.last_attempt = Some(Instant::now() - Duration::from_secs(31));
        };
        renew_if_due(&app, no_pulse).unwrap();
        due();
        let idle_before = app.idle();
        renew_if_due(&app, |pulse| {
            assert_eq!(pulse.verify().unwrap(), maker);
            let until = pulse.deadline(now()).unwrap();
            Ok(json!({"ok":true,"maker":maker,"maker_online_until":until}))
        })
        .unwrap();
        assert!(app.idle() >= idle_before);
        assert_eq!(
            app.market_session.lock().sharing.as_ref().unwrap().rejected,
            0
        );
        due();
        app.pretend_idle_for(Duration::from_secs(60 * 60 * 24));
        assert!(renew_if_due(&app, no_pulse).is_err());
        app.touch();
        for _ in 0..3 {
            due();
            assert!(renew_if_due(&app, |_| Ok(Value::Null)).is_err());
        }
        disabled();
        current(&app, &id, Some(epoch))
            .unwrap()
            .share(maker.clone(), event.action.expires);
        app.market_session
            .lock()
            .sharing
            .as_mut()
            .unwrap()
            .last_attempt = Some(Instant::now());
        assert_eq!(
            heartbeat(&app, &id, epoch, no_pulse).unwrap()["enabled"],
            true
        );
        assert!(handle(&app, "presence", json!({"wallet":id,"stop":true})).is_err());
        current(&app, &id, Some(epoch)).unwrap().stop_sharing();
        disabled();
        let mut changed = ticket.clone();
        changed.action.btc_sats += 1;
        assert!(submit_approved(&app, &id, epoch, &changed, reject).is_err());
        let mut changed = ticket.clone();
        changed.token.clear();
        assert!(submit_approved(&app, &id, epoch, &changed, reject).is_err());

        current(&app, &id, Some(epoch))
            .unwrap()
            .share(maker, event.action.expires);
        assert!(app.lock_wallet("test"));
        let path = app.vault.lock().path_of(&id).unwrap();
        app.open_wallet(&id, Wallet::open(&path, PW, None).unwrap())
            .unwrap();
        let next = current(&app, &id, None).unwrap().generation;
        assert_ne!(next, epoch);
        assert!(heartbeat(&app, &id, epoch, no_pulse).is_err());
        assert_eq!(
            heartbeat(&app, &id, next, no_pulse).unwrap()["enabled"],
            false
        );
        assert!(submit_approved(&app, &id, epoch, &ticket, reject).is_err());
        assert!(submit_approved(&app, &id, next, &ticket, reject).is_err());
    }
}
