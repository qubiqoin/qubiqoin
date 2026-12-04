//! Which of the addresses its peers report a node advertises as its own.
//!
//! A node that listens on all addresses and was not told its public one
//! learns it from what its outbound peers observe. A node with one address
//! hears one answer. A multi-homed node (a host on two networks) hears two,
//! one from the peers of each network, again and again. Adopting whatever
//! was heard last made such a node change its advertised address, sign a
//! new node record and write a log line with every observation (finding
//! QBQ-N-2: 3,267 changes in eight hours on a host with two networks).
//!
//! The rule here is stable:
//!
//! * an address is adopted when enough distinct network groups report it;
//! * once an address of a family is advertised it is replaced only by one
//!   that **more** groups report at that moment (a tie keeps the current
//!   one), and not within [`MIN_CHANGE_INTERVAL`] of the last change;
//! * a report counts for [`VOTE_TTL`], so an address the node no longer has
//!   loses its votes and gives way.
//!
//! Everything here is local bookkeeping about this node's own address. A
//! peer's report is a claim; it changes nothing but which of this node's
//! own endpoints the node puts into its own record.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// How long one report counts.
pub const VOTE_TTL: Duration = Duration::from_secs(30 * 60);
/// The advertised address of a family changes at most this often.
pub const MIN_CHANGE_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Distinct addresses remembered.
pub const MAX_OBSERVED: usize = 16;
/// Reporters remembered per address.
pub const MAX_VOTERS: usize = 8;

/// Reports of this node's address by network group `G` of the reporter.
#[derive(Debug)]
pub struct Observed<G> {
    votes: HashMap<IpAddr, HashMap<G, Instant>>,
    /// The advertised address per family (IPv4, IPv6) and when it was adopted.
    current: [Option<(IpAddr, Instant)>; 2],
}

impl<G> Default for Observed<G> {
    fn default() -> Self {
        Self {
            votes: HashMap::new(),
            current: [None, None],
        }
    }
}

fn family(ip: &IpAddr) -> usize {
    usize::from(ip.is_ipv6())
}

impl<G: Eq + Hash + Copy> Observed<G> {
    fn live(&self, ip: &IpAddr, now: Instant) -> usize {
        self.votes.get(ip).map_or(0, |v| {
            v.values()
                .filter(|t| now.saturating_duration_since(**t) <= VOTE_TTL)
                .count()
        })
    }

    /// The address advertised for the family of `ip`, if any.
    pub fn current(&self, ip: &IpAddr) -> Option<IpAddr> {
        self.current[family(ip)].map(|(a, _)| a)
    }

    /// Records that a peer of group `from` sees this node at `ip`. Returns
    /// true when `ip` is to be advertised from now on (instead of the
    /// current address of its family, if there is one); `needed` is how
    /// many distinct groups must report an address before it is adopted.
    pub fn note(&mut self, ip: IpAddr, from: G, needed: usize, now: Instant) -> bool {
        let slot = family(&ip);
        let current = self.current[slot];
        // Forget what nobody has reported for a long time.
        self.votes.retain(|_, v| {
            v.retain(|_, t| now.saturating_duration_since(*t) <= VOTE_TTL);
            !v.is_empty()
        });
        if !self.votes.contains_key(&ip) && self.votes.len() >= MAX_OBSERVED {
            // Full: the least reported address that is not advertised goes.
            let weakest = self
                .votes
                .iter()
                .filter(|(a, _)| !self.current.iter().flatten().any(|(c, _)| c == *a))
                .min_by_key(|(_, v)| v.len())
                .map(|(a, _)| *a);
            match weakest {
                Some(a) => {
                    self.votes.remove(&a);
                }
                None => return false,
            }
        }
        let voters = self.votes.entry(ip).or_default();
        if voters.len() < MAX_VOTERS || voters.contains_key(&from) {
            voters.insert(from, now);
        }
        let mine = self.live(&ip, now);
        if mine < needed.max(1) {
            return false;
        }
        let adopt = match current {
            None => true,
            Some((cur, _)) if cur == ip => false,
            Some((cur, since)) => {
                mine > self.live(&cur, now)
                    && now.saturating_duration_since(since) >= MIN_CHANGE_INTERVAL
            }
        };
        if adopt {
            self.current[slot] = Some((ip, now));
        }
        adopt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn one_address_is_adopted_once() {
        let t = Instant::now();
        let mut o: Observed<u8> = Observed::default();
        assert!(o.note(ip("172.21.0.5"), 1, 1, t));
        for i in 0..1000 {
            assert!(!o.note(ip("172.21.0.5"), 1, 1, t + Duration::from_secs(i)));
        }
        assert_eq!(o.current(&ip("10.0.0.1")), Some(ip("172.21.0.5")));
    }

    #[test]
    fn a_public_address_needs_two_groups() {
        let t = Instant::now();
        let mut o: Observed<u8> = Observed::default();
        assert!(!o.note(ip("8.8.4.4"), 1, 2, t));
        assert!(!o.note(ip("8.8.4.4"), 1, 2, t), "the same group twice");
        assert!(o.note(ip("8.8.4.4"), 2, 2, t));
    }

    #[test]
    fn two_networks_reporting_in_turn_do_not_make_the_address_flap() {
        // The host of finding QBQ-N-2: the peers of one network see it at
        // one address, the peers of the other at another, for eight hours,
        // several times a second at moments.
        let t = Instant::now();
        let mut o: Observed<u8> = Observed::default();
        let (a, b) = (ip("172.21.0.5"), ip("172.23.0.3"));
        let mut changes = 0;
        for i in 0..100_000u64 {
            let now = t + Duration::from_millis(i * 288);
            let (addr, group) = if i % 2 == 0 { (a, 1) } else { (b, 2) };
            if o.note(addr, group, 1, now) {
                changes += 1;
            }
        }
        assert_eq!(changes, 1, "the first address is kept");
        assert_eq!(o.current(&a), Some(a));
    }

    #[test]
    fn a_better_supported_address_takes_over_but_not_at_once() {
        let t = Instant::now();
        let mut o: Observed<u8> = Observed::default();
        let (a, b) = (ip("172.21.0.5"), ip("172.23.0.3"));
        assert!(o.note(a, 1, 1, t));
        // Two groups report b: more than a has, but a was adopted just now.
        assert!(!o.note(b, 2, 1, t + Duration::from_secs(1)));
        assert!(!o.note(b, 3, 1, t + Duration::from_secs(2)));
        // After the interval the better supported address is adopted, once.
        let later = t + MIN_CHANGE_INTERVAL + Duration::from_secs(5);
        assert!(!o.note(a, 1, 1, later), "a is still current and unchanged");
        assert!(o.note(b, 2, 1, later));
        assert!(!o.note(b, 3, 1, later));
        assert_eq!(o.current(&a), Some(b));
        // And a cannot take it back with fewer reporters.
        assert!(!o.note(a, 1, 1, later + MIN_CHANGE_INTERVAL));
    }

    #[test]
    fn an_address_nobody_reports_any_more_gives_way() {
        let t = Instant::now();
        let mut o: Observed<u8> = Observed::default();
        let (old, new) = (ip("8.8.4.4"), ip("9.9.9.9"));
        assert!(!o.note(old, 1, 2, t));
        assert!(o.note(old, 2, 2, t));
        // The node's address changed: only the new one is reported now.
        let later = t + VOTE_TTL + Duration::from_secs(1);
        assert!(!o.note(new, 1, 2, later));
        assert!(o.note(new, 2, 2, later), "the old votes have expired");
        assert_eq!(o.current(&old), Some(new));
    }

    #[test]
    fn the_table_is_bounded_and_the_two_families_are_apart() {
        let t = Instant::now();
        let mut o: Observed<u16> = Observed::default();
        assert!(o.note(ip("10.0.0.1"), 0, 1, t));
        assert!(o.note(ip("fd00::1"), 0, 1, t), "one address per family");
        for i in 0..200u16 {
            let a = ip(&format!("10.1.{}.{}", i / 250, i % 250 + 1));
            assert!(!o.note(a, i, 1, t + Duration::from_secs(1)));
        }
        assert!(o.votes.len() <= MAX_OBSERVED);
        assert_eq!(o.current(&ip("10.9.9.9")), Some(ip("10.0.0.1")));
        assert_eq!(o.current(&ip("fd00::2")), Some(ip("fd00::1")));
        for g in 0..100u16 {
            o.note(ip("10.0.0.1"), g, 1, t + Duration::from_secs(2));
        }
        assert!(o.votes[&ip("10.0.0.1")].len() <= MAX_VOTERS);
    }
}
