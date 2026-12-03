//! Kademlia-style routing table and iterative lookups over node records.
//!
//! The table is keyed by `node_id` with the XOR metric: 256 buckets of at
//! most [`K`] records. It only ever holds [`VerifiedRecord`]s, so a record's
//! signature has been checked before it can be stored or dialed, and the
//! cheap [`RoutingTable::precheck`] decides whether that expensive check is
//! worth doing at all.
//!
//! Limits keep one subnet or one informant from filling the table: per
//! network group (IPv4 /16, IPv6 /32) at most [`BUCKET_GROUP_LIMIT`] records
//! in a bucket and [`TABLE_GROUP_LIMIT`] in the table, and at most
//! [`TABLE_SOURCE_LIMIT`] records learned through one informant's group.
//!
//! This module has no upstream counterpart.

use crate::netaddr::{AddrPolicy, NetGroup};
use crate::record::{NodeId, NodeRecord, RecordError, VerifiedRecord};
use rand::Rng;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Records per bucket, and nodes a lookup converges on.
pub const K: usize = 16;
/// Queries a lookup keeps in flight.
pub const ALPHA: usize = 3;
/// One bucket per bit of the identifier.
pub const BUCKETS: usize = 256;
/// Records of one network group in one bucket.
pub const BUCKET_GROUP_LIMIT: usize = 2;
/// Records of one network group in the whole table.
pub const TABLE_GROUP_LIMIT: usize = 10;
/// Records in the table that were learned through one informant's group.
pub const TABLE_SOURCE_LIMIT: usize = 64;
/// A record whose node failed this many dials in a row may be replaced.
pub const REPLACEABLE_AFTER_FAILS: u32 = 2;
/// Highest sequence numbers remembered for nodes, table members or not.
pub const SEQ_MEMORY: usize = 8192;
/// Nodes one lookup asks at most.
pub const LOOKUP_MAX_QUERIES: usize = 24;
/// Candidates one lookup keeps at most.
pub const LOOKUP_MAX_CANDIDATES: usize = 64;

pub fn distance(a: &NodeId, b: &NodeId) -> [u8; 32] {
    let mut d = [0u8; 32];
    for i in 0..32 {
        d[i] = a[i] ^ b[i];
    }
    d
}

/// The bucket of `other` as seen from `local`: 255 for the far half of the
/// identifier space, 0 for the single nearest identifier. `None` for `local`.
pub fn bucket_index(local: &NodeId, other: &NodeId) -> Option<usize> {
    let d = distance(local, other);
    let mut zeros = 0usize;
    for b in d {
        if b == 0 {
            zeros += 8;
        } else {
            zeros += b.leading_zeros() as usize;
            return Some(BUCKETS - 1 - zeros);
        }
    }
    None
}

/// Why a record does not go into the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    /// The record is this node's own.
    Local,
    /// A node without endpoints cannot be reached, so it is not routed to.
    NoEndpoints,
    Invalid(RecordError),
    BucketFull,
    GroupLimit,
    SourceLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    New,
    /// A newer record replaced the one held for the same node.
    Updated,
    /// A node that kept failing made room.
    Replaced,
}

#[derive(Debug, Clone)]
pub struct TableEntry {
    pub record: VerifiedRecord,
    groups: Vec<NetGroup>,
    /// Network group of the peer this record was learned through.
    pub via: NetGroup,
    /// Unix seconds this record was stored or last replaced by a newer one.
    pub learned: u64,
    /// Unix seconds this node was last known to answer; 0 for never.
    pub last_seen: u64,
    /// Consecutive failed dials.
    pub fails: u32,
}

fn groups_of(rec: &NodeRecord) -> Vec<NetGroup> {
    let mut g: Vec<NetGroup> = rec.endpoints.iter().map(|e| NetGroup::of(*e)).collect();
    g.sort();
    g.dedup();
    g
}

pub struct RoutingTable {
    local: NodeId,
    policy: AddrPolicy,
    buckets: Vec<Vec<TableEntry>>,
    group_counts: HashMap<NetGroup, usize>,
    source_counts: HashMap<NetGroup, usize>,
    seqs: HashMap<NodeId, u64>,
    seq_order: VecDeque<NodeId>,
    len: usize,
}

impl RoutingTable {
    pub fn new(local: NodeId, policy: AddrPolicy) -> Self {
        Self {
            local,
            policy,
            buckets: (0..BUCKETS).map(|_| Vec::new()).collect(),
            group_counts: HashMap::new(),
            source_counts: HashMap::new(),
            seqs: HashMap::new(),
            seq_order: VecDeque::new(),
            len: 0,
        }
    }

    pub fn local(&self) -> NodeId {
        self.local
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn bucket_len(&self, i: usize) -> usize {
        self.buckets.get(i).map_or(0, Vec::len)
    }

    pub fn get(&self, id: &NodeId) -> Option<&TableEntry> {
        let i = bucket_index(&self.local, id)?;
        self.buckets[i].iter().find(|e| e.record.node_id == *id)
    }

    fn get_mut(&mut self, id: &NodeId) -> Option<&mut TableEntry> {
        let i = bucket_index(&self.local, id)?;
        self.buckets[i].iter_mut().find(|e| e.record.node_id == *id)
    }

    /// The highest sequence number verified for `id`, if any is remembered.
    pub fn seq_of(&self, id: &NodeId) -> Option<u64> {
        self.seqs.get(id).copied()
    }

    /// Whether exactly this record (same node, same sequence number) has
    /// been verified before and is still held.
    pub fn holds(&self, rec: &NodeRecord) -> bool {
        self.get(&rec.node_id)
            .is_some_and(|e| e.record.seq == rec.seq && e.record.signature == rec.signature)
    }

    fn remember_seq(&mut self, id: NodeId, seq: u64) {
        match self.seqs.get_mut(&id) {
            Some(s) => *s = (*s).max(seq),
            None => {
                if self.seq_order.len() >= SEQ_MEMORY
                    && let Some(old) = self.seq_order.pop_front()
                {
                    self.seqs.remove(&old);
                }
                self.seqs.insert(id, seq);
                self.seq_order.push_back(id);
            }
        }
    }

    /// The replay rule: a record is accepted only when its sequence number
    /// is higher than the highest one verified for the same node.
    fn check_seq(&self, rec: &NodeRecord) -> Result<(), Reject> {
        match self.seqs.get(&rec.node_id) {
            Some(have) if rec.seq <= *have => Err(Reject::Invalid(RecordError::Replayed {
                have: *have,
                got: rec.seq,
            })),
            _ => Ok(()),
        }
    }

    fn limits_allow(
        &self,
        bucket: usize,
        groups: &[NetGroup],
        via: &NetGroup,
        replacing: Option<&TableEntry>,
    ) -> Result<(), Reject> {
        let freed = |g: &NetGroup| replacing.is_some_and(|r| r.groups.contains(g)) as usize;
        for g in groups {
            let in_bucket = self.buckets[bucket]
                .iter()
                .filter(|e| e.groups.contains(g))
                .count();
            let in_table = self.group_counts.get(g).copied().unwrap_or(0);
            if in_bucket - freed(g).min(in_bucket) >= BUCKET_GROUP_LIMIT
                || in_table - freed(g).min(in_table) >= TABLE_GROUP_LIMIT
            {
                return Err(Reject::GroupLimit);
            }
        }
        let from_source = self.source_counts.get(via).copied().unwrap_or(0);
        let freed_source = replacing.is_some_and(|r| r.via == *via) as usize;
        if from_source - freed_source.min(from_source) >= TABLE_SOURCE_LIMIT {
            return Err(Reject::SourceLimit);
        }
        Ok(())
    }

    fn plan(&self, rec: &NodeRecord, via: &NetGroup, now: u64) -> Result<Plan, Reject> {
        let Some(bucket) = bucket_index(&self.local, &rec.node_id) else {
            return Err(Reject::Local);
        };
        if rec.endpoints.is_empty() {
            return Err(Reject::NoEndpoints);
        }
        rec.check(now, &self.policy).map_err(Reject::Invalid)?;
        self.check_seq(rec)?;
        let groups = groups_of(rec);
        if let Some(at) = self.buckets[bucket]
            .iter()
            .position(|e| e.record.node_id == rec.node_id)
        {
            // The node may have moved; its new groups must fit too. The
            // informant of the stored record stays the informant.
            let old = &self.buckets[bucket][at];
            self.limits_allow(bucket, &groups, &old.via, Some(old))?;
            return Ok(Plan::Update { bucket, at });
        }
        if self.buckets[bucket].len() < K {
            self.limits_allow(bucket, &groups, via, None)?;
            return Ok(Plan::Push { bucket });
        }
        // Full: long-lived nodes stay, as in Kademlia. Only a node that kept
        // failing gives up its place.
        let victim = self.buckets[bucket]
            .iter()
            .enumerate()
            .filter(|(_, e)| e.fails >= REPLACEABLE_AFTER_FAILS)
            .max_by_key(|(_, e)| e.fails)
            .map(|(i, _)| i);
        match victim {
            Some(at) => {
                self.limits_allow(bucket, &groups, via, Some(&self.buckets[bucket][at]))?;
                Ok(Plan::Replace { bucket, at })
            }
            None => Err(Reject::BucketFull),
        }
    }

    /// Whether `rec`, if its signature turns out valid, would be stored.
    /// Costs a hash and a few lookups, no signature verification: this is the
    /// gate in front of the expensive check.
    pub fn precheck(&self, rec: &NodeRecord, via: &NetGroup, now: u64) -> Result<(), Reject> {
        self.plan(rec, via, now).map(|_| ())
    }

    fn count(map: &mut HashMap<NetGroup, usize>, g: &NetGroup, add: bool) {
        if add {
            *map.entry(*g).or_insert(0) += 1;
        } else if let Some(c) = map.get_mut(g) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                map.remove(g);
            }
        }
    }

    fn account(&mut self, e: &TableEntry, add: bool) {
        for g in &e.groups {
            Self::count(&mut self.group_counts, g, add);
        }
        Self::count(&mut self.source_counts, &e.via, add);
    }

    /// Stores a verified record. The rules of [`RoutingTable::precheck`] are
    /// applied again, since the table may have changed in between.
    pub fn insert(
        &mut self,
        rec: VerifiedRecord,
        via: NetGroup,
        now: u64,
    ) -> Result<Inserted, Reject> {
        let plan = self.plan(&rec, &via, now)?;
        self.remember_seq(rec.node_id, rec.seq);
        let groups = groups_of(&rec);
        match plan {
            Plan::Update { bucket, at } => {
                let old = self.buckets[bucket][at].clone();
                self.account(&old, false);
                let entry = TableEntry {
                    record: rec,
                    groups,
                    via: old.via,
                    learned: now,
                    last_seen: old.last_seen,
                    fails: old.fails,
                };
                self.account(&entry, true);
                self.buckets[bucket][at] = entry;
                Ok(Inserted::Updated)
            }
            Plan::Push { bucket } => {
                let entry = TableEntry {
                    record: rec,
                    groups,
                    via,
                    learned: now,
                    last_seen: 0,
                    fails: 0,
                };
                self.account(&entry, true);
                self.buckets[bucket].push(entry);
                self.len += 1;
                Ok(Inserted::New)
            }
            Plan::Replace { bucket, at } => {
                let old = self.buckets[bucket][at].clone();
                self.account(&old, false);
                let entry = TableEntry {
                    record: rec,
                    groups,
                    via,
                    learned: now,
                    last_seen: 0,
                    fails: 0,
                };
                self.account(&entry, true);
                self.buckets[bucket][at] = entry;
                Ok(Inserted::Replaced)
            }
        }
    }

    /// The node answered (a connection, or a reply to a query).
    pub fn note_seen(&mut self, id: &NodeId, now: u64) {
        if let Some(e) = self.get_mut(id) {
            e.last_seen = now;
            e.fails = 0;
        }
    }

    /// A dial to the node failed.
    pub fn note_failed(&mut self, id: &NodeId) {
        if let Some(e) = self.get_mut(id) {
            e.fails = e.fails.saturating_add(1);
        }
    }

    /// A dial to `endpoint` failed: every node that names it is counted as
    /// having failed once.
    pub fn note_failed_endpoint(&mut self, endpoint: std::net::SocketAddr) {
        for e in self.buckets.iter_mut().flatten() {
            if e.record.endpoints.contains(&endpoint) {
                e.fails = e.fails.saturating_add(1);
            }
        }
    }

    pub fn remove(&mut self, id: &NodeId) -> bool {
        let Some(i) = bucket_index(&self.local, id) else {
            return false;
        };
        let Some(at) = self.buckets[i].iter().position(|e| e.record.node_id == *id) else {
            return false;
        };
        let old = self.buckets[i].remove(at);
        self.account(&old, false);
        self.len -= 1;
        true
    }

    /// Drops records whose time has passed. Returns how many.
    pub fn remove_expired(&mut self, now: u64) -> usize {
        let expired: Vec<NodeId> = self
            .entries()
            .filter(|e| e.record.expiry <= now)
            .map(|e| e.record.node_id)
            .collect();
        for id in &expired {
            self.remove(id);
        }
        expired.len()
    }

    pub fn entries(&self) -> impl Iterator<Item = &TableEntry> {
        self.buckets.iter().flatten()
    }

    /// The `n` records closest to `target`.
    pub fn closest(&self, target: &NodeId, n: usize) -> Vec<Arc<NodeRecord>> {
        let mut all: Vec<([u8; 32], &TableEntry)> = self
            .entries()
            .map(|e| (distance(target, &e.record.node_id), e))
            .collect();
        all.sort_by_key(|a| a.0);
        all.into_iter()
            .take(n)
            .map(|(_, e)| e.record.record().clone())
            .collect()
    }

    /// A random identifier that falls into bucket `i`: used to refresh it.
    pub fn random_id_in_bucket(&self, i: usize, rng: &mut impl Rng) -> NodeId {
        let i = i.min(BUCKETS - 1);
        let mut d = [0u8; 32];
        rng.fill(&mut d[..]);
        // Bit `i` (counted from the least significant) is the highest set bit.
        let top = BUCKETS - 1 - i;
        let (byte, bit) = (top / 8, 7 - top % 8);
        for b in d.iter_mut().take(byte) {
            *b = 0;
        }
        d[byte] &= (1u16 << (bit + 1)).wrapping_sub(1) as u8;
        d[byte] |= 1 << bit;
        distance(&self.local, &d)
    }

    /// Records per network group, for tests and diagnostics.
    pub fn group_count(&self, g: &NetGroup) -> usize {
        self.group_counts.get(g).copied().unwrap_or(0)
    }
}

enum Plan {
    Update { bucket: usize, at: usize },
    Push { bucket: usize },
    Replace { bucket: usize, at: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueryState {
    Fresh,
    InFlight,
    Responded,
    Failed,
}

struct LookupEntry {
    record: Arc<NodeRecord>,
    dist: [u8; 32],
    state: QueryState,
}

/// The state of one iterative `FindNode` lookup.
///
/// The caller asks [`Lookup::next_query`] for nodes to query (at most [`ALPHA`]
/// in flight), reports each outcome, and feeds returned records back with
/// [`Lookup::add`]. The lookup is finished when the [`K`] closest nodes it
/// knows have all answered or failed, or when its query budget is spent.
/// Records held here are not yet verified; the caller verifies a record
/// before dialing it.
pub struct Lookup {
    target: NodeId,
    entries: Vec<LookupEntry>,
    queries: usize,
    max_queries: usize,
}

impl Lookup {
    pub fn new(target: NodeId, seeds: impl IntoIterator<Item = Arc<NodeRecord>>) -> Self {
        let mut l = Self {
            target,
            entries: Vec::new(),
            queries: 0,
            max_queries: LOOKUP_MAX_QUERIES,
        };
        for s in seeds {
            l.add(s);
        }
        l
    }

    pub fn target(&self) -> NodeId {
        self.target
    }

    /// Offers a candidate. Returns whether it was new to this lookup.
    pub fn add(&mut self, record: Arc<NodeRecord>) -> bool {
        if record.endpoints.is_empty() {
            return false;
        }
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.record.node_id == record.node_id)
        {
            if e.state == QueryState::Fresh && record.seq > e.record.seq {
                e.record = record;
            }
            return false;
        }
        let dist = distance(&self.target, &record.node_id);
        let at = self.entries.partition_point(|e| e.dist < dist);
        self.entries.insert(
            at,
            LookupEntry {
                record,
                dist,
                state: QueryState::Fresh,
            },
        );
        if self.entries.len() > LOOKUP_MAX_CANDIDATES
            && let Some(far) = self
                .entries
                .iter()
                .rposition(|e| e.state == QueryState::Fresh)
        {
            // The farthest candidate not yet asked goes; if that is the one
            // just offered, it was not kept.
            let dropped_new = far == at;
            self.entries.remove(far);
            return !dropped_new;
        }
        true
    }

    pub fn in_flight(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.state == QueryState::InFlight)
            .count()
    }

    fn next_index(&self) -> Option<usize> {
        if self.queries >= self.max_queries || self.in_flight() >= ALPHA {
            return None;
        }
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.state != QueryState::Failed)
            .take(K)
            .find(|(_, e)| e.state == QueryState::Fresh)
            .map(|(i, _)| i)
    }

    /// The next node to ask, marked as in flight.
    pub fn next_query(&mut self) -> Option<Arc<NodeRecord>> {
        let i = self.next_index()?;
        self.entries[i].state = QueryState::InFlight;
        self.queries += 1;
        Some(self.entries[i].record.clone())
    }

    fn set(&mut self, id: &NodeId, state: QueryState) {
        if let Some(e) = self
            .entries
            .iter_mut()
            .find(|e| e.record.node_id == *id && e.state == QueryState::InFlight)
        {
            e.state = state;
        }
    }

    pub fn responded(&mut self, id: &NodeId) {
        self.set(id, QueryState::Responded);
    }

    pub fn failed(&mut self, id: &NodeId) {
        self.set(id, QueryState::Failed);
    }

    /// Nothing in flight and nothing left to ask.
    pub fn is_done(&self) -> bool {
        self.in_flight() == 0 && self.next_index().is_none()
    }

    pub fn queries(&self) -> usize {
        self.queries
    }

    /// The closest nodes that answered, nearest first.
    pub fn closest_responded(&self, n: usize) -> Vec<Arc<NodeRecord>> {
        self.entries
            .iter()
            .filter(|e| e.state == QueryState::Responded)
            .take(n)
            .map(|e| e.record.clone())
            .collect()
    }

    /// Every candidate this lookup holds, nearest first.
    pub fn candidates(&self) -> impl Iterator<Item = &Arc<NodeRecord>> {
        self.entries.iter().map(|e| &e.record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Capabilities;
    use crate::record::{NetworkBinding, NodeIdentity};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::net::SocketAddr;

    const NOW: u64 = 1_800_000_000;

    fn policy() -> AddrPolicy {
        AddrPolicy {
            allow_private: false,
        }
    }

    /// A record with a chosen identifier. Its signature is not real; the
    /// table never looks at signatures (it takes `VerifiedRecord`), so the
    /// table rules can be tested over thousands of nodes without signing.
    fn fake(id: NodeId, endpoint: &str, seq: u64) -> VerifiedRecord {
        fake_with(id, &[endpoint], seq, NOW + 3600)
    }

    fn fake_with(id: NodeId, endpoints: &[&str], seq: u64, expiry: u64) -> VerifiedRecord {
        // `check` requires the id to be the hash of the key, so the key is
        // chosen first and the id follows from it; `id` only seeds the key.
        let public_key = id.to_vec();
        VerifiedRecord::unverified_for_tests(NodeRecord {
            node_id: crate::record::node_id_of(&public_key),
            public_key,
            endpoints: endpoints.iter().map(|e| e.parse().unwrap()).collect(),
            capabilities: Capabilities::FULL,
            seq,
            expiry,
            signature: vec![seq as u8; 4],
        })
    }

    fn seed(n: u32) -> NodeId {
        let mut s = [0u8; 32];
        s[..4].copy_from_slice(&n.to_le_bytes());
        s
    }

    /// A public endpoint in its own /16 for every `n`.
    fn spread(n: u32) -> String {
        format!("{}.{}.1.1:40333", 11 + (n / 200) % 200, n % 200)
    }

    fn via(n: u32) -> NetGroup {
        NetGroup::of(spread(n + 20_000).parse().unwrap())
    }

    #[test]
    fn distance_and_buckets() {
        let zero = [0u8; 32];
        let mut one = [0u8; 32];
        one[31] = 1;
        let mut top = [0u8; 32];
        top[0] = 0x80;
        assert_eq!(bucket_index(&zero, &zero), None);
        assert_eq!(bucket_index(&zero, &one), Some(0));
        assert_eq!(bucket_index(&zero, &top), Some(255));
        let mut mid = [0u8; 32];
        mid[1] = 0x01;
        assert_eq!(bucket_index(&zero, &mid), Some(255 - 15));
        assert_eq!(distance(&one, &top)[0], 0x80);
        assert_eq!(distance(&one, &top)[31], 1);
        assert_eq!(distance(&top, &top), zero);

        let table = RoutingTable::new(seed(1), policy());
        let mut rng = StdRng::seed_from_u64(7);
        for i in [0usize, 1, 7, 8, 100, 254, 255] {
            for _ in 0..50 {
                let id = table.random_id_in_bucket(i, &mut rng);
                assert_eq!(bucket_index(&table.local(), &id), Some(i));
            }
        }
    }

    #[test]
    fn the_table_is_bounded_to_k_per_bucket_and_keeps_old_nodes() {
        let mut table = RoutingTable::new(seed(0), policy());
        let mut accepted = 0;
        for n in 1..5000u32 {
            let rec = fake(seed(n), &spread(n), 1);
            if table.insert(rec, via(n), NOW).is_ok() {
                accepted += 1;
            }
        }
        assert_eq!(table.len(), accepted);
        for i in 0..BUCKETS {
            assert!(table.bucket_len(i) <= K, "bucket {i}");
        }
        // 5000 random identifiers fill the top buckets and leave the near
        // ones almost empty: far fewer than 5000 are kept.
        assert_eq!(table.bucket_len(255), K);
        assert_eq!(table.bucket_len(254), K);
        assert!(table.len() <= 14 * K, "{}", table.len());
        assert!(table.len() <= BUCKETS * K);

        // A full bucket refuses a newcomer while its members are alive...
        let members: Vec<NodeId> = table.buckets[255]
            .iter()
            .map(|e| e.record.node_id)
            .collect();
        let newcomer = (5000..6000u32)
            .map(|n| fake(seed(n), &spread(n), 1))
            .find(|r| bucket_index(&table.local(), &r.node_id) == Some(255))
            .unwrap();
        assert_eq!(
            table.insert(newcomer.clone(), via(1), NOW),
            Err(Reject::BucketFull)
        );
        // ...and admits it in place of one that failed repeatedly.
        table.note_failed(&members[3]);
        assert_eq!(
            table.insert(newcomer.clone(), via(1), NOW),
            Err(Reject::BucketFull)
        );
        table.note_failed(&members[3]);
        assert_eq!(
            table.insert(newcomer.clone(), via(1), NOW),
            Ok(Inserted::Replaced)
        );
        assert!(table.get(&members[3]).is_none());
        assert!(table.get(&newcomer.node_id).is_some());
        assert_eq!(table.bucket_len(255), K);
        // A node that answers again is no longer replaceable.
        table.note_failed(&members[4]);
        table.note_failed(&members[4]);
        table.note_seen(&members[4], NOW);
        assert_eq!(table.get(&members[4]).unwrap().fails, 0);
    }

    #[test]
    fn one_subnet_cannot_fill_a_bucket_or_the_table() {
        let mut table = RoutingTable::new(seed(0), policy());
        // 3000 nodes, all in 45.67.0.0/16, each learned through its own informant.
        let mut kept = 0;
        for n in 1..3000u32 {
            let ep = format!("45.67.{}.{}:40333", n / 250, n % 250 + 1);
            if table.insert(fake(seed(n), &ep, 1), via(n), NOW).is_ok() {
                kept += 1;
            }
        }
        let g = NetGroup::of("45.67.1.1:40333".parse().unwrap());
        assert_eq!(kept, TABLE_GROUP_LIMIT);
        assert_eq!(table.group_count(&g), TABLE_GROUP_LIMIT);
        for i in 0..BUCKETS {
            let in_bucket = table.buckets[i]
                .iter()
                .filter(|e| e.groups.contains(&g))
                .count();
            assert!(in_bucket <= BUCKET_GROUP_LIMIT, "bucket {i}");
        }
        // Nodes elsewhere are still welcome.
        let other = fake(seed(9001), "99.1.1.1:40333", 1);
        assert_eq!(table.insert(other, via(1), NOW), Ok(Inserted::New));
        // A record that lists an endpoint in the full group is held to the
        // same limit: a second endpoint elsewhere does not get it in.
        let two = fake_with(
            seed(9002),
            &["98.1.1.1:40333", "45.67.9.9:40333"],
            1,
            NOW + 60,
        );
        assert_eq!(table.insert(two, via(2), NOW), Err(Reject::GroupLimit));
        // IPv6 /32 is a group too.
        let mut v6 = 0;
        for n in 0..500u32 {
            let ep = format!("[2a01:4f8:{:x}::1]:40333", n + 1);
            if table
                .insert(fake(seed(10_000 + n), &ep, 1), via(n), NOW)
                .is_ok()
            {
                v6 += 1;
            }
        }
        assert_eq!(v6, TABLE_GROUP_LIMIT);
    }

    #[test]
    fn one_informant_cannot_fill_the_table() {
        let mut table = RoutingTable::new(seed(0), policy());
        let liar = via(7);
        let mut kept = 0;
        for n in 1..5000u32 {
            if table
                .insert(fake(seed(n), &spread(n), 1), liar, NOW)
                .is_ok()
            {
                kept += 1;
            }
        }
        assert_eq!(kept, TABLE_SOURCE_LIMIT);
        assert_eq!(table.len(), TABLE_SOURCE_LIMIT);
        // The precheck says so before any signature would be verified.
        let rec = fake(seed(7000), &spread(7000), 1);
        let honest = via(8);
        let would = table.precheck(&rec, &liar, NOW);
        assert!(
            matches!(would, Err(Reject::SourceLimit) | Err(Reject::BucketFull)),
            "{would:?}"
        );
        // Through another informant the same record is fine (bucket permitting).
        let through_honest = table.precheck(&rec, &honest, NOW);
        assert!(
            matches!(through_honest, Ok(()) | Err(Reject::BucketFull)),
            "{through_honest:?}"
        );
    }

    #[test]
    fn sequence_numbers_protect_against_replay() {
        let mut table = RoutingTable::new(seed(0), policy());
        let id = seed(42);
        let v = via(1);
        let r5 = fake(id, "45.1.1.1:40333", 5);
        let node = r5.node_id;
        assert_eq!(table.insert(r5.clone(), v, NOW), Ok(Inserted::New));
        assert_eq!(table.seq_of(&node), Some(5));
        assert!(table.holds(&r5));

        // An older record of the same node, validly signed at the time, is a replay.
        let r4 = fake(id, "46.1.1.1:40333", 4);
        let replay = Reject::Invalid(RecordError::Replayed { have: 5, got: 4 });
        assert_eq!(table.precheck(&r4, &v, NOW), Err(replay.clone()));
        assert_eq!(table.insert(r4, v, NOW), Err(replay));
        // The same sequence number again changes nothing either.
        assert_eq!(
            table.insert(r5.clone(), v, NOW),
            Err(Reject::Invalid(RecordError::Replayed { have: 5, got: 5 }))
        );
        assert_eq!(
            table.get(&node).unwrap().record.endpoints[0],
            "45.1.1.1:40333".parse::<SocketAddr>().unwrap()
        );

        // A newer one replaces it, endpoints included.
        let r6 = fake(id, "47.1.1.1:40333", 6);
        assert_eq!(table.insert(r6.clone(), v, NOW), Ok(Inserted::Updated));
        assert_eq!(table.len(), 1);
        assert!(table.holds(&r6));
        assert!(!table.holds(&r5));
        assert_eq!(
            table.group_count(&NetGroup::of("45.1.1.1:40333".parse().unwrap())),
            0
        );
        assert_eq!(
            table.group_count(&NetGroup::of("47.1.1.1:40333".parse().unwrap())),
            1
        );

        // The sequence number is remembered after the record is gone, so the
        // old record cannot come back once the node drops out of the table.
        assert!(table.remove(&node));
        assert_eq!(table.len(), 0);
        assert_eq!(
            table.insert(r5, v, NOW),
            Err(Reject::Invalid(RecordError::Replayed { have: 6, got: 5 }))
        );
        let r7 = fake(id, "47.1.1.1:40333", 7);
        assert_eq!(table.insert(r7, v, NOW), Ok(Inserted::New));
    }

    #[test]
    fn a_genuine_older_record_is_a_replay_and_a_stolen_identity_needs_the_signature() {
        let binding = NetworkBinding {
            magic: *b"QBQ1",
            genesis: [0; 32],
        };
        let node = NodeIdentity::from_seed(&[21u8; 32]);
        let mut table = RoutingTable::new(seed(0), policy());
        let sign = |seq: u64, endpoint: &str| {
            node.sign_record(
                &binding,
                &[endpoint.parse().unwrap()],
                Capabilities::FULL,
                seq,
                NOW + 3600,
            )
            .unwrap()
        };
        let newer = sign(5, "45.1.1.1:40333");
        let older = sign(4, "46.1.1.1:40333");
        // Both are genuine: really signed by the node, at different times.
        let verified = newer.clone().verify(&binding, NOW, &policy()).unwrap();
        assert!(older.clone().verify(&binding, NOW, &policy()).is_ok());
        assert_eq!(table.precheck(&older, &via(1), NOW), Ok(()));
        assert_eq!(table.insert(verified, via(1), NOW), Ok(Inserted::New));
        // Once the newer one is known, the older one is refused by the cheap
        // check alone, and so is the newer one a second time.
        assert_eq!(
            table.precheck(&older, &via(1), NOW),
            Err(Reject::Invalid(RecordError::Replayed { have: 5, got: 4 }))
        );
        assert_eq!(
            table.precheck(&newer, &via(1), NOW),
            Err(Reject::Invalid(RecordError::Replayed { have: 5, got: 5 }))
        );

        // Someone else's record under this node's identifier does not get
        // past the cheap check...
        let thief = NodeIdentity::from_seed(&[22u8; 32]);
        let mut forged = thief
            .sign_record(
                &binding,
                &["47.1.1.1:40333".parse().unwrap()],
                Capabilities::FULL,
                9,
                NOW + 3600,
            )
            .unwrap();
        forged.node_id = node.id();
        assert_eq!(
            table.precheck(&forged, &via(1), NOW),
            Err(Reject::Invalid(RecordError::IdMismatch))
        );
        // ...and with the node's real key attached, only the signature can
        // tell, which is why the table takes verified records only.
        forged.public_key = node.public_key().to_vec();
        assert_eq!(table.precheck(&forged, &via(1), NOW), Ok(()));
        assert_eq!(
            forged.verify(&binding, NOW, &policy()),
            Err(RecordError::BadSignature)
        );
        let held = table.get(&node.id()).unwrap();
        assert_eq!(held.record.seq, 5);
        assert_eq!(
            held.record.endpoints,
            vec!["45.1.1.1:40333".parse::<SocketAddr>().unwrap()]
        );
    }

    #[test]
    fn expired_local_and_unreachable_records_stay_out() {
        let local = NodeIdentity::from_seed(&[9u8; 32]);
        let mut table = RoutingTable::new(local.id(), policy());
        let binding = NetworkBinding {
            magic: *b"QBQ1",
            genesis: [0; 32],
        };
        let own = local
            .sign_record(
                &binding,
                &["45.1.1.1:40333".parse().unwrap()],
                Capabilities::FULL,
                1,
                NOW + 60,
            )
            .unwrap()
            .verify(&binding, NOW, &policy())
            .unwrap();
        assert_eq!(table.insert(own, via(1), NOW), Err(Reject::Local));

        let no_endpoints = fake_with(seed(1), &[], 1, NOW + 60);
        assert_eq!(
            table.insert(no_endpoints, via(1), NOW),
            Err(Reject::NoEndpoints)
        );
        let expired = fake_with(seed(2), &["45.1.1.1:40333"], 1, NOW);
        assert_eq!(
            table.insert(expired, via(1), NOW),
            Err(Reject::Invalid(RecordError::Expired))
        );
        let local_addr = fake_with(seed(3), &["192.168.1.1:40333"], 1, NOW + 60);
        assert_eq!(
            table.insert(local_addr, via(1), NOW),
            Err(Reject::Invalid(RecordError::BadEndpoint))
        );

        // Records leave the table when their time passes.
        let short = fake_with(seed(4), &["45.1.1.1:40333"], 1, NOW + 10);
        let long = fake_with(seed(5), &["46.1.1.1:40333"], 1, NOW + 1000);
        table.insert(short, via(1), NOW).unwrap();
        table.insert(long.clone(), via(1), NOW).unwrap();
        assert_eq!(table.remove_expired(NOW + 9), 0);
        assert_eq!(table.remove_expired(NOW + 10), 1);
        assert_eq!(table.len(), 1);
        assert!(table.get(&long.node_id).is_some());
        assert_eq!(table.group_counts.len(), 1);
        assert_eq!(table.source_counts.values().sum::<usize>(), 1);
    }

    #[test]
    fn closest_returns_nodes_in_order_of_distance() {
        let mut table = RoutingTable::new(seed(0), policy());
        for n in 1..400u32 {
            let _ = table.insert(fake(seed(n), &spread(n), 1), via(n), NOW);
        }
        let target = seed(77_777);
        let got = table.closest(&target, K);
        assert_eq!(got.len(), K);
        for w in got.windows(2) {
            assert!(distance(&target, &w[0].node_id) < distance(&target, &w[1].node_id));
        }
        let best = table
            .entries()
            .map(|e| distance(&target, &e.record.node_id))
            .min()
            .unwrap();
        assert_eq!(distance(&target, &got[0].node_id), best);
        assert_eq!(table.closest(&target, 10_000).len(), table.len());
    }

    /// A simulated network: every node has a table filled from a random
    /// sample of the others; `FindNode` is answered from that table.
    struct Sim {
        tables: HashMap<NodeId, RoutingTable>,
        records: Vec<VerifiedRecord>,
    }

    fn sim(nodes: u32, known: usize, rng: &mut StdRng) -> Sim {
        let records: Vec<VerifiedRecord> =
            (0..nodes).map(|n| fake(seed(n), &spread(n), 1)).collect();
        let mut tables = HashMap::new();
        for (n, r) in records.iter().enumerate() {
            let mut t = RoutingTable::new(r.node_id, policy());
            for _ in 0..known {
                let other = &records[rng.gen_range(0..records.len())];
                let _ = t.insert(other.clone(), via(n as u32), NOW);
            }
            tables.insert(r.node_id, t);
        }
        Sim { tables, records }
    }

    fn run(sim: &Sim, start: &VerifiedRecord, target: NodeId, dead: &[NodeId]) -> Lookup {
        let seeds = sim.tables[&start.node_id].closest(&target, K);
        let mut lookup = Lookup::new(target, seeds);
        let mut flying: Vec<Arc<NodeRecord>> = Vec::new();
        loop {
            while let Some(next) = lookup.next_query() {
                flying.push(next);
            }
            assert!(flying.len() <= ALPHA, "at most alpha queries in flight");
            assert_eq!(lookup.in_flight(), flying.len());
            let Some(asked) = flying.pop() else { break };
            if dead.contains(&asked.node_id) {
                lookup.failed(&asked.node_id);
                continue;
            }
            for rec in sim.tables[&asked.node_id].closest(&target, K) {
                lookup.add(rec);
            }
            lookup.responded(&asked.node_id);
        }
        assert!(lookup.is_done());
        lookup
    }

    #[test]
    fn iterative_lookups_converge_on_the_closest_nodes() {
        let mut rng = StdRng::seed_from_u64(11);
        let sim = sim(400, 40, &mut rng);
        let mut exact = 0;
        for round in 0..30u32 {
            let target = seed(1_000_000 + round);
            let start = &sim.records[rng.gen_range(0..sim.records.len())];
            let lookup = run(&sim, start, target, &[]);
            assert!(lookup.queries() <= LOOKUP_MAX_QUERIES);
            let found = lookup.closest_responded(1);
            let truth = sim
                .records
                .iter()
                .min_by_key(|r| distance(&target, &r.node_id))
                .unwrap();
            if found[0].node_id == truth.node_id {
                exact += 1;
            }
            // Whatever it found is among the few closest of the whole network.
            let rank = sim
                .records
                .iter()
                .filter(|r| distance(&target, &r.node_id) < distance(&target, &found[0].node_id))
                .count();
            assert!(rank < 4, "round {round}: rank {rank}");
        }
        assert!(exact >= 25, "{exact} of 30 lookups found the closest node");
    }

    #[test]
    fn a_lookup_survives_dead_nodes_and_is_bounded() {
        let mut rng = StdRng::seed_from_u64(12);
        let sim = sim(300, 40, &mut rng);
        // A third of the network is gone.
        let dead: Vec<NodeId> = sim.records.iter().step_by(3).map(|r| r.node_id).collect();
        let start = &sim.records[1];
        for round in 0..10u32 {
            let lookup = run(&sim, start, seed(2_000_000 + round), &dead);
            assert!(lookup.queries() <= LOOKUP_MAX_QUERIES);
            assert!(lookup.candidates().count() <= LOOKUP_MAX_CANDIDATES);
            let found = lookup.closest_responded(K);
            assert!(!found.is_empty());
            assert!(found.iter().all(|r| !dead.contains(&r.node_id)));
        }
    }

    #[test]
    fn lookup_candidates_are_deduplicated_and_capped() {
        let target = seed(5);
        let mut lookup = Lookup::new(target, []);
        let a = fake(seed(1), &spread(1), 1).record().clone();
        assert!(lookup.add(a.clone()));
        assert!(!lookup.add(a.clone()), "the same node twice");
        // A newer record of a node not yet asked replaces the older one.
        let newer = fake(seed(1), &spread(2), 2).record().clone();
        assert!(!lookup.add(newer.clone()));
        assert_eq!(lookup.candidates().next().unwrap().seq, 2);
        // Nodes without endpoints cannot be asked.
        assert!(!lookup.add(fake_with(seed(2), &[], 1, NOW + 60).record().clone()));
        for n in 10..500u32 {
            lookup.add(fake(seed(n), &spread(n), 1).record().clone());
        }
        assert_eq!(lookup.candidates().count(), LOOKUP_MAX_CANDIDATES);
        let d: Vec<[u8; 32]> = lookup
            .candidates()
            .map(|r| distance(&target, &r.node_id))
            .collect();
        assert!(d.windows(2).all(|w| w[0] < w[1]), "nearest first");
        // An empty lookup is done at once.
        assert!(Lookup::new(target, []).is_done());
    }
}
