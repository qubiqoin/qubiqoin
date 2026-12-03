// Derived from Genoryn Krypton (krypton-p2p/src/lib.rs: `pick_eviction`,
// `Candidate`); see NOTICE.

//! Which inbound peer makes room for a new one.

use crate::netaddr::NetGroup;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::Instant;

/// An inbound peer as eviction sees it.
#[derive(Debug, Clone)]
pub struct EvictionCandidate {
    pub id: u64,
    pub group: NetGroup,
    pub connected: Instant,
    /// When it last delivered a block this node did not have.
    pub block: Option<Instant>,
    /// When it last delivered a transaction this node did not have.
    pub tx: Option<Instant>,
}

/// Peers kept for having delivered new blocks most recently.
pub const PROTECT_BLOCK_PEERS: usize = 8;
/// Peers kept for having delivered new transactions most recently.
pub const PROTECT_TX_PEERS: usize = 4;
/// Network groups, chosen by a secret of this node, whose longest-connected
/// peer is kept.
pub const PROTECT_GROUPS: usize = 4;

/// Chooses the inbound peer to disconnect, as Bitcoin Core does: the peers
/// that most recently delivered new blocks (8) or transactions (4) are kept,
/// and so is the longest-connected peer of each of 4 network groups picked by
/// a secret of this node. Of the others, the newest peer of the network
/// group with the most peers goes. `None` when every peer is kept: then the
/// newcomer is refused instead.
pub fn pick_eviction(mut c: Vec<EvictionCandidate>, salt: u64) -> Option<u64> {
    fn keep_recent(
        c: &mut Vec<EvictionCandidate>,
        n: usize,
        at: impl Fn(&EvictionCandidate) -> Option<Instant>,
    ) {
        let mut v: Vec<(Instant, u64)> =
            c.iter().filter_map(|x| at(x).map(|t| (t, x.id))).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        let kept: HashSet<u64> = v.into_iter().take(n).map(|x| x.1).collect();
        c.retain(|x| !kept.contains(&x.id));
    }
    keep_recent(&mut c, PROTECT_BLOCK_PEERS, |x| x.block);
    keep_recent(&mut c, PROTECT_TX_PEERS, |x| x.tx);
    let keyed = |g: &NetGroup| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (salt, g).hash(&mut h);
        h.finish()
    };
    let mut groups: Vec<NetGroup> = c.iter().map(|x| x.group).collect();
    groups.sort_by_key(keyed);
    groups.dedup();
    for g in groups.into_iter().take(PROTECT_GROUPS) {
        if let Some(oldest) = c
            .iter()
            .filter(|x| x.group == g)
            .min_by_key(|x| x.connected)
            .map(|x| x.id)
        {
            c.retain(|x| x.id != oldest);
        }
    }
    let mut by_group: HashMap<NetGroup, Vec<&EvictionCandidate>> = HashMap::new();
    for x in &c {
        by_group.entry(x.group).or_default().push(x);
    }
    let (_, members) = by_group
        .into_iter()
        .max_by_key(|(_, v)| (v.len(), v.iter().map(|x| x.connected).max()))?;
    members
        .into_iter()
        .max_by_key(|x| x.connected)
        .map(|x| x.id)
}

/// Inbound peers kept from one network group at most, so a few providers'
/// ranges cannot take every inbound slot.
pub fn max_inbound_per_group(max_inbound: usize) -> usize {
    (max_inbound / 8).max(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn group(n: u32) -> NetGroup {
        NetGroup::V4([(n >> 8) as u8, n as u8])
    }

    #[test]
    fn eviction_keeps_useful_and_diverse_peers_and_drops_a_crowd() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut c = Vec::new();
        // 16 idle peers from 4 groups of 4 (one operator), connected first.
        for i in 0..16u64 {
            c.push(EvictionCandidate {
                id: i,
                group: group(100 + (i / 4) as u32),
                connected: at(i),
                block: None,
                tx: None,
            });
        }
        // Honest peers, each from its own group; two relay blocks, one transactions.
        for i in 16..24u64 {
            c.push(EvictionCandidate {
                id: i,
                group: group(1000 + i as u32),
                connected: at(100 + i),
                block: (i < 18).then(|| at(200 + i)),
                tx: (i == 18).then(|| at(300)),
            });
        }
        for salt in 0..50 {
            let gone = pick_eviction(c.clone(), salt).unwrap();
            assert!(gone < 16, "a peer of the crowd goes, not peer {gone}");
        }
        // Every peer useful: nobody is evicted for a newcomer.
        let all: Vec<EvictionCandidate> = (0..8u64)
            .map(|i| EvictionCandidate {
                id: i,
                group: group(i as u32),
                connected: at(i),
                block: Some(at(50 + i)),
                tx: None,
            })
            .collect();
        assert_eq!(pick_eviction(all, 7), None);
        assert_eq!(pick_eviction(Vec::new(), 7), None);
    }

    #[test]
    fn long_lived_peers_outlast_newcomers_of_the_same_group() {
        let t0 = Instant::now();
        let c: Vec<EvictionCandidate> = (0..40u64)
            .map(|i| EvictionCandidate {
                id: i,
                group: group(7),
                connected: t0 + Duration::from_secs(i * 60),
                block: None,
                tx: None,
            })
            .collect();
        for salt in 0..20 {
            assert_eq!(pick_eviction(c.clone(), salt), Some(39), "the newest goes");
        }
    }

    #[test]
    fn the_group_cap_scales_with_the_inbound_limit() {
        assert_eq!(max_inbound_per_group(0), 4);
        assert_eq!(max_inbound_per_group(64), 8);
        assert_eq!(max_inbound_per_group(1024), 128);
    }
}
