//! Balance-funded V2 owner locks. Funding is never automatic: the user
//! reviews both fees, signs, saves a return kit and authorizes one deposit.
//! An authenticated local job can list only that exact output and broadcast
//! its already signed self-return. No relay input can choose a payment.
use super::{App, CHANGED, active_words, confirmation, current, locked};
use crate::{app::Session, bitcoin::collateral as btc, plans::collateral as qbq};
use anyhow::{Context, Result, bail, ensure};
use axum::{Json, extract::State, response::Response};
use qubiqoin_core::{Network, now, tx::Transaction};
use qubiqoin_swap::bitcoin::OutPoint;
use qubiqoin_wallet_core::{
    ChainSource, MasterSeed, Wallet,
    file::{self, FileKey, LOCK_MAGIC},
    locked_quote::{HOLD, Terms},
    market::is_hex,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
const BAD: &str = "The recovery file is invalid or belongs to another wallet.";
const BUSY: &str = "Another wallet action is running. Try again shortly.";
const DAY: u64 = 86400;
const LIMIT: usize = 1_000_000;
const MAX_ACTIVE: usize = 32;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Return {
    Bitcoin(btc::Pair),
    Qbq { refund: String, descriptor: String },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    wallet: String,
    // created/expires are review time and review time + agreed lifetime.
    // Listing shifts both by the same amount within the admission window.
    terms: Terms,
    refund_id: String,
    net: u64,
    pair: Return,
    publish: bool,
    listed: Option<Terms>,
    receipt: bool,
    seen: Option<u64>,
    sent: bool,
    returned: Option<u64>,
    warning: Option<String>,
}

impl Job {
    fn ttl(&self) -> u64 {
        self.terms.expires - self.terms.created
    }
    fn deadline(&self) -> u64 {
        let buffer = if self.terms.side == "sell" {
            HOLD
        } else {
            self.ttl() + 1
        };
        self.terms
            .unlock
            .saturating_sub(buffer)
            .min(self.terms.created + DAY)
    }
    fn listing(&self, time: u64) -> Result<Terms> {
        ensure!(
            self.publish
                && self.listed.is_none()
                && self.seen.is_some_and(|d| d >= 6)
                && time >= self.terms.created
                && time < self.deadline(),
            CHANGED
        );
        let terms = Terms {
            created: time,
            expires: time + self.ttl(),
            ..self.terms.clone()
        };
        terms.validate().map_err(anyhow::Error::msg)?;
        Ok(terms)
    }
    fn summary(&self) -> Value {
        json!({"txid":self.terms.txid,"side":self.terms.side,"unlock":self.terms.unlock,
            "amount":if self.terms.side=="buy"{self.terms.btc_sats}else{self.terms.qbq_qubits},
            "refund":self.refund_id,"net":self.net,"deadline":self.deadline(),"confirmations":self.seen,
            "auto_list":self.publish,"quote":self.listed.as_ref().map(Terms::id),"receipt":self.receipt,
            "return_sent":self.sent,"return_depth":self.returned,"warning":self.warning})
    }
    fn validate(&self, w: &Wallet) -> Result<()> {
        let t = &self.terms;
        t.validate().map_err(anyhow::Error::msg)?;
        ensure!(
            w.network() == Network::Mainnet && self.wallet == hex::encode(w.wallet_id()),
            BAD
        );
        match &self.pair {
            Return::Bitcoin(pair) => {
                ensure!(
                    t.side == "buy"
                        && t.vout == 0
                        && t.owner == crate::bitcoin::quote_owner(w.recovery_phrase()?)?,
                    BAD
                );
                pair.validate(&t.owner, t.btc_sats, t.unlock, &t.txid)?;
                ensure!(
                    self.refund_id == pair.refund_txid()?
                        && self.net == t.btc_sats - btc::RETURN_FEE,
                    BAD
                );
            }
            Return::Qbq { refund, .. } => {
                ensure!(t.side == "sell", BAD);
                let tx = decode(refund)?;
                qbq::validate_refund(w, t, &tx)?;
                ensure!(
                    self.refund_id == hex::encode(tx.txid()) && self.net == tx.outputs[0].value(),
                    BAD
                );
            }
        }
        Ok(())
    }
}
fn decode(hex_tx: &str) -> Result<Transaction> {
    let bytes = hex::decode(hex_tx)?;
    let tx = Transaction::from_bytes(&bytes)?;
    ensure!(tx.to_bytes() == bytes, BAD);
    Ok(tx)
}
struct Store {
    dir: PathBuf,
    seed: MasterSeed,
    wallet: String,
}
impl Store {
    fn open(app: &App, id: &str) -> Result<Self> {
        let guard = app.session.lock();
        let w = &guard
            .as_ref()
            .filter(|s| s.id == id)
            .context(CHANGED)?
            .wallet;
        ensure!(w.network() == Network::Mainnet && !w.is_locked(), CHANGED);
        let wallet = hex::encode(w.wallet_id());
        Ok(Self {
            dir: app.dir.join("quote-returns").join(&wallet),
            wallet,
            seed: w.recovery_phrase()?.master_seed(""),
        })
    }
    fn kit(&self, j: &Job) -> Result<Vec<u8>> {
        let mut kit = self.unpack(&self.pack(j)?)?;
        kit.publish = false;
        if let Return::Bitcoin(pair) = &mut kit.pair {
            pair.strip_funding_signature()?;
        }
        self.pack(&kit)
    }
    fn path(&self, txid: &str) -> Result<PathBuf> {
        ensure!(is_hex(txid, 64), BAD);
        Ok(self.dir.join(format!("{txid}.qbqlock")))
    }
    fn pack(&self, j: &Job) -> Result<Vec<u8>> {
        ensure!(j.wallet == self.wallet, BAD);
        let body = Zeroizing::new(serde_json::to_vec(j)?);
        let bytes = FileKey::from_seed(&self.seed)?.seal(LOCK_MAGIC, &body)?;
        ensure!(bytes.len() <= LIMIT, "Recovery file too large.");
        Ok(bytes)
    }
    fn unpack(&self, bytes: &[u8]) -> Result<Job> {
        ensure!(bytes.len() <= LIMIT, BAD);
        let (_, raw) = FileKey::open_with_seed(LOCK_MAGIC, bytes, &self.seed).context(BAD)?;
        let j: Job = serde_json::from_slice(&raw).context(BAD)?;
        ensure!(
            j.wallet == self.wallet && j.terms.validate().is_ok() && is_hex(&j.refund_id, 64),
            BAD
        );
        Ok(j)
    }
    fn read(&self, p: &Path) -> Result<Job> {
        let info = fs::symlink_metadata(p)?;
        ensure!(info.is_file() && info.len() <= LIMIT as u64, BAD);
        let j = self.unpack(&file::read_file(p)?)?;
        ensure!(self.path(&j.terms.txid)? == p, BAD);
        Ok(j)
    }
    fn files(&self) -> Result<Vec<PathBuf>> {
        if !self.dir.try_exists()? {
            return Ok(vec![]);
        }
        let mut v = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let p = entry?.path();
            if p.extension().is_some_and(|e| e == "qbqlock") {
                v.push(p)
            }
        }
        v.sort();
        Ok(v)
    }
    fn jobs(&self) -> Result<Vec<Job>> {
        self.files()?.iter().map(|p| self.read(p)).collect()
    }
    fn save(&self, j: &Job, new: bool) -> Result<()> {
        let bytes = self.pack(j)?;
        let path = self.path(&j.terms.txid)?;
        if new {
            fs::create_dir_all(&self.dir)?;
            file::write_new(&path, &bytes)?;
        } else {
            file::write_atomic(&path, &bytes)?;
        }
        ensure!(
            file::read_file(&path)? == bytes,
            "Could not verify the saved refund."
        );
        Ok(())
    }
}
pub(crate) fn reserved_btc(app: &App, id: &str) -> Result<HashSet<OutPoint>> {
    let mut used = HashSet::new();
    for job in Store::open(app, id)?.jobs()? {
        if let Return::Bitcoin(pair) = job.pair {
            // A provider can lag after an ambiguous broadcast. A reserved input
            // stays excluded even if the address endpoint still reports it.
            if now() < job.terms.unlock && (pair.has_funding_signature()? || job.seen.is_some()) {
                used.extend(pair.inputs()?);
            }
        }
    }
    Ok(used)
}

enum Phase {
    Bitcoin(btc::Plan),
    Qbq(qbq::Review),
    Signed(Box<Job>, Option<Transaction>),
}
pub(super) struct Review {
    phase: Phase,
    wallet: String,
    terms: Terms,
    net: u64,
    token: String,
    at: Instant,
}
impl Review {
    pub(super) fn fresh(&self) -> bool {
        self.at.elapsed() < Duration::from_secs(300) && now().abs_diff(self.terms.created) < 300
    }
}
fn token() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    side: String,
    btc_sats: u64,
    qbq_qubits: u64,
    ttl: u64,
}
impl Draft {
    fn terms(self, owner: String, txid: String, time: u64, unlock: u64) -> Result<Terms> {
        let t = Terms {
            side: self.side,
            owner,
            txid,
            vout: 0,
            created: time,
            expires: time.checked_add(self.ttl).context(CHANGED)?,
            unlock,
            btc_sats: self.btc_sats,
            qbq_qubits: self.qbq_qubits,
        };
        t.validate().map_err(anyhow::Error::msg)?;
        Ok(t)
    }
}
fn selected<T>(
    app: &App,
    id: &str,
    epoch: u64,
    f: impl FnOnce(&mut Session) -> Result<T>,
) -> Result<T> {
    let mut g = app.session.lock();
    let s = g.as_mut().filter(|s| s.id == id).context(CHANGED)?;
    ensure!(
        app.market_session.lock().generation() == epoch
            && !app.signing.is_active()
            && !app.quitting.load(std::sync::atomic::Ordering::SeqCst)
            && !app.updating.load(std::sync::atomic::Ordering::SeqCst),
        CHANGED
    );
    f(s)
}
fn prepare(app: &App, id: &str, epoch: u64, store: &Store, d: Draft) -> Result<Value> {
    current(app, id, Some(epoch))?.funding = None;
    ensure!(
        (600..=30 * DAY).contains(&d.ttl)
            && (2_000..=2_100_000_000_000_000).contains(&d.btc_sats)
            && (100_000..=2_100_000_000_000_000).contains(&d.qbq_qubits),
        "Check the two amounts and lifetime."
    );
    ensure!(
        store
            .jobs()?
            .iter()
            .filter(|j| j.returned.unwrap_or(0) < 6 && (j.seen.is_some() || j.terms.unlock > now()))
            .count()
            < MAX_ACTIVE,
        "Too many active locks."
    );
    locked::observers()?;
    let time = now();
    let (phase, terms, net, plan) = match d.side.as_str() {
        "buy" => {
            let _btc = app.bitcoin_gate.try_lock().context(BUSY)?;
            let owner = crate::bitcoin::quote_owner(active_words(app, id)?)?;
            let unlock = time + DAY + d.ttl;
            let p = btc::Plan::prepare(&owner, d.btc_sats, unlock, &reserved_btc(app, id)?)?;
            let mut view = p.review();
            let t = d.terms(
                owner,
                view["txid"].as_str().context(CHANGED)?.to_owned(),
                time,
                unlock,
            )?;
            let net = view["refund_sats"].as_u64().context(CHANGED)?;
            view["refund_amount"] = json!(net);
            view["destination"] = view["source"].clone();
            (Phase::Bitcoin(p), t, net, view)
        }
        "sell" => {
            let src = app.source().map_err(anyhow::Error::msg)?;
            let p = selected(app, id, epoch, |s| {
                let (_, rates) = crate::plans::prepare(s, Some(&src))?;
                qbq::prepare(&mut s.wallet, d.qbq_qubits, rates.next, time)
            })?;
            let t = d.terms(p.owner.clone(), p.txid.clone(), time, p.unlock)?;
            let net = p.refund_amount;
            let view = serde_json::to_value(&p)?;
            (Phase::Qbq(p), t, net, view)
        }
        _ => bail!(CHANGED),
    };
    let token = token();
    let reply = json!({"token":token,"terms":terms,"plan":plan});
    current(app, id, Some(epoch))?.funding = Some(Review {
        phase,
        terms,
        net,
        wallet: store.wallet.clone(),
        token,
        at: Instant::now(),
    });
    Ok(reply)
}

fn sign(
    app: &App,
    id: &str,
    epoch: u64,
    store: &Store,
    mut r: Review,
    mut input: Value,
) -> Result<Value> {
    let password = confirmation(app, &mut input)?;
    let path = app.vault.lock().path_of(id).context(CHANGED)?;
    let fresh = Wallet::open(&path, &password, None)
        .map_err(|_| anyhow::anyhow!("Incorrect password or wallet unavailable."))?;
    drop(password);
    ensure!(
        fresh.network() == Network::Mainnet
            && hex::encode(fresh.wallet_id()) == r.wallet
            && r.fresh(),
        CHANGED
    );
    let (pair, refund_id, parent) = match r.phase {
        Phase::Bitcoin(p) => {
            let _gate = app.bitcoin_gate.try_lock().context(BUSY)?;
            let reserved = reserved_btc(app, id)?;
            ensure!(!p.inputs().iter().any(|i| reserved.contains(i)), CHANGED);
            let pair = p.sign(fresh.recovery_phrase()?)?;
            let refund = pair.refund_txid()?;
            (Return::Bitcoin(pair), refund, None)
        }
        Phase::Qbq(p) => {
            let src = app.source().map_err(anyhow::Error::msg)?;
            let pair = selected(app, id, epoch, |s| {
                qbq::sign(&mut s.wallet, &src, &p, input["backup"] == true)
            })?;
            ensure!(
                hex::encode(pair.funding.txid()) == r.terms.txid && pair.funding.fee() == p.fee,
                CHANGED
            );
            let refund = hex::encode(pair.refund.txid());
            (
                Return::Qbq {
                    refund: hex::encode(pair.refund.to_bytes()),
                    descriptor: p.descriptor,
                },
                refund,
                Some(pair.funding.tx().clone()),
            )
        }
        Phase::Signed(..) => bail!(CHANGED),
    };
    drop(fresh);
    // The exported copy authorizes recovery only. The ephemeral funding
    // authorization cannot be restored from it, even on the same machine.
    let job = Job {
        wallet: r.wallet.clone(),
        terms: r.terms.clone(),
        pair,
        net: r.net,
        refund_id,
        publish: false,
        listed: None,
        receipt: false,
        seen: None,
        sent: false,
        returned: None,
        warning: None,
    };
    let kit = store.kit(&job)?;
    selected(app, id, epoch, |s| store.unpack(&kit)?.validate(&s.wallet))?;
    r.token = token();
    let reply =
        json!({"token":r.token,"kit":hex::encode(kit),"txid":r.terms.txid,"refund":job.refund_id});
    r.phase = Phase::Signed(Box::new(job), parent);
    ensure!(r.fresh(), CHANGED);
    current(app, id, Some(epoch))?.funding = Some(r);
    Ok(reply)
}
fn commit_qbq(
    app: &App,
    s: &mut Session,
    src: &crate::chain::NodeSource,
    tx: &Transaction,
) -> Result<bool> {
    let verified = s
        .wallet
        .dry_run(tx, src, Some(s.wallet.settings().fee_ceiling))?;
    let id = verified.txid();
    let change = s.wallet.commit(verified);
    if let Err(e) = s.wallet.save() {
        s.wallet.uncommit(&change);
        return Err(e.into());
    }
    let accepted = match src.submit_tx(tx) {
        Ok(ack) => ack == id,
        Err(qubiqoin_wallet_core::SourceError::Rejected(_)) => {
            s.wallet.uncommit(&change);
            s.wallet.save()?;
            let snap = app.snapshot_of(s);
            *app.snapshot.lock() = Some(snap);
            bail!("The local node rejected the transaction.");
        }
        Err(_) => false,
    };
    let snap = app.snapshot_of(s);
    *app.snapshot.lock() = Some(snap);
    Ok(accepted)
}
fn fund(app: &App, id: &str, epoch: u64, store: &Store, r: Review) -> Result<Value> {
    let Phase::Signed(mut job, parent) = r.phase else {
        bail!(CHANGED)
    };
    ensure!(
        job.terms == r.terms && job.wallet == store.wallet && !job.publish,
        CHANGED
    );
    locked::observers()?;
    job.publish = true;
    let valid =
        || r.at.elapsed() < Duration::from_secs(300) && now().abs_diff(r.terms.created) < 300;
    let accepted = match (&job.pair, parent) {
        (Return::Bitcoin(pair), None) => {
            let _gate = app.bitcoin_gate.try_lock().context(BUSY)?;
            let reserved = reserved_btc(app, id)?;
            ensure!(
                !pair.inputs()?.iter().any(|i| reserved.contains(i)),
                CHANGED
            );
            pair.check_inputs()?;
            selected(app, id, epoch, |s| {
                job.validate(&s.wallet)?;
                ensure!(valid(), CHANGED);
                store.save(&job, true)?;
                *app.bitcoin_review.lock() = None;
                Ok(())
            })?;
            pair.broadcast_funding().unwrap_or(false)
        }
        (Return::Qbq { .. }, Some(tx)) => {
            let src = app.source().map_err(anyhow::Error::msg)?;
            selected(app, id, epoch, |s| {
                let (_, rates) = crate::plans::prepare(s, Some(&src))?;
                job.validate(&s.wallet)?;
                ensure!(valid() && hex::encode(tx.txid()) == job.terms.txid, CHANGED);
                s.wallet.check_change_inputs(&tx.inputs)?;
                let verified =
                    s.wallet
                        .dry_run(&tx, &src, Some(s.wallet.settings().fee_ceiling))?;
                ensure!(
                    verified.fee()
                        >= qubiqoin_wallet_core::send::fee_for(tx.encoded_len(), rates.min_relay),
                    "The relay fee changed. Review again."
                );
                store.save(&job, true)?;
                commit_qbq(app, s, &src, &tx)
            })?
        }
        _ => bail!(CHANGED),
    };
    Ok(json!({"txid":job.terms.txid,"accepted":accepted}))
}

fn status(app: &App, id: &str, epoch: u64, store: &Store) -> Result<Value> {
    let mut jobs = vec![];
    let mut unreadable = 0;
    for p in store.files()? {
        match store.read(&p) {
            Ok(j) => jobs.push(j.summary()),
            Err(_) => unreadable += 1,
        }
    }
    let rate = app
        .source()
        .ok()
        .filter(|s| s.mode() == crate::chain::Mode::LocalFullNode)
        .and_then(|s| s.fee_estimate().ok())
        .filter(|r| r.next >= r.min_relay && r.min_relay > 0);
    let max = selected(app, id, epoch, |s| {
        Ok(rate.and_then(|r| qbq::maximum(&s.wallet, r.next).ok()))
    })?;
    Ok(json!({"jobs":jobs,"max_qbq":max,"unreadable":unreadable}))
}
fn restore(app: &App, id: &str, epoch: u64, store: &Store, kit: &str) -> Result<Value> {
    ensure!(kit.len() <= LIMIT * 2, BAD);
    let mut j = store.unpack(&hex::decode(kit).context(BAD)?)?;
    let path = store.path(&j.terms.txid)?;
    let damaged = match fs::symlink_metadata(&path) {
        Ok(info) => {
            ensure!(info.is_file() && info.len() <= LIMIT as u64, BAD);
            let bytes = file::read_file(&path)?;
            ensure!(
                store.unpack(&bytes).is_err(),
                "This deposit is already tracked."
            );
            Some(bytes)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    j.publish = false;
    j.seen = None;
    if let Return::Bitcoin(pair) = &mut j.pair {
        pair.strip_funding_signature()?;
    }
    j.returned = None;
    j.warning = None;
    j.sent = false;
    selected(app, id, epoch, |s| {
        if let Return::Qbq { descriptor, refund } = &j.pair {
            qbq::restore(&mut s.wallet, descriptor, &j.terms, &decode(refund)?)?;
        }
        j.validate(&s.wallet)?;
        if let Some(bytes) = damaged {
            file::write_new(&path.with_extension(format!("damaged-{}", token())), &bytes)?;
            ensure!(file::read_file(&path)? == bytes, CHANGED);
            store.save(&j, false)
        } else {
            store.save(&j, true)
        }
    })?;
    Ok(json!({"ok":true,"txid":j.terms.txid}))
}
fn handle(app: &App, mut input: Value) -> Result<Value> {
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        CHANGED
    );
    let id = input["wallet"].as_str().context(CHANGED)?.to_owned();
    let epoch = current(app, &id, None)?.generation;
    let op = input["op"].as_str().context(CHANGED)?.to_owned();
    let store = Store::open(app, &id)?;
    if op == "status" {
        return status(app, &id, epoch, &store);
    }
    let _guard = app.market_gate.try_lock().context(BUSY)?;
    drop(current(app, &id, Some(epoch))?);
    let state = || current(app, &id, Some(epoch));
    if op == "discard" {
        let mut g = state()?;
        if g.funding
            .as_ref()
            .is_some_and(|r| input["token"] == r.token)
        {
            g.funding = None;
        }
        return Ok(json!({"ok":true}));
    }
    if op == "restore" {
        return restore(app, &id, epoch, &store, input["kit"].as_str().context(BAD)?);
    }
    if matches!(op.as_str(), "stop" | "export" | "recheck") {
        let path = store.path(input["txid"].as_str().context(CHANGED)?)?;
        let mut j = store.read(&path)?;
        drop(state()?);
        if op == "recheck" {
            // A deep reorganization or a changed observation may justify
            // another check. This cannot restart funding or publication.
            ensure!(j.returned.is_some(), CHANGED);
            j.publish = false;
            j.returned = None;
            j.sent = false;
            store.save(&j, false)?;
            return Ok(json!({"ok":true}));
        }
        if op == "stop" {
            ensure!(
                j.listed.is_none(),
                "This quote may already be public. Use Cancel quote."
            );
            j.publish = false;
            store.save(&j, false)?;
            return Ok(json!({"ok":true}));
        }
        j.publish = false;
        return Ok(json!({"kit":hex::encode(store.kit(&j)?)}));
    }
    ensure!(
        app.vault
            .lock()
            .entry(&id)
            .is_some_and(|e| e.backup_confirmed),
        "Confirm your wallet backup in Security before funding."
    );
    ensure!(app.locks_in() != Some(0) && !app.signing.is_active(), BUSY);
    if op == "review" {
        let obj = input.as_object_mut().context(CHANGED)?;
        obj.remove("op");
        obj.remove("wallet");
        return prepare(app, &id, epoch, &store, serde_json::from_value(input)?);
    }
    ensure!(
        input["confirmed"] == true && input["backup"] == true,
        "Save and confirm your recovery backup first."
    );
    let r = state()?.funding.take().context(CHANGED)?;
    ensure!(
        input["token"] == r.token && r.fresh() && r.wallet == store.wallet,
        CHANGED
    );
    match op.as_str() {
        "sign" => sign(app, &id, epoch, &store, r, input),
        "fund" => fund(app, &id, epoch, &store, r),
        _ => bail!(CHANGED),
    }
}
pub(crate) async fn submit(State(app): State<Arc<App>>, Json(input): Json<Value>) -> Response {
    crate::echange::run(move || handle(&app, input)).await
}

pub(crate) fn watch(app: &Arc<App>) {
    if app.network != Network::Mainnet || app.opts.fixture {
        return;
    }
    let weak = Arc::downgrade(app);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(40)).await;
            let Some(app) = weak.upgrade() else { break };
            if app.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            if !app.dir.join("quote-returns").is_dir() {
                continue;
            }
            let _ = tokio::task::spawn_blocking(move || round(&app)).await;
        }
    });
}
fn round(app: &App) -> Result<()> {
    let id = app.active_id().context(CHANGED)?;
    let epoch = current(app, &id, None)?.generation;
    let store = Store::open(app, &id)?;
    let mut paths = store.files()?;
    // Give matured deposits priority over new listings, even on relay failure.
    paths.sort_by_cached_key(|p| store.read(p).map(|j| j.terms.unlock).unwrap_or(0));
    for path in paths {
        if app.locks_in() == Some(0) {
            break;
        }
        drop(current(app, &id, Some(epoch))?);
        let Some(_gate) = app.market_gate.try_lock() else {
            break;
        };
        let Ok(mut j) = store.read(&path) else {
            continue;
        };
        if j.returned.unwrap_or(0) >= 6 {
            continue;
        }
        let prior = j.warning.take();
        if progress(app, &id, epoch, &store, &mut j).is_err() {
            j.warning=Some(if now()>=j.terms.unlock {
                if j.terms.side=="sell" {"Return pending. Check Full DNA, the contract and its fee in Vault."}
                else {"Return pending. Bitcoin median time, fee acceptance or the provider can delay it. Keep the file."}
            } else if j.listed.is_some() {
                "Listing receipt unavailable. Check the book. The return is still scheduled."
            } else {
                "Deposit check pending. Do not fund again. Keep the return file."
            }.into());
        }
        if j.warning != prior {
            let _ = store.save(&j, false);
        }
    }
    Ok(())
}
fn depth(w: &Wallet, txid: &str) -> Option<u64> {
    let tip = w.height()?;
    let hash = crate::chain::parse_hash(txid)?;
    w.state()
        .history
        .iter()
        .find(|row| row.txid == hash && row.height <= tip)
        .map(|row| tip - row.height + 1)
}
fn progress(app: &App, id: &str, epoch: u64, store: &Store, j: &mut Job) -> Result<()> {
    let time = now();
    if !j.publish && j.seen.is_none() && time < j.terms.unlock && j.listed.is_none() {
        // Stopping publication (including a restored kit) need not expose
        // any more address-history queries before return time.
        return Ok(());
    }
    let before = (j.seen, j.returned, j.sent);
    let mature = time >= j.terms.unlock;
    if !mature
        && !j.receipt
        && let Some(terms) = &j.listed
        && terms.expires > time
    {
        if locked::listed(terms)? {
            j.receipt = true;
            store.save(j, false)?;
        }
        return Ok(());
    }
    if !mature && (now() >= j.deadline() || (!j.publish && j.seen.is_some_and(|n| n >= 6))) {
        return Ok(());
    }
    selected(app, id, epoch, |s| j.validate(&s.wallet))?;
    match &j.pair {
        Return::Bitcoin(pair) => {
            if mature {
                if let Ok(d) = pair.confirmations(true) {
                    j.returned = Some(d);
                    j.sent = true;
                } else {
                    j.returned = None;
                    drop(current(app, id, Some(epoch))?);
                    ensure!(pair.broadcast_refund()?, "No return acknowledgment.");
                    j.sent = true;
                }
            } else {
                match pair.confirmations(false) {
                    Ok(d) => j.seen = Some(d),
                    Err(err) => {
                        // An unacknowledged parent may be safely re-announced only
                        // as the originally approved bytes, while matching inputs
                        // are available. Exported kits have no such authority.
                        if j.publish
                            && j.seen.is_none()
                            && time < j.terms.created + 900
                            && pair.has_funding_signature()?
                        {
                            let _gate = app.bitcoin_gate.try_lock().context(BUSY)?;
                            pair.check_inputs()?;
                            drop(current(app, id, Some(epoch))?);
                            if pair.broadcast_funding()? {
                                j.seen = Some(0);
                            } else {
                                return Err(err);
                            }
                        } else {
                            return Err(err);
                        }
                    }
                }
            }
        }
        Return::Qbq { refund, .. } => {
            let src = app.source().map_err(anyhow::Error::msg)?;
            selected(app, id, epoch, |s| {
                j.seen = depth(&s.wallet, &j.terms.txid);
                if !mature {
                    return Ok(());
                }
                let (_, rates) = crate::plans::prepare(s, Some(&src))?;
                j.returned = depth(&s.wallet, &j.refund_id);
                if j.returned.is_some() {
                    j.sent = true;
                    return Ok(());
                }
                if s.wallet.median_time_past() < j.terms.unlock {
                    return Ok(());
                }
                let tx = decode(refund)?;
                let point = tx.inputs[0];
                ensure!(
                    j.terms.qbq_qubits - j.net
                        >= qubiqoin_wallet_core::send::fee_for(tx.encoded_len(), rates.min_relay)
                        && j.net >= s.wallet.dust_threshold(rates.min_relay),
                    "Return needs a new fee."
                );
                ensure!(src.utxo(&point)?.is_some(), CHANGED);
                if let Some(p) = s.wallet.pending().iter().find(|p| {
                    p.status == qubiqoin_wallet_core::state::PendingStatus::Broadcast
                        && p.tx.inputs.contains(&point)
                }) {
                    ensure!(p.tx == tx, CHANGED);
                    j.sent = src.submit_tx(&tx).is_ok_and(|ack| ack == tx.txid());
                } else {
                    j.sent = commit_qbq(app, s, &src, &tx)?;
                }
                Ok(())
            })?;
        }
    }
    if before != (j.seen, j.returned, j.sent) {
        if j.seen.unwrap_or(0) >= 6
            && let Return::Bitcoin(pair) = &mut j.pair
        {
            pair.strip_funding_signature()?;
        }
        store.save(j, false)?;
    }
    if !mature && j.listing(now()).is_ok() {
        let terms = j.listing(now())?;
        let proof = locked::prepare_job(app, id, epoch, terms.clone())?;
        drop(current(app, id, Some(epoch))?);
        // Record exactly one candidate before contacting the relay. A lost
        // response must never cause a duplicate or an extended lifetime.
        j.listed = Some(terms.clone());
        j.publish = false;
        store.save(j, false)?;
        locked::post_job(app, id, epoch, proof)?;
        j.receipt = true;
        store.save(j, false)?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{app::tests::options, proc::testing::FakeLauncher};
    use qubiqoin_swap::bitcoin::{
        self,
        consensus::{deserialize, serialize},
    };
    use qubiqoin_wallet_core::{RecoveryPhrase, locked_quote::Proof};
    use std::cell::RefCell;

    // All chain and relay replies in the end-to-end test are local. Unexpected
    // requests fail here, including attempts to broadcast before backup.
    struct Fixture {
        coin: bitcoin::Transaction,
        posts: Vec<String>,
        quotes: Vec<Terms>,
        depth: u64,
        mtp: u64,
    }
    thread_local! {static FIX:RefCell<Option<Fixture>>=const {RefCell::new(None)};}
    fn fixture<T>(f: impl FnOnce(&mut Fixture) -> T) -> Option<T> {
        FIX.with_borrow_mut(|v| v.as_mut().map(f))
    }
    pub(crate) fn bitcoin(path: &str, raw: &Option<String>) -> Option<Result<Vec<u8>>> {
        fixture(|s| {
            let hash = "ab".repeat(32);
            let prev = s.coin.compute_txid().to_string();
            if path.starts_with("address/") && path.ends_with("/utxo") {
                return Ok(serde_json::to_vec(
                    &json!([{"txid":prev,"vout":0,"value":100000,"status":{"confirmed":true}}]),
                )?);
            }
            if path == format!("tx/{prev}/raw") {
                return Ok(serialize(&s.coin));
            }
            if path == "tx" {
                let tx: bitcoin::Transaction = deserialize(&hex::decode(raw.as_ref().unwrap())?)?;
                let id = tx.compute_txid().to_string();
                s.posts.push(id.clone());
                return Ok(id.into_bytes());
            }
            if path.starts_with("tx/") && path.ends_with("/status") {
                ensure!(
                    s.posts.iter().any(|p| path == format!("tx/{p}/status")),
                    "Unknown transaction."
                );
                return Ok(serde_json::to_vec(
                    &json!({"confirmed":true,"block_height":100,"block_hash":hash}),
                )?);
            }
            if path == "blocks/tip/hash" || path == "block-height/100" {
                return Ok(hash.into_bytes());
            }
            if path == format!("block/{hash}") {
                return Ok(serde_json::to_vec(
                    &json!({"id":hash,"height":99+s.depth,"mediantime":s.mtp}),
                )?);
            }
            panic!("Unexpected fixture path {path}")
        })
    }
    pub(crate) fn relay(proof: Option<&Proof>) -> Option<Result<Vec<u8>>> {
        fixture(|s| {
            let body = if let Some(p) = proof {
                assert_eq!(p.intent.kind, "list");
                assert!(s.depth >= 6);
                s.quotes.push(p.intent.terms.clone());
                json!({"ok":true,"kind":"list","id":p.intent.terms.id(),"settlement":false})
            } else {
                json!({"version":2,"network":"mainnet","pair":"QBQ/BTC","mode":"locked_quotes","settlement":false,
                    "time":now(),"qbq_ready":true,"btc_ready":true,"quotes":[]})
            };
            Ok(serde_json::to_vec(&body)?)
        })
    }
    fn account() -> RecoveryPhrase {
        RecoveryPhrase::from_entropy(&[104; 48])
    }
    fn sample(t: u64) -> Job {
        let pair = btc::test_pair(account(), t + DAY + 3600);
        let terms = Draft {
            side: "buy".into(),
            qbq_qubits: 500_000_000_000,
            btc_sats: 50_000,
            ttl: 3600,
        }
        .terms(
            crate::bitcoin::quote_owner(account()).unwrap(),
            pair.funding_txid().unwrap(),
            t,
            t + DAY + 3600,
        )
        .unwrap();
        Job {
            wallet: "12".repeat(32),
            terms,
            net: 50_000 - btc::RETURN_FEE,
            refund_id: pair.refund_txid().unwrap(),
            pair: Return::Bitcoin(pair),
            publish: true,
            seen: None,
            listed: None,
            receipt: false,
            returned: None,
            sent: false,
            warning: None,
        }
    }
    #[test]
    fn authenticated_recovery_keeps_the_return_only() {
        let dir = tempfile::tempdir().unwrap();
        let j = sample(now());
        let mut store = Store {
            dir: dir.path().to_owned(),
            wallet: j.wallet.clone(),
            seed: account().master_seed(""),
        };
        store.save(&j, true).unwrap();
        assert!(store.save(&j, true).is_err());
        assert!(store.path("../a").is_err());
        let jobs = store.jobs().unwrap();
        assert_eq!(jobs.len(), 1);
        let Return::Bitcoin(pair) = &jobs[0].pair else {
            panic!()
        };
        assert!(pair.has_funding_signature().unwrap());
        let mut file = store.kit(&j).unwrap();
        let saved = store.unpack(&file).unwrap();
        let Return::Bitcoin(pair) = saved.pair else {
            panic!()
        };
        assert!(!saved.publish && !pair.has_funding_signature().unwrap());
        assert_eq!(pair.refund_txid().unwrap(), j.refund_id);
        assert_eq!(j.terms, saved.terms);
        file[80] ^= 1;
        assert!(store.unpack(&file).is_err());
        file[80] ^= 1;
        store.seed = RecoveryPhrase::from_entropy(&[105; 48]).master_seed("");
        assert!(store.unpack(&file).is_err());
    }

    #[test]
    fn listing_cannot_extend_the_review_or_outlive_the_lock() {
        let t = now();
        let mut job = sample(t);
        job.seen = Some(5);
        assert!(job.listing(t + 1).is_err());
        job.seen = Some(6);
        assert_eq!(job.listing(t + 12).unwrap().expires, t + 12 + 3600);
        assert!(job.listing(t - 1).is_err());
        assert!(job.listing(t + DAY - 1).is_err());
        job.publish = false;
        assert!(job.listing(t + 1).is_err());
        job.publish = true;
        job.listed = Some(job.listing(t + 1).unwrap());
        assert!(job.listing(t + 2).is_err());
        let draft = Draft {
            side: "sell".into(),
            btc_sats: 50_000,
            qbq_qubits: 500_000,
            ttl: 30 * DAY,
        };
        job.terms = draft
            .terms("ab".repeat(32), "cd".repeat(32), t, t + 50 * DAY)
            .unwrap();
        job.listed = None;
        assert_eq!(job.listing(t + DAY - 1).unwrap().expires, t + 31 * DAY - 1);
        assert!(job.listing(t + DAY).is_err());
    }
    #[test]
    fn balance_to_backup_to_chain_then_six_blocks_and_restart_recovery() {
        const PW: &str = "disposable-local-funding-test-only";
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        let (entry, wallet) = app
            .vault
            .lock()
            .add(Network::Mainnet, "Test", &account(), PW, 0, true)
            .unwrap();
        let id = entry.id;
        app.open_wallet(&id, wallet).unwrap();
        let key: bitcoin::CompressedPublicKey = crate::bitcoin::quote_owner(account())
            .unwrap()
            .parse()
            .unwrap();
        let address = bitcoin::Address::p2wpkh(&key, bitcoin::Network::Bitcoin);
        let coin = bitcoin::Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![bitcoin::TxIn::default()],
            output: vec![bitcoin::TxOut {
                value: bitcoin::Amount::from_sat(100_000),
                script_pubkey: address.script_pubkey(),
            }],
        };
        FIX.set(Some(Fixture {
            coin,
            posts: vec![],
            quotes: vec![],
            depth: 5,
            mtp: now(),
        }));
        let request = |mut value: Value| {
            value["wallet"] = json!(id);
            handle(&app, value)
        };
        let draft = json!({"op":"review","side":"buy","qbq_qubits":500000000000_u64,"btc_sats":50000,"ttl":30*DAY});
        let first = request(draft.clone()).unwrap();
        let auth = json!({"op":"sign","token":first["token"],"confirmed":true,"backup":true,"password":PW});
        app.market_session.lock().reset();
        assert!(request(auth).is_err());
        let review = request(draft.clone()).unwrap();
        assert_eq!(review["plan"]["fee"], 308);
        assert_eq!(review["plan"]["refund_amount"], 49774);
        let sign = json!({"op":"sign","token":review["token"],"confirmed":true,"backup":true,"password":PW});
        let signed = request(sign.clone()).unwrap();
        let mut submit =
            json!({"op":"fund","token":signed["token"],"backup":false,"confirmed":true});
        assert!(request(submit.clone()).is_err());
        assert!(fixture(|s| s.posts.is_empty()).unwrap());
        submit["backup"] = json!(true);
        assert_eq!(request(submit.clone()).unwrap()["accepted"], true);
        assert!(request(submit).is_err());
        assert!(request(sign).is_err());
        assert!(request(draft).is_err());
        assert_eq!(reserved_btc(&app, &id).unwrap().len(), 1);
        let store = Store::open(&app, &id).unwrap();
        let path = store.path(signed["txid"].as_str().unwrap()).unwrap();
        assert_eq!(
            fixture(|s| s.posts.clone()).unwrap(),
            vec![signed["txid"].as_str().unwrap()]
        );
        app.market_session.lock().reset();
        round(&app).unwrap();
        assert_eq!(store.read(&path).unwrap().seen, Some(5));
        fixture(|s| {
            assert!(s.quotes.is_empty());
            s.depth = 6;
        });
        round(&app).unwrap();
        assert!(store.read(&path).unwrap().receipt);
        round(&app).unwrap();
        fixture(|s| {
            assert_eq!(s.quotes.len(), 1);
            assert_eq!(s.quotes[0].txid, signed["txid"]);
            assert_eq!(s.posts.len(), 1);
        });
        let restore = json!({"op":"restore","kit":signed["kit"]});
        assert!(request(restore.clone()).is_err());
        let mut bad = file::read_file(&path).unwrap();
        bad[69] ^= 1;
        file::write_atomic(&path, &bad).unwrap();
        assert!(store.read(&path).is_err());
        assert!(reserved_btc(&app, &id).is_err());
        request(restore).unwrap();
        let restored = store.read(&path).unwrap();
        assert!(!restored.publish && restored.listed.is_none());
        // Separate already-mature fixture. No wall clock changes or sleeps.
        let mut old = sample(now() - DAY - 3700);
        old.wallet = store.wallet.clone();
        old.publish = false;
        let oldpath = store.path(&old.terms.txid).unwrap();
        store.save(&old, true).unwrap();
        fixture(|s| s.mtp = old.terms.unlock);
        round(&app).unwrap();
        assert!(!store.read(&oldpath).unwrap().sent);
        fixture(|s| s.mtp += 1);
        round(&app).unwrap();
        assert!(store.read(&oldpath).unwrap().sent);
        round(&app).unwrap();
        assert_eq!(store.read(&oldpath).unwrap().returned, Some(6));
        request(json!({"op":"recheck","txid":old.terms.txid})).unwrap();
        round(&app).unwrap();
        assert_eq!(store.read(&oldpath).unwrap().returned, Some(6));
        fixture(|s| {
            assert_eq!(s.posts.len(), 2);
            assert_eq!(s.posts[1], old.refund_id);
            assert_eq!(s.quotes.len(), 1);
        });
        FIX.set(None);
    }
}
