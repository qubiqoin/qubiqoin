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
const MAX_RECORDS: usize = 1_024;
const MAX_ACTIVE: usize = 8;
const MAX_PER_DAY: usize = 32;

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
          "qbq_qubits":a.qbq_qubits,"btc_sats":a.btc_sats,"created":a.created,
          "expires":a.expires,"state":self.state(t),"updated":self.update_time(t)})
    }
    fn seen(&self, event: &str) -> bool {
        let p = &self.record.proof;
        [&p.matching, &p.cancel]
            .iter()
            .any(|a| a.as_ref().is_some_and(|v| v.id() == event))
    }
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
            } else {
                fs::remove_file(f.path())?;
            }
        }
        Ok(book)
    }
    pub fn index(&self, t: u64) -> Value {
        let mut rows: Vec<_> = self.records.iter().filter(|(_, e)| e.keep(t)).collect();
        rows.sort_by_key(|(_, e)| std::cmp::Reverse(e.update_time(t)));
        let requests: Vec<_> = rows
            .iter()
            .filter(|(_, e)| e.active(t))
            .map(|(id, e)| e.row(id, t))
            .collect();
        let activity: Vec<_> = rows.iter().map(|(id, e)| e.row(id, t)).collect();
        // Signatures prove intent only. Never convert a match into a fill or price.
        json!({"version":1,"network":"mainnet","pair":"QBQ/BTC","time":t,"settlement":false,
      "price":null,"orders":[],"trades":[],"requests":requests,"activity":activity})
    }
    pub fn proof(&self, id: &str, t: u64) -> Option<Proof> {
        self.records
            .get(id)
            .filter(|e| e.keep(t))
            .map(|e| e.record.proof.clone())
    }
    pub fn accept(&mut self, s: Signed, who: String, t: u64) -> Result<Value, &'static str> {
        let ev = s.id();
        let is_publish = s.action.kind == "publish";
        let id = if is_publish {
            ev.clone()
        } else {
            s.action.id.clone()
        };
        let response = json!({"ok":true,"id":ev,"request_id":id});
        if let Some(e) = self.records.get(&id)
            && (is_publish || e.seen(&ev))
        {
            return Ok(response);
        }
        s.action.fresh(t)?;
        if s.action.kind != "cancel"
            && self
                .records
                .values()
                .filter(|e| e.active(t) && (e.maker == who || e.taker.as_ref() == Some(&who)))
                .count()
                >= MAX_ACTIVE
        {
            return Err("Close an active request before adding another.");
        }
        let entry = if is_publish {
            self.records.retain(|i, e| {
                e.keep(t) || fs::remove_file(self.root.join(format!("{i}.json"))).is_err()
            });
            if self.records.len() >= MAX_RECORDS
                || self
                    .records
                    .values()
                    .filter(|e| e.maker == who && t.saturating_sub(e.record.published) < 86_400)
                    .count()
                    >= MAX_PER_DAY
            {
                return Err("Publication limit reached. Try again later.");
            }
            Entry {
                maker: who,
                taker: None,
                record: Record {
                    published: t,
                    matched: None,
                    cancelled: None,
                    proof: Proof {
                        publish: s,
                        matching: None,
                        cancel: None,
                    },
                },
            }
        } else {
            let mut e = self.records.get(&id).ok_or("Request not found.")?.clone();
            e.apply(s, who, t)?;
            e
        };
        let bytes = serde_json::to_vec(&entry.record).map_err(|_| "Could not save the request.")?;
        file::write_atomic(&self.root.join(format!("{id}.json")), &bytes)
            .map_err(|_| "Could not save the request.")?;
        self.records.insert(id, entry);
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_wallet_core::{
        RecoveryPhrase,
        market::{Action, sign},
    };
    #[test]
    fn validate_history_reservations_and_replay() {
        let seller = RecoveryPhrase::generate().unwrap();
        let buyer = RecoveryPhrase::generate().unwrap();
        let other = RecoveryPhrase::generate().unwrap();
        let d = tempfile::tempdir().unwrap();
        let t = 1_800_000_000;
        let mut book = Book::load(d.path(), t).unwrap();
        let a = Action {
            kind: "publish".to_string(),
            id: "".to_string(),
            side: "sell".to_string(),
            qbq_qubits: 100_000_000,
            btc_sats: 20000,
            created: t,
            expires: t + 600,
            nonce: "ab".repeat(16),
        };
        let p = sign(&seller, a.clone()).unwrap();
        let id = p.id();
        let do_it = |b: &mut Book, s: &Signed, at| b.accept(s.clone(), s.verify().unwrap(), at);
        let event = |words: &RecoveryPhrase, kind: &str| {
            sign(
                words,
                Action {
                    kind: kind.into(),
                    id: id.clone(),
                    created: t + 1,
                    ..a.clone()
                },
            )
            .unwrap()
        };
        assert!(do_it(&mut book, &p, t + 200).is_err());
        assert_eq!(do_it(&mut book, &p, t).unwrap()["id"], id);
        let m = event(&buyer, "match");
        assert!(do_it(&mut book, &event(&seller, "match"), t + 1).is_err());
        assert!(do_it(&mut book, &event(&other, "cancel"), t + 2).is_err());
        let mut changed = m.action.clone();
        changed.btc_sats += 1;
        assert!(do_it(&mut book, &sign(&buyer, changed).unwrap(), t + 3).is_err());
        assert!(do_it(&mut book, &m, t + 4).is_ok());
        assert!(do_it(&mut book, &event(&other, "match"), t + 5).is_err());
        assert!(do_it(&mut book, &m, t + 8).is_ok());
        assert_eq!(book.index(t + 9)["requests"][0]["state"], "matched");
        assert_eq!(book.index(t + 601)["activity"][0]["state"], "expired");
        assert!(
            book.index(t + 601)["requests"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(do_it(&mut book, &event(&buyer, "cancel"), t + 15).is_ok());
        let mut restored = Book::load(d.path(), t + 60).unwrap();
        assert!(do_it(&mut restored, &p, t + 61).is_ok());
        let data = restored.index(t + 62);
        assert_eq!(data["activity"][0]["state"], "cancelled");
        assert!(
            data["price"].is_null()
                && data["orders"].as_array().unwrap().is_empty()
                && data["trades"].as_array().unwrap().is_empty()
        );
        assert!(restored.proof(&id, t + 62).unwrap().cancel.is_some());
        assert!(
            Book::load(d.path(), t + 100_000)
                .unwrap()
                .records
                .is_empty()
        );
    }
}
