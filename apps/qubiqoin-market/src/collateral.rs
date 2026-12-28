//! A locked quote is a consent to reserve one existing output. A reservation
//! confers no claim on it. This service has no keys or broadcast endpoint.
mod bitcoin;
mod esplora;
mod journal;
mod qbq;

use crate::now;
use journal::Journal;
use qubiqoin_wallet_core::{
    locked_quote::{Proof, Terms},
    market::is_hex,
};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Check<T> = Result<T, &'static str>;
const DOWN: &str = "Both chain observers must be ready. No funds were moved.";
const STALE: &str = "The observation is stale. Check the chain again.";
const CLOSED: &str = "No new locked quotes are accepted by this relay.";
const MAX_AGE: u64 = 25;

#[derive(Clone)]
struct Evidence {
    tip: String,
    height: u64,
    confirmations: u64,
    mtp: u64,
}
impl Evidence {
    fn validate(&self, o: &Terms, at: u64) -> Check<()> {
        if !is_hex(&self.tip, 64)
            || self.tip.bytes().all(|v| v == b'0')
            || self.height == 0
            || self.confirmations < 6
            || self.confirmations > self.height
            || self.mtp.abs_diff(at) > 7200
            || self.mtp >= o.unlock
            || self.mtp >= o.expires
            || at >= o.expires
        {
            return Err(STALE);
        }
        Ok(())
    }
}
fn authenticate(proof: &Proof) -> Check<()> {
    proof.intent.validate(proof.intent.at)?;
    let o = &proof.intent.terms;
    match o.side.as_str() {
        "sell" => proof.verify_qbq(),
        "buy" if proof.key == o.owner => {
            bitcoin::verify(&o.owner, proof.intent.digest(), &proof.signature)
        }
        _ => Err("Invalid owner proof."),
    }
}
#[derive(Clone, Copy)]
enum Source {
    Hosted,
    Local,
}
struct Nodes {
    local: Client,
    public: Client,
    src: Source,
}
fn client(https: bool) -> io::Result<Client> {
    Client::builder()
        .no_proxy()
        .https_only(https)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(5))
        .user_agent("QBQ-Market/2")
        .build()
        .map_err(io::Error::other)
}
impl Nodes {
    // Construct and drop blocking clients off the Tokio runtime.
    fn new(src: Source) -> io::Result<Self> {
        Ok(Self {
            local: client(false)?,
            public: client(true)?,
            src,
        })
    }
    fn health(&self, cache: &mut esplora::TipCache) -> (bool, bool, Option<String>) {
        let q = qbq::health(&self.local, now()).is_ok();
        match self.src {
            Source::Hosted => {
                let tip = esplora::health(&self.public, now(), cache).ok();
                if tip.is_none() {
                    *cache = esplora::TipCache::default();
                }
                (q, tip.is_some(), tip)
            }
            Source::Local => (q, bitcoin::health(&self.local, now()).is_ok(), None),
        }
    }
    fn check(&self, o: &Terms) -> Check<Evidence> {
        let t = now();
        if o.side == "sell" {
            return qbq::check(&self.local, o, t);
        }
        match self.src {
            Source::Hosted => esplora::check(&self.public, o, t),
            Source::Local => bitcoin::check(&self.local, o, t),
        }
    }
}
#[derive(Default)]
struct Observations {
    health: Option<(Instant, u64, bool, bool)>,
    rows: BTreeMap<String, (Instant, u64, Evidence)>,
    attempted: BTreeMap<String, Instant>,
}
impl Observations {
    fn status(&self, at: u64) -> (bool, bool) {
        match self.health {
            Some((stamp, t, q, b))
                if stamp.elapsed().as_secs() <= MAX_AGE && t <= at && at - t <= MAX_AGE =>
            {
                (q, b)
            }
            _ => (false, false),
        }
    }
}
pub(super) struct Locked {
    source: Option<Source>,
    journal: Mutex<Journal>,
    seen: Mutex<Observations>,
    writer: Mutex<()>,
}
impl Locked {
    pub(super) fn open(root: &Path) -> io::Result<Arc<Self>> {
        let src = match std::env::var("QBQ_MARKET_OBSERVER").as_deref() {
            Ok("esplora") => Some(Source::Hosted),
            Ok("local") => Some(Source::Local),
            Err(std::env::VarError::NotPresent) => None,
            _ => return Err(io::Error::other("Unknown market observer")),
        };
        let book = Arc::new(Self {
            source: src,
            journal: Mutex::new(Journal::open(root)?),
            seen: Mutex::default(),
            writer: Mutex::new(()),
        });
        if let Some(src) = src {
            let this = Arc::downgrade(&book);
            std::thread::Builder::new()
                .name("locked-quotes".to_owned())
                .spawn(move || {
                    let Ok(nodes) = Nodes::new(src) else {
                        return;
                    };
                    let mut cache = esplora::TipCache::default();
                    while let Some(b) = this.upgrade() {
                        let before = Instant::now();
                        b.refresh(&nodes, &mut cache);
                        drop(b);
                        std::thread::sleep(
                            Duration::from_secs(15).saturating_sub(before.elapsed()),
                        );
                    }
                })?;
        }
        Ok(book)
    }
    fn refresh(&self, nodes: &Nodes, cache: &mut esplora::TipCache) {
        let start = Instant::now();
        let at = now();
        let (q, b, tip) = nodes.health(cache);
        if let Ok(mut seen) = self.seen.lock() {
            seen.health = Some((start, at, q, b));
            if !(q && b) {
                seen.rows.clear();
                return;
            }
        }
        let Ok(j) = self.journal.lock() else {
            return;
        };
        let mut active = j.active(now());
        drop(j);
        // Bound each sweep. Stale rows expire even if the worker is stalled.
        if let Ok(mut seen) = self.seen.lock() {
            seen.rows.retain(|k, _| active.iter().any(|o| o.id() == *k));
            seen.attempted
                .retain(|k, _| active.iter().any(|o| o.id() == *k));
            // A confirmed CLTV output cannot be spent on the very same
            // immutable chain tip before maturity. This optimization applies
            // only to display. Admission and reservation always run the full
            // proof including outspend checks against both services.
            active.retain(|o| {
                if let Some((tick, t, ev)) = seen.rows.get_mut(&o.id())
                    && o.side == "buy"
                    && Some(ev.tip.as_str()) == tip.as_deref()
                    && ev.validate(o, at).is_ok()
                {
                    *tick = start;
                    *t = at;
                    return false;
                }
                true
            });
            active.sort_by_key(|o| seen.attempted.get(&o.id()).copied());
        }
        for o in active {
            if start.elapsed().as_secs() >= 12 {
                break;
            }
            let at = now();
            let stamp = Instant::now();
            let check = nodes.check(&o);
            if let Ok(mut seen) = self.seen.lock() {
                seen.rows.remove(&o.id());
                seen.attempted.insert(o.id(), stamp);
                if let Ok(ev) = check
                    && ev.validate(&o, now()).is_ok()
                {
                    seen.rows.insert(o.id(), (stamp, at, ev));
                }
            }
        }
    }
    pub(super) fn status(&self, id: &str) -> Option<Value> {
        if !is_hex(id, 64) {
            return None;
        }
        self.journal.lock().ok()?.status(id, now())
    }
    pub(super) fn recovery(&self) -> Option<Value> {
        self.journal.lock().ok()?.recovery(now())
    }
    pub(super) fn index(&self) -> Value {
        let t = now();
        let mut ready = (false, false);
        let mut rows = vec![];
        if let Ok(j) = self.journal.lock()
            && let Ok(s) = self.seen.lock()
        {
            ready = s.status(t);
            if ready == (true, true) {
                for o in j.active(t) {
                    let id = o.id();
                    if let Some((tick, at, ev)) = s.rows.get(&id)
                        && tick.elapsed().as_secs() <= MAX_AGE
                        && *at <= t
                        && t - *at <= MAX_AGE
                        && ev.validate(&o, t).is_ok()
                    {
                        let mut row = json!(o);
                        row["id"] = json!(id);
                        row["checked_at"] = json!(at);
                        row["confirmations"] = json!(ev.confirmations);
                        rows.push(row);
                    }
                }
            }
        }
        json!({"mode":"locked_quotes","network":"mainnet","pair":"QBQ/BTC","version":2,
            "time":t,"settlement":false,"qbq_ready":ready.0,"btc_ready":ready.1,"quotes":rows})
    }
    pub(super) fn submit(&self, proof: Proof) -> Check<Value> {
        proof.intent.validate(now())?;
        authenticate(&proof)?;
        let id = proof.intent.terms.id();
        let kind = proof.intent.kind.clone();
        let reply = json!({"ok":true,"id":id,"kind":kind,"settlement":false});
        // Do not hold the reader lock across network I/O. Only one write can
        // reach the observers at once. Cancellation never needs an observer.
        let _gate = self
            .writer
            .try_lock()
            .map_err(|_| "Another update is being checked. Retry.")?;
        let (own, other) = {
            let j = self.journal.lock().map_err(|_| CLOSED)?;
            if j.contains(&proof) {
                return Ok(reply);
            }
            j.preflight(&proof, now())?
        };
        let start = Instant::now();
        let at = now();
        let mut updates = Vec::new();
        if kind != "cancel" {
            // Recheck both observers on reservation. The periodic liveness
            // indication alone never admits an output or executes a fill.
            let nodes = Nodes::new(self.source.ok_or(CLOSED)?).map_err(|_| DOWN)?;
            if self.seen.lock().map_err(|_| DOWN)?.status(at) != (true, true) {
                return Err(DOWN);
            }
            for o in [Some(own), other].into_iter().flatten() {
                let stamp = Instant::now();
                let t = now();
                let ev = nodes.check(&o)?;
                ev.validate(&o, now())?;
                updates.push((o, stamp, t, ev));
            }
            if start.elapsed().as_secs() > 20
                || self.seen.lock().map_err(|_| DOWN)?.status(now()) != (true, true)
            {
                return Err(STALE);
            }
        }
        let mut j = self.journal.lock().map_err(|_| CLOSED)?;
        let t = now();
        proof.intent.validate(t)?;
        if at > t || t - at > 20 {
            return Err(STALE);
        }
        for (o, _, _, ev) in &updates {
            ev.validate(o, t)?;
        }
        j.commit(proof, t, &updates)?;
        if let Ok(mut s) = self.seen.lock() {
            for (o, stamp, at, ev) in updates {
                s.rows.insert(o.id(), (stamp, at, ev));
            }
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
