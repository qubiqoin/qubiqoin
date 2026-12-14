//! Only the native wallet talks to the public board. The HTTP client is
//! pinned to one origin and can serialize only a typed, signed market event.
//! These actions cannot prepare, authorize, or broadcast either chain's coins.
use crate::app::App;
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Path, State},
    response::Response,
};
use qubiqoin_core::{Network, now};
use qubiqoin_wallet_core::{
    Wallet,
    market::{self, Action, Signed},
};
use serde::Deserialize;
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

/// The wallet ID alone survives lock/unlock and switching away and back.
/// Reset under App::session at every change of the active session.
#[derive(Default)]
pub(crate) struct MarketSession {
    generation: u64,
    review: Option<Review>,
    approved: Option<[u8; 32]>,
}

impl MarketSession {
    pub(crate) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.review = None;
        self.approved = None;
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

// The public event ID covers the terms and key. Bind retries to the exact
// signature bytes as well, and only in the session that approved them.
fn fingerprint(event: &Signed) -> Result<[u8; 32]> {
    Ok(qubiqoin_crypto::hash::blake3(&serde_json::to_vec(event)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    publish: Signed,
    matching: Option<Signed>,
    cancel: Option<Signed>,
}
fn remote(path: &str, event: Option<&Signed>, limit: usize) -> Result<Value> {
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
        Some(e) => client.post(URL).header("X-QBQ-Wallet", "native-v1").json(e),
    };
    let res = req.send().map_err(|_| anyhow::anyhow!(OFFLINE))?;
    match res.status().as_u16() {
        200 => {}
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
fn id_for(app: &App, id: &str) -> Result<String> {
    let words = {
        let session = app.session.lock();
        let w = &session
            .as_ref()
            .filter(|s| s.id == id)
            .context(CHANGED)?
            .wallet;
        w.recovery_phrase()?
    };
    Ok(market::identity(&words))
}
fn send(event: &Signed) -> Result<Value> {
    let ev = event.id();
    let request_id = if event.action.kind == "publish" {
        &ev
    } else {
        &event.action.id
    };
    let result = remote("", Some(event), 4096)?;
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
    event: &Signed,
    submit: impl FnOnce(&Signed) -> Result<Value>,
) -> Result<Value> {
    let approved = fingerprint(event)?;
    event.action.fresh(now()).map_err(anyhow::Error::msg)?;
    ensure!(
        current(app, id, Some(generation))?.approved == Some(approved),
        CHANGED
    );
    // A missing receipt may be retried with the same signed event. The relay
    // deduplicates its ID. No response can restore a revoked authorization.
    submit(event)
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
        let data = remote("", None, 2_000_000)?;
        ensure!(
            data["version"] == 1
                && data["network"] == "mainnet"
                && data["pair"] == "QBQ/BTC"
                && data["settlement"] == false
                && data["time"]
                    .as_u64()
                    .is_some_and(|t| t.abs_diff(now()) <= market::SKEW),
            OFFLINE
        );
        drop(session()?);
        // No untrusted HTML, errors or server-controlled links are used.
        return Ok(data);
    }
    if op == "identity" {
        let owner = id_for(app, &id)?;
        drop(session()?);
        return Ok(json!({"owner":owner}));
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
        let mut password = Zeroizing::new(String::new());
        if let Value::String(p) = input["password"].take() {
            *password = p;
        }
        ensure!(
            input["confirmed"] == true && !password.is_empty() && !app.signing.is_active(),
            "Confirm the request with your wallet password."
        );
        let r = session()?.review.take().context(CHANGED)?;
        ensure!(input["token"] == r.token && r.valid(), CHANGED);
        r.action.fresh(now()).map_err(anyhow::Error::msg)?;
        let path = app.vault.lock().path_of(&id).context(CHANGED)?;
        let fresh = Wallet::open(&path, &password, None).map_err(|_| {
            anyhow::anyhow!("Incorrect password or wallet unavailable. Review again.")
        })?;
        drop(password);
        let words = fresh.recovery_phrase()?;
        drop(fresh);
        ensure!(market::identity(&words) == r.identity && r.valid(), CHANGED);
        drop(session()?);
        let event = market::sign(&words, r.action.clone()).map_err(anyhow::Error::msg)?;
        drop(words);
        ensure!(event.verify().ok().as_ref() == Some(&r.identity), CHANGED);
        let approved = fingerprint(&event)?;
        let reply = json!({"event":event,"id":event.id()});
        let mut state = session()?;
        ensure!(r.valid(), CHANGED);
        event.action.fresh(now()).map_err(anyhow::Error::msg)?;
        state.approved = Some(approved);
        return Ok(reply);
    }
    if op == "post" {
        let event: Signed = serde_json::from_value(input["event"].take()).context(CHANGED)?;
        return submit_approved(app, &id, generation, &event, send);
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
    use qubiqoin_wallet_core::RecoveryPhrase;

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
            let terms = json!({"kind":"publish","id":"","side":"sell","qbq_qubits":100_000_000,
                "btc_sats":2000,"created":t,"expires":t+3600,"nonce":""});
            handle(&app, "review", json!({"wallet":id,"action":terms})).unwrap()["token"].clone()
        };
        let sign = |token: Value| {
            handle(
                &app,
                "sign",
                json!({"wallet":id,"token":token,"confirmed":true,"password":PW}),
            )
        };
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
        let token = review();
        let reply = sign(token.clone()).unwrap();
        assert!(sign(token).is_err());
        let event: Signed = serde_json::from_value(reply["event"].clone()).unwrap();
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
        assert!(submit_approved(&app, &id, epoch, &event, |_| bail!(OFFLINE)).is_err());
        assert!(submit_approved(&app, &id, epoch, &event, |_| Ok(Value::Null)).is_ok());
        let mut changed = event.clone();
        changed.slh.clear();
        assert_eq!(event.id(), changed.id());
        assert!(submit_approved(&app, &id, epoch, &changed, reject).is_err());

        assert!(app.lock_wallet("test"));
        let path = app.vault.lock().path_of(&id).unwrap();
        app.open_wallet(&id, Wallet::open(&path, PW, None).unwrap())
            .unwrap();
        let next = current(&app, &id, None).unwrap().generation;
        assert_ne!(next, epoch);
        assert!(submit_approved(&app, &id, epoch, &event, reject).is_err());
        assert!(submit_approved(&app, &id, next, &event, reject).is_err());
    }
}
