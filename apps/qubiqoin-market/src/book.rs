use crate::history::{History, Sample};
use qubiqoin_wallet_core::{
    file,
    market::{PRESENCE_TTL, Presence, Signed, is_hex},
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
const MAX_RETAINED_PER_MAKER: usize = 64;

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
    // Never serialized to the journal, proof, or daily observations.
    maker_online_until: Option<u64>,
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
            maker_online_until: None,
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
        let online_until = self.maker_online_until.filter(|_| self.active(t));
        json!({"id":id,"maker":self.maker,"taker":self.taker,"side":a.side,
          "maker_online_until":online_until,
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
    history: History,
}
impl Book {
    pub fn load(root: &Path, t: u64) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let mut book = Self {
            root: root.to_owned(),
            records: BTreeMap::new(),
            history: History::load(root),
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
    fn sample(&self, t: u64, fx: Option<&Value>) -> Sample {
        let open = self
            .records
            .values()
            .filter(|e| e.record.published <= t && e.state(t) == "open")
            .map(|e| &e.record.proof.publish.action);
        Sample::observe(t, open, fx)
    }
    pub fn checkpoint(&mut self, t: u64, fx: Option<&Value>) -> Option<History> {
        self.history.checkpoint(self.sample(t, fx))
    }
    pub fn index(&self, t: u64, fx: Option<&Value>) -> Value {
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
      "price":null,"orders":[],"trades":[],"requests":requests,"activity":activity,
      "history":self.history.snapshot(self.sample(t, fx))})
    }
    pub fn proof(&self, id: &str, t: u64) -> Option<Proof> {
        self.records
            .get(id)
            .filter(|e| e.keep(t))
            .map(|e| e.record.proof.clone())
    }
    pub fn presence(
        &mut self,
        pulse: &Presence,
        maker: &str,
        t: u64,
    ) -> Result<Value, &'static str> {
        let until = pulse.deadline(t).ok_or("Stale presence.")?;
        let mut found = false;
        for e in self.records.values_mut() {
            if e.maker == maker && e.active(t) && e.record.published <= pulse.presence {
                e.maker_online_until = e.maker_online_until.max(Some(until));
                found = true;
            }
        }
        if !found {
            return Err("No active maker request.");
        }
        Ok(json!({"ok":true,"maker":maker,"maker_online_until":until}))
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
            // A maker could otherwise cycle through cancelled month-long
            // publications and consume almost the entire journal by itself.
            let publications = self
                .records
                .values()
                .filter(|e| e.maker == who && e.keep(t));
            if publications.clone().count() >= MAX_RETAINED_PER_MAKER {
                return Err(
                    "64 retained publications. A slot opens 24 hours after the original expiry.",
                );
            }
            if self.records.len() >= MAX_RECORDS
                || publications
                    .filter(|e| t.saturating_sub(e.record.published) < 86_400)
                    .count()
                    >= MAX_PER_DAY
            {
                return Err("Publication limit reached. Try again later.");
            }
            Entry {
                maker: who,
                taker: None,
                maker_online_until: None,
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
            // Only new matches require a current, signed maker check-in.
            // Recheck under the book lock, including after a restart (unknown)
            // or clock rollback (a check-in now in the future). Journal replay,
            // exact retries above and participant cancellations remain available.
            if s.action.kind == "match"
                && e.maker_online_until
                    .is_none_or(|until| t >= until || until - t > PRESENCE_TTL)
            {
                return Err("Maker availability unconfirmed. Wait for a fresh check-in.");
            }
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
    fn retained_limit_is_maker_scoped_and_does_not_block_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let t = 1_800_000_000;
        let mut book = Book::load(dir.path(), t).unwrap();
        let seller = RecoveryPhrase::generate().unwrap();
        let action = Action {
            kind: "publish".into(),
            id: String::new(),
            side: "buy".into(),
            qbq_qubits: 200_000_000,
            btc_sats: 5000,
            created: t,
            expires: t + 30 * 86_400,
            nonce: "de".repeat(16),
        };
        let publish = sign(&seller, action.clone()).unwrap();
        let maker = publish.verify().unwrap();
        // Seed prior cancelled entries directly to avoid signing 63 pairs.
        // None count against the active or rolling 24-hour limits.
        let mut old = Entry::read(Record {
            published: t,
            matched: None,
            cancelled: None,
            proof: Proof {
                publish: publish.clone(),
                matching: None,
                cancel: None,
            },
        })
        .unwrap();
        old.record.published = t - 2 * 86_400;
        old.record.cancelled = Some(t - 86_400);
        for i in 1..MAX_RETAINED_PER_MAKER {
            book.records.insert(format!("{i:064x}"), old.clone());
        }
        let id = publish.id();
        book.accept(publish.clone(), maker.clone(), t).unwrap();
        // Repeated delivery of the last publication is idempotent.
        book.accept(publish, maker.clone(), t).unwrap();
        let cancel = sign(
            &seller,
            Action {
                kind: "cancel".into(),
                id: id.clone(),
                created: t + 1,
                ..action.clone()
            },
        )
        .unwrap();
        book.accept(cancel, maker.clone(), t + 1).unwrap();
        assert!(book.proof(&id, t + 2).unwrap().cancel.is_some());
        let next = sign(
            &seller,
            Action {
                nonce: "ea".repeat(16),
                ..action.clone()
            },
        )
        .unwrap();
        assert!(
            book.accept(next.clone(), maker.clone(), t + 2)
                .unwrap_err()
                .contains("retained")
        );
        let other = sign(&RecoveryPhrase::generate().unwrap(), action).unwrap();
        let owner = other.verify().unwrap();
        book.accept(other, owner, t + 2).unwrap();
        assert_eq!(book.records.len(), MAX_RETAINED_PER_MAKER + 1);
        // The original expiry, plus retention, frees a slot.
        let key = format!("{:064x}", 1);
        book.records
            .get_mut(&key)
            .unwrap()
            .record
            .proof
            .publish
            .action
            .expires = t + 3 - RETAIN;
        fs::write(dir.path().join(format!("{key}.json")), b"").unwrap();
        book.accept(next, maker, t + 3).unwrap();
        assert!(!book.records.contains_key(&key));
    }

    #[test]
    fn month_terms_survive_restart_and_expire_without_extending_proof_retention() {
        const DAY: u64 = 86_400;
        let seller = RecoveryPhrase::generate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let t = 1_800_000_000;
        let expires = t + 30 * DAY;
        let publish = sign(
            &seller,
            Action {
                kind: "publish".into(),
                id: String::new(),
                side: "sell".into(),
                qbq_qubits: 550_000_000,
                btc_sats: 32_000,
                created: t,
                expires,
                nonce: "ac".repeat(16),
            },
        )
        .unwrap();
        let id = publish.id();
        let maker = publish.verify().unwrap();
        let mut book = Book::load(dir.path(), t).unwrap();
        book.accept(publish.clone(), maker.clone(), t).unwrap();
        let observed = book.checkpoint(t, None).unwrap();
        assert!(observed.persist(dir.path()));

        let mut restored = Book::load(dir.path(), expires - 1).unwrap();
        let data = restored.index(expires - 1, None);
        assert_eq!(data["requests"][0]["expires"], expires);
        assert_eq!(data["history"][0]["ask"]["btc_sats"], 32_000);
        let expired = restored.index(expires, None);
        assert_eq!(expired["activity"][0]["state"], "expired");
        assert!(expired["history"][0]["ask"].is_null());
        assert!(restored.proof(&id, expires + DAY - 1).is_some());
        assert!(restored.proof(&id, expires + DAY).is_none());

        let cancel = sign(
            &seller,
            Action {
                kind: "cancel".into(),
                id: id.clone(),
                created: t + 12 * DAY,
                ..publish.action.clone()
            },
        )
        .unwrap();
        restored
            .accept(cancel, maker.clone(), t + 12 * DAY)
            .unwrap();
        let mut reopened = Book::load(dir.path(), expires - 1).unwrap();
        reopened.accept(publish, maker, expires - 1).unwrap();
        let final_data = reopened.index(expires - 1, None);
        assert_eq!(final_data["activity"][0]["state"], "cancelled");
        assert!(final_data["history"][0]["ask"].is_null());
        assert!(final_data["price"].is_null() && final_data["trades"] == json!([]));
    }

    #[test]
    fn a_maker_check_in_renews_only_existing_lots_and_leaves_their_terms_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let t = 1_800_000_000;
        let mut book = Book::load(dir.path(), t).unwrap();
        let seller = RecoveryPhrase::generate().unwrap();
        let lot = |start| {
            sign(
                &seller,
                Action {
                    kind: "publish".into(),
                    side: "sell".into(),
                    id: String::new(),
                    qbq_qubits: 100_000_000,
                    btc_sats: 20_000,
                    created: start,
                    expires: start + 3600,
                    nonce: "ab".repeat(16),
                },
            )
            .unwrap()
        };
        let first = lot(t);
        let second = lot(t + 2);
        let maker = first.verify().unwrap();
        book.accept(first.clone(), maker.clone(), t).unwrap();
        let early = Presence::sign(&seller, t + 1).unwrap();
        book.accept(second.clone(), second.verify().unwrap(), t + 2)
            .unwrap();
        let proof = |id: &str| fs::read(dir.path().join(format!("{id}.json"))).unwrap();
        let originals = [proof(&first.id()), proof(&second.id())];

        // A delayed check-in cannot make a later publication look online.
        book.presence(&early, &early.verify().unwrap(), t + 3)
            .unwrap();
        assert_eq!(
            book.records[&first.id()].maker_online_until,
            early.deadline(t + 3)
        );
        assert_eq!(book.records[&second.id()].maker_online_until, None);

        let renewed = Presence::sign(&seller, t + 4).unwrap();
        book.presence(&renewed, &renewed.verify().unwrap(), t + 4)
            .unwrap();
        // An out-of-order receipt cannot shorten the latest deadline.
        book.presence(&early, &maker, t + 5).unwrap();
        let end = renewed.deadline(t + 5).unwrap();
        for id in [first.id(), second.id()] {
            assert_eq!(book.records[&id].maker_online_until, Some(end));
        }
        assert_eq!(originals, [proof(&first.id()), proof(&second.id())]);
        let cancel = sign(
            &seller,
            Action {
                kind: "cancel".into(),
                id: first.id(),
                created: t + 6,
                ..first.action.clone()
            },
        )
        .unwrap();
        book.accept(cancel, maker.clone(), t + 6).unwrap();
        drop(book);
        let mut reopened = Book::load(dir.path(), t + 7).unwrap();
        let pulse = Presence::sign(&seller, t + 8).unwrap();
        reopened.presence(&pulse, &maker, t + 8).unwrap();
        let feed = reopened.index(t + 8, None);
        assert_eq!(feed["requests"].as_array().unwrap().len(), 1);
        assert_eq!(feed["requests"][0]["id"], second.id());
        assert_eq!(
            feed["requests"][0]["maker_online_until"],
            pulse.deadline(t + 8).unwrap()
        );
        assert_eq!(reopened.records[&first.id()].state(t + 8), "cancelled");
        assert_eq!(reopened.records[&first.id()].maker_online_until, None);
        assert_eq!(proof(&second.id()), originals[1]);
        assert_eq!(feed["settlement"], false);
        assert!(feed["trades"].as_array().unwrap().is_empty());
        assert!(feed["price"].is_null());
    }

    #[test]
    fn offline_maker_cannot_be_matched_but_either_party_can_exit_after_interruption() {
        let dir = tempfile::tempdir().unwrap();
        let t = 1_800_000_000;
        let seller = RecoveryPhrase::generate().unwrap();
        let buyer = RecoveryPhrase::generate().unwrap();
        let mut book = Book::load(dir.path(), t).unwrap();
        let send = |b: &mut Book, e: &Signed, at| b.accept(e.clone(), e.verify().unwrap(), at);
        let pulse = |b: &mut Book, at| {
            let p = Presence::sign(&seller, at).unwrap();
            b.presence(&p, &p.verify().unwrap(), at).unwrap();
            p.deadline(at).unwrap()
        };
        for i in 0..3 {
            let start = t + i * 1000;
            let a = Action {
                kind: "publish".into(),
                id: String::new(),
                side: "sell".into(),
                qbq_qubits: 100_000_000,
                btc_sats: 20000,
                created: start,
                expires: start + 3600,
                nonce: "ae".repeat(16),
            };
            let offer = sign(&seller, a.clone()).unwrap();
            send(&mut book, &offer, start).unwrap();
            let id = offer.id();
            let event = |words: &RecoveryPhrase, kind: &str, at| {
                sign(
                    words,
                    Action {
                        kind: kind.into(),
                        id: id.clone(),
                        created: at,
                        ..a.clone()
                    },
                )
                .unwrap()
            };
            let pending = event(&buyer, "match", start + 1);
            assert!(send(&mut book, &pending, start + 1).is_err());
            let until = pulse(&mut book, start + 2);
            // A backwards clock cannot extend the check-in window.
            assert!(send(&mut book, &pending, start + 1).is_err());
            if i == 2 {
                book = Book::load(dir.path(), start + 3).unwrap();
                assert_eq!(book.records[&id].maker_online_until, None);
                assert!(send(&mut book, &pending, start + 3).is_err());
                assert!(book.proof(&id, start + 3).unwrap().matching.is_none());
            }
            let taking = event(&buyer, "match", until - 1);
            assert!(send(&mut book, &taking, until).is_err());
            assert_eq!(book.records[&id].state(until), "open");
            if i == 0 {
                let cancel = event(&seller, "cancel", until);
                send(&mut book, &cancel, until).unwrap();
                continue;
            }
            let next = pulse(&mut book, until + 1);
            let taking = event(&buyer, "match", next - 1);
            let receipt = send(&mut book, &taking, next - 1).unwrap();
            assert_eq!(send(&mut book, &taking, next + 1).unwrap(), receipt);
            book = Book::load(dir.path(), next + 2).unwrap();
            assert_eq!(book.records[&id].state(next + 2), "matched");
            assert_eq!(send(&mut book, &taking, next + 2).unwrap(), receipt);
            let who = if i == 1 { &buyer } else { &seller };
            let cancel = event(who, "cancel", next + 3);
            send(&mut book, &cancel, next + 3).unwrap();
            book = Book::load(dir.path(), next + 4).unwrap();
            assert_eq!(book.records[&id].state(next + 4), "cancelled");
            assert_eq!(send(&mut book, &taking, next + 5).unwrap(), receipt);
            assert_eq!(book.records[&id].state(next + 5), "cancelled");
        }
    }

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
        assert_eq!(book.index(t, None)["history"][0]["ask"]["btc_sats"], 20000);
        let pulse = Presence::sign(&seller, t).unwrap();
        book.presence(&pulse, &pulse.verify().unwrap(), t).unwrap();
        let m = event(&buyer, "match");
        assert!(do_it(&mut book, &event(&seller, "match"), t + 1).is_err());
        assert!(do_it(&mut book, &event(&other, "cancel"), t + 2).is_err());
        let mut changed = m.action.clone();
        changed.btc_sats += 1;
        assert!(do_it(&mut book, &sign(&buyer, changed).unwrap(), t + 3).is_err());
        assert!(do_it(&mut book, &m, t + 4).is_ok());
        assert!(do_it(&mut book, &event(&other, "match"), t + 5).is_err());
        assert!(do_it(&mut book, &m, t + 8).is_ok());
        assert_eq!(book.index(t + 9, None)["requests"][0]["state"], "matched");
        assert!(book.index(t + 9, None)["history"][0]["ask"].is_null());
        assert_eq!(book.index(t + 601, None)["activity"][0]["state"], "expired");
        assert!(
            book.index(t + 601, None)["requests"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(do_it(&mut book, &event(&buyer, "cancel"), t + 15).is_ok());
        let mut restored = Book::load(d.path(), t + 60).unwrap();
        assert!(do_it(&mut restored, &p, t + 61).is_ok());
        let data = restored.index(t + 62, None);
        assert_eq!(data["activity"][0]["state"], "cancelled");
        assert!(data["history"][0]["ask"].is_null());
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
