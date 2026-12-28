//! Existing Mainnet owner locks can be monitored, listed and returned.
//! Their scripts cannot settle a trade. Do not fund another one from a
//! ticket, a stale approval, or an unacknowledged parent in the journal.
use super::{App, CHANGED, active_words, confirmation, current, locked};
use crate::{app::Session, bitcoin::collateral as btc, plans::collateral as qbq};
use anyhow::{Context, Result, bail, ensure};
use axum::{Json, extract::State, response::Response};
use qubiqoin_core::{Network, now, tx::Transaction};
use qubiqoin_swap::bitcoin::OutPoint;
use qubiqoin_wallet_core::{
    ChainSource, KeyPath, MasterSeed, Purpose, Wallet,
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
mod recovery;

const BAD: &str = "The recovery file is invalid or belongs to another wallet.";
const BUSY: &str = "Another wallet action is running. Try again shortly.";
const DEPOSITS_PAUSED: &str = "New market deposits are disabled. These locks cannot exchange BTC and QBQ. Existing returns remain available.";
const DAY: u64 = 86400;
const LIMIT: usize = 1_000_000;
const MAX_ACTIVE: usize = 32;

// This is a local spending rule. Neither a relay response nor any wallet
// setting or API parameter is authority to enable a Mainnet deposit.
fn new_deposits_allowed() -> bool {
    #[cfg(test)]
    if tests::simulated_deposits() {
        return true;
    }
    false
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Return {
    Bitcoin(btc::Pair),
    Qbq {
        refund: String,
        descriptor: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner_path: Option<String>,
    },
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
        let owner_path = match &self.pair {
            Return::Qbq { owner_path, .. } => owner_path.as_deref(),
            Return::Bitcoin(_) => None,
        };
        json!({"owner_path":owner_path,"txid":self.terms.txid,"side":self.terms.side,"unlock":self.terms.unlock,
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
        Self::from_wallet(app, w)
    }
    fn from_wallet(app: &App, w: &Wallet) -> Result<Self> {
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
    // The recovery-only copy is never edited by the active job watcher.
    // Its exact on-disk format is the same as "Save another copy".
    fn backups(&self) -> Result<PathBuf> {
        ensure!(is_hex(&self.wallet, 64), BAD);
        let root = self.dir.parent().and_then(Path::parent).context(BAD)?;
        Ok(root.join("quote-backups").join(&self.wallet))
    }
    fn backup(&self, txid: &str, extension: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        ensure!(
            is_hex(txid, 64) && matches!(extension, "qbqlock" | "qbqdesc"),
            BAD
        );
        let dir = self.backups()?;
        let _dirs = recovery::directories(&dir, true)?.context(BAD)?;
        let path = dir.join(format!("QBQ-{txid}.{extension}"));
        // Never replace a previous backup, even on ambiguous submission.
        file::write_new(&path, hex::encode(bytes).as_bytes())?;
        let stored = hex::decode(recovery::read(&path, 2 * LIMIT)?)?;
        ensure!(stored == bytes, "Could not verify the recovery copy.");
        Ok(stored)
    }
    fn backup_descriptor(&self, p: &qbq::Review) -> Result<()> {
        self.descriptor_copy(&p.txid, &p.descriptor, &p.owner_path, false)
    }
    fn descriptor_copy(
        &self,
        txid: &str,
        descriptor: &str,
        owner_path: &str,
        allow_existing: bool,
    ) -> Result<()> {
        ensure!(
            is_hex(txid, 64)
                && (1..=65536).contains(&descriptor.len())
                && (1..=128).contains(&owner_path.len()),
            BAD
        );
        let plain = Zeroizing::new(serde_json::to_vec(&json!({
            "type":"qbq-lock-descriptor-v1","wallet":self.wallet,
            "descriptor":descriptor,"owner_path":owner_path,"txid":txid
        }))?);
        let dir = self.backups()?;
        let _held = recovery::directories(&dir, true)?.context(BAD)?;
        let path = dir.join(format!("QBQ-{txid}.qbqdesc"));
        let bytes = match fs::symlink_metadata(&path) {
            Ok(_) => {
                ensure!(allow_existing, "A descriptor backup already exists.");
                hex::decode(recovery::read(&path, 2 * LIMIT)?)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let sealed = FileKey::from_seed(&self.seed)?.seal(LOCK_MAGIC, &plain)?;
                self.backup(txid, "qbqdesc", &sealed)?
            }
            Err(e) => return Err(e.into()),
        };
        let (_, opened) = FileKey::open_with_seed(LOCK_MAGIC, &bytes, &self.seed)?;
        ensure!(opened.as_slice() == plain.as_slice(), BAD);
        Ok(())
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
        let _dirs = recovery::directories(&self.dir, false)?.context(BAD)?;
        let j = self.unpack(&recovery::read(p, LIMIT)?)?;
        ensure!(self.path(&j.terms.txid)? == p, BAD);
        Ok(j)
    }
    fn files(&self) -> Result<Vec<PathBuf>> {
        let Some(_dirs) = recovery::directories(&self.dir, false)? else {
            return Ok(vec![]);
        };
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
        let _dirs = recovery::directories(&self.dir, true)?.context(BAD)?;
        if new {
            file::write_new(&path, &bytes)?;
        } else {
            recovery::check_file(&path)?;
            file::write_atomic(&path, &bytes)?;
        }
        ensure!(
            recovery::read(&path, LIMIT)? == bytes,
            "Could not verify the saved refund."
        );
        Ok(())
    }
}
/// The caller has verified the owner and policy and holds market_gate.
/// No descriptor import or wallet change is permitted in this step.
pub(super) fn backup_recovered_descriptor(
    app: &App,
    id: &str,
    txid: &str,
    descriptor: &str,
    owner_path: &str,
) -> Result<()> {
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        CHANGED
    );
    let epoch = current(app, id, None)?.generation;
    let store = Store::open(app, id)?;
    selected(app, id, epoch, |_| {
        store.descriptor_copy(txid, descriptor, owner_path, true)
    })
}

/// Vault already holds the selected session. Never take the session lock
/// again here. An unreadable ciphertext alone cannot prove a return exists.
pub(crate) fn tracks_qbq_return(
    app: &App,
    wallet: &Wallet,
    point: &qubiqoin_core::tx::OutPoint,
) -> Result<bool> {
    if app.network != Network::Mainnet || wallet.network() != Network::Mainnet || point.index != 0 {
        return Ok(false);
    }
    let dir = app
        .dir
        .join("quote-returns")
        .join(hex::encode(wallet.wallet_id()));
    let Some(_held) = recovery::directories(&dir, false)? else {
        return Ok(false);
    };
    let txid = hex::encode(point.txid);
    let path = dir.join(format!("{txid}.qbqlock"));
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
        Ok(_) => (),
    }
    let bytes = recovery::read(&path, LIMIT)?;
    let store = Store::from_wallet(app, wallet)?;
    let Ok(job) = store.unpack(&bytes) else {
        return Ok(false);
    };
    Ok(job.terms.txid == txid
        && job.terms.vout == point.index
        && matches!(job.pair, Return::Qbq { .. })
        && job.returned.unwrap_or(0) < 6
        && job.validate(wallet).is_ok())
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
pub(super) fn selected<T>(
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
    ensure!(new_deposits_allowed(), DEPOSITS_PAUSED);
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

fn lock(
    app: &App,
    id: &str,
    epoch: u64,
    store: &Store,
    r: Review,
    mut input: Value,
) -> Result<Value> {
    ensure!(new_deposits_allowed(), DEPOSITS_PAUSED);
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
    locked::observers()?;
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
                // This check is native. A checkbox in the webview is not a backup.
                store
                    .backup_descriptor(&p)
                    .context("Cannot save the QBQ descriptor. No deposit sent.")?;
                qbq::sign(&mut s.wallet, &src, &p, true)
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
                    owner_path: Some(p.owner_path),
                },
                refund,
                Some(pair.funding.tx().clone()),
            )
        }
    };
    drop(fresh);
    // The exported copy authorizes recovery only. The ephemeral funding
    // authorization cannot be restored from it, even on the same machine.
    let mut job = Job {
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
    let saved = store.backup(&job.terms.txid, "qbqlock", &kit)
        .context("Cannot save the signed return. No deposit sent. Check disk space and the original lock ID.")?;
    let recovery = store.unpack(&saved)?;
    ensure!(
        !recovery.publish
            && recovery.listed.is_none()
            && recovery.terms == job.terms
            && recovery.refund_id == job.refund_id,
        BAD
    );
    if let Return::Bitcoin(pair) = &recovery.pair {
        ensure!(!pair.has_funding_signature()?, BAD);
    }
    selected(app, id, epoch, |s| recovery.validate(&s.wallet))?;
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
    Ok(
        json!({"txid":job.terms.txid,"refund":job.refund_id,"accepted":accepted,"backup_saved":true}),
    )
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
    Ok(json!({"jobs":jobs,"max_qbq":max,"unreadable":unreadable,
        "new_deposits":new_deposits_allowed()}))
}
// New encrypted files remember the exact receive path. The descriptor
// alone names only a key ID. Do not scan an arbitrary range from a file.
fn owner_key(path: &str, account: u32, cached: usize) -> Result<KeyPath> {
    let index = path
        .rsplit('/')
        .next()
        .context(BAD)?
        .parse::<u32>()
        .context(BAD)?;
    let key = KeyPath::new(account, Purpose::Receive, index);
    ensure!(key.to_string() == path, BAD);
    ensure!(
        (index as usize) < cached.saturating_add(32),
        "Sync the original wallet through receive path {key} before importing this return."
    );
    Ok(key)
}
fn restore(app: &App, id: &str, epoch: u64, store: &Store, kit: &str) -> Result<Value> {
    ensure!(kit.len() <= LIMIT * 2, BAD);
    let job = store.unpack(&hex::decode(kit).context(BAD)?)?;
    let txid = job.terms.txid.clone();
    ensure!(
        restore_job(app, id, epoch, store, job)?,
        "This deposit is already tracked."
    );
    Ok(json!({"ok":true,"txid":txid}))
}

// Both a manually supplied file and a local copy must pass these checks.
// Callers hold market_gate. A healthy record always wins over a backup.
fn restore_job(app: &App, id: &str, epoch: u64, store: &Store, mut j: Job) -> Result<bool> {
    let path = store.path(&j.terms.txid)?;
    let _dirs = recovery::directories(&store.dir, true)?.context(BAD)?;
    let damaged = match fs::symlink_metadata(&path) {
        Ok(_) => {
            let bytes = recovery::read(&path, LIMIT)?;
            if let Ok(existing) = store.unpack(&bytes) {
                ensure!(existing.terms.txid == j.terms.txid, BAD);
                return Ok(false);
            }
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
        if let Return::Qbq {
            descriptor,
            refund,
            owner_path,
        } = &j.pair
        {
            let refund = decode(refund)?;
            ensure!(
                hex::encode(refund.txid()) == j.refund_id
                    && refund.outputs.first().is_some_and(|o| o.value() == j.net),
                BAD
            );
            if let Some(path) = owner_path {
                let state = s.wallet.state();
                let count = state
                    .keys
                    .iter()
                    .filter(|k| k.path.purpose == Purpose::Receive)
                    .count();
                let key = owner_key(path, state.account, count)?;
                ensure!(hex::encode(s.wallet.key(key)?.key_id) == j.terms.owner, BAD);
            }
            qbq::restore(&mut s.wallet, descriptor, &j.terms, &refund)?;
        }
        j.validate(&s.wallet)?;
        if let Some(bytes) = damaged {
            file::write_new(&path.with_extension(format!("damaged-{}", token())), &bytes)?;
            ensure!(recovery::read(&path, LIMIT)? == bytes, CHANGED);
            store.save(&j, false)
        } else {
            store.save(&j, true)
        }
    })?;
    Ok(true)
}
fn handle(app: &App, mut input: Value) -> Result<Value> {
    ensure!(
        app.network == Network::Mainnet && !app.opts.fixture,
        CHANGED
    );
    // An old WebView can still call review/lock or the retired sign/fund.
    // Reject every non-recovery operation before opening the wallet store.
    let op = input["op"].as_str().context(CHANGED)?.to_owned();
    ensure!(
        matches!(
            op.as_str(),
            "status" | "discard" | "restore" | "stop" | "export" | "recheck" | "recover_local"
        ) || new_deposits_allowed(),
        DEPOSITS_PAUSED
    );
    let id = input["wallet"].as_str().context(CHANGED)?.to_owned();
    let epoch = current(app, &id, None)?.generation;
    let store = Store::open(app, &id)?;
    if op == "status" {
        return status(app, &id, epoch, &store);
    }
    let _guard = app.market_gate.try_lock().context(BUSY)?;
    drop(current(app, &id, Some(epoch))?);
    if op == "recover_local" {
        ensure!(input.as_object().is_some_and(|o| o.len() == 2), BAD);
        return recovery::discover(app, &id, epoch, &store);
    }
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
    // No "sign, then fund" capability can survive in the webview.
    // Reject old calls and bind every approval to the exact review and ID.
    ensure!(
        op == "lock"
            && input["confirmed"] == true
            && input.as_object().is_some_and(|o| o.len() == 6),
        CHANGED
    );
    let r = state()?.funding.take().context(CHANGED)?;
    ensure!(
        input["token"] == r.token
            && input["txid"] == r.terms.txid
            && r.fresh()
            && r.wallet == store.wallet,
        CHANGED
    );
    let txid = r.terms.txid.clone();
    let path = store.path(&txid)?;
    ensure!(!path.try_exists()?, "This deposit is already tracked.");
    match lock(app, &id, epoch, &store, r, input) {
        Ok(result) => Ok(result),
        Err(e) if path.try_exists().is_ok_and(|exists| !exists) => Err(e),
        // The journal is durable before any submission. A failure from
        // that point must not invite the user to create a second payment.
        Err(_) => Ok(json!({"txid":txid,"accepted":false,"backup_saved":true})),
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
            if !app.dir.join("quote-returns").is_dir() && !app.dir.join("quote-backups").is_dir() {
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
    // Recovery is local only. The normal watcher can examine a restored
    // return on the next pass, after the original maturity checks.
    if let Some(_gate) = app.market_gate.try_lock() {
        let _ = recovery::discover(app, &id, epoch, &store);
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
                // A missing provider receipt does not establish whether the
                // parent ever left the old wallet. Observe it without sending
                // it. Keep its original refund and input reservations intact.
                j.seen = Some(pair.confirmations(false)?);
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
        simulate_deposits: bool,
        missing_receipt: bool,
    }
    thread_local! {static FIX:RefCell<Option<Fixture>>=const {RefCell::new(None)};}
    fn fixture<T>(f: impl FnOnce(&mut Fixture) -> T) -> Option<T> {
        FIX.with_borrow_mut(|v| v.as_mut().map(f))
    }
    pub(super) fn simulated_deposits() -> bool {
        fixture(|s| s.simulate_deposits).unwrap_or(false)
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
                    !s.missing_receipt && s.posts.iter().any(|p| path == format!("tx/{p}/status")),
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

    fn local_wallet(dir: &Path) -> Result<(Arc<App>, String, Store)> {
        let app = App::new(options(dir, Network::Mainnet), FakeLauncher::obedient())?;
        let (entry, wallet) = app.vault.lock().add(
            Network::Mainnet,
            "Offline",
            &account(),
            "only-for-a-local-restore-test",
            0,
            true,
        )?;
        app.open_wallet(&entry.id, wallet)
            .map_err(anyhow::Error::msg)?;
        let store = Store::open(&app, &entry.id)?;
        Ok((app, entry.id, store))
    }

    #[test]
    fn local_bitcoin_copy_recovers_missing_and_damaged_jobs_without_relisting() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (app, id, store) = local_wallet(dir.path())?;
        let request = || handle(&app, json!({"op":"recover_local","wallet":id}));
        let report = |r: usize, t: usize, u: usize| json!({"ok":true,"restored":r,"already_tracked":t,"unavailable":u});
        assert_eq!(request()?, report(0, 0, 0));
        let mut job = sample(now());
        job.wallet = store.wallet.clone();
        let kit = store.kit(&job)?;
        let txid = &job.terms.txid;
        let backup = store.backups()?.join(format!("QBQ-{txid}.qbqlock"));
        store.backup(txid, "qbqlock", &kit)?;
        let path = store.path(txid)?;
        assert!(!store.dir.parent().unwrap().exists());
        assert!(
            handle(
                &app,
                json!({"op":"recover_local","wallet":id,"path":backup})
            )
            .is_err()
        );
        assert!(handle(&app, json!({"op":"recover_local","wallet":"other"})).is_err());
        round(&app)?;
        let restored = store.read(&path)?;
        assert!(!restored.publish && restored.listed.is_none() && !restored.sent);
        assert_eq!(restored.refund_id, job.refund_id);
        let Return::Bitcoin(pair) = &restored.pair else {
            panic!()
        };
        assert!(!pair.has_funding_signature()?);
        let healthy = fs::read(&path)?;
        assert_eq!(request()?, report(0, 1, 0));
        assert_eq!(healthy, fs::read(&path)?);

        let damaged = b"corrupted job bytes";
        fs::write(&path, damaged)?;
        assert_eq!(request()?, report(1, 0, 0));
        assert_eq!(restored.refund_id, store.read(&path)?.refund_id);
        let saved: Vec<_> = fs::read_dir(&store.dir)?
            .filter_map(|entry| {
                let p = entry.ok()?.path();
                p.extension()?
                    .to_str()?
                    .starts_with("damaged-")
                    .then_some(p)
            })
            .collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(fs::read(&saved[0])?, damaged);
        assert_eq!(fs::read_to_string(&backup)?, hex::encode(&kit));

        // Wrong name, damaged ciphertext, oversized file and a directory
        // in place of a regular file must never create a watcher job.
        let bad = |c: &str| {
            store
                .backups()
                .unwrap()
                .join(format!("QBQ-{}.qbqlock", c.repeat(32)))
        };
        fs::copy(&backup, bad("31"))?;
        fs::write(bad("32"), "00")?;
        fs::File::create_new(bad("33"))?.set_len(2 * LIMIT as u64 + 1)?;
        fs::create_dir(bad("34"))?;
        fs::write(store.backups()?.join("ignore.qbqlock"), "00")?;
        assert_eq!(request()?, report(0, 1, 4));
        assert_eq!(store.files()?.len(), 1);
        assert!(!new_deposits_allowed());
        Ok(())
    }

    // Prepare a fixture signed over an invented outpoint, with no chain
    // backend or funding transaction. Discovery never signs anything.
    fn qbq_fixture(w: &mut Wallet) -> Result<Job> {
        use qubiqoin_core::{
            consensus::TxContext,
            policy::Policy,
            tx::{OutPoint as Point, TX_VERSION, TxOut},
        };
        use qubiqoin_wallet_core::{
            Psqt, SignOptions,
            descriptor::{Descriptor, Lock},
            psqt::{PsqtInput, PsqtOutput},
        };
        let owner = w.key(KeyPath::new(0, Purpose::Receive, 0))?;
        let time = now();
        let unlock = time + 50 * DAY;
        let point = Point {
            txid: [83; 32],
            index: 0,
        };
        let descriptor = Descriptor::Timelock {
            lock: Lock::Time(unlock),
            k: 1,
            keys: vec![owner.key_id],
        };
        let policy = descriptor.policy()?;
        let amount = 100_000_000;
        let net = amount - 40_000;
        let mut psqt = Psqt::create(
            w.domain(),
            Transaction {
                version: TX_VERSION,
                inputs: vec![point],
                outputs: vec![TxOut::Pay {
                    value: net,
                    commitment: Policy::single(owner.key_id)?.commitment(),
                }],
                witnesses: vec![],
            },
            vec![PsqtInput::new(
                TxOut::Pay {
                    value: amount,
                    commitment: policy.commitment(),
                },
                w.next_height(),
                false,
                policy.encode(),
                0,
            )],
            vec![PsqtOutput::default()],
        )?;
        w.sign_psqt(&mut psqt, &SignOptions::default())?;
        let ctx = TxContext::new(w.params(), w.next_height() + 1, unlock);
        psqt.finalize(&ctx, &psqt.clone().self_view())?;
        let refund = psqt.extract()?;
        Ok(Job {
            wallet: hex::encode(w.wallet_id()),
            terms: Draft {
                side: "sell".into(),
                qbq_qubits: amount,
                btc_sats: 20_000,
                ttl: DAY,
            }
            .terms(
                hex::encode(owner.key_id),
                hex::encode(point.txid),
                time,
                unlock,
            )?,
            net,
            refund_id: hex::encode(refund.txid()),
            pair: Return::Qbq {
                refund: hex::encode(refund.to_bytes()),
                descriptor: descriptor.encode(w.network()),
                owner_path: Some(owner.path.to_string()),
            },
            publish: false,
            seen: None,
            listed: None,
            receipt: false,
            returned: None,
            sent: false,
            warning: None,
        })
    }
    #[test]
    fn local_qbq_recovery_checks_signed_return_and_keeps_descriptor_immutable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (app, id, store) = local_wallet(dir.path())?;
        let mut job = qbq_fixture(&mut app.session.lock().as_mut().unwrap().wallet)?;
        let Return::Qbq {
            descriptor,
            owner_path: Some(key),
            ..
        } = &job.pair
        else {
            panic!()
        };
        let txid = job.terms.txid.clone();
        let backup = store.backups()?.join(format!("QBQ-{txid}.qbqdesc"));
        {
            let _gate = app.market_gate.lock();
            let write = |s: &str| backup_recovered_descriptor(&app, &id, &txid, s, key);
            write(descriptor)?;
            let first = fs::read(&backup)?;
            write(descriptor)?;
            assert!(write("changed").is_err());
            assert_eq!(fs::read(&backup)?, first);
            fs::write(&backup, "invalid")?;
            assert!(write(descriptor).is_err());
            assert_eq!(fs::read(&backup)?, b"invalid");
        }
        let recover = || handle(&app, json!({"op":"recover_local","wallet":id}));
        let path = store.path(&txid)?;
        let good = store.kit(&job)?;
        job.net -= 1;
        store.backup(&txid, "qbqlock", &store.kit(&job)?)?;
        assert_eq!(recover()?["unavailable"], 1);
        assert!(!path.exists());
        assert!(
            app.session
                .lock()
                .as_ref()
                .unwrap()
                .wallet
                .contracts()
                .is_empty()
        );
        let copy = store.backups()?.join(format!("QBQ-{txid}.qbqlock"));
        job.net += 1;
        let Return::Qbq { refund, .. } = &mut job.pair else {
            panic!()
        };
        let mut invalid = decode(refund)?;
        invalid.witnesses[0].auths[0].ml_sig[0] ^= 1;
        *refund = hex::encode(invalid.to_bytes());
        fs::write(&copy, hex::encode(store.kit(&job)?))?;
        assert_eq!(recover()?["unavailable"], 1);
        assert!(!path.exists());
        fs::write(&copy, hex::encode(&good))?;
        assert_eq!(recover()?["restored"], 1);
        let restored = store.read(&path)?;
        assert!(!restored.publish && !restored.sent && restored.listed.is_none());
        assert_eq!(restored.refund_id, job.refund_id);
        let session = app.session.lock();
        let w = &session.as_ref().unwrap().wallet;
        restored.validate(w)?;
        assert!(w.pending().is_empty());
        assert_eq!(w.contracts().len(), 1);
        let mut point = qubiqoin_core::tx::OutPoint {
            txid: [83; 32],
            index: 0,
        };
        assert!(tracks_qbq_return(&app, w, &point)?);
        point.index = 1;
        assert!(!tracks_qbq_return(&app, w, &point)?);
        point.index = 0;
        fs::write(&path, b"damaged")?;
        assert!(!tracks_qbq_return(&app, w, &point)?);
        drop(session);
        assert_eq!(recover()?["restored"], 1);
        assert_eq!(store.read(&path)?.refund_id, job.refund_id);
        Ok(())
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
    fn only_canonical_nearby_receive_paths_can_expand_recovery() {
        let k = KeyPath::new(0, Purpose::Receive, 41);
        assert_eq!(owner_key(&k.to_string(), 0, 10).unwrap(), k);
        assert!(owner_key(&k.to_string(), 0, 9).is_err());
        assert!(owner_key(&k.to_string(), 1, 10).is_err());
        assert!(owner_key(&KeyPath::new(0, Purpose::Change, 1).to_string(), 0, 10).is_err());
        assert!(
            owner_key(
                &KeyPath::new(0, Purpose::Receive, u32::MAX).to_string(),
                0,
                100
            )
            .is_err()
        );
        assert!(owner_key("../1", 0, 20).is_err());
        let old = json!({"Qbq":{"refund":"0123","descriptor":"old"}});
        let pair: Return = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(pair).unwrap(), old);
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
    fn no_new_mainnet_deposits_from_either_side_or_retired_operations() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            options(dir.path(), Network::Mainnet),
            FakeLauncher::obedient(),
        )
        .unwrap();
        assert!(!new_deposits_allowed());
        for side in ["buy", "sell"] {
            for op in ["review", "lock", "sign", "fund", "publish"] {
                let body = json!({"wallet":"test","op":op,"side":side,"confirmed":true,
                    "btc_sats":4143,"qbq_qubits":400000000,"ttl":7*DAY,
                    "new_deposits":true,"settlement":true,"simulate_deposits":true});
                assert_eq!(handle(&app, body).unwrap_err().to_string(), DEPOSITS_PAUSED);
            }
        }
        assert!(!app.dir.join("quote-backups").exists());
        assert!(!app.dir.join("quote-returns").exists());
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
            simulate_deposits: true,
            missing_receipt: false,
        }));
        let request = |mut value: Value| {
            value["wallet"] = json!(id);
            handle(&app, value)
        };
        let draft = json!({"op":"review","side":"buy","qbq_qubits":500000000000_u64,"btc_sats":50000,"ttl":30*DAY});
        let first = request(draft.clone()).unwrap();
        let auth = json!({"op":"lock","token":first["token"],"txid":first["terms"]["txid"],"confirmed":true,"password":PW});
        app.market_session.lock().reset();
        assert!(request(auth).is_err());
        let review = request(draft.clone()).unwrap();
        assert_eq!(review["plan"]["fee"], 308);
        assert_eq!(review["plan"]["refund_amount"], 49774);
        let approval = |v: &Value| json!({"op":"lock","token":v["token"],"txid":v["terms"]["txid"],"confirmed":true,"password":PW});
        let mut wrong = approval(&review);
        wrong["txid"] = json!("11".repeat(32));
        assert!(request(wrong).is_err());
        assert!(request(approval(&review)).is_err());
        let review = request(draft.clone()).unwrap();
        let mut wrong = approval(&review);
        wrong["password"] = json!("incorrect");
        assert!(request(wrong).is_err());
        let backup_dir = app.dir.join("quote-backups");
        fs::write(&backup_dir, b"unavailable").unwrap();
        let review = request(draft.clone()).unwrap();
        assert!(request(approval(&review)).is_err());
        assert!(fixture(|s| s.posts.is_empty()).unwrap());
        assert!(Store::open(&app, &id).unwrap().files().unwrap().is_empty());
        fs::remove_file(&backup_dir).unwrap();
        let review = request(draft.clone()).unwrap();
        let submit = approval(&review);
        // Even an exact, unexpired review with the right password cannot
        // authorize a new payment while owner-only deposits are paused.
        fixture(|s| s.simulate_deposits = false);
        for request_body in [draft.clone(), submit.clone()] {
            assert_eq!(
                request(request_body).unwrap_err().to_string(),
                DEPOSITS_PAUSED
            );
        }
        assert!(!backup_dir.exists());
        fixture(|s| s.simulate_deposits = true);
        for invalid in ["sign", "fund"] {
            let mut legacy = submit.clone();
            legacy["op"] = json!(invalid);
            assert!(request(legacy).is_err());
        }
        assert!(fixture(|s| s.posts.is_empty()).unwrap());
        let signed = request(submit.clone()).unwrap();
        assert_eq!(signed["accepted"], true);
        assert_eq!(signed["backup_saved"], true);
        assert_eq!(signed["txid"], review["terms"]["txid"]);
        assert!(signed.get("kit").is_none() && signed.get("token").is_none());
        assert!(request(submit).is_err());
        assert!(request(draft).is_err());
        assert_eq!(reserved_btc(&app, &id).unwrap().len(), 1);
        let store = Store::open(&app, &id).unwrap();
        let path = store.path(signed["txid"].as_str().unwrap()).unwrap();
        assert_eq!(
            fixture(|s| s.posts.clone()).unwrap(),
            vec![signed["txid"].as_str().unwrap()]
        );
        app.market_session.lock().reset();
        // From this point on use the production pause, even in the mock.
        // A temporarily missing receipt must not re-submit a signed parent.
        fixture(|s| {
            s.simulate_deposits = false;
            s.missing_receipt = true;
        });
        let status = request(json!({"op":"status"})).unwrap();
        assert_eq!(status["new_deposits"], false);
        assert_eq!(status["jobs"][0]["txid"], signed["txid"]);
        round(&app).unwrap();
        assert!(store.read(&path).unwrap().seen.is_none());
        assert_eq!(fixture(|s| s.posts.len()).unwrap(), 1);
        assert_eq!(reserved_btc(&app, &id).unwrap().len(), 1);
        fixture(|s| s.missing_receipt = false);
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
        let file = backup_dir
            .join(&store.wallet)
            .join(format!("QBQ-{}.qbqlock", signed["txid"].as_str().unwrap()));
        let kit = fs::read_to_string(&file).unwrap();
        let recovered = store.unpack(&hex::decode(&kit).unwrap()).unwrap();
        assert!(!recovered.publish);
        assert_eq!(recovered.refund_id, signed["refund"]);
        let Return::Bitcoin(pair) = recovered.pair else {
            panic!()
        };
        assert!(!pair.has_funding_signature().unwrap());
        let restore = json!({"op":"restore","kit":kit});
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
