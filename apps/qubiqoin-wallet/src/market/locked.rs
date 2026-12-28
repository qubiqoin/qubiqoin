//! Native V2 review and publication. All book rows are relay observations,
//! never payment evidence. An order can refer to one pre-existing output.
//! No transaction signing or broadcast APIs are used in this module.
mod recovery;
use super::{App, CHANGED, URL, active_words, confirmation, current};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::{Query, State},
    response::Response,
};
use qubiqoin_core::{Network, TxOut, now, policy::Policy};
use qubiqoin_wallet_core::{
    Wallet,
    locked_quote::{HOLD, Intent, Proof, Terms},
    market::is_hex,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    sync::Arc,
    time::{Duration, Instant},
};

const OFFLINE: &str = "No fresh deposit checks are available. Refresh the quotes.";
const WRONG: &str = "No matching time lock in the selected wallet.";
const RECEIPT: &str = "No reliable quote receipt. Refresh the book before trying again.";
const MAX_AGE: u64 = 90;

struct Review {
    token: String,
    intent: Intent,
    wallet: [u8; 32],
    started: Instant,
}

impl Review {
    fn fresh(&self) -> bool {
        self.started.elapsed() < Duration::from_secs(75) && self.intent.validate(now()).is_ok()
    }
}

#[derive(Default)]
pub(super) struct Session {
    review: Option<Review>,
    // Only remembered for cancellation in this unlock session. Never
    // count a cached record as verified, available or spendable.
    own: BTreeMap<String, Terms>,
}

impl Session {
    pub(super) fn review_pending(&self) -> bool {
        self.review.as_ref().is_some_and(Review::fresh)
    }
    fn remember(&mut self, t: &Terms) {
        self.own.retain(|_, o| o.expires > now());
        if self.own.len() < 1024 {
            self.own.insert(t.id(), t.clone());
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    confirmations: u64,
    checked_at: u64,
    #[serde(flatten)]
    terms: Terms,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u8,
    network: String,
    pair: String,
    mode: String,
    settlement: bool,
    time: u64,
    qbq_ready: bool,
    btc_ready: bool,
    quotes: Vec<Row>,
}

impl Book {
    fn validate(&self, time: u64) -> Result<()> {
        ensure!(
            self.version == 2
                && self.network == "mainnet"
                && self.pair == "QBQ/BTC"
                && self.mode == "locked_quotes"
                && !self.settlement
                && self.time.abs_diff(time) < MAX_AGE
                && self.quotes.len() <= 1024,
            OFFLINE
        );
        let mut ids = HashSet::new();
        let mut points = HashSet::new();
        for row in &self.quotes {
            let o = &row.terms;
            o.validate().map_err(anyhow::Error::msg)?;
            ensure!(
                row.id == o.id()
                    && ids.insert(&row.id)
                    && points.insert((&o.side, &o.txid, o.vout))
                    && row.confirmations >= 6
                    && row.confirmations <= 9_007_199_254_740_991
                    && row.checked_at <= self.time
                    && self.time - row.checked_at <= 25
                    && row.checked_at.abs_diff(time) < MAX_AGE
                    && o.created <= self.time
                    && o.expires > self.time.max(time)
                    && self.qbq_ready
                    && self.btc_ready,
                OFFLINE
            );
        }
        Ok(())
    }
    fn get(&self, id: &str) -> Result<&Terms> {
        Ok(&self
            .quotes
            .iter()
            .find(|r| r.id == id)
            .context(CHANGED)?
            .terms)
    }
    fn check_action(&self, action: &Intent) -> Result<()> {
        self.validate(now())?;
        let t = &action.terms;
        ensure!(self.qbq_ready && self.btc_ready, OFFLINE);
        match action.kind.as_str() {
            "list" => ensure!(
                !self.quotes.iter().any(|r| r.terms.side == t.side
                    && r.terms.txid == t.txid
                    && r.terms.vout == t.vout),
                "This deposit already has a quote."
            ),
            "reserve" => {
                let other = self.get(&action.counter)?;
                ensure!(
                    self.get(&t.id())? == t
                        && t.side != other.side
                        && t.qbq_qubits == other.qbq_qubits
                        && t.btc_sats == other.btc_sats,
                    "Choose equal whole lots on opposite sides."
                );
            }
            _ => bail!(CHANGED),
        }
        Ok(())
    }
}

fn remote(event: Option<&Proof>, limit: usize) -> Result<Vec<u8>> {
    request(event, limit, "/locked")
}

fn request(event: Option<&Proof>, limit: usize, path: &'static str) -> Result<Vec<u8>> {
    #[cfg(test)]
    if let Some(result) = super::funding::tests::relay(event) {
        return result;
    }
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let req = match event {
        Some(p) => client.post(URL).header("X-QBQ-Wallet", "native-v1").json(p),
        None => client
            .get(format!("{URL}{path}"))
            .header("Cache-Control", "no-cache, no-store"),
    };
    let err = if event.is_some() { RECEIPT } else { OFFLINE };
    let res = req.send().map_err(|_| anyhow::anyhow!(err))?;
    match res.status().as_u16() {
        200 => {}
        409 | 400 => bail!("Quote rejected. Check the deposit, expiry and current book."),
        429 => bail!("Too many requests. Wait a minute and refresh."),
        _ => bail!(err),
    }
    let mut bytes = Vec::new();
    res.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .context(err)?;
    ensure!(bytes.len() <= limit, err);
    Ok(bytes)
}

fn book() -> Result<Book> {
    let board: Book = serde_json::from_slice(&remote(None, 1_500_000)?).context(OFFLINE)?;
    board.validate(now())?;
    Ok(board)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    ok: bool,
    id: String,
    kind: String,
    settlement: bool,
}

fn acknowledge(wire: &[u8], action: &Intent) -> Result<Value> {
    let receipt: Receipt = serde_json::from_slice(wire).context(RECEIPT)?;
    ensure!(
        receipt.ok
            && receipt.kind == action.kind
            && receipt.id == action.terms.id()
            && !receipt.settlement,
        RECEIPT
    );
    Ok(json!({"ok":true,"kind":receipt.kind,"id":receipt.id,"settlement":false}))
}

#[derive(Serialize)]
struct Deposit {
    owner: String,
    txid: String,
    vout: u32,
    qbq_qubits: u64,
    unlock: u64,
    confirmations: u64,
}

struct Local {
    wallet: [u8; 32],
    bitcoin: String,
    sellers: HashSet<(String, u64)>,
    deposits: Vec<Deposit>,
}

impl Local {
    fn read(app: &App, id: &str) -> Result<Self> {
        let bitcoin = crate::bitcoin::quote_owner(active_words(app, id)?)?;
        let session = app.session.lock();
        let wallet = &session
            .as_ref()
            .filter(|s| s.id == id)
            .context(CHANGED)?
            .wallet;
        ensure!(
            wallet.network() == Network::Mainnet && !wallet.is_watch_only() && !wallet.is_locked(),
            CHANGED
        );
        let mut local = Self {
            wallet: wallet.wallet_id(),
            bitcoin,
            sellers: HashSet::new(),
            deposits: Vec::new(),
        };
        let height = wallet.height().unwrap_or_default();
        let time = now();
        for record in wallet
            .contracts()
            .iter()
            .filter(|r| r.backup_confirmed && r.own_keys.len() == 1)
        {
            let key = record.own_keys[0].key_id;
            let policy = Policy::decode(&record.policy)?;
            let Some(unlock) = policy.branch(0).and_then(|b| b.after_time) else {
                continue;
            };
            if Policy::timelock_time(1, &[key], unlock)?.commitment() != record.commitment
                || policy.commitment() != record.commitment
            {
                continue;
            }
            let owner = hex::encode(key);
            local.sellers.insert((owner.clone(), unlock));
            if unlock <= time.max(wallet.median_time_past()) {
                continue;
            }
            for coin in wallet.contract_outputs(&record.commitment) {
                let TxOut::Pay { value, commitment } = &coin.output else {
                    continue;
                };
                if *commitment != record.commitment
                    || coin.reward
                    || coin.height == 0
                    || height.saturating_sub(coin.height) < 5
                    || wallet
                        .pending()
                        .iter()
                        .any(|tx| tx.tx.inputs.contains(&coin.outpoint))
                {
                    continue;
                }
                local.deposits.push(Deposit {
                    owner: owner.clone(),
                    txid: hex::encode(coin.outpoint.txid),
                    vout: coin.outpoint.index,
                    qbq_qubits: *value,
                    unlock,
                    confirmations: height - coin.height + 1,
                });
            }
        }
        Ok(local)
    }
    fn mine(&self, o: &Terms) -> bool {
        if o.side == "buy" {
            o.owner == self.bitcoin
        } else {
            self.sellers.contains(&(o.owner.clone(), o.unlock))
        }
    }
    fn check(&self, action: &Intent) -> Result<()> {
        let o = &action.terms;
        ensure!(self.mine(o), WRONG);
        if o.side == "sell" && action.kind != "cancel" {
            ensure!(
                self.deposits.iter().any(|d| d.owner == o.owner
                    && d.unlock == o.unlock
                    && d.txid == o.txid
                    && d.vout == o.vout
                    && d.qbq_qubits == o.qbq_qubits),
                WRONG
            );
        }
        Ok(())
    }
}

pub(super) fn observers() -> Result<()> {
    let feed = book()?;
    ensure!(feed.qbq_ready && feed.btc_ready, OFFLINE);
    Ok(())
}

/// Only called for terms read from an authenticated, locally approved job.
/// The same local 6-block checks and the same independent relay verification
/// as a manual listing apply. This does not authorize settlement.
pub(super) fn prepare_job(app: &App, id: &str, epoch: u64, terms: Terms) -> Result<Proof> {
    let local = Local::read(app, id)?;
    let action = Intent {
        version: 2,
        kind: "list".into(),
        at: terms.created,
        terms,
        counter: String::new(),
    };
    preflight(&local, &action)?;
    drop(current(app, id, Some(epoch))?);
    let proof = if action.terms.side == "sell" {
        let session = app.session.lock();
        let w = &session
            .as_ref()
            .filter(|s| s.id == id)
            .context(CHANGED)?
            .wallet;
        let proof = w
            .prove_locked_quote(action.clone())
            .map_err(anyhow::Error::msg)?;
        proof.verify_qbq().map_err(anyhow::Error::msg)?;
        proof
    } else {
        crate::bitcoin::prove_locked_quote(active_words(app, id)?, action.clone())?
    };
    ensure!(proof.intent == action && app.locks_in() != Some(0), CHANGED);
    Ok(proof)
}
pub(super) fn listed(terms: &Terms) -> Result<bool> {
    Ok(book()?.get(&terms.id()).is_ok_and(|o| o == terms))
}
pub(super) fn post_job(app: &App, id: &str, epoch: u64, proof: Proof) -> Result<()> {
    let action = &proof.intent;
    action.validate(now()).map_err(anyhow::Error::msg)?;
    current(app, id, Some(epoch))?
        .locked
        .remember(&action.terms);
    acknowledge(&remote(Some(&proof), 4096)?, action)?;
    Ok(())
}

fn generation(app: &App, id: &str) -> Result<u64> {
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        "Use the Mainnet wallet."
    );
    Ok(current(app, id, None)?.generation)
}

fn read(app: &App, id: &str) -> Result<Value> {
    let epoch = generation(app, id)?;
    let board = book()?;
    let local = Local::read(app, id)?;
    board.validate(now())?;
    let mut data = serde_json::to_value(&board)?;
    let mut state = current(app, id, Some(epoch))?;
    for row in &board.quotes {
        if local.mine(&row.terms) {
            state.locked.remember(&row.terms);
        }
    }
    data["owned"] = json!(
        state
            .locked
            .own
            .iter()
            .filter(|(_, o)| o.expires > now())
            .map(|(id, o)| {
                let mut term = json!(o);
                term["id"] = json!(id);
                term
            })
            .collect::<Vec<_>>()
    );
    data["deposits"] = json!(
        local
            .deposits
            .into_iter()
            .filter(|d| d.unlock.saturating_sub(now()) >= HOLD
                && !board.quotes.iter().any(|r| r.terms.side == "sell"
                    && r.terms.txid == d.txid
                    && r.terms.vout == d.vout))
            .collect::<Vec<_>>()
    );
    Ok(data)
}

fn listing(local: &Local, input: &Value, time: u64) -> Result<Terms> {
    let value = |k: &str| input[k].as_u64().context("Enter a whole number of units.");
    let txid = input["txid"]
        .as_str()
        .filter(|v| is_hex(v, 64))
        .context(WRONG)?
        .to_owned();
    let vout = u32::try_from(value("vout")?).context(WRONG)?;
    let side = input["side"].as_str().context(WRONG)?.to_owned();
    let unlock = value("unlock")?;
    let qbq_qubits = value("qbq_qubits")?;
    let owner = match side.as_str() {
        "sell" => local
            .deposits
            .iter()
            .find(|d| {
                d.txid == txid && d.vout == vout && d.qbq_qubits == qbq_qubits && d.unlock == unlock
            })
            .context(WRONG)?
            .owner
            .clone(),
        "buy" => local.bitcoin.clone(),
        _ => bail!(WRONG),
    };
    let expires = time.checked_add(value("ttl")?).context(CHANGED)?;
    ensure!(expires < unlock, "Choose an expiry before the lock opens.");
    let t = Terms {
        side,
        owner,
        txid,
        vout,
        qbq_qubits,
        btc_sats: value("btc_sats")?,
        created: time,
        expires,
        unlock,
    };
    t.validate().map_err(anyhow::Error::msg)?;
    Ok(t)
}

fn preflight(local: &Local, intent: &Intent) -> Result<()> {
    local.check(intent)?;
    intent.validate(now()).map_err(anyhow::Error::msg)?;
    if intent.kind != "cancel" {
        let board = book()?;
        board.check_action(intent)?;
        if intent.kind == "reserve" {
            ensure!(
                !local.mine(board.get(&intent.counter)?),
                "Choose another wallet’s quote."
            );
        }
    }
    intent.validate(now()).map_err(anyhow::Error::msg)
}

fn handle(app: &App, mut input: Value) -> Result<Value> {
    let id = input["wallet"].as_str().context(CHANGED)?.to_owned();
    let epoch = generation(app, &id)?;
    let session = || current(app, &id, Some(epoch));
    let _gate = app
        .market_gate
        .try_lock()
        .context("Wait for the previous market action.")?;
    if input["op"] == "find_vault" || input["op"] == "recover_vault" {
        return recovery::handle(app, &id, epoch, input);
    }
    if input["op"] == "discard" {
        let mut state = session()?;
        if state
            .locked
            .review
            .as_ref()
            .is_some_and(|r| input["token"] == r.token)
        {
            state.locked.review = None;
        }
        return Ok(json!({"ok":true}));
    }
    ensure!(
        app.vault
            .lock()
            .entry(&id)
            .is_some_and(|e| e.backup_confirmed),
        "Confirm your backup in Security before signing."
    );
    if input["op"] == "review" {
        session()?.locked.review = None;
        let local = Local::read(app, &id)?;
        let time = now();
        let kind = input["kind"].as_str().context(CHANGED)?.to_owned();
        let terms = match kind.as_str() {
            "list" => listing(&local, &input, time)?,
            "reserve" | "cancel" => {
                let key = input["id"].as_str().context(CHANGED)?;
                session()?.locked.own.get(key).cloned().context(CHANGED)?
            }
            _ => bail!(CHANGED),
        };
        let counter = if kind == "reserve" {
            input["counter"].as_str().context(CHANGED)?.to_owned()
        } else {
            String::new()
        };
        let intent = Intent {
            kind,
            terms,
            at: time,
            version: 2,
            counter,
        };
        preflight(&local, &intent)?;
        let token = hex::encode(rand::random::<[u8; 32]>());
        let data = json!({"intent":intent,"token":token,"id":intent.terms.id()});
        session()?.locked.review = Some(Review {
            token,
            intent,
            wallet: local.wallet,
            started: Instant::now(),
        });
        return Ok(data);
    }
    ensure!(input["op"] == "confirm", CHANGED);
    let password = confirmation(app, &mut input)?;
    let review = session()?.locked.review.take().context(CHANGED)?;
    ensure!(input["token"] == review.token && review.fresh(), CHANGED);
    let local = Local::read(app, &id)?;
    ensure!(local.wallet == review.wallet, CHANGED);
    let path = app.vault.lock().path_of(&id).context(CHANGED)?;
    let fresh = Wallet::open(&path, &password, None)
        .map_err(|_| anyhow::anyhow!("Incorrect password or wallet unavailable. Review again."))?;
    drop(password);
    ensure!(
        fresh.wallet_id() == local.wallet && fresh.network() == Network::Mainnet && review.fresh(),
        CHANGED
    );
    let action = &review.intent;
    preflight(&local, action)?;
    drop(session()?);
    ensure!(
        review.fresh() && !app.signing.is_active() && app.locks_in() != Some(0),
        CHANGED
    );
    // The native review is single-use. Never accept a digest or a proof from
    // the renderer and never return a reusable signed message to it.
    let proof = if action.terms.side == "sell" {
        let proof = fresh
            .prove_locked_quote(action.clone())
            .map_err(anyhow::Error::msg)?;
        proof.verify_qbq().map_err(anyhow::Error::msg)?;
        proof
    } else {
        crate::bitcoin::prove_locked_quote(fresh.recovery_phrase()?, action.clone())?
    };
    drop(fresh);
    ensure!(
        &proof.intent == action
            && review.fresh()
            && !app.signing.is_active()
            && app.locks_in() != Some(0),
        CHANGED
    );
    {
        let mut state = session()?;
        if action.kind == "list" {
            // A lost receipt may hide an accepted listing. Retain its exact
            // terms for cancellation but never assume the relay accepted it.
            state.locked.remember(&action.terms);
        }
    }
    let result = acknowledge(&remote(Some(&proof), 4096)?, action)?;
    let mut state = session()?;
    if action.kind != "list" {
        state.locked.own.remove(&action.terms.id());
    }
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WalletQuery {
    wallet: String,
}

pub(crate) async fn feed(State(app): State<Arc<App>>, Query(q): Query<WalletQuery>) -> Response {
    crate::echange::run(move || read(&app, &q.wallet)).await
}
pub(crate) async fn submit(State(app): State<Arc<App>>, Json(input): Json<Value>) -> Response {
    crate::echange::run(move || handle(&app, input)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(t: u64) -> Terms {
        Terms {
            side: "sell".into(),
            owner: "33".repeat(32),
            txid: "12".repeat(32),
            vout: 1,
            qbq_qubits: 125_000_000,
            btc_sats: 40_000,
            created: t,
            expires: t + 3600,
            unlock: t + HOLD + 3600,
        }
    }
    fn bid(t: u64) -> Terms {
        Terms {
            side: "buy".into(),
            owner: format!("02{}", "64".repeat(32)),
            txid: "23".repeat(32),
            ..ask(t)
        }
    }
    fn feed_data(t: u64) -> Value {
        let quotes = [ask(t), bid(t)].map(|o| {
            let mut row = json!(o);
            row["id"] = json!(o.id());
            row["confirmations"] = json!(6);
            row["checked_at"] = json!(t);
            row
        });
        json!({"version":2,"mode":"locked_quotes","settlement":false,"time":t,"network":"mainnet",
            "pair":"QBQ/BTC","btc_ready":true,"qbq_ready":true,"quotes":quotes})
    }
    #[test]
    fn book_rejects_stale_mismatches_and_duplicates() {
        let t = now();
        let parse = |data| -> Result<()> { serde_json::from_value::<Book>(data)?.validate(t) };
        parse(feed_data(t)).unwrap();
        for (field, bad) in [
            ("time", json!(t - 90)),
            ("network", json!("devnet")),
            ("settlement", json!(true)),
            ("btc_ready", json!(false)),
            ("qbq_ready", json!(false)),
        ] {
            let mut data = feed_data(t);
            data[field] = bad;
            assert!(parse(data).is_err(), "{field}");
        }
        for (field, bad) in [
            ("checked_at", json!(t - 26)),
            ("checked_at", json!(t + 1)),
            ("confirmations", json!(5)),
            ("btc_sats", json!(45_000)),
            ("vout", json!(4)),
            ("id", json!("c".repeat(64))),
            ("side", json!("buy")),
            ("unknown", json!(true)),
        ] {
            let mut data = feed_data(t);
            data["quotes"][0][field] = bad;
            assert!(parse(data).is_err(), "{field}");
        }
        let mut data = feed_data(t);
        data["quotes"][1] = data["quotes"][0].clone();
        assert!(parse(data).is_err());
    }
    #[test]
    fn reserve_needs_two_listed_opposite_equal_lots() {
        let t = now();
        let mut board: Book = serde_json::from_value(feed_data(t)).unwrap();
        let action = Intent {
            version: 2,
            kind: "reserve".into(),
            terms: ask(t),
            at: t,
            counter: bid(t).id(),
        };
        board.check_action(&action).unwrap();
        let second = &mut board.quotes[1];
        second.terms.qbq_qubits += 1;
        second.id = second.terms.id();
        let changed = Intent {
            counter: second.id.clone(),
            ..action.clone()
        };
        assert!(board.check_action(&changed).is_err());
        assert!(board.check_action(&action).is_err());
        board.quotes.remove(1);
        assert!(board.check_action(&action).is_err());
        let duplicate = Intent {
            kind: "list".into(),
            counter: String::new(),
            ..action
        };
        assert!(board.check_action(&duplicate).is_err());
    }
    #[test]
    fn listing_is_bound_to_local_owner_and_output() {
        let t = now();
        let o = ask(t);
        let local = Local {
            wallet: [1; 32],
            bitcoin: bid(t).owner,
            sellers: HashSet::new(),
            deposits: vec![Deposit {
                owner: o.owner.clone(),
                txid: o.txid.clone(),
                vout: o.vout,
                qbq_qubits: o.qbq_qubits,
                unlock: o.unlock,
                confirmations: 10,
            }],
        };
        let mut form = json!(o);
        form["ttl"] = json!(3600);
        form["owner"] = json!("ff".repeat(32));
        assert_eq!(listing(&local, &form, t).unwrap(), o);
        for (field, bad) in [
            ("txid", json!("09".repeat(32))),
            ("vout", json!(0)),
            ("unlock", json!(o.unlock + 1)),
            ("qbq_qubits", json!(100_000)),
            ("ttl", json!(599)),
            ("ttl", json!(2_592_001)),
        ] {
            let mut wrong = form.clone();
            wrong[field] = bad;
            assert!(listing(&local, &wrong, t).is_err(), "{field}");
        }
    }
    #[test]
    fn receipts_never_indicate_settlement() {
        let t = now();
        let action = Intent {
            version: 2,
            kind: "cancel".into(),
            terms: ask(t),
            at: t,
            counter: String::new(),
        };
        let msg = json!({"ok":true,"id":action.terms.id(),"kind":"cancel","settlement":false});
        acknowledge(&serde_json::to_vec(&msg).unwrap(), &action).unwrap();
        for (field, bad) in [
            ("kind", json!("list")),
            ("id", json!(bid(t).id())),
            ("settlement", json!(true)),
            ("ok", json!(false)),
        ] {
            let mut wrong = msg.clone();
            wrong[field] = bad;
            assert!(
                acknowledge(&serde_json::to_vec(&wrong).unwrap(), &action).is_err(),
                "{field}"
            );
        }
    }
}
