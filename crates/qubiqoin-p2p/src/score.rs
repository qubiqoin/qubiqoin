//! Local reputation: reports, misbehaviour points, rate limits, local bans.
//!
//! Everything in this module is local and temporary. A score is this node's
//! private opinion of a peer, formed only from what that peer did on this
//! node's own connections. No message carries a score, a ban or a request to
//! drop anyone, and nothing a peer, a seed or any key holder sends can change
//! another peer's score here. A ban is a refusal by this node to talk to one
//! address for a bounded time, held in memory and gone after a restart.
//!
//! This module has no upstream counterpart (upstream banned an address for a
//! fixed day on the first malformed message and kept no score).

use crate::netaddr::{ip_key, routable};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

/// Misbehaviour points at which a peer is banned locally.
pub const BAN_THRESHOLD: u32 = 100;
/// No local ban lasts longer than this, whoever asks for it.
pub const MAX_BAN_DURATION: Duration = Duration::from_secs(24 * 3600);
/// Bans held at once.
pub const MAX_BANS: usize = 4096;
/// One misbehaviour point is forgiven per this much time.
pub const FORGIVE_EVERY: Duration = Duration::from_secs(60);

/// What the node layer tells the manager about a peer's conduct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// Delivered a block this node did not have.
    UsefulBlock,
    /// Delivered a transaction this node did not have.
    UsefulTx,
    /// Delivered other data that was asked for and valid.
    UsefulData,
    /// Sent something that led nowhere (known already, not wanted).
    Useless,
    /// Did not answer a request in time.
    Timeout,
    /// Sent data that can never be valid.
    InvalidData,
    /// Sent far more than the protocol allows.
    Spam,
    /// Sent a block whose time is still ahead of this node's clock. That is
    /// not the peer's fault (clocks differ): never scored.
    TooEarly,
    /// This node failed to process the peer's data (a storage error, say).
    /// That is this node's problem: never scored.
    LocalError,
}

impl Report {
    /// Misbehaviour points this report adds to the connection.
    pub fn penalty(self) -> u32 {
        match self {
            Report::InvalidData => 100,
            Report::Spam => 20,
            Report::Timeout => 10,
            Report::Useless => 1,
            Report::UsefulBlock
            | Report::UsefulTx
            | Report::UsefulData
            | Report::TooEarly
            | Report::LocalError => 0,
        }
    }

    /// How the report moves the address's score in the peer book.
    pub fn book_delta(self) -> i32 {
        match self {
            Report::UsefulBlock => 2,
            Report::UsefulTx | Report::UsefulData => 1,
            Report::Useless | Report::TooEarly | Report::LocalError => 0,
            Report::Timeout => -5,
            Report::Spam => -10,
            Report::InvalidData => -50,
        }
    }

    /// Whether the report says anything about the peer at all.
    pub fn concerns_peer(self) -> bool {
        !matches!(self, Report::TooEarly | Report::LocalError)
    }
}

/// Misbehaviour points of one connection, forgiven slowly.
#[derive(Debug, Clone)]
pub struct Misbehaviour {
    points: u32,
    since: Instant,
}

impl Misbehaviour {
    pub fn new(now: Instant) -> Self {
        Self {
            points: 0,
            since: now,
        }
    }

    fn forgive(&mut self, now: Instant) {
        let steps = (now.saturating_duration_since(self.since).as_secs() / FORGIVE_EVERY.as_secs())
            .min(u64::from(u32::MAX)) as u32;
        if steps > 0 {
            self.points = self.points.saturating_sub(steps);
            self.since += FORGIVE_EVERY * steps;
        }
    }

    /// Adds points; true when the ban threshold is reached.
    pub fn add(&mut self, points: u32, now: Instant) -> bool {
        self.forgive(now);
        self.points = self.points.saturating_add(points);
        self.points >= BAN_THRESHOLD
    }

    pub fn points(&mut self, now: Instant) -> u32 {
        self.forgive(now);
        self.points
    }
}

/// A token bucket: `burst` at once, refilled at `per_minute`.
#[derive(Debug, Clone)]
pub struct TokenBucket {
    tokens: f64,
    burst: f64,
    per_sec: f64,
    last: Instant,
}

impl TokenBucket {
    pub fn new(per_minute: f64, burst: f64, now: Instant) -> Self {
        Self {
            tokens: burst,
            burst,
            per_sec: per_minute / 60.0,
            last: now,
        }
    }

    /// Takes one token if there is one.
    pub fn allow(&mut self, now: Instant) -> bool {
        self.take(1, now) == 1
    }

    /// Takes up to `n` tokens and returns how many it took.
    pub fn take(&mut self, n: usize, now: Instant) -> usize {
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + dt * self.per_sec).min(self.burst);
        self.last = now;
        let got = (self.tokens.floor() as usize).min(n);
        self.tokens -= got as f64;
        got
    }
}

/// What a local ban applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BanKey {
    /// A public address: the IPv4 address or the IPv6 /64.
    Ip(IpAddr),
    /// A non-public address and the listening port of the node behind it
    /// (many nodes of a development network share one loopback address).
    Local(IpAddr, u16),
}

impl BanKey {
    /// The key for a peer at `ip` whose node listens on `listen_port`
    /// (0 when unknown or not listening).
    pub fn of(ip: IpAddr, listen_port: u16) -> Self {
        let ip = ip.to_canonical();
        if routable(ip) {
            BanKey::Ip(ip_key(ip))
        } else {
            BanKey::Local(ip, listen_port)
        }
    }

    /// The key for an endpoint this node might dial.
    pub fn of_endpoint(a: SocketAddr) -> Self {
        Self::of(a.ip(), a.port())
    }
}

#[derive(Debug, Clone)]
pub struct Ban {
    pub until: Instant,
    pub reason: String,
}

/// This node's temporary refusals. Bounded; in memory only.
#[derive(Debug, Default)]
pub struct BanList {
    bans: HashMap<BanKey, Ban>,
}

impl BanList {
    /// Bans `key` for `duration`, at most [`MAX_BAN_DURATION`]. Returns the
    /// duration applied.
    pub fn ban(&mut self, key: BanKey, duration: Duration, reason: &str, now: Instant) -> Duration {
        let duration = duration.min(MAX_BAN_DURATION);
        self.purge(now);
        if self.bans.len() >= MAX_BANS
            && !self.bans.contains_key(&key)
            && let Some(soonest) = self
                .bans
                .iter()
                .min_by_key(|(_, b)| b.until)
                .map(|(k, _)| *k)
        {
            self.bans.remove(&soonest);
        }
        let reason: String = reason.chars().take(120).collect();
        self.bans.insert(
            key,
            Ban {
                until: now + duration,
                reason,
            },
        );
        duration
    }

    pub fn is_banned(&self, key: &BanKey, now: Instant) -> bool {
        self.bans.get(key).is_some_and(|b| b.until > now)
    }

    pub fn unban(&mut self, key: &BanKey) -> bool {
        self.bans.remove(key).is_some()
    }

    /// Forgets bans whose time has passed.
    pub fn purge(&mut self, now: Instant) {
        self.bans.retain(|_, b| b.until > now);
    }

    pub fn len(&self) -> usize {
        self.bans.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bans.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&BanKey, &Ban)> {
        self.bans.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_blocks_and_local_errors_are_never_scored_against_a_peer() {
        for r in [Report::TooEarly, Report::LocalError] {
            assert_eq!(r.penalty(), 0, "{r:?}");
            assert_eq!(r.book_delta(), 0, "{r:?}");
            assert!(!r.concerns_peer());
        }
        // However often they are reported, the peer is never banned for them.
        let t = Instant::now();
        let mut m = Misbehaviour::new(t);
        for _ in 0..100_000 {
            assert!(!m.add(Report::TooEarly.penalty(), t));
            assert!(!m.add(Report::LocalError.penalty(), t));
        }
        assert_eq!(m.points(t), 0);
    }

    #[test]
    fn score_events_have_the_documented_weights() {
        assert_eq!(Report::InvalidData.penalty(), BAN_THRESHOLD);
        assert_eq!(Report::Spam.penalty(), 20);
        assert_eq!(Report::Timeout.penalty(), 10);
        assert_eq!(Report::Useless.penalty(), 1);
        for good in [Report::UsefulBlock, Report::UsefulTx, Report::UsefulData] {
            assert_eq!(good.penalty(), 0);
            assert!(good.book_delta() > 0);
        }
        for bad in [Report::Timeout, Report::Spam, Report::InvalidData] {
            assert!(bad.book_delta() < 0);
        }
    }

    #[test]
    fn misbehaviour_reaches_the_threshold_and_is_forgiven_over_time() {
        let t = Instant::now();
        let mut m = Misbehaviour::new(t);
        // Invalid data bans at once.
        assert!(Misbehaviour::new(t).add(Report::InvalidData.penalty(), t));
        // Spam needs five reports in a short time.
        for _ in 0..4 {
            assert!(!m.add(Report::Spam.penalty(), t));
        }
        assert!(m.add(Report::Spam.penalty(), t));
        // Spread out over hours it never gets there.
        let mut m = Misbehaviour::new(t);
        for i in 0..50u64 {
            let at = t + Duration::from_secs(i * 1800);
            assert!(!m.add(Report::Spam.penalty(), at), "report {i}");
        }
        // One point a minute comes back.
        let mut m = Misbehaviour::new(t);
        m.add(30, t);
        assert_eq!(m.points(t + Duration::from_secs(59)), 30);
        assert_eq!(m.points(t + Duration::from_secs(60)), 29);
        assert_eq!(m.points(t + Duration::from_secs(600)), 20);
        assert_eq!(m.points(t + Duration::from_secs(86_400)), 0);
    }

    #[test]
    fn token_buckets_allow_a_burst_and_then_the_rate() {
        let t = Instant::now();
        let mut b = TokenBucket::new(60.0, 5.0, t);
        for _ in 0..5 {
            assert!(b.allow(t));
        }
        assert!(!b.allow(t));
        assert!(!b.allow(t + Duration::from_millis(900)));
        assert!(b.allow(t + Duration::from_millis(1900)));
        assert!(!b.allow(t + Duration::from_millis(1900)));
        // Idle time refills to the burst and no further.
        let later = t + Duration::from_secs(3600);
        assert_eq!(b.take(100, later), 5);
        assert_eq!(b.take(100, later), 0);
        assert_eq!(b.take(3, later + Duration::from_secs(10)), 3);
    }

    #[test]
    fn bans_are_temporary_bounded_and_capped_in_length() {
        let t = Instant::now();
        let mut l = BanList::default();
        let k = BanKey::of("8.8.8.8".parse().unwrap(), 40333);
        assert_eq!(k, BanKey::Ip("8.8.8.8".parse().unwrap()));
        let applied = l.ban(k, Duration::from_secs(600), "garbage", t);
        assert_eq!(applied, Duration::from_secs(600));
        assert!(l.is_banned(&k, t));
        assert!(l.is_banned(&k, t + Duration::from_secs(599)));
        assert!(
            !l.is_banned(&k, t + Duration::from_secs(600)),
            "it ends by itself"
        );
        // Nobody can ban for longer than a day, not even the local operator.
        let applied = l.ban(k, Duration::from_secs(10 * 365 * 86_400), "forever", t);
        assert_eq!(applied, MAX_BAN_DURATION);
        assert!(!l.is_banned(&k, t + MAX_BAN_DURATION));
        assert!(l.unban(&k));
        assert!(!l.is_banned(&k, t));

        // The list is bounded: the ban closest to its end makes room.
        for i in 0..(MAX_BANS as u32 + 500) {
            let ip = IpAddr::from((0x0b00_0000u32 + i).to_be_bytes());
            l.ban(
                BanKey::Ip(ip),
                Duration::from_secs(1000 + u64::from(i)),
                "x",
                t,
            );
        }
        assert_eq!(l.len(), MAX_BANS);
        l.purge(t + MAX_BAN_DURATION);
        assert!(l.is_empty());
        // A long reason is cut.
        l.ban(k, Duration::from_secs(1), &"r".repeat(10_000), t);
        assert_eq!(l.iter().next().unwrap().1.reason.len(), 120);
    }

    #[test]
    fn ban_keys_separate_nodes_that_share_a_loopback_address() {
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        assert_ne!(BanKey::of(lo, 5000), BanKey::of(lo, 5001));
        assert_eq!(
            BanKey::of(lo, 5000),
            BanKey::of_endpoint("127.0.0.1:5000".parse().unwrap())
        );
        // Public addresses are banned whole, whatever the port, and an IPv6
        // /64 is one unit.
        assert_eq!(
            BanKey::of_endpoint("8.8.8.8:1".parse().unwrap()),
            BanKey::of_endpoint("8.8.8.8:2".parse().unwrap())
        );
        assert_eq!(
            BanKey::of("2a01:4f8:1:2::1".parse().unwrap(), 1),
            BanKey::of("2a01:4f8:1:2:ffff::9".parse().unwrap(), 2)
        );
        assert_eq!(
            BanKey::of("::ffff:8.8.8.8".parse().unwrap(), 1),
            BanKey::Ip("8.8.8.8".parse().unwrap())
        );
    }
}
