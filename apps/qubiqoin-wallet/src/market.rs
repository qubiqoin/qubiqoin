//! V1 remains cancellation only. Separate V2 messages attest to existing
//! time locks. Neither path authorizes a spend or a cross-chain exchange.
pub(crate) mod funding;
pub(crate) mod locked;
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
    market::{self, Action, Signed},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::Read,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
const CANCEL_ONLY: &str = "Mainnet only accepts cancellation of earlier requests.";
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
    approved: Option<(Ticket, Signed)>,
    locked: locked::Session,
    funding: Option<funding::Review>,
}

impl MarketSession {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.review = None;
        self.approved = None;
        self.locked = locked::Session::default();
        self.funding = None;
    }

    pub(crate) fn review_pending(&self) -> bool {
        self.review.as_ref().is_some_and(Review::valid)
            || self.locked.review_pending()
            || self.funding.as_ref().is_some_and(funding::Review::fresh)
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
// cancellation native and bind retries to the current unlock session.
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
fn remote(path: &str, event: Option<&Signed>, limit: usize) -> Result<Value> {
    if let Some(e) = event {
        ensure!(path.is_empty() && e.action.kind == "cancel", CANCEL_ONLY);
    }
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
        409 => bail!("Cancellation unavailable. Refresh the archive and check the request status."),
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
    ensure!(action.kind == "cancel", CANCEL_ONLY);
    ensure!(action.follows(&p.publish) && p.cancel.is_none(), CHANGED);
    let result = inspect(&action.id, &p, now())?;
    let maker = result["maker"].as_str().context(CHANGED)?.to_string();
    ensure!(
        me == maker || result["taker"].as_str() == Some(me),
        "Only a participant can cancel."
    );
    Ok(maker)
}

fn proof(id: &str) -> Result<Proof> {
    #[cfg(not(test))]
    let data = remote(id, None, 256 * 1024)?;
    #[cfg(test)]
    let data = tests::TEST_PROOF.take().context(OFFLINE)?;
    ensure!(market::is_hex(id, 64), CHANGED);
    serde_json::from_value(data).context(CHANGED)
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
    ensure!(event.action.kind == "cancel", CANCEL_ONLY);
    let ev = event.id();
    let request_id = &event.action.id;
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
    ticket: &Ticket,
    submit: impl FnOnce(&Signed) -> Result<Value>,
) -> Result<Value> {
    ensure!(ticket.action.kind == "cancel", CANCEL_ONLY);
    let event = {
        let state = current(app, id, Some(generation))?;
        let (approved, event) = state.approved.as_ref().context(CHANGED)?;
        ensure!(ticket == approved && ticket.action == event.action, CHANGED);
        event.action.fresh(now()).map_err(anyhow::Error::msg)?;
        event.clone()
    };
    // A missing receipt may be retried with the same signed event. The relay
    // deduplicates its ID. No response can restore a revoked authorization.
    let reply = submit(&event)?;
    drop(current(app, id, Some(generation))?);
    Ok(reply)
}

pub(crate) fn btc_generation(app: &App, id: &str) -> Result<u64> {
    Ok(current(app, id, None)?.generation)
}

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
        // No untrusted HTML, errors or server-controlled links are used.
        return Ok(data);
    }
    if op == "identity" {
        let owner = id_for(app, &id)?;
        drop(session()?);
        return Ok(json!({"owner":owner,"enabled":false}));
    }
    ensure!(op != "presence", CANCEL_ONLY);
    let _guard = app
        .market_gate
        .try_lock()
        .context("Wait for the previous market action.")?;
    if op == "verify" {
        let request = input["id"].as_str().context(CHANGED)?;
        ensure!(market::is_hex(request, 64), "Enter the full request ID.");
        let p = proof(request)?;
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
        "Confirm your backup in Security before cancelling."
    );
    if op == "review" {
        let mut action: Action =
            serde_json::from_value(input["action"].take()).context("Invalid market terms.")?;
        ensure!(action.kind == "cancel", CANCEL_ONLY);
        action.nonce = hex::encode(rand::random::<[u8; 16]>());
        action.fresh(now()).map_err(anyhow::Error::msg)?;
        let me = id_for(app, &id)?;
        let maker = verify_proof(&action, &me, proof(&action.id)?)?;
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
        ensure!(r.action.kind == "cancel", CANCEL_ONLY);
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
        let event_id = event.id();
        state.approved = Some((ticket.clone(), event));
        drop(state);
        return Ok(json!({"event":ticket,"id":event_id,"enabled":false}));
    }
    if op == "post" {
        let ticket: Ticket = serde_json::from_value(input["event"].take()).context(CHANGED)?;
        return submit_approved(app, &id, generation, &ticket, send);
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

    thread_local! {
        pub(super) static TEST_BOARD: std::cell::Cell<Option<Value>> = const { std::cell::Cell::new(None) };
        pub(super) static TEST_PROOF: std::cell::Cell<Option<Value>> = const { std::cell::Cell::new(None) };
    }

    #[test]
    fn only_verified_legacy_cancellations_can_be_reviewed_signed_and_retried() {
        const PW: &str = "disposable-cancellation-test-12345";
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let maker_words = RecoveryPhrase::generate().unwrap();
        let (entry, wallet) = app
            .vault
            .lock()
            .add(Network::Mainnet, "A", &maker_words, PW, 0, true)
            .unwrap();
        let id = entry.id;
        app.open_wallet(&id, wallet).unwrap();
        let generation = btc_generation(&app, &id).unwrap();
        let maker = market::identity(&maker_words);
        let at = now();
        // A legacy fixture signed locally. The desktop cannot issue new publications.
        let publish = market::sign(
            &maker_words,
            Action {
                kind: "publish".into(),
                id: String::new(),
                side: "sell".into(),
                btc_sats: 3000,
                qbq_qubits: 150000,
                created: at,
                expires: at + 3600,
                nonce: "a".repeat(32),
            },
        )
        .unwrap();
        let cancellation = Action {
            kind: "cancel".into(),
            id: publish.id(),
            nonce: "b".repeat(32),
            ..publish.action.clone()
        };
        let matching = Action {
            kind: "match".into(),
            ..cancellation.clone()
        };
        let buyer_words = RecoveryPhrase::generate().unwrap();
        let buyer = market::identity(&buyer_words);
        let matched = market::sign(&buyer_words, matching.clone()).unwrap();
        let archive = || Proof {
            publish: publish.clone(),
            matching: Some(matched.clone()),
            cancel: None,
        };
        let review = |a: &Action| handle(&app, "review", json!({"wallet":id,"action":a}));
        let sign = |token: Value| {
            handle(
                &app,
                "sign",
                json!({"wallet":id,"token":token,"confirmed":true,"password":PW}),
            )
        };
        let reject = |_: &Signed| -> Result<Value> { panic!("No unauthorized submission") };
        let identity = handle(&app, "identity", json!({"wallet":id})).unwrap();
        assert_eq!(identity["enabled"], false);
        assert!(handle(&app, "presence", json!({"wallet":id})).is_err());
        for a in [&publish.action, &matching] {
            assert_eq!(review(a).unwrap_err().to_string(), CANCEL_ONLY);
            assert!(!app.market_session.lock().review_pending());
            let ticket = Ticket {
                token: "unused".into(),
                action: a.clone(),
            };
            assert_eq!(
                submit_approved(&app, &id, generation, &ticket, reject)
                    .unwrap_err()
                    .to_string(),
                CANCEL_ONLY
            );
            // Even an old native review held across a policy change must fail.
            app.market_session.lock().review = Some(Review {
                token: ticket.token.clone(),
                action: a.clone(),
                identity: maker.clone(),
                at: Instant::now(),
            });
            assert_eq!(
                sign(json!(ticket.token)).unwrap_err().to_string(),
                CANCEL_ONLY
            );
            assert!(app.market_session.lock().approved.is_none());
        }
        assert!(verify_proof(&cancellation, &"f".repeat(64), archive()).is_err());
        assert_eq!(
            verify_proof(&cancellation, &buyer, archive()).unwrap(),
            maker
        );
        let mut changed = cancellation.clone();
        changed.btc_sats += 1;
        assert!(verify_proof(&changed, &maker, archive()).is_err());
        let mut corrupt = archive();
        corrupt.publish.slh.clear();
        assert!(verify_proof(&cancellation, &maker, corrupt).is_err());

        TEST_PROOF.set(Some(
            json!({"publish":publish,"matching":null,"cancel":null}),
        ));
        let reply = review(&cancellation).unwrap();
        let token = reply["token"].clone();
        let signed = sign(token.clone()).unwrap();
        assert!(sign(token).is_err());
        assert_eq!(signed["enabled"], false);
        assert_eq!(signed["event"].as_object().unwrap().len(), 2);
        let ticket: Ticket = serde_json::from_value(signed["event"].clone()).unwrap();
        let mut other = ticket.clone();
        other.action.btc_sats += 1;
        assert!(submit_approved(&app, &id, generation, &other, reject).is_err());
        let verify = |event: &Signed| {
            assert_eq!(event.verify().unwrap(), maker);
            assert_eq!(event.action.kind, "cancel");
            assert!(event.action.follows(&publish));
            assert_eq!(signed["id"], event.id());
        };
        assert!(
            submit_approved(&app, &id, generation, &ticket, |event| {
                verify(event);
                bail!(OFFLINE)
            })
            .is_err()
        );
        let receipt = submit_approved(&app, &id, generation, &ticket, |event| {
            verify(event);
            let mut closed = archive();
            closed.cancel = Some(event.clone());
            assert_eq!(
                inspect(&publish.id(), &closed, now()).unwrap()["state"],
                "cancelled"
            );
            assert!(verify_proof(&cancellation, &maker, closed).is_err());
            Ok(json!({"ok":true}))
        })
        .unwrap();
        assert_eq!(receipt["ok"], true);
        assert!(app.lock_wallet("test"));
        let path = app.vault.lock().path_of(&id).unwrap();
        app.open_wallet(&id, Wallet::open(&path, PW, None).unwrap())
            .unwrap();
        let fresh = btc_generation(&app, &id).unwrap();
        assert_ne!(generation, fresh);
        assert!(submit_approved(&app, &id, generation, &ticket, reject).is_err());
        assert!(submit_approved(&app, &id, fresh, &ticket, reject).is_err());
    }
}
