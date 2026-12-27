use qubiqoin_wallet_core::{
    file,
    market::{Signed, is_hex},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const RETAIN: u64 = 86_400;
pub(super) const CANCEL_ONLY: &str =
    "Mainnet is cancellation-only. New requests, matches and check-ins are disabled.";

// Verify outside the book lock, then check policy and journal state under it.
// Callers cannot supply a participant identity independent of the signature.
pub(super) struct Verified {
    event: Signed,
    owner: String,
}

impl Verified {
    pub(super) fn verify(event: Signed) -> Result<Self, &'static str> {
        let owner = event.verify()?;
        Ok(Self { event, owner })
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    pub publish: Signed,
    pub matching: Option<Signed>,
    pub cancel: Option<Signed>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Record {
    proof: Proof,
    published: u64,
    matched: Option<u64>,
    cancelled: Option<u64>,
}

#[derive(Clone)]
struct Entry {
    record: Record,
    maker: String,
    taker: Option<String>,
}

impl Entry {
    fn read(record: Record) -> Result<Self, &'static str> {
        let p = &record.proof;
        let maker = p.publish.verify()?;
        if p.publish.action.kind != "publish" {
            return Err("Bad publication");
        }
        p.publish.action.fresh(record.published)?;
        let mut e = Self {
            maker,
            taker: None,
            record: Record {
                proof: Proof {
                    publish: p.publish.clone(),
                    matching: None,
                    cancel: None,
                },
                published: record.published,
                matched: None,
                cancelled: None,
            },
        };
        for (kind, proof, at) in [
            ("match", &p.matching, record.matched),
            ("cancel", &p.cancel, record.cancelled),
        ] {
            match (proof, at) {
                (None, None) => {}
                (Some(a), Some(t)) if a.action.kind == kind => {
                    let who = a.verify()?;
                    a.action.fresh(t)?;
                    e.apply(a.clone(), who, t)?;
                }
                _ => return Err("Incomplete journal"),
            }
        }
        Ok(e)
    }
    fn state(&self, t: u64) -> &'static str {
        if self.record.cancelled.is_some() {
            "cancelled"
        } else if self.record.proof.publish.action.expires <= t {
            "expired"
        } else if self.taker.is_some() {
            "matched"
        } else {
            "open"
        }
    }
    fn active(&self, now: u64) -> bool {
        matches!(self.state(now), "open" | "matched")
    }
    fn keep(&self, now: u64) -> bool {
        self.record
            .proof
            .publish
            .action
            .expires
            .saturating_add(RETAIN)
            > now
    }
    fn update_time(&self, t: u64) -> u64 {
        let r = &self.record;
        if self.state(t) == "expired" {
            r.proof.publish.action.expires
        } else {
            r.cancelled.or(r.matched).unwrap_or(r.published)
        }
    }
    fn row(&self, id: &str, t: u64) -> Value {
        let a = &self.record.proof.publish.action;
        json!({"id":id,"maker":self.maker,"taker":self.taker,"side":a.side,
          "maker_online_until":null,
          "qbq_qubits":a.qbq_qubits,"btc_sats":a.btc_sats,"created":a.created,
          "expires":a.expires,"state":self.state(t),"updated":self.update_time(t)})
    }
    // Historical matches are reconstructed only by read(). Live admission
    // rejects all non-cancellations before calling this transition.
    fn apply(&mut self, s: Signed, who: String, t: u64) -> Result<(), &'static str> {
        if !s.action.follows(&self.record.proof.publish)
            || !self.active(t)
            || self.update_time(t) > t
        {
            return Err("Terms changed, expired or cancelled. Refresh the market.");
        }
        match s.action.kind.as_str() {
            "match" if who != self.maker && self.taker.is_none() => {
                self.record.proof.matching = Some(s);
                self.taker = Some(who);
                self.record.matched = Some(t);
            }
            "cancel" if who == self.maker || self.taker.as_deref() == Some(who.as_str()) => {
                self.record.proof.cancel = Some(s);
                self.record.cancelled = Some(t);
            }
            _ => return Err("Check the request status and signing account."),
        }
        Ok(())
    }
}

pub(super) struct Book {
    root: PathBuf,
    records: BTreeMap<String, Entry>,
}
impl Book {
    pub fn load(root: &Path, t: u64) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let mut book = Self {
            root: root.to_owned(),
            records: BTreeMap::new(),
        };
        for p in fs::read_dir(root)? {
            let f = p?;
            let name = f.file_name();
            let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".json")) else {
                continue;
            };
            if !is_hex(id, 64) || !f.file_type()?.is_file() || f.metadata()?.len() > 256 * 1024 {
                return Err(io::Error::other("Invalid market store"));
            }
            let r: Record = serde_json::from_slice(&fs::read(f.path())?)?;
            let entry = Entry::read(r).map_err(io::Error::other)?;
            if entry.record.proof.publish.id() != id {
                return Err(io::Error::other("Wrong publication id"));
            }
            if entry.keep(t) {
                book.records.insert(id.to_owned(), entry);
            }
        }
        Ok(book)
    }
    pub fn index(&self, t: u64) -> Value {
        let mut rows: Vec<_> = self.records.iter().filter(|(_, e)| e.keep(t)).collect();
        rows.sort_by_key(|(_, e)| std::cmp::Reverse(e.update_time(t)));
        // Keep old clients' trading lists empty. Only the separate archive
        // can contain legacy open or matched records pending cancellation.
        let mut legacy = Vec::new();
        let mut activity = Vec::new();
        for (id, entry) in rows {
            if entry.active(t) {
                legacy.push(entry.row(id, t));
            } else {
                activity.push(entry.row(id, t));
            }
        }
        json!({"version":1,"network":"mainnet","pair":"QBQ/BTC","time":t,
            "mode":"cancel_only","settlement":false,"price":null,
            "orders":[],"trades":[],"requests":[],"history":[],
            "activity":activity,"legacy_requests":legacy})
    }
    pub fn proof(&self, id: &str, t: u64) -> Option<Proof> {
        self.records
            .get(id)
            .filter(|e| e.keep(t))
            .map(|e| e.record.proof.clone())
    }
    pub fn accept(&mut self, verified: Verified, t: u64) -> Result<Value, &'static str> {
        let Verified { event, owner } = verified;
        // Gate before all acknowledgements, even a previously recorded match.
        if event.action.kind != "cancel" {
            return Err(CANCEL_ONLY);
        }
        let id = event.action.id.clone();
        let existing = self
            .records
            .get(&id)
            .filter(|entry| entry.keep(t))
            .ok_or("Request not found.")?;
        let response = json!({"ok":true,"id":event.id(),"request_id":id});
        if let Some(prior) = &existing.record.proof.cancel {
            // Re-acknowledge only a byte-identical signed cancellation, even
            // if its original freshness window closed after a lost receipt.
            if prior.action == event.action
                && prior.key == event.key
                && prior.ml == event.ml
                && prior.slh == event.slh
            {
                return Ok(response);
            }
            return Err("Request already cancelled.");
        }
        event.action.fresh(t)?;
        let mut entry = existing.clone();
        entry.apply(event, owner, t)?;
        let bytes = serde_json::to_vec(&entry.record).map_err(|_| "Could not save the request.")?;
        file::write_atomic(&self.root.join(format!("{id}.json")), &bytes)
            .map_err(|_| "Could not save the request.")?;
        self.records.insert(id, entry);
        Ok(response)
    }
}

#[cfg(test)]
pub(super) mod fixture {
    use super::*;
    use qubiqoin_wallet_core::{
        RecoveryPhrase,
        market::{Action, sign},
    };

    pub fn follow(publication: &Signed, words: &RecoveryPhrase, kind: &str, at: u64) -> Signed {
        sign(
            words,
            Action {
                kind: kind.into(),
                id: publication.id(),
                created: at,
                ..publication.action.clone()
            },
        )
        .unwrap()
    }

    // Seed the pre-upgrade disk format directly, never via a live policy switch.
    pub fn legacy(
        root: &Path,
        maker: &RecoveryPhrase,
        taker: Option<&RecoveryPhrase>,
        at: u64,
    ) -> Proof {
        let publish = sign(
            maker,
            Action {
                kind: "publish".into(),
                id: String::new(),
                side: "sell".into(),
                qbq_qubits: 100_000_000,
                btc_sats: 20_000,
                created: at,
                expires: at + 30 * 86_400,
                nonce: "ab".repeat(16),
            },
        )
        .unwrap();
        let matching = taker.map(|w| follow(&publish, w, "match", at));
        let record = Record {
            published: at,
            matched: taker.map(|_| at),
            cancelled: None,
            proof: Proof {
                publish,
                matching,
                cancel: None,
            },
        };
        let path = root.join(format!("{}.json", record.proof.publish.id()));
        fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
        record.proof
    }
}

#[cfg(test)]
mod tests {
    use super::{
        fixture::{follow, legacy},
        *,
    };
    use qubiqoin_wallet_core::RecoveryPhrase;

    const T: u64 = 1_800_000_000;

    fn submit(book: &mut Book, event: &Signed, at: u64) -> Result<Value, &'static str> {
        book.accept(Verified::verify(event.clone())?, at)
    }

    #[test]
    fn legacy_only_index_and_proof_retention() {
        let dir = tempfile::tempdir().unwrap();
        let maker = RecoveryPhrase::generate().unwrap();
        let proof = legacy(dir.path(), &maker, None, T);
        let id = proof.publish.id();
        let expires = proof.publish.action.expires;
        let mut book = Book::load(dir.path(), T).unwrap();
        let feed = book.index(T);
        assert_eq!(feed["mode"], "cancel_only");
        assert_eq!(feed["settlement"], false);
        assert!(feed["price"].is_null());
        for field in ["activity", "orders", "trades", "requests", "history"] {
            assert_eq!(feed[field], json!([]));
        }
        let row = &feed["legacy_requests"][0];
        assert_eq!(row["id"], id);
        assert_eq!(row["state"], "open");
        assert_eq!(row["maker_online_until"], Value::Null);
        assert_eq!(row["expires"], expires);
        let expired = book.index(expires);
        assert_eq!(expired["legacy_requests"], json!([]));
        assert_eq!(expired["activity"][0]["state"], "expired");
        let late = follow(&proof.publish, &maker, "cancel", expires - 1);
        assert!(submit(&mut book, &late, expires).is_err());
        assert!(
            book.proof(&id, expires + RETAIN - 1)
                .unwrap()
                .cancel
                .is_none()
        );
        assert!(book.proof(&id, expires + RETAIN).is_none());
        assert_eq!(book.index(expires + RETAIN)["activity"], json!([]));
    }

    #[test]
    fn only_participant_cancellation_can_mutate_the_legacy_journal() {
        let maker = RecoveryPhrase::generate().unwrap();
        let taker = RecoveryPhrase::generate().unwrap();
        let other = RecoveryPhrase::generate().unwrap();
        for (matched, actor) in [(false, &maker), (true, &taker), (true, &maker)] {
            let dir = tempfile::tempdir().unwrap();
            let p = legacy(dir.path(), &maker, matched.then_some(&taker), T);
            let id = p.publish.id();
            let path = dir.path().join(format!("{id}.json"));
            let original = fs::read(&path).unwrap();
            let mut book = Book::load(dir.path(), T).unwrap();
            let matching = p
                .matching
                .unwrap_or_else(|| follow(&p.publish, &taker, "match", T));
            let first_state = if matched { "matched" } else { "open" };
            assert_eq!(book.index(T)["legacy_requests"][0]["state"], first_state);
            for denied in [&p.publish, &matching] {
                assert_eq!(submit(&mut book, denied, T), Err(CANCEL_ONLY));
            }
            let outsider = follow(&p.publish, &other, "cancel", T + 1);
            assert!(submit(&mut book, &outsider, T + 1).is_err());
            let cancel = follow(&p.publish, actor, "cancel", T + 2);
            let mut modified = cancel.clone();
            modified.action.btc_sats += 1;
            let changed = qubiqoin_wallet_core::market::sign(actor, modified.action).unwrap();
            assert!(submit(&mut book, &changed, T + 2).is_err());
            assert_eq!(fs::read(&path).unwrap(), original);

            let receipt = submit(&mut book, &cancel, T + 2).unwrap();
            assert_eq!(receipt["id"], cancel.id());
            let closed = fs::read(&path).unwrap();
            assert_ne!(closed, original);
            let mut reopened = Book::load(dir.path(), T + 200).unwrap();
            assert_eq!(submit(&mut reopened, &cancel, T + 200).unwrap(), receipt);
            let second = follow(&p.publish, actor, "cancel", T + 200);
            assert!(submit(&mut reopened, &second, T + 200).is_err());
            for denied in [&p.publish, &matching] {
                assert_eq!(submit(&mut reopened, denied, T + 201), Err(CANCEL_ONLY));
            }
            let feed = reopened.index(T + 201);
            assert_eq!(feed["legacy_requests"], json!([]));
            assert_eq!(feed["activity"][0]["state"], "cancelled");
            assert!(reopened.proof(&id, T + 201).unwrap().cancel.is_some());
            assert_eq!(fs::read(&path).unwrap(), closed);
        }
    }
}
