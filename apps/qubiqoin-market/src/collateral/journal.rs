//! Persist a whole transition (including both legs of a reservation)
//! in one atomic replacement. Never treat disk contents as chain evidence.
use super::{Check, Evidence, Proof, Terms, authenticate};
use qubiqoin_wallet_core::file;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::Instant,
};

const MAX: usize = 128;
const BAD: &str = "Invalid locked quote journal.";
const GONE: &str = "Order inactive or unavailable.";
const CONFLICT: &str = "The deposit has already been assigned.";
const DISK: &str = "Reservation journal unavailable. Reconcile the file before restarting.";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    listing: Proof,
    close: Option<Proof>,
}
impl Entry {
    fn open(&self, at: u64) -> bool {
        let o = &self.listing.intent.terms;
        self.close.is_none() && at >= o.created && at < o.expires
    }
}

pub(super) struct Journal {
    _exclusive: File,
    path: PathBuf,
    entries: BTreeMap<String, Entry>,
    last: [u8; 32],
    failed: bool,
}
fn encode(map: &BTreeMap<String, Entry>) -> Check<Vec<u8>> {
    let bytes = serde_json::to_vec(&map.values().collect::<Vec<_>>()).map_err(|_| BAD)?;
    let mut data = checksum(&bytes).to_vec();
    data.extend(bytes);
    Ok(data)
}
fn checksum(data: &[u8]) -> [u8; 32] {
    qubiqoin_crypto::hash::tagged_parts("Qubiqoin/locked-quote/v2/journal", &[data])
}
impl Journal {
    pub(super) fn open(root: &Path) -> io::Result<Self> {
        let dir = root.join("locked-v2");
        let init = match fs::create_dir(&dir) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e),
        };
        let writer = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("writer"))?;
        writer
            .try_lock()
            .map_err(|_| io::Error::other("Locked quote journal in use"))?;
        let path = dir.join("orders");
        if init {
            let empty = encode(&BTreeMap::new()).map_err(io::Error::other)?;
            file::write_atomic(&path, &empty).map_err(io::Error::other)?;
        }
        let before = fs::symlink_metadata(&path)?;
        if !before.is_file() || before.len() > 24 * 1024 * 1024 {
            return Err(io::Error::other(BAD));
        }
        let bytes = fs::read(&path)?;
        if bytes.len() < 34 || checksum(&bytes[32..]) != bytes[..32] {
            return Err(io::Error::other(BAD));
        }
        let entries: Vec<Entry> = serde_json::from_slice(&bytes[32..])?;
        let mut j = Self {
            path,
            _exclusive: writer,
            entries: BTreeMap::new(),
            last: checksum(&bytes),
            failed: false,
        };
        j.load(entries).map_err(io::Error::other)?;
        Ok(j)
    }
    fn load(&mut self, entries: Vec<Entry>) -> Check<()> {
        if entries.len() > MAX {
            return Err(BAD);
        }
        for entry in entries {
            let p = &entry.listing;
            authenticate(p)?;
            let o = &p.intent.terms;
            if p.intent.kind != "list" || self.duplicate(o) {
                return Err(BAD);
            }
            let id = o.id();
            if self.entries.insert(id, entry).is_some() {
                return Err(BAD);
            }
        }
        for (id, e) in &self.entries {
            if let Some(p) = &e.close {
                authenticate(p)?;
                let i = &p.intent;
                let own = i.terms.id();
                match i.kind.as_str() {
                    "cancel" if &own == id => {}
                    "reserve" if &own == id || &i.counter == id => {
                        let a = self.entries.get(&own).ok_or(BAD)?;
                        let b = self.entries.get(&i.counter).ok_or(BAD)?;
                        if a.close.as_ref() != Some(p) || b.close.as_ref() != Some(p) {
                            return Err(BAD);
                        }
                        compatible(&a.listing.intent.terms, &b.listing.intent.terms, i.at)?;
                    }
                    _ => return Err(BAD),
                }
            }
        }
        Ok(())
    }
    fn duplicate(&self, o: &Terms) -> bool {
        self.entries.values().any(|entry| {
            let old = &entry.listing.intent.terms;
            old.side == o.side && old.txid == o.txid && old.vout == o.vout
        })
    }
    pub(super) fn status(&self, id: &str, at: u64) -> Option<serde_json::Value> {
        let entry = self.entries.get(id)?;
        let o = &entry.listing.intent.terms;
        if self.failed || at >= o.expires.saturating_add(86400) {
            return None;
        }
        // Public receipt for the caller with a lost response. No secret, no
        // owner signature or spendable output witness is served here.
        let (state, other) = match &entry.close {
            Some(p) if p.intent.kind == "reserve" => (
                "reserved",
                Some(if p.intent.counter == id {
                    p.intent.terms.id()
                } else {
                    p.intent.counter.clone()
                }),
            ),
            Some(_) => ("cancelled", None),
            None if at >= o.expires => ("expired", None),
            _ => ("recorded", None),
        };
        Some(
            serde_json::json!({"version":2,"network":"mainnet","id":id,"time":at,
                "terms":o,"state":state,"other":other,"settlement":false}),
        )
    }
    // A wallet can rebuild a one-key timestamp descriptor from its own
    // keys and these public hints. Closing a quote cannot shorten its lock.
    // Never serialize a listing here or inherit a paired lot's longer life.
    pub(super) fn recovery(&self, at: u64) -> Option<serde_json::Value> {
        if self.failed {
            return None;
        }
        let outputs: Vec<_> = self
            .entries
            .values()
            .map(|e| &e.listing.intent.terms)
            .filter(|o| {
                o.side == "sell" && o.created <= at && at <= o.unlock.saturating_add(86_400)
            })
            .take(128)
            .map(|o| serde_json::json!({"txid":o.txid,"vout":o.vout,"unlock":o.unlock}))
            .collect();
        Some(serde_json::json!({"network":"mainnet","version":2,"time":at,"outputs":outputs}))
    }
    pub(super) fn active(&self, at: u64) -> Vec<Terms> {
        if self.failed {
            return Vec::new();
        }
        self.entries
            .values()
            .filter(|e| e.open(at))
            .map(|e| e.listing.intent.terms.clone())
            .collect()
    }
    pub(super) fn contains(&self, p: &Proof) -> bool {
        !self.failed
            && self
                .entries
                .get(&p.intent.terms.id())
                .is_some_and(|e| e.close.as_ref() == Some(p))
    }
    pub(super) fn preflight(&self, p: &Proof, at: u64) -> Check<(Terms, Option<Terms>)> {
        if self.failed {
            return Err(DISK);
        }
        let i = &p.intent;
        i.validate(at)?;
        let o = &i.terms;
        if o.created > at {
            return Err("The order clock is in the future.");
        }
        let get = |id: &str| {
            self.entries
                .get(id)
                .filter(|e| e.open(at))
                .map(|e| &e.listing.intent.terms)
                .ok_or(GONE)
        };
        match i.kind.as_str() {
            "list" if !self.duplicate(o) => Ok((o.clone(), None)),
            "list" => Err(CONFLICT),
            "cancel" if get(&o.id())? == o => Ok((o.clone(), None)),
            "reserve" if get(&o.id())? == o => {
                let b = get(&i.counter)?;
                compatible(o, b, i.at)?;
                Ok((o.clone(), Some(b.clone())))
            }
            _ => Err(GONE),
        }
    }
    pub(super) fn commit(
        &mut self,
        p: Proof,
        t: u64,
        checks: &[(Terms, Instant, u64, Evidence)],
    ) -> Check<()> {
        let (o, b) = self.preflight(&p, t)?;
        let id = o.id();
        let kind = &p.intent.kind;
        let expected = if kind == "cancel" {
            vec![]
        } else {
            [Some(&o), b.as_ref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };
        if expected.len() != checks.len() {
            return Err("Missing chain observations.");
        }
        for (want, (seen, tick, at, ev)) in expected.into_iter().zip(checks) {
            if want != seen || *at > t || t - *at > 20 || tick.elapsed().as_secs() > 20 {
                return Err(super::STALE);
            }
            ev.validate(want, t)?;
        }
        let mut next = self.entries.clone();
        // A spent or expired outpoint cannot qualify again after its timelock.
        // Keep reservation pairs together until both holds have ended.
        next.retain(|_, e| {
            let mut end = e.listing.intent.terms.unlock;
            if let Some(c) = &e.close
                && c.intent.kind == "reserve"
            {
                end = end
                    .max(c.intent.terms.unlock)
                    .max(self.entries[&c.intent.counter].listing.intent.terms.unlock);
            }
            t <= end.saturating_add(86400)
        });
        if kind == "list" {
            if next.len() >= MAX {
                return Err("The locked quote book is full.");
            }
            next.insert(
                id,
                Entry {
                    listing: p,
                    close: None,
                },
            );
        } else {
            if let Some(other) = b {
                next.get_mut(&other.id()).ok_or(GONE)?.close = Some(p.clone());
            }
            next.get_mut(&id).ok_or(GONE)?.close = Some(p);
        }
        let bytes = encode(&next)?;
        // Atomic replacement may fail after a rename. Fail closed on any
        // uncertain result instead of acknowledging a conflicting update.
        self.failed = true;
        if fs::metadata(&self.path).map_err(|_| DISK)?.len() > 24 * 1024 * 1024
            || checksum(&fs::read(&self.path).map_err(|_| DISK)?) != self.last
        {
            return Err(DISK);
        }
        file::write_atomic(&self.path, &bytes).map_err(|_| DISK)?;
        self.last = checksum(&bytes);
        self.entries = next;
        self.failed = false;
        Ok(())
    }
}
fn compatible(a: &Terms, b: &Terms, at: u64) -> Check<()> {
    if a.side == b.side
        || a.qbq_qubits != b.qbq_qubits
        || a.btc_sats != b.btc_sats
        || at < b.created
        || at >= b.expires
    {
        return Err("A reservation requires two opposite, exact, active lots.");
    }
    Ok(())
}
