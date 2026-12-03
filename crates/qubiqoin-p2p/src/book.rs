//! The persistent peer book.
//!
//! Upstream kept `peers.txt`, a bare list of addresses, and forgot any
//! address that failed once. This book keeps, for every address, where it
//! came from and how it has behaved, in two bounded tables after the idea of
//! Bitcoin's address manager:
//!
//! * `tried`: addresses this node itself completed a handshake with, on the
//!   right network.
//! * `new`: addresses somebody advertised and nobody here has verified.
//!
//! Advertisements only ever touch `new`, and `new` has caps per network
//! group, per advertiser's network group and per kind of source, so no flood
//! of advertisements can displace a `tried` address. Manual and built-in
//! peers live in a third list that is never evicted.
//!
//! Nothing here removes an address because a seed failed or a DNS query came
//! back empty: there is no operation that clears the book.
//!
//! This module has no upstream counterpart.

use crate::backoff::BackoffPolicy;
use crate::codec::{DecodeError, Reader, Writer};
use crate::fsutil;
use crate::message::{AddrEntry, Capabilities, round_to_hour};
use crate::netaddr::{AddrPolicy, NetGroup, canonical};
use crate::tags;
use qubiqoin_crypto::hash::tagged;
use rand::Rng;
use rand::seq::SliceRandom;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

/// How this node first heard of an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// A built-in fallback address.
    Seed = 0,
    /// The answer of a DNS seed.
    Dns = 1,
    /// A peer's `Addr` message.
    PeerExchange = 2,
    /// A node record found through the DHT.
    Dht = 3,
    /// Named by the operator.
    Manual = 4,
    /// The listening port an inbound peer claimed.
    Inbound = 5,
}

impl Source {
    pub const ALL: [Source; 6] = [
        Source::Seed,
        Source::Dns,
        Source::PeerExchange,
        Source::Dht,
        Source::Manual,
        Source::Inbound,
    ];

    fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|s| *s as u8 == v)
    }

    pub fn name(self) -> &'static str {
        match self {
            Source::Seed => "seed",
            Source::Dns => "dns",
            Source::PeerExchange => "peer-exchange",
            Source::Dht => "dht",
            Source::Manual => "manual",
            Source::Inbound => "inbound",
        }
    }
}

/// Sizes of the tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BookLimits {
    pub tried_max: usize,
    /// `tried` addresses of one network group.
    pub tried_per_group: usize,
    pub new_max: usize,
    /// `new` addresses of one network group.
    pub new_per_group: usize,
    /// `new` addresses advertised from one network group.
    pub new_per_origin: usize,
    /// Manual and built-in peers.
    pub fixed_max: usize,
}

impl Default for BookLimits {
    fn default() -> Self {
        Self {
            tried_max: 1024,
            tried_per_group: 8,
            new_max: 4096,
            new_per_group: 32,
            new_per_origin: 64,
            fixed_max: 256,
        }
    }
}

impl BookLimits {
    /// The share of `new` one kind of source may hold, so that no single
    /// discovery mechanism can own the table.
    pub fn source_quota(&self, s: Source) -> usize {
        let q = match s {
            Source::PeerExchange => self.new_max / 2,
            Source::Dht => self.new_max / 4,
            Source::Dns | Source::Inbound => self.new_max / 8,
            Source::Seed | Source::Manual => self.new_max / 16,
        };
        q.max(1)
    }
}

/// Score bounds. The score is local, never sent to anyone, and only orders
/// this node's own choice of whom to dial.
pub const SCORE_MIN: i32 = -100;
pub const SCORE_MAX: i32 = 100;
/// A `new` address is replaceable once it failed this often without ever
/// succeeding, or once nobody has mentioned it for [`STALE_NEW_SECS`].
pub const TERRIBLE_FAILURES: u32 = 3;
pub const STALE_NEW_SECS: u64 = 30 * 24 * 3600;
/// A `tried` address is dropped after this many consecutive failures once
/// its last success is older than [`STALE_TRIED_SECS`].
pub const TRIED_DROP_FAILURES: u32 = 10;
pub const STALE_TRIED_SECS: u64 = 7 * 24 * 3600;
/// Anchors remembered across restarts.
pub const MAX_ANCHORS: usize = 2;
/// The book file is never read beyond this size.
pub const MAX_BOOK_FILE: u64 = 8 * 1024 * 1024;
pub const BOOK_FORMAT_VERSION: u32 = 1;
const BOOK_MAGIC: &[u8; 8] = b"QBQPEERS";
const MAX_FIXED_TARGET: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub endpoint: SocketAddr,
    pub source: Source,
    /// Network group of whoever advertised the address (none for DNS).
    pub origin: Option<NetGroup>,
    pub first_seen: u64,
    /// When somebody last vouched for it, rounded to the hour.
    pub last_seen: u64,
    /// Last successful handshake; 0 for never.
    pub last_success: u64,
    pub last_attempt: u64,
    /// Consecutive failed attempts.
    pub failures: u32,
    /// No attempt before this time.
    pub backoff_until: u64,
    pub score: i32,
    pub capabilities: Capabilities,
    /// One of the peers to try first after a restart.
    pub anchor: bool,
}

/// A manual or built-in peer: a `host:port` or `ip:port` target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedEntry {
    pub target: String,
    /// [`Source::Manual`] or [`Source::Seed`].
    pub source: Source,
    pub first_seen: u64,
    pub last_success: u64,
    pub last_attempt: u64,
    pub failures: u32,
    pub backoff_until: u64,
    pub score: i32,
    pub capabilities: Capabilities,
}

/// An address somebody told this node about.
#[derive(Clone, Copy, Debug)]
pub struct Advert {
    pub endpoint: SocketAddr,
    pub source: Source,
    /// Network group of the advertiser.
    pub origin: Option<NetGroup>,
    pub capabilities: Capabilities,
    pub last_seen: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    Added,
    /// Already in `new`; refreshed.
    Updated,
    /// Already in `tried`; an advertisement changes nothing there.
    Known,
    Rejected(RejectReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    BadAddress,
    GroupCap,
    OriginCap,
    SourceQuota,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Tried,
    New,
}

/// The order in which kinds of candidates are tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Anchor,
    Tried,
    Manual,
    Dns,
    FallbackSeed,
    Dht,
    Other,
}

const TIERS: [Tier; 7] = [
    Tier::Anchor,
    Tier::Tried,
    Tier::Manual,
    Tier::Dns,
    Tier::FallbackSeed,
    Tier::Dht,
    Tier::Other,
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CandidateKey {
    Addr(SocketAddr),
    Fixed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub key: CandidateKey,
    pub source: Source,
    pub tier: Tier,
}

/// What the connection manager currently holds, for choosing the next dial.
pub struct SelectContext<'a> {
    pub now: u64,
    /// Endpoints connected or being dialed.
    pub busy_addrs: &'a HashSet<SocketAddr>,
    /// Fixed targets connected or being dialed.
    pub busy_fixed: &'a HashSet<String>,
    /// Outbound connections (and dials) per network group.
    pub outbound_groups: &'a HashMap<NetGroup, usize>,
    /// Outbound connections (and dials) per discovery source.
    pub outbound_sources: &'a HashMap<Source, usize>,
    /// Locally banned endpoints.
    pub banned: &'a dyn Fn(SocketAddr) -> bool,
    pub max_per_group: usize,
    pub max_per_source: usize,
    /// Built-in fallback addresses may be dialed (the node is short of peers).
    pub use_seeds: bool,
    /// Prefer groups and sources with no connection at all (partition recovery).
    pub prefer_unrepresented: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum BookError {
    #[error("not a peer book file")]
    BadMagic,
    #[error("peer book format version {0} is not supported")]
    UnsupportedVersion(u32),
    #[error("peer book belongs to another network")]
    WrongNetwork,
    #[error("checksum mismatch")]
    Checksum,
    #[error("malformed: {0}")]
    Malformed(#[from] DecodeError),
    #[error("file of {0} bytes is too large")]
    TooLarge(u64),
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
}

/// What loading the book file came to.
#[derive(Debug)]
pub enum LoadOutcome {
    /// No file yet: a first start.
    Missing,
    Loaded {
        tried: usize,
        new: usize,
        fixed: usize,
    },
    /// The file could not be used. The node starts with an empty book; the
    /// file was set aside under `kept_as` when the rename worked.
    Unusable {
        error: BookError,
        kept_as: Option<PathBuf>,
    },
}

pub struct PeerBook {
    policy: AddrPolicy,
    limits: BookLimits,
    backoff: BackoffPolicy,
    tried: HashMap<SocketAddr, Entry>,
    new: HashMap<SocketAddr, Entry>,
    fixed: Vec<FixedEntry>,
    tried_groups: HashMap<NetGroup, usize>,
    new_groups: HashMap<NetGroup, usize>,
    new_origins: HashMap<NetGroup, usize>,
    new_sources: HashMap<Source, usize>,
}

fn bump<K: std::hash::Hash + Eq + Copy>(map: &mut HashMap<K, usize>, k: &K, add: bool) {
    if add {
        *map.entry(*k).or_insert(0) += 1;
    } else if let Some(c) = map.get_mut(k) {
        *c = c.saturating_sub(1);
        if *c == 0 {
            map.remove(k);
        }
    }
}

fn clamp_score(s: i32) -> i32 {
    s.clamp(SCORE_MIN, SCORE_MAX)
}

impl PeerBook {
    pub fn new(policy: AddrPolicy, limits: BookLimits, backoff: BackoffPolicy) -> Self {
        Self {
            policy,
            limits,
            backoff,
            tried: HashMap::new(),
            new: HashMap::new(),
            fixed: Vec::new(),
            tried_groups: HashMap::new(),
            new_groups: HashMap::new(),
            new_origins: HashMap::new(),
            new_sources: HashMap::new(),
        }
    }

    pub fn limits(&self) -> &BookLimits {
        &self.limits
    }
    pub fn tried_len(&self) -> usize {
        self.tried.len()
    }
    pub fn new_len(&self) -> usize {
        self.new.len()
    }
    pub fn fixed_len(&self) -> usize {
        self.fixed.len()
    }
    pub fn tried(&self) -> impl Iterator<Item = &Entry> {
        self.tried.values()
    }
    pub fn new_entries(&self) -> impl Iterator<Item = &Entry> {
        self.new.values()
    }
    pub fn fixed(&self) -> &[FixedEntry] {
        &self.fixed
    }

    pub fn get(&self, a: &SocketAddr) -> Option<(&Entry, Table)> {
        let a = canonical(*a);
        self.tried
            .get(&a)
            .map(|e| (e, Table::Tried))
            .or_else(|| self.new.get(&a).map(|e| (e, Table::New)))
    }

    fn get_mut(&mut self, a: &SocketAddr) -> Option<&mut Entry> {
        let a = canonical(*a);
        match self.tried.get_mut(&a) {
            Some(e) => Some(e),
            None => self.new.get_mut(&a),
        }
    }

    fn new_insert(&mut self, e: Entry) {
        bump(&mut self.new_groups, &NetGroup::of(e.endpoint), true);
        if let Some(o) = &e.origin {
            bump(&mut self.new_origins, o, true);
        }
        bump(&mut self.new_sources, &e.source, true);
        self.new.insert(e.endpoint, e);
    }

    fn new_remove(&mut self, a: &SocketAddr) -> Option<Entry> {
        let e = self.new.remove(a)?;
        bump(&mut self.new_groups, &NetGroup::of(e.endpoint), false);
        if let Some(o) = &e.origin {
            bump(&mut self.new_origins, o, false);
        }
        bump(&mut self.new_sources, &e.source, false);
        Some(e)
    }

    fn tried_insert_raw(&mut self, e: Entry) {
        bump(&mut self.tried_groups, &NetGroup::of(e.endpoint), true);
        self.tried.insert(e.endpoint, e);
    }

    fn tried_remove(&mut self, a: &SocketAddr) -> Option<Entry> {
        let e = self.tried.remove(a)?;
        bump(&mut self.tried_groups, &NetGroup::of(e.endpoint), false);
        Some(e)
    }

    fn is_terrible(e: &Entry, now: u64) -> bool {
        (e.failures >= TERRIBLE_FAILURES && e.last_success == 0)
            || now.saturating_sub(e.last_seen.max(e.first_seen)) > STALE_NEW_SECS
    }

    /// Whether `new` has, or can make, room for an entry that passed the caps.
    fn new_make_room(&mut self, origin: Option<NetGroup>, now: u64) -> bool {
        if self.new.len() < self.limits.new_max {
            return true;
        }
        // A useless entry goes first.
        let terrible = self
            .new
            .values()
            .filter(|e| Self::is_terrible(e, now))
            .max_by_key(|e| (e.failures, std::cmp::Reverse(e.last_seen)))
            .map(|e| e.endpoint);
        if let Some(a) = terrible {
            self.new_remove(&a);
            return true;
        }
        // Otherwise the advertiser holding the most gives up its stalest
        // entry, but only to one holding clearly less: a table that is full
        // of ordinary entries is not churned by whoever talks the most.
        let mine = origin
            .and_then(|o| self.new_origins.get(&o).copied())
            .unwrap_or(0);
        let Some((top, count)) = self
            .new_origins
            .iter()
            .max_by_key(|(_, c)| **c)
            .map(|(g, c)| (*g, *c))
        else {
            return false;
        };
        if count <= mine + 1 {
            return false;
        }
        let victim = self
            .new
            .values()
            .filter(|e| e.origin == Some(top))
            .min_by_key(|e| e.last_seen)
            .map(|e| e.endpoint);
        match victim {
            Some(a) => {
                self.new_remove(&a);
                true
            }
            None => false,
        }
    }

    /// Records an advertised address. Only `new` can change.
    pub fn add_advertised(&mut self, ad: Advert, now: u64) -> AddOutcome {
        let endpoint = canonical(ad.endpoint);
        if !self.policy.accepts_advertised(endpoint) {
            return AddOutcome::Rejected(RejectReason::BadAddress);
        }
        let seen = round_to_hour(ad.last_seen.min(now));
        if self.tried.contains_key(&endpoint) {
            return AddOutcome::Known;
        }
        if let Some(e) = self.new.get_mut(&endpoint) {
            e.last_seen = e.last_seen.max(seen);
            e.capabilities = e.capabilities.union(ad.capabilities);
            return AddOutcome::Updated;
        }
        if self.new_sources.get(&ad.source).copied().unwrap_or(0)
            >= self.limits.source_quota(ad.source)
        {
            return AddOutcome::Rejected(RejectReason::SourceQuota);
        }
        if let Some(o) = &ad.origin
            && self.new_origins.get(o).copied().unwrap_or(0) >= self.limits.new_per_origin
        {
            return AddOutcome::Rejected(RejectReason::OriginCap);
        }
        let group = NetGroup::of(endpoint);
        if self.new_groups.get(&group).copied().unwrap_or(0) >= self.limits.new_per_group {
            return AddOutcome::Rejected(RejectReason::GroupCap);
        }
        if !self.new_make_room(ad.origin, now) {
            return AddOutcome::Rejected(RejectReason::Full);
        }
        self.new_insert(Entry {
            endpoint,
            source: ad.source,
            origin: ad.origin,
            first_seen: now,
            last_seen: seen,
            last_success: 0,
            last_attempt: 0,
            failures: 0,
            backoff_until: 0,
            score: 0,
            capabilities: ad.capabilities,
            anchor: false,
        });
        AddOutcome::Added
    }

    /// Adds a manual or built-in peer. These are never evicted. Returns
    /// false when the list is full or the target is not `host:port`.
    pub fn add_fixed(&mut self, target: &str, source: Source, now: u64) -> bool {
        let target = target.trim();
        if self.fixed.iter().any(|f| f.target == target) {
            return true;
        }
        let valid = !target.is_empty()
            && target.len() <= MAX_FIXED_TARGET
            && target.bytes().all(|b| b.is_ascii_graphic())
            && target
                .rsplit_once(':')
                .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok());
        if !valid || self.fixed.len() >= self.limits.fixed_max {
            return false;
        }
        if let Ok(a) = target.parse::<SocketAddr>()
            && !self.policy.accepts_configured(a)
        {
            return false;
        }
        self.fixed.push(FixedEntry {
            target: target.to_string(),
            source: if source == Source::Manual {
                Source::Manual
            } else {
                Source::Seed
            },
            first_seen: now,
            last_success: 0,
            last_attempt: 0,
            failures: 0,
            backoff_until: 0,
            score: 0,
            capabilities: Capabilities::NONE,
        });
        true
    }

    /// Removes a manual peer on the operator's request.
    pub fn remove_fixed(&mut self, target: &str) -> bool {
        let before = self.fixed.len();
        self.fixed
            .retain(|f| !(f.target == target && f.source == Source::Manual));
        self.fixed.len() != before
    }

    pub fn mark_attempt(&mut self, key: &CandidateKey, now: u64) {
        match key {
            CandidateKey::Addr(a) => {
                if let Some(e) = self.get_mut(a) {
                    e.last_attempt = now;
                }
            }
            CandidateKey::Fixed(t) => {
                if let Some(f) = self.fixed.iter_mut().find(|f| f.target == *t) {
                    f.last_attempt = now;
                }
            }
        }
    }

    fn badness(e: &Entry, now: u64) -> (u32, u64) {
        (e.failures, now.saturating_sub(e.last_success))
    }

    /// Puts `e` into `tried`, making room by the rules. False when it could
    /// not be placed (its group is full of healthy entries).
    fn tried_place(&mut self, e: Entry, now: u64) -> bool {
        let group = NetGroup::of(e.endpoint);
        if self.tried_groups.get(&group).copied().unwrap_or(0) >= self.limits.tried_per_group {
            let worst = self
                .tried
                .values()
                .filter(|x| NetGroup::of(x.endpoint) == group && !x.anchor)
                .max_by_key(|x| Self::badness(x, now))
                .filter(|x| x.failures > 0)
                .map(|x| x.endpoint);
            match worst {
                Some(a) => {
                    self.tried_remove(&a);
                }
                None => return false,
            }
        }
        if self.tried.len() >= self.limits.tried_max {
            let worst = self
                .tried
                .values()
                .filter(|x| !x.anchor)
                .max_by_key(|x| Self::badness(x, now))
                .map(|x| x.endpoint);
            match worst {
                Some(a) => {
                    self.tried_remove(&a);
                }
                None => return false,
            }
        }
        self.tried_insert_raw(e);
        true
    }

    /// A handshake with `endpoint` completed and the peer is on this node's
    /// network. This is the only way into `tried`.
    pub fn mark_success(
        &mut self,
        endpoint: SocketAddr,
        source: Source,
        capabilities: Capabilities,
        now: u64,
    ) {
        let endpoint = canonical(endpoint);
        if let Some(e) = self.tried.get_mut(&endpoint) {
            e.last_success = now;
            e.last_seen = round_to_hour(now);
            e.failures = 0;
            e.backoff_until = 0;
            e.capabilities = capabilities;
            e.score = clamp_score(e.score + 5);
            return;
        }
        if !self.policy.accepts_advertised(endpoint) {
            // Reached through a fixed target; such addresses are not kept in
            // the tables (and so are never advertised to others).
            return;
        }
        let mut e = self.new_remove(&endpoint).unwrap_or(Entry {
            endpoint,
            source,
            origin: None,
            first_seen: now,
            last_seen: 0,
            last_success: 0,
            last_attempt: now,
            failures: 0,
            backoff_until: 0,
            score: 0,
            capabilities,
            anchor: false,
        });
        e.last_success = now;
        e.last_seen = round_to_hour(now);
        e.failures = 0;
        e.backoff_until = 0;
        e.capabilities = capabilities;
        e.score = clamp_score(e.score + 5);
        if !self.tried_place(e.clone(), now) {
            // Its group is full of healthy tried peers: it stays a verified
            // candidate in `new` when the caps there allow.
            let group = NetGroup::of(endpoint);
            if self.new.len() < self.limits.new_max
                && self.new_groups.get(&group).copied().unwrap_or(0) < self.limits.new_per_group
            {
                self.new_insert(e);
            }
        }
    }

    /// An attempt on `endpoint` failed: count it and back off.
    pub fn mark_failure(&mut self, endpoint: SocketAddr, now: u64, rng: &mut impl Rng) {
        let endpoint = canonical(endpoint);
        let backoff = self.backoff;
        let mut drop_tried = false;
        if let Some(e) = self.get_mut(&endpoint) {
            e.failures = e.failures.saturating_add(1);
            e.backoff_until = now.saturating_add(backoff.delay(e.failures, rng).as_secs().max(1));
            e.score = clamp_score(e.score - 2);
            e.anchor = false;
            drop_tried = e.failures >= TRIED_DROP_FAILURES
                && now.saturating_sub(e.last_success) > STALE_TRIED_SECS;
        }
        if drop_tried {
            self.tried_remove(&endpoint);
        }
    }

    /// The peer at `endpoint` turned out to be on another chain. An
    /// unverified entry is forgotten; a tried one is treated as a failure.
    pub fn mark_wrong_network(&mut self, endpoint: SocketAddr, now: u64, rng: &mut impl Rng) {
        let endpoint = canonical(endpoint);
        if self.new_remove(&endpoint).is_none() {
            self.mark_failure(endpoint, now, rng);
            self.adjust_score(endpoint, -20);
        }
    }

    /// Removes an address from both tables (it turned out to be this node
    /// itself).
    pub fn forget(&mut self, endpoint: SocketAddr) {
        let endpoint = canonical(endpoint);
        self.new_remove(&endpoint);
        self.tried_remove(&endpoint);
    }

    /// A connection to a peer ended without a fault: wait as after a first
    /// failure before dialing it again, without counting a failure.
    pub fn cool_down(&mut self, key: &CandidateKey, now: u64, rng: &mut impl Rng) {
        let until = now.saturating_add(self.backoff.delay(1, rng).as_secs().max(1));
        match key {
            CandidateKey::Addr(a) => {
                if let Some(e) = self.get_mut(a) {
                    e.backoff_until = e.backoff_until.max(until);
                }
            }
            CandidateKey::Fixed(t) => {
                if let Some(f) = self.fixed.iter_mut().find(|f| f.target == *t) {
                    f.backoff_until = f.backoff_until.max(until);
                }
            }
        }
    }

    pub fn fixed_success(&mut self, target: &str, capabilities: Capabilities, now: u64) {
        if let Some(f) = self.fixed.iter_mut().find(|f| f.target == target) {
            f.last_success = now;
            f.failures = 0;
            f.backoff_until = 0;
            f.capabilities = capabilities;
            f.score = clamp_score(f.score + 5);
        }
    }

    pub fn fixed_failure(&mut self, target: &str, now: u64, rng: &mut impl Rng) {
        let backoff = self.backoff;
        if let Some(f) = self.fixed.iter_mut().find(|f| f.target == target) {
            f.failures = f.failures.saturating_add(1);
            f.backoff_until = now.saturating_add(backoff.delay(f.failures, rng).as_secs().max(1));
            f.score = clamp_score(f.score - 2);
        }
    }

    /// Moves the local score of an address. Purely local bookkeeping.
    pub fn adjust_score(&mut self, endpoint: SocketAddr, delta: i32) {
        if let Some(e) = self.get_mut(&endpoint) {
            e.score = clamp_score(e.score.saturating_add(delta));
        }
    }

    /// Lets scores drift one step back towards zero, so that neither praise
    /// nor blame is permanent.
    pub fn decay_scores(&mut self) {
        for e in self.tried.values_mut().chain(self.new.values_mut()) {
            e.score -= e.score.signum();
        }
        for f in &mut self.fixed {
            f.score -= f.score.signum();
        }
    }

    /// Marks the given `tried` addresses (at most [`MAX_ANCHORS`]) as the
    /// ones to try first after a restart, and no others.
    pub fn set_anchors(&mut self, anchors: &[SocketAddr]) {
        let keep: HashSet<SocketAddr> = anchors
            .iter()
            .map(|a| canonical(*a))
            .filter(|a| self.tried.contains_key(a))
            .take(MAX_ANCHORS)
            .collect();
        for e in self.tried.values_mut() {
            e.anchor = keep.contains(&e.endpoint);
        }
    }

    pub fn anchors(&self) -> Vec<SocketAddr> {
        self.tried
            .values()
            .filter(|e| e.anchor)
            .map(|e| e.endpoint)
            .collect()
    }

    /// Chooses the next address to dial, or `None` when nothing may be
    /// dialed now.
    ///
    /// Candidates are taken in the bootstrap order (anchors, tried peers,
    /// manual peers, DNS answers, built-in fallback addresses, DHT findings,
    /// everything else), under two diversity rules: a network group holds at
    /// most `max_per_group` outbound connections, and a discovery source at
    /// most `max_per_source`. The source rule is dropped when it leaves no
    /// candidate. The group rule is dropped only when the book knows no
    /// address at all in a group with room, in backoff or not: while an
    /// alternative exists the node waits for it rather than give one network
    /// group a third connection. Manual peers are the operator's choice and
    /// are exempt from both rules.
    pub fn select(&self, ctx: &SelectContext<'_>, rng: &mut impl Rng) -> Option<Candidate> {
        struct Item {
            key: CandidateKey,
            source: Source,
            tier: Tier,
            group: Option<NetGroup>,
            exempt: bool,
            weight: u64,
        }
        let group_count = |g: &NetGroup| ctx.outbound_groups.get(g).copied().unwrap_or(0);
        let source_count = |s: Source| ctx.outbound_sources.get(&s).copied().unwrap_or(0);
        let weight = |score: i32, failures: u32| -> u64 {
            let s = (100 + i64::from(clamp_score(score))).max(1) as u64;
            (s * 16 / (1 + u64::from(failures.min(15)))).max(1)
        };

        let mut items: Vec<Item> = Vec::new();
        let mut alternative = false;
        let tables = self
            .tried
            .values()
            .map(|e| (e, true))
            .chain(self.new.values().map(|e| (e, false)));
        for (e, tried) in tables {
            if ctx.busy_addrs.contains(&e.endpoint) || (ctx.banned)(e.endpoint) {
                continue;
            }
            let group = NetGroup::of(e.endpoint);
            if group_count(&group) < ctx.max_per_group {
                alternative = true;
            }
            if e.backoff_until > ctx.now {
                continue;
            }
            let tier = match (tried, e.anchor, e.source) {
                (true, true, _) => Tier::Anchor,
                (true, false, _) => Tier::Tried,
                (false, _, Source::Dns) => Tier::Dns,
                (false, _, Source::Dht) => Tier::Dht,
                (false, _, _) => Tier::Other,
            };
            items.push(Item {
                key: CandidateKey::Addr(e.endpoint),
                source: e.source,
                tier,
                group: Some(group),
                exempt: false,
                weight: weight(e.score, e.failures),
            });
        }
        for f in &self.fixed {
            let manual = f.source == Source::Manual;
            if (!manual && !ctx.use_seeds)
                || ctx.busy_fixed.contains(&f.target)
                || f.backoff_until > ctx.now
            {
                continue;
            }
            let addr = f.target.parse::<SocketAddr>().ok().map(canonical);
            if let Some(a) = addr
                && (ctx.busy_addrs.contains(&a) || (ctx.banned)(a))
            {
                continue;
            }
            items.push(Item {
                key: CandidateKey::Fixed(f.target.clone()),
                source: f.source,
                tier: if manual {
                    Tier::Manual
                } else {
                    Tier::FallbackSeed
                },
                group: addr.map(NetGroup::of),
                exempt: manual,
                weight: weight(f.score, f.failures),
            });
        }

        let mut passes: Vec<(usize, usize)> = Vec::new();
        if ctx.prefer_unrepresented {
            passes.push((1, 1));
        }
        passes.push((ctx.max_per_group, ctx.max_per_source));
        passes.push((ctx.max_per_group, usize::MAX));
        if !alternative {
            passes.push((usize::MAX, usize::MAX));
        }
        for (group_limit, source_limit) in passes {
            for tier in TIERS {
                let pool: Vec<&Item> = items
                    .iter()
                    .filter(|it| it.tier == tier)
                    .filter(|it| {
                        it.exempt
                            || (it
                                .group
                                .as_ref()
                                .is_none_or(|g| group_count(g) < group_limit)
                                && source_count(it.source) < source_limit)
                    })
                    .collect();
                let total: u64 = pool.iter().map(|it| it.weight).sum();
                if total == 0 {
                    continue;
                }
                let mut at = rng.gen_range(0..total);
                for it in pool {
                    if at < it.weight {
                        return Some(Candidate {
                            key: it.key.clone(),
                            source: it.source,
                            tier: it.tier,
                        });
                    }
                    at -= it.weight;
                }
            }
        }
        None
    }

    /// A manual peer that may be dialed now, if any. Manual peers are the
    /// operator's choice: they are dialed whether or not an outbound slot is
    /// free and are exempt from the diversity rules.
    pub fn select_manual(
        &self,
        now: u64,
        busy_addrs: &HashSet<SocketAddr>,
        busy_fixed: &HashSet<String>,
        banned: &dyn Fn(SocketAddr) -> bool,
    ) -> Option<Candidate> {
        self.fixed
            .iter()
            .filter(|f| {
                f.source == Source::Manual
                    && f.backoff_until <= now
                    && !busy_fixed.contains(&f.target)
            })
            .find(|f| match f.target.parse::<SocketAddr>() {
                Ok(a) => {
                    let a = canonical(a);
                    !busy_addrs.contains(&a) && !banned(a)
                }
                Err(_) => true,
            })
            .map(|f| Candidate {
                key: CandidateKey::Fixed(f.target.clone()),
                source: Source::Manual,
                tier: Tier::Manual,
            })
    }

    /// An unverified address worth a short test connection, if any.
    pub fn select_feeler(
        &self,
        now: u64,
        busy: &HashSet<SocketAddr>,
        banned: &dyn Fn(SocketAddr) -> bool,
        rng: &mut impl Rng,
    ) -> Option<SocketAddr> {
        let pool: Vec<SocketAddr> = self
            .new
            .values()
            .filter(|e| e.backoff_until <= now && !busy.contains(&e.endpoint))
            .filter(|e| !banned(e.endpoint))
            .map(|e| e.endpoint)
            .collect();
        pool.choose(rng).copied()
    }

    /// Addresses to tell a peer about: a random sample of at most a quarter
    /// of the book (but up to 32 from a small one). Unverified addresses make
    /// up at most half of it, unless there are too few verified ones to fill
    /// the rest: a young node passes on what it has heard.
    pub fn sample(&self, max: usize, now: u64, rng: &mut impl Rng) -> Vec<AddrEntry> {
        let total = self.tried.len() + self.new.len();
        let n = max.min(total.min((total / 4).max(32)));
        let mut tried: Vec<&Entry> = self
            .tried
            .values()
            .filter(|e| e.failures < TRIED_DROP_FAILURES)
            .collect();
        let mut new: Vec<&Entry> = self
            .new
            .values()
            .filter(|e| e.failures == 0 && !Self::is_terrible(e, now))
            .collect();
        tried.shuffle(rng);
        new.shuffle(rng);
        let new_cap = if tried.len() >= n - n / 2 {
            n / 2
        } else {
            n - tried.len()
        };
        let from_new = new.len().min(new_cap);
        let mut out: Vec<AddrEntry> = tried
            .into_iter()
            .take(n - from_new)
            .chain(new.into_iter().take(from_new))
            .map(|e| AddrEntry {
                endpoint: e.endpoint,
                capabilities: e.capabilities,
                last_seen: round_to_hour(e.last_seen.max(e.last_success)),
            })
            .collect();
        out.shuffle(rng);
        out
    }

    fn encode_group(w: &mut Writer, g: &Option<NetGroup>) {
        match g {
            None => {
                w.u8(0);
            }
            Some(NetGroup::V4(b)) => {
                w.u8(1).raw(b);
            }
            Some(NetGroup::V6(b)) => {
                w.u8(2).raw(b);
            }
            Some(NetGroup::Local(ip, port)) => {
                w.u8(3).ip(*ip).u16(*port);
            }
        }
    }

    fn decode_group(r: &mut Reader) -> Result<Option<NetGroup>, DecodeError> {
        Ok(match r.u8()? {
            0 => None,
            1 => Some(NetGroup::V4(r.array()?)),
            2 => Some(NetGroup::V6(r.array()?)),
            3 => {
                let ip: IpAddr = r.ip()?;
                Some(NetGroup::Local(ip, r.u16()?))
            }
            _ => return Err(DecodeError::Invalid("network group")),
        })
    }

    fn encode_entry(w: &mut Writer, e: &Entry) {
        w.endpoint(e.endpoint).u8(e.source as u8);
        Self::encode_group(w, &e.origin);
        w.u64(e.first_seen)
            .u64(e.last_seen)
            .u64(e.last_success)
            .u64(e.last_attempt)
            .u32(e.failures)
            .u64(e.backoff_until)
            .i32(e.score)
            .u32(e.capabilities.bits())
            .u8(e.anchor as u8);
    }

    fn decode_entry(r: &mut Reader) -> Result<Entry, DecodeError> {
        let endpoint = r.endpoint()?;
        let source = Source::from_u8(r.u8()?).ok_or(DecodeError::Invalid("source"))?;
        let origin = Self::decode_group(r)?;
        Ok(Entry {
            endpoint,
            source,
            origin,
            first_seen: r.u64()?,
            last_seen: r.u64()?,
            last_success: r.u64()?,
            last_attempt: r.u64()?,
            failures: r.u32()?,
            backoff_until: r.u64()?,
            score: r.i32()?,
            capabilities: Capabilities::from_bits(r.u32()?),
            anchor: match r.u8()? {
                0 => false,
                1 => true,
                _ => return Err(DecodeError::Invalid("anchor flag")),
            },
        })
    }

    /// The whole book as a file image (see
    /// `docs/spec/peer-discovery-and-reconnection.md` for the format).
    pub fn encode(&self, magic: &[u8; 4], now: u64) -> Vec<u8> {
        let mut w = Writer::default();
        w.raw(BOOK_MAGIC)
            .u32(BOOK_FORMAT_VERSION)
            .raw(magic)
            .u64(now)
            .u32(self.tried.len() as u32)
            .u32(self.new.len() as u32)
            .u32(self.fixed.len() as u32);
        // Sorted, so the same book always gives the same file.
        let mut tried: Vec<&Entry> = self.tried.values().collect();
        tried.sort_by_key(|e| e.endpoint);
        let mut new: Vec<&Entry> = self.new.values().collect();
        new.sort_by_key(|e| e.endpoint);
        for e in tried.into_iter().chain(new) {
            Self::encode_entry(&mut w, e);
        }
        for f in &self.fixed {
            w.bytes(f.target.as_bytes())
                .u8(f.source as u8)
                .u64(f.first_seen)
                .u64(f.last_success)
                .u64(f.last_attempt)
                .u32(f.failures)
                .u64(f.backoff_until)
                .i32(f.score)
                .u32(f.capabilities.bits());
        }
        let sum = tagged(tags::PEER_BOOK, &w.0);
        w.raw(&sum);
        w.0
    }

    /// Rebuilds a book from a file image. Every entry goes back through the
    /// same caps as at run time, times in the future are pulled back to
    /// `now`, and a backoff can never outlast the policy's cap: a file cannot
    /// make the book exceed its limits or silence a peer for long.
    pub fn decode(
        bytes: &[u8],
        magic: &[u8; 4],
        policy: AddrPolicy,
        limits: BookLimits,
        backoff: BackoffPolicy,
        now: u64,
    ) -> Result<Self, BookError> {
        if bytes.len() < 8 + 4 + 4 + 8 + 12 + 32 {
            return Err(if bytes.starts_with(BOOK_MAGIC) || bytes.len() < 8 {
                BookError::Malformed(DecodeError::Truncated)
            } else {
                BookError::BadMagic
            });
        }
        let (body, sum) = bytes.split_at(bytes.len() - 32);
        let mut r = Reader::new(body);
        if r.take(8)? != BOOK_MAGIC {
            return Err(BookError::BadMagic);
        }
        let version = r.u32()?;
        if version != BOOK_FORMAT_VERSION {
            return Err(BookError::UnsupportedVersion(version));
        }
        if tagged(tags::PEER_BOOK, body)[..] != sum[..] {
            return Err(BookError::Checksum);
        }
        if r.take(4)? != magic {
            return Err(BookError::WrongNetwork);
        }
        let _saved_at = r.u64()?;
        let n_tried = r.count(usize::MAX, 40, "tried entries")?;
        let n_new = r.count(usize::MAX, 40, "new entries")?;
        let n_fixed = r.count(usize::MAX, 40, "fixed entries")?;
        let mut book = Self::new(policy, limits, backoff);
        let max_backoff = now.saturating_add(backoff.bounds(u32::MAX).1.as_secs().max(1));
        let tidy = |e: &mut Entry| {
            e.endpoint = canonical(e.endpoint);
            e.first_seen = e.first_seen.min(now);
            e.last_seen = round_to_hour(e.last_seen.min(now));
            e.last_success = e.last_success.min(now);
            e.last_attempt = e.last_attempt.min(now);
            e.backoff_until = e.backoff_until.min(max_backoff);
            e.score = clamp_score(e.score);
        };
        let mut anchors = 0;
        for _ in 0..n_tried {
            let mut e = Self::decode_entry(&mut r)?;
            tidy(&mut e);
            if !policy.accepts_advertised(e.endpoint) || book.tried.contains_key(&e.endpoint) {
                continue;
            }
            if e.anchor {
                anchors += 1;
                e.anchor = anchors <= MAX_ANCHORS;
            }
            let group = NetGroup::of(e.endpoint);
            if book.tried.len() < limits.tried_max
                && book.tried_groups.get(&group).copied().unwrap_or(0) < limits.tried_per_group
            {
                book.tried_insert_raw(e);
            }
        }
        for _ in 0..n_new {
            let mut e = Self::decode_entry(&mut r)?;
            tidy(&mut e);
            e.anchor = false;
            if !policy.accepts_advertised(e.endpoint)
                || book.tried.contains_key(&e.endpoint)
                || book.new.contains_key(&e.endpoint)
            {
                continue;
            }
            let group = NetGroup::of(e.endpoint);
            let fits = book.new.len() < limits.new_max
                && book.new_groups.get(&group).copied().unwrap_or(0) < limits.new_per_group
                && book.new_sources.get(&e.source).copied().unwrap_or(0)
                    < limits.source_quota(e.source)
                && e.origin.is_none_or(|o| {
                    book.new_origins.get(&o).copied().unwrap_or(0) < limits.new_per_origin
                });
            if fits {
                book.new_insert(e);
            }
        }
        for _ in 0..n_fixed {
            let target = r.bytes_ref(MAX_FIXED_TARGET, "fixed target")?;
            let target = std::str::from_utf8(target)
                .map_err(|_| DecodeError::Invalid("fixed target"))?
                .to_string();
            let source = Source::from_u8(r.u8()?).ok_or(DecodeError::Invalid("source"))?;
            let f = FixedEntry {
                target,
                source,
                first_seen: r.u64()?.min(now),
                last_success: r.u64()?.min(now),
                last_attempt: r.u64()?.min(now),
                failures: r.u32()?,
                backoff_until: r.u64()?.min(max_backoff),
                score: clamp_score(r.i32()?),
                capabilities: Capabilities::from_bits(r.u32()?),
            };
            // Only the operator's own peers are restored from the file: the
            // built-in list comes from this build's configuration.
            if f.source == Source::Manual && book.add_fixed(&f.target, Source::Manual, now) {
                let stored = book.fixed.iter_mut().find(|x| x.target == f.target.trim());
                if let Some(stored) = stored {
                    let target = stored.target.clone();
                    *stored = FixedEntry { target, ..f };
                }
            }
        }
        r.finish()?;
        Ok(book)
    }

    /// Writes the book atomically: temporary file, flush to disk, rename.
    pub fn save(&self, path: &Path, magic: &[u8; 4], now: u64) -> std::io::Result<()> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        fsutil::write_atomic(path, &self.encode(magic, now))
    }

    /// Loads the book. A missing file gives an empty book. A file that
    /// cannot be read or does not verify also gives an empty book, and the
    /// file is kept under another name for inspection.
    pub fn load(
        path: &Path,
        magic: &[u8; 4],
        policy: AddrPolicy,
        limits: BookLimits,
        backoff: BackoffPolicy,
        now: u64,
    ) -> (Self, LoadOutcome) {
        let read = || -> Result<Option<Vec<u8>>, BookError> {
            let meta = match std::fs::metadata(path) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            if meta.len() > MAX_BOOK_FILE {
                return Err(BookError::TooLarge(meta.len()));
            }
            Ok(Some(std::fs::read(path)?))
        };
        let result = match read() {
            Ok(None) => return (Self::new(policy, limits, backoff), LoadOutcome::Missing),
            Ok(Some(bytes)) => Self::decode(&bytes, magic, policy, limits, backoff, now),
            Err(e) => Err(e),
        };
        match result {
            Ok(book) => {
                let outcome = LoadOutcome::Loaded {
                    tried: book.tried.len(),
                    new: book.new.len(),
                    fixed: book.fixed.len(),
                };
                (book, outcome)
            }
            Err(error) => {
                let kept_as = fsutil::move_aside(path, now);
                (
                    Self::new(policy, limits, backoff),
                    LoadOutcome::Unusable { error, kept_as },
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    const NOW: u64 = 1_800_000_000;
    const MAGIC: [u8; 4] = *b"QBQ1";

    fn public() -> AddrPolicy {
        AddrPolicy {
            allow_private: false,
        }
    }

    fn book() -> PeerBook {
        PeerBook::new(public(), BookLimits::default(), BackoffPolicy::default())
    }

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    /// A public address: `a.b` is the /16.
    fn at(a: u8, b: u8, c: u8, d: u8) -> SocketAddr {
        SocketAddr::from(([a, b, c, d], 40333))
    }

    fn ad(endpoint: SocketAddr, source: Source, origin: Option<SocketAddr>) -> Advert {
        Advert {
            endpoint,
            source,
            origin: origin.map(NetGroup::of),
            capabilities: Capabilities::FULL,
            last_seen: NOW - 100,
        }
    }

    /// 200 tried peers in 100 groups, two per group.
    fn with_tried(b: &mut PeerBook) -> Vec<SocketAddr> {
        let mut v = Vec::new();
        for g in 0..100u8 {
            for h in 1..=2u8 {
                let a = at(20 + g / 50, g, 1, h);
                b.mark_success(a, Source::PeerExchange, Capabilities::FULL, NOW - 500);
                v.push(a);
            }
        }
        assert_eq!(b.tried_len(), 200);
        v
    }

    fn tried_snapshot(b: &PeerBook) -> Vec<Entry> {
        let mut v: Vec<Entry> = b.tried().cloned().collect();
        v.sort_by_key(|e| e.endpoint);
        v
    }

    fn assert_within_caps(b: &PeerBook) {
        let l = b.limits();
        assert!(b.tried_len() <= l.tried_max);
        assert!(b.new_len() <= l.new_max);
        let mut groups: HashMap<NetGroup, usize> = HashMap::new();
        let mut origins: HashMap<NetGroup, usize> = HashMap::new();
        let mut sources: HashMap<Source, usize> = HashMap::new();
        for e in b.new_entries() {
            *groups.entry(NetGroup::of(e.endpoint)).or_default() += 1;
            if let Some(o) = e.origin {
                *origins.entry(o).or_default() += 1;
            }
            *sources.entry(e.source).or_default() += 1;
        }
        assert!(groups.values().all(|c| *c <= l.new_per_group));
        assert!(origins.values().all(|c| *c <= l.new_per_origin));
        for (s, c) in &sources {
            assert!(*c <= l.source_quota(*s), "{s:?}: {c}");
        }
        // The running counters agree with a recount.
        assert_eq!(groups, b.new_groups);
        assert_eq!(origins, b.new_origins);
        assert_eq!(sources, b.new_sources);
        let mut tg: HashMap<NetGroup, usize> = HashMap::new();
        for e in b.tried() {
            *tg.entry(NetGroup::of(e.endpoint)).or_default() += 1;
        }
        assert!(tg.values().all(|c| *c <= l.tried_per_group));
        assert_eq!(tg, b.tried_groups);
    }

    #[test]
    fn a_flood_of_100_000_advertisements_from_one_peer_leaves_tried_intact() {
        let mut b = book();
        with_tried(&mut b);
        let before = tried_snapshot(&b);
        let flooder = at(66, 66, 1, 1);
        let mut added = 0;
        for i in 0..100_000u32 {
            // 100,000 distinct public addresses spread over many groups.
            let a = at(
                70 + (i / 60_000) as u8,
                (i / 250 % 240) as u8,
                (i % 250) as u8,
                1 + (i % 200) as u8,
            );
            if b.add_advertised(ad(a, Source::PeerExchange, Some(flooder)), NOW)
                == AddOutcome::Added
            {
                added += 1;
            }
        }
        assert_eq!(added, b.limits().new_per_origin);
        assert_eq!(b.new_len(), b.limits().new_per_origin);
        assert_eq!(tried_snapshot(&b), before, "no tried entry changed or left");
        assert_within_caps(&b);
        // The same flood naming the tried peers themselves changes nothing.
        for e in &before {
            assert_eq!(
                b.add_advertised(ad(e.endpoint, Source::PeerExchange, Some(flooder)), NOW),
                AddOutcome::Known
            );
        }
        assert_eq!(tried_snapshot(&b), before);
    }

    #[test]
    fn a_flood_from_many_peers_in_one_16_leaves_tried_intact_and_stays_within_caps() {
        let mut b = book();
        with_tried(&mut b);
        let before = tried_snapshot(&b);
        let mut added = 0;
        for i in 0..100_000u32 {
            // 1,000 advertisers, all in 66.66.0.0/16, 100 addresses each.
            let peer = at(66, 66, (i / 100 % 250) as u8, 1 + (i / 100 / 250) as u8);
            let a = at(
                80 + (i / 60_000) as u8,
                (i / 250 % 240) as u8,
                (i % 250) as u8,
                1 + (i % 200) as u8,
            );
            if b.add_advertised(ad(a, Source::PeerExchange, Some(peer)), NOW) == AddOutcome::Added {
                added += 1;
            }
        }
        // One /16 of advertisers counts as one origin.
        assert_eq!(added, b.limits().new_per_origin);
        assert_eq!(b.new_len(), b.limits().new_per_origin);
        assert_eq!(tried_snapshot(&b), before);
        assert_within_caps(&b);
    }

    #[test]
    fn a_flood_from_many_networks_fills_new_only_up_to_its_caps() {
        let mut b = book();
        with_tried(&mut b);
        let before = tried_snapshot(&b);
        // 100,000 advertisements from 5,000 different /16 networks.
        for i in 0..100_000u32 {
            let p = i / 20;
            let peer = at(100 + (p / 250) as u8, (p % 250) as u8, 1, 1);
            let a = at(
                130 + (i / 50_000) as u8,
                (i / 200 % 250) as u8,
                (i % 200) as u8,
                1,
            );
            b.add_advertised(ad(a, Source::PeerExchange, Some(peer)), NOW);
        }
        assert_eq!(
            b.new_len(),
            b.limits().source_quota(Source::PeerExchange),
            "peer exchange alone cannot take more than its share of `new`"
        );
        assert_eq!(tried_snapshot(&b), before);
        assert_within_caps(&b);

        // All advertised addresses in one target /16: the group cap holds.
        let mut b = book();
        for i in 0..100_000u32 {
            let peer = at(100 + (i / 20 / 250 % 100) as u8, (i / 20 % 250) as u8, 1, 1);
            let a = SocketAddr::from((
                [45, 67, (i / 250 % 250) as u8, (i % 250) as u8],
                10_000 + (i / 62_500) as u16,
            ));
            b.add_advertised(ad(a, Source::PeerExchange, Some(peer)), NOW);
        }
        assert_eq!(b.new_len(), b.limits().new_per_group);
        assert_within_caps(&b);
    }

    /// Fills `new` to its total cap. No single kind of source may fill it,
    /// so the entries come from several; `origin` names the advertiser of
    /// the `i`-th entry.
    fn fill_new(b: &mut PeerBook, origin: impl Fn(u32) -> Option<SocketAddr>) {
        let mut i = 0u32;
        for s in [
            Source::PeerExchange,
            Source::Dht,
            Source::Dns,
            Source::Inbound,
        ] {
            for _ in 0..b.limits().source_quota(s) {
                let a = at(60 + (i / 250) as u8, (i % 250) as u8, 1, 1);
                assert_eq!(
                    b.add_advertised(ad(a, s, origin(i)), NOW),
                    AddOutcome::Added
                );
                i += 1;
            }
        }
        assert_eq!(b.new_len(), b.limits().new_max, "the table is full");
    }

    #[test]
    fn a_full_new_table_gives_way_only_to_an_advertiser_holding_clearly_less() {
        let limits = BookLimits {
            new_max: 64,
            new_per_origin: 8,
            ..BookLimits::default()
        };
        let mut b = PeerBook::new(public(), limits, BackoffPolicy::default());
        // Eight advertisers, eight entries each.
        fill_new(&mut b, |i| Some(at(50, (i / 8) as u8, 1, 1)));
        assert!(b.new_origins.values().all(|c| *c == 8));

        // An advertiser at its cap gets nothing more in.
        let out = b.add_advertised(
            ad(at(90, 1, 1, 1), Source::Seed, Some(at(50, 0, 1, 1))),
            NOW,
        );
        assert_eq!(out, AddOutcome::Rejected(RejectReason::OriginCap));

        // A newcomer holding nothing takes the stalest entry of an
        // advertiser holding the most; the table does not grow.
        let stranger = at(51, 1, 1, 1);
        for n in 0..3u8 {
            let out = b.add_advertised(ad(at(91, n, 1, 1), Source::Seed, Some(stranger)), NOW);
            assert_eq!(out, AddOutcome::Added);
            assert_eq!(b.new_len(), 64);
        }
        assert_eq!(b.new_origins[&NetGroup::of(stranger)], 3);
        assert_eq!(b.new_origins.values().filter(|c| **c == 7).count(), 3);

        // An advertiser that holds nearly as much as the largest does not
        // get to push anyone out: the table is simply full for it.
        let seven = *b.new_origins.iter().find(|(_, c)| **c == 7).unwrap().0;
        let out = b.add_advertised(
            Advert {
                origin: Some(seven),
                ..ad(at(92, 1, 1, 1), Source::Manual, None)
            },
            NOW,
        );
        assert_eq!(out, AddOutcome::Rejected(RejectReason::Full));
        assert_eq!(b.new_len(), 64);
        assert_within_caps(&b);
    }

    #[test]
    fn terrible_entries_make_room_when_new_is_full() {
        let limits = BookLimits {
            new_max: 64,
            ..BookLimits::default()
        };
        let mut b = PeerBook::new(public(), limits, BackoffPolicy::default());
        let mut rng = StdRng::seed_from_u64(1);
        fill_new(&mut b, |_| None);
        // Full of ordinary entries: a newcomer waits.
        let newcomer = ad(at(90, 1, 1, 1), Source::Seed, None);
        assert_eq!(
            b.add_advertised(newcomer, NOW),
            AddOutcome::Rejected(RejectReason::Full)
        );
        // One entry fails three times without ever having worked: it is replaceable.
        let bad = at(60, 3, 1, 1);
        for _ in 0..TERRIBLE_FAILURES {
            b.mark_failure(bad, NOW, &mut rng);
        }
        assert_eq!(b.add_advertised(newcomer, NOW), AddOutcome::Added);
        assert!(b.get(&bad).is_none());
        assert_eq!(b.new_len(), 64);
        // So is one nobody has mentioned for a month.
        let later = NOW + STALE_NEW_SECS + 3600 + 1;
        assert_eq!(
            b.add_advertised(
                Advert {
                    last_seen: later,
                    ..ad(at(91, 1, 1, 1), Source::Seed, None)
                },
                later
            ),
            AddOutcome::Added
        );
        assert_eq!(b.new_len(), 64);
        assert_within_caps(&b);
    }
    #[test]
    fn unroutable_advertisements_are_rejected_on_a_public_network() {
        let mut b = book();
        for bad in [
            "127.0.0.1:40333",
            "10.0.0.1:40333",
            "192.168.1.1:40333",
            "169.254.1.1:40333",
            "224.0.0.1:40333",
            "0.0.0.0:40333",
            "240.0.0.1:40333",
            "[::1]:40333",
            "[fe80::1]:40333",
            "[ff02::1]:40333",
            "8.8.8.8:22",
            "8.8.8.8:0",
        ] {
            assert_eq!(
                b.add_advertised(ad(addr(bad), Source::PeerExchange, None), NOW),
                AddOutcome::Rejected(RejectReason::BadAddress),
                "{bad}"
            );
        }
        assert_eq!(b.new_len(), 0);
        // A development network takes local addresses, still not special ones.
        let mut dev = PeerBook::new(
            AddrPolicy {
                allow_private: true,
            },
            BookLimits::default(),
            BackoffPolicy::default(),
        );
        assert_eq!(
            dev.add_advertised(ad(addr("127.0.0.1:42333"), Source::PeerExchange, None), NOW),
            AddOutcome::Added
        );
        assert_eq!(
            dev.add_advertised(ad(addr("224.0.0.1:42333"), Source::PeerExchange, None), NOW),
            AddOutcome::Rejected(RejectReason::BadAddress)
        );
        // A mapped address is stored as the IPv4 address it is.
        assert_eq!(
            b.add_advertised(
                ad(addr("[::ffff:8.8.4.4]:40333"), Source::PeerExchange, None),
                NOW
            ),
            AddOutcome::Added
        );
        assert_eq!(
            b.add_advertised(ad(addr("8.8.4.4:40333"), Source::PeerExchange, None), NOW),
            AddOutcome::Updated
        );
    }

    #[test]
    fn only_a_completed_handshake_moves_an_address_to_tried() {
        let mut b = book();
        let mut rng = StdRng::seed_from_u64(2);
        let a = at(60, 1, 1, 1);
        b.add_advertised(ad(a, Source::Dht, Some(at(61, 1, 1, 1))), NOW);
        assert_eq!(b.get(&a).unwrap().1, Table::New);
        b.mark_attempt(&CandidateKey::Addr(a), NOW + 1);
        b.mark_failure(a, NOW + 1, &mut rng);
        let (e, t) = b.get(&a).unwrap();
        assert_eq!(t, Table::New);
        assert_eq!(e.failures, 1);
        assert_eq!(e.last_attempt, NOW + 1);
        assert!(e.backoff_until >= NOW + 1 + 4 && e.backoff_until <= NOW + 1 + 6);
        assert_eq!(e.score, -2);

        b.mark_success(
            a,
            Source::Dht,
            Capabilities::FULL | Capabilities::RELAY,
            NOW + 10,
        );
        let (e, t) = b.get(&a).unwrap();
        assert_eq!(t, Table::Tried);
        assert_eq!(e.source, Source::Dht, "provenance is kept");
        assert_eq!(e.first_seen, NOW);
        assert_eq!(e.last_success, NOW + 10);
        assert_eq!(e.failures, 0);
        assert_eq!(e.backoff_until, 0);
        assert_eq!(e.score, 3);
        assert!(e.capabilities.contains(Capabilities::RELAY));
        assert_eq!((b.new_len(), b.tried_len()), (0, 1));

        // Consecutive failures back off exponentially within the jitter bounds.
        let policy = BackoffPolicy::default();
        for n in 1..=12u32 {
            b.mark_failure(a, NOW + 100, &mut rng);
            let e = b.get(&a).unwrap().0;
            assert_eq!(e.failures, n);
            let (lo, hi) = policy.bounds(n);
            let wait = e.backoff_until - (NOW + 100);
            assert!(wait >= lo.as_secs() && wait <= hi.as_secs(), "{n}: {wait}");
        }
        assert!(b.get(&a).unwrap().0.backoff_until <= NOW + 100 + 4320);
        // Still tried: it worked recently, however often it fails now.
        assert_eq!(b.get(&a).unwrap().1, Table::Tried);
        // Long dead and failing: dropped.
        let much_later = NOW + STALE_TRIED_SECS + 1000;
        b.mark_failure(a, much_later, &mut rng);
        assert!(b.get(&a).is_none());
        assert_within_caps(&b);
    }

    #[test]
    fn tried_keeps_at_most_eight_per_group_and_prefers_live_peers() {
        let mut b = book();
        let mut rng = StdRng::seed_from_u64(3);
        for h in 1..=8u8 {
            b.mark_success(at(60, 1, 1, h), Source::Dns, Capabilities::FULL, NOW);
        }
        assert_eq!(b.tried_len(), 8);
        // A ninth working peer of the same /16 does not displace a healthy one.
        let ninth = at(60, 1, 2, 1);
        b.mark_success(ninth, Source::Dns, Capabilities::FULL, NOW + 1);
        assert_eq!(b.tried_len(), 8);
        assert_eq!(b.get(&ninth).unwrap().1, Table::New);
        assert_eq!(b.get(&ninth).unwrap().0.last_success, NOW + 1);
        // Once one of the eight is failing, the newcomer takes its place.
        b.mark_failure(at(60, 1, 1, 5), NOW + 2, &mut rng);
        b.mark_success(ninth, Source::Dns, Capabilities::FULL, NOW + 3);
        assert_eq!(b.tried_len(), 8);
        assert_eq!(b.get(&ninth).unwrap().1, Table::Tried);
        assert!(b.get(&at(60, 1, 1, 5)).is_none());
        assert_within_caps(&b);

        // The total cap evicts the worst, never an anchor.
        let limits = BookLimits {
            tried_max: 4,
            ..BookLimits::default()
        };
        let mut b = PeerBook::new(public(), limits, BackoffPolicy::default());
        for g in 0..4u8 {
            b.mark_success(
                at(70, g, 1, 1),
                Source::Dns,
                Capabilities::FULL,
                NOW + u64::from(g),
            );
        }
        b.set_anchors(&[at(70, 0, 1, 1)]);
        b.mark_success(at(70, 9, 1, 1), Source::Dns, Capabilities::FULL, NOW + 100);
        assert_eq!(b.tried_len(), 4);
        assert!(b.get(&at(70, 0, 1, 1)).is_some(), "the anchor stays");
        assert!(
            b.get(&at(70, 1, 1, 1)).is_none(),
            "the stalest non-anchor went"
        );
    }

    #[test]
    fn manual_and_built_in_peers_are_kept_apart_and_never_evicted() {
        let limits = BookLimits {
            new_max: 4,
            tried_max: 4,
            fixed_max: 3,
            ..BookLimits::default()
        };
        let mut b = PeerBook::new(public(), limits, BackoffPolicy::default());
        let mut rng = StdRng::seed_from_u64(4);
        assert!(b.add_fixed("node.example.org:40333", Source::Manual, NOW));
        assert!(b.add_fixed("192.168.1.20:40333", Source::Manual, NOW));
        assert!(b.add_fixed("45.1.1.1:40333", Source::Seed, NOW));
        assert!(
            b.add_fixed("45.1.1.1:40333", Source::Seed, NOW),
            "already there"
        );
        assert!(
            !b.add_fixed("46.1.1.1:40333", Source::Manual, NOW),
            "list full"
        );
        assert_eq!(b.fixed_len(), 3);
        for bad in [
            "",
            "nocolon",
            ":40333",
            "host:notaport",
            "host:99999",
            "a b:1",
        ] {
            let mut x = book();
            assert!(!x.add_fixed(bad, Source::Manual, NOW), "{bad:?}");
        }
        let mut x = book();
        assert!(!x.add_fixed("0.0.0.0:40333", Source::Manual, NOW));
        assert!(!x.add_fixed("224.0.0.1:40333", Source::Manual, NOW));

        // A flood and any number of failures leave the fixed list alone.
        for i in 0..10_000u32 {
            let a = at(80, (i % 250) as u8, (i / 250) as u8, 1);
            b.add_advertised(
                ad(a, Source::PeerExchange, Some(at(81, (i % 199) as u8, 1, 1))),
                NOW,
            );
            b.mark_success(a, Source::PeerExchange, Capabilities::FULL, NOW);
        }
        for _ in 0..50 {
            b.fixed_failure("45.1.1.1:40333", NOW, &mut rng);
            b.fixed_failure("node.example.org:40333", NOW, &mut rng);
        }
        assert_eq!(b.fixed_len(), 3);
        let seed = b.fixed().iter().find(|f| f.source == Source::Seed).unwrap();
        assert_eq!(seed.failures, 50);
        assert!(
            seed.backoff_until <= NOW + 4320,
            "capped at an hour plus jitter"
        );
        assert!(b.tried_len() <= 4 && b.new_len() <= 4);
        // Only the operator removes a manual peer; a built-in one is not removable.
        assert!(!b.remove_fixed("45.1.1.1:40333"));
        assert!(b.remove_fixed("node.example.org:40333"));
        assert_eq!(b.fixed_len(), 2);
        b.fixed_success("45.1.1.1:40333", Capabilities::FULL, NOW + 5);
        let seed = b.fixed().iter().find(|f| f.source == Source::Seed).unwrap();
        assert_eq!(
            (seed.failures, seed.backoff_until, seed.last_success),
            (0, 0, NOW + 5)
        );
    }

    #[test]
    fn a_failed_seed_or_an_empty_dns_answer_never_clears_the_book() {
        let mut b = book();
        let mut rng = StdRng::seed_from_u64(5);
        let tried = with_tried(&mut b);
        for i in 0..50u8 {
            b.add_advertised(ad(at(90, i, 1, 1), Source::Dns, None), NOW);
        }
        b.add_fixed("45.1.1.1:40333", Source::Seed, NOW);
        let before = (tried_snapshot(&b), b.new_len());
        // The seed fails over and over; a DNS seed answers with nothing
        // (which is simply no advertisement at all).
        for n in 0..500u64 {
            b.fixed_failure("45.1.1.1:40333", NOW + n, &mut rng);
        }
        let empty_answer: Vec<SocketAddr> = Vec::new();
        for a in empty_answer {
            b.add_advertised(ad(a, Source::Dns, None), NOW);
        }
        assert_eq!((tried_snapshot(&b), b.new_len()), before);
        assert_eq!(b.tried_len(), tried.len());
    }

    struct Ctx {
        busy: HashSet<SocketAddr>,
        busy_fixed: HashSet<String>,
        groups: HashMap<NetGroup, usize>,
        sources: HashMap<Source, usize>,
    }

    impl Ctx {
        fn new() -> Self {
            Self {
                busy: HashSet::new(),
                busy_fixed: HashSet::new(),
                groups: HashMap::new(),
                sources: HashMap::new(),
            }
        }

        fn select(&self, b: &PeerBook, now: u64, rng: &mut StdRng) -> Option<Candidate> {
            self.select_with(b, now, rng, false, false)
        }

        fn select_with(
            &self,
            b: &PeerBook,
            now: u64,
            rng: &mut StdRng,
            use_seeds: bool,
            prefer_unrepresented: bool,
        ) -> Option<Candidate> {
            b.select(
                &SelectContext {
                    now,
                    busy_addrs: &self.busy,
                    busy_fixed: &self.busy_fixed,
                    outbound_groups: &self.groups,
                    outbound_sources: &self.sources,
                    banned: &|_| false,
                    max_per_group: 2,
                    max_per_source: 4,
                    use_seeds,
                    prefer_unrepresented,
                },
                rng,
            )
        }

        /// Treats the candidate as connected.
        fn connect(&mut self, c: &Candidate) {
            match &c.key {
                CandidateKey::Addr(a) => {
                    self.busy.insert(*a);
                    if c.tier != Tier::Manual {
                        *self.groups.entry(NetGroup::of(*a)).or_default() += 1;
                    }
                }
                CandidateKey::Fixed(t) => {
                    self.busy_fixed.insert(t.clone());
                    if let Ok(a) = t.parse::<SocketAddr>() {
                        self.busy.insert(a);
                        if c.tier != Tier::Manual {
                            *self.groups.entry(NetGroup::of(a)).or_default() += 1;
                        }
                    }
                }
            }
            *self.sources.entry(c.source).or_default() += 1;
        }
    }

    #[test]
    fn outbound_selection_never_exceeds_two_per_group_when_alternatives_exist() {
        for seed in 0..40u64 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut b = book();
            // One operator runs many nodes in 60.1.0.0/16; honest peers are
            // scattered, one or two per group.
            for h in 1..=8u8 {
                b.mark_success(
                    at(60, 1, 1, h),
                    Source::PeerExchange,
                    Capabilities::FULL,
                    NOW,
                );
            }
            for i in 0..32u8 {
                b.add_advertised(
                    ad(
                        at(60, 1, 2, 1 + i),
                        Source::PeerExchange,
                        Some(at(60, 1, 9, 9)),
                    ),
                    NOW,
                );
            }
            for g in 0..12u8 {
                b.mark_success(at(61, g, 1, 1), Source::Dht, Capabilities::FULL, NOW);
            }
            for g in 0..12u8 {
                b.add_advertised(ad(at(62, g, 1, 1), Source::Dns, None), NOW);
            }
            let mut ctx = Ctx::new();
            for slot in 0..8 {
                let c = ctx
                    .select(&b, NOW, &mut rng)
                    .unwrap_or_else(|| panic!("seed {seed}: slot {slot} has a candidate"));
                ctx.connect(&c);
            }
            assert_eq!(ctx.busy.len(), 8);
            let crowd = NetGroup::of(at(60, 1, 1, 1));
            assert!(
                ctx.groups.get(&crowd).copied().unwrap_or(0) <= 2,
                "seed {seed}"
            );
            assert!(
                ctx.groups.values().all(|c| *c <= 2),
                "seed {seed}: {:?}",
                ctx.groups
            );
            // The sources are spread as well: no source holds more than half.
            assert!(
                ctx.sources.values().all(|c| *c <= 4),
                "seed {seed}: {:?}",
                ctx.sources
            );
            assert!(ctx.sources.len() >= 2, "seed {seed}");
        }
    }

    #[test]
    fn a_group_gets_a_third_connection_only_when_the_book_knows_nothing_else() {
        let mut rng = StdRng::seed_from_u64(9);
        // Alternatives exist but are backing off: wait, do not exceed.
        let mut b = book();
        for h in 1..=8u8 {
            b.mark_success(
                at(60, 1, 1, h),
                Source::PeerExchange,
                Capabilities::FULL,
                NOW,
            );
        }
        let other = at(61, 1, 1, 1);
        b.mark_success(other, Source::PeerExchange, Capabilities::FULL, NOW);
        b.mark_failure(other, NOW, &mut rng);
        let mut ctx = Ctx::new();
        for _ in 0..2 {
            let c = ctx.select(&b, NOW, &mut rng).unwrap();
            assert_eq!(
                NetGroup::of(at(60, 1, 1, 1)),
                match &c.key {
                    CandidateKey::Addr(a) => NetGroup::of(*a),
                    CandidateKey::Fixed(_) => panic!("no fixed peers here"),
                }
            );
            ctx.connect(&c);
        }
        assert_eq!(
            ctx.select(&b, NOW, &mut rng),
            None,
            "waits for the alternative"
        );
        // When its backoff ends, the alternative is chosen.
        let c = ctx.select(&b, NOW + 10, &mut rng).unwrap();
        assert_eq!(c.key, CandidateKey::Addr(other));

        // The book holds one group only: staying connected comes first.
        let mut b = book();
        for h in 1..=8u8 {
            b.mark_success(
                at(60, 1, 1, h),
                Source::PeerExchange,
                Capabilities::FULL,
                NOW,
            );
        }
        let mut ctx = Ctx::new();
        for _ in 0..8 {
            let c = ctx.select(&b, NOW, &mut rng).unwrap();
            ctx.connect(&c);
        }
        assert_eq!(ctx.busy.len(), 8);
        assert_eq!(ctx.select(&b, NOW, &mut rng), None, "nothing left");
    }

    #[test]
    fn candidates_come_in_the_bootstrap_order() {
        let mut rng = StdRng::seed_from_u64(10);
        let mut b = book();
        let anchor = at(60, 1, 1, 1);
        let tried = at(61, 1, 1, 1);
        b.mark_success(anchor, Source::PeerExchange, Capabilities::FULL, NOW);
        b.mark_success(tried, Source::PeerExchange, Capabilities::FULL, NOW);
        b.set_anchors(&[anchor]);
        assert_eq!(b.anchors(), vec![anchor]);
        b.add_fixed("62.1.1.1:40333", Source::Manual, NOW);
        b.add_advertised(ad(at(63, 1, 1, 1), Source::Dns, None), NOW);
        b.add_fixed("64.1.1.1:40333", Source::Seed, NOW);
        b.add_advertised(ad(at(65, 1, 1, 1), Source::Dht, Some(at(1, 1, 1, 1))), NOW);
        b.add_advertised(
            ad(at(66, 1, 1, 1), Source::Inbound, Some(at(2, 1, 1, 1))),
            NOW,
        );

        let mut ctx = Ctx::new();
        let mut order = Vec::new();
        while let Some(c) = ctx.select_with(&b, NOW, &mut rng, true, false) {
            order.push(c.tier);
            ctx.connect(&c);
        }
        assert_eq!(
            order,
            vec![
                Tier::Anchor,
                Tier::Tried,
                Tier::Manual,
                Tier::Dns,
                Tier::FallbackSeed,
                Tier::Dht,
                Tier::Other
            ]
        );
        // Built-in fallback addresses are skipped while the node has peers.
        let ctx = Ctx::new();
        let mut seen_seed = false;
        let mut c2 = Ctx::new();
        while let Some(c) = c2.select(&b, NOW, &mut rng) {
            seen_seed |= c.tier == Tier::FallbackSeed;
            c2.connect(&c);
        }
        assert!(!seen_seed);
        // Banned and busy addresses are never offered.
        let banned = |a: SocketAddr| a == anchor;
        let got = b.select(
            &SelectContext {
                now: NOW,
                busy_addrs: &HashSet::from([tried]),
                busy_fixed: &ctx.busy_fixed,
                outbound_groups: &ctx.groups,
                outbound_sources: &ctx.sources,
                banned: &banned,
                max_per_group: 2,
                max_per_source: 4,
                use_seeds: false,
                prefer_unrepresented: false,
            },
            &mut rng,
        );
        assert_eq!(got.unwrap().tier, Tier::Manual);
    }

    #[test]
    fn manual_peers_are_offered_whatever_the_slots_and_the_diversity_rules_say() {
        let mut rng = StdRng::seed_from_u64(15);
        let mut b = book();
        // Two in one /16 and a host name: the operator's business.
        for t in ["60.1.1.1:40333", "60.1.1.2:40333", "node.example.org:40333"] {
            assert!(b.add_fixed(t, Source::Manual, NOW));
        }
        b.add_fixed("61.1.1.1:40333", Source::Seed, NOW);
        let no_addrs = HashSet::new();
        let mut busy_fixed = HashSet::new();
        let mut picked = Vec::new();
        while let Some(c) = b.select_manual(NOW, &no_addrs, &busy_fixed, &|_| false) {
            assert_eq!((c.tier, c.source), (Tier::Manual, Source::Manual));
            let CandidateKey::Fixed(t) = c.key else {
                panic!("manual peers are fixed targets");
            };
            busy_fixed.insert(t.clone());
            picked.push(t);
        }
        assert_eq!(picked.len(), 3, "all three, never the built-in address");
        assert!(!picked.contains(&"61.1.1.1:40333".to_string()));

        // Backoff, local bans and existing connections are respected.
        let none = HashSet::new();
        b.fixed_failure("60.1.1.1:40333", NOW, &mut rng);
        b.fixed_failure("node.example.org:40333", NOW, &mut rng);
        let only = b.select_manual(NOW, &no_addrs, &none, &|_| false).unwrap();
        assert_eq!(only.key, CandidateKey::Fixed("60.1.1.2:40333".into()));
        let banned = |a: SocketAddr| a == addr("60.1.1.2:40333");
        assert_eq!(b.select_manual(NOW, &no_addrs, &none, &banned), None);
        let connected = HashSet::from([addr("60.1.1.2:40333")]);
        assert_eq!(b.select_manual(NOW, &connected, &none, &|_| false), None);
        assert!(
            b.select_manual(NOW + 10, &connected, &none, &|_| false)
                .is_some(),
            "after the backoff the others are offered again"
        );
    }

    #[test]
    fn partition_recovery_prefers_groups_and_sources_without_a_connection() {
        let mut rng = StdRng::seed_from_u64(11);
        let mut b = book();
        for g in 0..6u8 {
            b.mark_success(
                at(60, g, 1, 1),
                Source::PeerExchange,
                Capabilities::FULL,
                NOW,
            );
        }
        let fresh = at(70, 1, 1, 1);
        b.add_advertised(ad(fresh, Source::Dht, Some(at(71, 1, 1, 1))), NOW);
        let mut ctx = Ctx::new();
        // Two peer-exchange peers are connected already.
        for _ in 0..2 {
            let c = ctx.select(&b, NOW, &mut rng).unwrap();
            assert_eq!(c.source, Source::PeerExchange);
            ctx.connect(&c);
        }
        // Ordinarily the next one is another tried peer...
        let c = ctx.select(&b, NOW, &mut rng).unwrap();
        assert_eq!(c.tier, Tier::Tried);
        // ...in partition recovery it is the one from a source not yet used.
        let c = ctx.select_with(&b, NOW, &mut rng, false, true).unwrap();
        assert_eq!(c.key, CandidateKey::Addr(fresh));
    }

    #[test]
    fn the_address_sample_is_partial_and_rounded() {
        let mut rng = StdRng::seed_from_u64(12);
        let mut b = book();
        with_tried(&mut b);
        for i in 0..200u8 {
            b.add_advertised(ad(at(90, i, 1, 1), Source::Dns, None), NOW);
        }
        let s = b.sample(250, NOW, &mut rng);
        assert_eq!(s.len(), 100, "a quarter of 400 known addresses");
        assert!(s.iter().all(|e| e.last_seen % 3600 == 0));
        let unverified = s
            .iter()
            .filter(|e| b.get(&e.endpoint).unwrap().1 == Table::New)
            .count();
        assert!(unverified <= 50, "{unverified}");
        let distinct: HashSet<SocketAddr> = s.iter().map(|e| e.endpoint).collect();
        assert_eq!(distinct.len(), s.len());
        // Two samples differ: nobody learns the book by asking once.
        let t = b.sample(250, NOW, &mut rng);
        assert_ne!(
            s.iter().map(|e| e.endpoint).collect::<Vec<_>>(),
            t.iter().map(|e| e.endpoint).collect::<Vec<_>>()
        );
        assert!(b.sample(10, NOW, &mut rng).len() <= 10);
        assert!(book().sample(250, NOW, &mut rng).is_empty());
        // A small book is shared whole (there is little to hide and much to gain).
        let mut small = book();
        for g in 0..10u8 {
            small.mark_success(at(60, g, 1, 1), Source::Dns, Capabilities::FULL, NOW);
        }
        assert_eq!(small.sample(250, NOW, &mut rng).len(), 10);
    }

    fn sample_book() -> PeerBook {
        let mut b = book();
        let mut rng = StdRng::seed_from_u64(13);
        let tried = with_tried(&mut b);
        b.set_anchors(&tried[..2]);
        b.mark_failure(tried[5], NOW - 10, &mut rng);
        b.mark_attempt(&CandidateKey::Addr(tried[6]), NOW - 20);
        b.adjust_score(tried[7], -40);
        for i in 0..100u8 {
            let s = Source::ALL[usize::from(i) % 6];
            let origin = (s != Source::Dns).then(|| at(100, i, 1, 1));
            b.add_advertised(ad(at(90, i, 1, 1), s, origin), NOW);
        }
        b.add_advertised(
            ad(
                addr("[2a01:4f8::1]:40333"),
                Source::Dht,
                Some(addr("[2a01:4f9::1]:1")),
            ),
            NOW,
        );
        b.add_fixed("node.example.org:40333", Source::Manual, NOW);
        b.add_fixed("45.1.1.1:40333", Source::Manual, NOW);
        b.fixed_failure("45.1.1.1:40333", NOW - 5, &mut rng);
        b.add_fixed("46.1.1.1:40333", Source::Seed, NOW);
        b
    }

    fn new_snapshot(b: &PeerBook) -> Vec<Entry> {
        let mut v: Vec<Entry> = b.new_entries().cloned().collect();
        v.sort_by_key(|e| e.endpoint);
        v
    }

    #[test]
    fn the_book_round_trips_through_its_file_format() {
        let b = sample_book();
        let bytes = b.encode(&MAGIC, NOW);
        assert_eq!(&bytes[..8], b"QBQPEERS");
        assert_eq!(bytes[8..12], BOOK_FORMAT_VERSION.to_le_bytes());
        assert_eq!(
            bytes,
            b.encode(&MAGIC, NOW),
            "the encoding is deterministic"
        );
        let back = PeerBook::decode(
            &bytes,
            &MAGIC,
            public(),
            BookLimits::default(),
            BackoffPolicy::default(),
            NOW,
        )
        .unwrap();
        assert_eq!(tried_snapshot(&back), tried_snapshot(&b));
        assert_eq!(new_snapshot(&back), new_snapshot(&b));
        assert_eq!(back.anchors().len(), 2);
        // Manual peers come back with their history; built-in ones come from
        // the configuration of the running build, not from the file.
        let manual: Vec<&FixedEntry> = b
            .fixed()
            .iter()
            .filter(|f| f.source == Source::Manual)
            .collect();
        assert_eq!(back.fixed().iter().collect::<Vec<_>>(), manual);
        assert_eq!(back.fixed()[1].failures, 1);
        assert_within_caps(&back);
        // Every per-entry field survived.
        let e = back.tried().find(|e| e.failures == 1).unwrap();
        assert!(e.backoff_until > NOW - 10);
        assert!(back.tried().any(|e| e.score == -35));
        assert!(back.tried().any(|e| e.last_attempt == NOW - 20));
        assert!(
            back.new_entries()
                .any(|e| e.source == Source::Inbound && e.origin.is_some())
        );
    }

    #[test]
    fn the_book_is_saved_atomically_and_loaded_on_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("net").join("peers.dat");
        let load = |now| {
            PeerBook::load(
                &path,
                &MAGIC,
                public(),
                BookLimits::default(),
                BackoffPolicy::default(),
                now,
            )
        };
        let (empty, outcome) = load(NOW);
        assert!(matches!(outcome, LoadOutcome::Missing));
        assert_eq!(empty.tried_len() + empty.new_len(), 0);

        let b = sample_book();
        b.save(&path, &MAGIC, NOW).unwrap();
        let first = std::fs::read(&path).unwrap();
        let (back, outcome) = load(NOW);
        assert!(
            matches!(
                outcome,
                LoadOutcome::Loaded {
                    tried: 200,
                    new: 101,
                    fixed: 2
                }
            ),
            "{outcome:?}"
        );
        assert_eq!(tried_snapshot(&back), tried_snapshot(&b));

        // Saving again replaces the file whole and leaves nothing else behind.
        let mut b2 = sample_book();
        b2.mark_success(at(95, 1, 1, 1), Source::Dns, Capabilities::FULL, NOW);
        b2.save(&path, &MAGIC, NOW + 1).unwrap();
        let second = std::fs::read(&path).unwrap();
        assert_ne!(first, second);
        let names: Vec<String> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["peers.dat"]);
        let (back, _) = load(NOW + 1);
        assert_eq!(back.tried_len(), 201);

        // A crash between writing the temporary file and renaming it leaves
        // the old book in place and readable.
        std::fs::write(fsutil::sibling(&path, "tmp"), &second[..second.len() / 2]).unwrap();
        let (back, outcome) = load(NOW + 1);
        assert!(matches!(outcome, LoadOutcome::Loaded { .. }));
        assert_eq!(back.tried_len(), 201);
        // The next save overwrites the leftover.
        b.save(&path, &MAGIC, NOW + 2).unwrap();
        assert!(!fsutil::sibling(&path, "tmp").exists());
        let (back, _) = load(NOW + 2);
        assert_eq!(back.tried_len(), 200);
    }

    #[test]
    fn a_corrupt_book_file_is_set_aside_and_the_node_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("peers.dat");
        let good = sample_book().encode(&MAGIC, NOW);
        let load = |magic: &[u8; 4]| {
            PeerBook::load(
                &path,
                magic,
                public(),
                BookLimits::default(),
                BackoffPolicy::default(),
                NOW,
            )
        };
        let mut flipped = good.clone();
        flipped[good.len() / 2] ^= 0x10;
        let mut bad_version = good.clone();
        bad_version[8] = 9;
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("one flipped bit", flipped),
            ("truncated", good[..good.len() - 7].to_vec()),
            ("cut to half", good[..good.len() / 2].to_vec()),
            ("empty", Vec::new()),
            ("text", b"203.0.113.5:30333\n198.51.100.7:30333\n".to_vec()),
            (
                "random",
                (0..5000u32).map(|i| (i * 31 % 251) as u8).collect(),
            ),
            ("unknown version", bad_version),
            ("appended byte", [good.clone(), vec![0]].concat()),
        ];
        for (i, (name, bytes)) in cases.into_iter().enumerate() {
            std::fs::write(&path, &bytes).unwrap();
            let (b, outcome) = load(&MAGIC);
            assert_eq!(b.tried_len() + b.new_len() + b.fixed_len(), 0, "{name}");
            let LoadOutcome::Unusable { error, kept_as } = outcome else {
                panic!("{name}: expected an unusable file, got {outcome:?}");
            };
            let kept = kept_as.unwrap_or_else(|| panic!("{name}: the bad file is kept"));
            assert_eq!(std::fs::read(&kept).unwrap(), bytes, "{name}: {error}");
            assert!(
                kept.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("peers.dat.corrupt-")
            );
            assert!(!path.exists(), "{name}: the bad file was moved away");
            // The node goes on and its next save works.
            b.save(&path, &MAGIC, NOW).unwrap();
            assert!(
                matches!(load(&MAGIC).1, LoadOutcome::Loaded { .. }),
                "{name}"
            );
            let kept_files = std::fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(kept_files, i + 2, "{name}: every bad file is kept");
        }
        // The specific errors.
        let err = |bytes: &[u8], magic: &[u8; 4]| {
            PeerBook::decode(
                bytes,
                magic,
                public(),
                BookLimits::default(),
                BackoffPolicy::default(),
                NOW,
            )
            .err()
            .unwrap()
        };
        let mut v = good.clone();
        v[8] = 9;
        assert!(matches!(err(&v, &MAGIC), BookError::UnsupportedVersion(9)));
        let mut v = good.clone();
        v[0] = b'X';
        assert!(matches!(err(&v, &MAGIC), BookError::BadMagic));
        let mut v = good.clone();
        v[100] ^= 1;
        assert!(matches!(err(&v, &MAGIC), BookError::Checksum));
        assert!(matches!(err(&good, b"QBT1"), BookError::WrongNetwork));
        // A book of another network is set aside too, not merged.
        std::fs::write(&path, &good).unwrap();
        let (b, outcome) = load(b"QBT1");
        assert!(matches!(
            outcome,
            LoadOutcome::Unusable {
                error: BookError::WrongNetwork,
                ..
            }
        ));
        assert_eq!(b.tried_len(), 0);
        // An oversized file is not even read.
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_BOOK_FILE + 1).unwrap();
        drop(f);
        let (_, outcome) = load(&MAGIC);
        assert!(matches!(
            outcome,
            LoadOutcome::Unusable {
                error: BookError::TooLarge(_),
                ..
            }
        ));
    }

    #[test]
    fn a_crafted_file_cannot_exceed_the_caps_or_silence_peers() {
        // A file with a valid checksum whose contents break every rule:
        // far more entries than the caps, local addresses, future times,
        // huge backoffs and scores, many anchors.
        let loose = BookLimits {
            tried_max: 100_000,
            tried_per_group: 100_000,
            new_max: 100_000,
            new_per_group: 100_000,
            new_per_origin: 100_000,
            fixed_max: 100_000,
        };
        let mut big = PeerBook::new(
            AddrPolicy {
                allow_private: true,
            },
            loose,
            BackoffPolicy::default(),
        );
        for i in 0..3000u32 {
            let a = at(60, 1, (i / 250) as u8, (i % 250) as u8 + 1);
            big.mark_success(a, Source::PeerExchange, Capabilities::FULL, NOW + 999_999);
        }
        for i in 0..20u8 {
            big.mark_success(
                addr(&format!("192.168.1.{i}:40333")),
                Source::Dns,
                Capabilities::FULL,
                NOW,
            );
        }
        for e in big.tried.values_mut() {
            e.anchor = true;
            e.backoff_until = u64::MAX;
            e.score = i32::MAX;
        }
        for i in 0..6000u32 {
            let a = at(70, (i % 250) as u8, (i / 250) as u8, 1);
            big.new_insert(Entry {
                endpoint: a,
                source: Source::PeerExchange,
                origin: Some(NetGroup::of(at(9, 9, 9, 9))),
                first_seen: u64::MAX,
                last_seen: u64::MAX,
                last_success: 0,
                last_attempt: u64::MAX,
                failures: 0,
                backoff_until: u64::MAX,
                score: i32::MIN,
                capabilities: Capabilities::FULL,
                anchor: true,
            });
        }
        let bytes = big.encode(&MAGIC, NOW);
        let b = PeerBook::decode(
            &bytes,
            &MAGIC,
            public(),
            BookLimits::default(),
            BackoffPolicy::default(),
            NOW,
        )
        .unwrap();
        assert_within_caps(&b);
        assert_eq!(b.tried_len(), 8, "one group: eight tried entries");
        assert_eq!(b.new_len(), 64, "one origin: sixty-four new entries");
        assert!(b.tried().all(|e| crate::netaddr::routable(e.endpoint.ip())));
        assert!(b.anchors().len() <= MAX_ANCHORS);
        for e in b.tried().chain(b.new_entries()) {
            assert!(e.backoff_until <= NOW + 4320, "{}", e.backoff_until);
            assert!(e.last_success <= NOW && e.first_seen <= NOW && e.last_attempt <= NOW);
            assert!((SCORE_MIN..=SCORE_MAX).contains(&e.score));
            assert!(e.last_seen <= NOW && e.last_seen % 3600 == 0);
        }
        assert!(b.new_entries().all(|e| !e.anchor));
    }

    #[test]
    fn scores_are_bounded_and_drift_back_to_zero() {
        let mut b = book();
        let a = at(60, 1, 1, 1);
        b.mark_success(a, Source::Dns, Capabilities::FULL, NOW);
        b.adjust_score(a, 10_000);
        assert_eq!(b.get(&a).unwrap().0.score, SCORE_MAX);
        b.adjust_score(a, i32::MIN);
        assert_eq!(b.get(&a).unwrap().0.score, SCORE_MIN);
        for _ in 0..100 {
            b.decay_scores();
        }
        assert_eq!(b.get(&a).unwrap().0.score, 0);
        b.decay_scores();
        assert_eq!(b.get(&a).unwrap().0.score, 0);
        // Scoring an unknown address does nothing and creates nothing.
        b.adjust_score(at(99, 1, 1, 1), -50);
        assert_eq!(b.tried_len() + b.new_len(), 1);
    }

    #[test]
    fn feelers_pick_unverified_addresses_that_may_be_tried_now() {
        let mut b = book();
        let mut rng = StdRng::seed_from_u64(14);
        let free = at(60, 1, 1, 1);
        let waiting = at(61, 1, 1, 1);
        b.add_advertised(ad(free, Source::Dns, None), NOW);
        b.add_advertised(ad(waiting, Source::Dns, None), NOW);
        b.mark_failure(waiting, NOW, &mut rng);
        b.mark_success(at(62, 1, 1, 1), Source::Dns, Capabilities::FULL, NOW);
        let none = HashSet::new();
        for _ in 0..20 {
            assert_eq!(
                b.select_feeler(NOW, &none, &|_| false, &mut rng),
                Some(free)
            );
        }
        assert_eq!(
            b.select_feeler(NOW, &HashSet::from([free]), &|_| false, &mut rng),
            None
        );
        assert_eq!(b.select_feeler(NOW, &none, &|a| a == free, &mut rng), None);
    }
}
