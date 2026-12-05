//! The connection manager: who to dial, when to look for more peers.
//!
//! Upstream ran one loop that redialed every 8 seconds, seeds first, and
//! forgot any address that failed. This manager fills the outbound slots
//! from the peer book under the diversity rules, backs off per address,
//! bounds concurrent dials, pings peers and replaces the unresponsive ones,
//! turns to seeds only when it is short of peers, and runs the DHT lookups
//! and the discovery rounds that keep a node connected when no seed answers.
//!
//! This module has no upstream counterpart beyond that loop.

use crate::api::{DisconnectReason, PeerId};
use crate::book::{Advert, Candidate, CandidateKey, SelectContext, Source, Tier};
use crate::dht::{ALPHA, K, Lookup};
use crate::message::{Capabilities, Message, Nodes};
use crate::net::{DialInfo, DialTicket, Direction, Inner, State, unix_now};
use crate::netaddr::{NetGroup, canonical, ip_key};
use crate::record::{NodeId, NodeRecord};
use crate::score::{BanKey, Report};
use crate::session::{self, Session, SessionError};
use rand::Rng;
use rand::seq::SliceRandom;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinSet;

/// Outbound peers of one network group at most, while the book knows
/// addresses elsewhere.
pub const MAX_OUTBOUND_PER_GROUP: usize = 2;
/// Seeds are only used while fewer outbound peers than this are ready.
pub const MIN_OUTBOUND_BEFORE_SEEDS: usize = 2;
/// Extra outbound connections while a partition is suspected.
pub const PARTITION_EXTRA_OUTBOUND: usize = 2;
/// Random-identifier lookups started by one discovery round.
pub const DISCOVERY_LOOKUPS: usize = 3;
/// Lookups waiting to run.
const MAX_LOOKUP_QUEUE: usize = 8;
/// Probe connections at once: one lookup's queries and one address test.
pub const MAX_PROBES: usize = ALPHA + 1;
/// A probe connection is closed after this long whatever it is doing.
const PROBE_TTL: Duration = Duration::from_secs(60);
/// After a discovery round that asks the seeds, built-in fallback addresses
/// may be dialed for this long even with peers connected.
const SEEDS_WINDOW: Duration = Duration::from_secs(300);
/// Addresses taken from one DNS seed's answer.
const MAX_DNS_ANSWER: usize = 32;

pub(crate) enum Action {
    Dial(DialTicket),
    ResolveSeeds,
    Lookup(NodeId),
    Feeler(SocketAddr),
    Save(Vec<u8>),
}

/// Completes when shutdown was signalled (now or earlier).
pub(crate) async fn stopped(rx: &mut watch::Receiver<bool>) {
    let _ = rx.wait_for(|stop| *stop).await;
}

enum ConnectError {
    Unreachable,
    Handshake(SessionError),
}

/// What is connected or being dialed, as the choice of the next dial sees it.
#[derive(Default)]
struct Busy {
    addrs: HashSet<SocketAddr>,
    fixed: HashSet<String>,
    /// Outbound connections and dials per network group (manual peers excluded).
    groups: HashMap<NetGroup, usize>,
    /// ...and per discovery source.
    sources: HashMap<Source, usize>,
    /// Addresses this node has a connection out to.
    out_ips: HashSet<IpAddr>,
}

/// Holds one of the probe slots while a probe connects.
struct ProbeSlot(Arc<Inner>);

impl Drop for ProbeSlot {
    fn drop(&mut self) {
        let mut st = self.0.state.lock();
        st.probing = st.probing.saturating_sub(1);
    }
}

impl Inner {
    pub(crate) async fn manager_loop(self: Arc<Self>) {
        let mut shutdown = self.shutdown.subscribe();
        let mut tick = tokio::time::interval(self.cfg.timing.tick);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                _ = self.wake.notified() => {
                    // Several wake-ups in a burst become one pass.
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                _ = stopped(&mut shutdown) => break,
            }
            if self.is_shutdown() {
                break;
            }
            for action in self.tick() {
                self.run_action(action);
            }
        }
    }

    fn run_action(self: &Arc<Self>, action: Action) {
        let me = self.clone();
        match action {
            Action::Dial(ticket) => {
                tokio::spawn(async move { me.dial(ticket).await });
            }
            Action::ResolveSeeds => {
                tokio::spawn(async move { me.resolve_seeds().await });
            }
            Action::Lookup(target) => {
                tokio::spawn(async move { me.run_lookup(target).await });
            }
            Action::Feeler(addr) => {
                tokio::spawn(async move {
                    // Reaching the node's `Hello` is the whole test: success
                    // moved the address to `tried` already.
                    if let Some(id) = me.probe(addr).await {
                        me.disconnect(id, DisconnectReason::Done);
                    }
                });
            }
            Action::Save(bytes) => {
                let Some(path) = self.book_path.clone() else {
                    return;
                };
                tokio::task::spawn_blocking(move || {
                    match crate::fsutil::write_atomic(&path, &bytes) {
                        Ok(()) => me.state.lock().counters.book_saves += 1,
                        Err(e) => tracing::error!("cannot save the peer book: {e}"),
                    }
                });
            }
        }
    }

    /// One pass over the state. Everything slow is returned as an action.
    fn tick(self: &Arc<Self>) -> Vec<Action> {
        let (now, now_i) = (unix_now(), Instant::now());
        let t = &self.cfg.timing;
        let mut actions = Vec::new();
        let mut guard = self.state.lock();
        let st = &mut *guard;
        st.bans.purge(now_i);
        self.heartbeat(st, now_i);
        self.reap_probes(st, now_i);
        self.refresh_own_record(st, now);
        st.table.remove_expired(now);

        if let Some(with_seeds) = st.discovery_requested
            && st
                .last_discovery
                .is_none_or(|l| now_i.saturating_duration_since(l) >= t.discovery_cooldown)
        {
            st.discovery_requested = None;
            self.discovery_round(st, now_i, with_seeds, &mut actions);
        }
        self.fill_outbound(st, now, now_i, &mut actions);
        self.maintain_dht(st, now_i, &mut actions);

        if now_i.saturating_duration_since(st.last_addr_round) >= t.addr_interval {
            st.last_addr_round = now_i;
            let outbound: Vec<PeerId> = st
                .peers
                .iter()
                .filter(|(_, p)| p.ready && p.dir == Direction::Outbound)
                .map(|(id, _)| *id)
                .collect();
            for id in outbound {
                self.ask_for_addresses(st, id);
            }
        }
        if now_i.saturating_duration_since(st.last_feeler) >= t.feeler_interval {
            st.last_feeler = now_i;
            let probes = st.probing
                + st.peers
                    .values()
                    .filter(|p| p.dir == Direction::Probe)
                    .count();
            if probes < MAX_PROBES {
                let busy: HashSet<SocketAddr> = st
                    .peers
                    .values()
                    .filter_map(|p| p.endpoint())
                    .chain(st.self_addrs.iter().copied())
                    .collect();
                let bans = &st.bans;
                let banned = |a: SocketAddr| bans.is_banned(&BanKey::of_endpoint(a), now_i);
                if let Some(a) = st
                    .book
                    .select_feeler(now, &busy, &banned, &mut rand::thread_rng())
                {
                    actions.push(Action::Feeler(a));
                }
            }
        }
        if now_i.saturating_duration_since(st.last_decay) >= Duration::from_secs(3600) {
            st.last_decay = now_i;
            st.book.decay_scores();
        }
        if self.book_path.is_some()
            && now_i.saturating_duration_since(st.last_save) >= t.save_interval
        {
            st.last_save = now_i;
            self.set_anchors(st);
            actions.push(Action::Save(st.book.encode(&self.cfg.network.magic, now)));
        }
        actions
    }

    /// Pings ready peers and drops those that do not answer in time.
    fn heartbeat(&self, st: &mut State, now: Instant) {
        let t = &self.cfg.timing;
        let mut unresponsive = Vec::new();
        let mut to_ping = Vec::new();
        for (id, p) in st.peers.iter_mut() {
            if !p.ready {
                continue;
            }
            match p.ping {
                Some((_, sent)) => {
                    if now.saturating_duration_since(sent) >= t.ping_timeout {
                        unresponsive.push(*id);
                    }
                }
                None => {
                    if now.saturating_duration_since(p.last_ping) >= t.ping_interval {
                        let nonce: u64 = rand::random();
                        p.ping = Some((nonce, now));
                        p.last_ping = now;
                        to_ping.push((*id, nonce));
                    }
                }
            }
        }
        for (id, nonce) in to_ping {
            self.send_msg(st, id, &Message::Ping(nonce));
        }
        let (unix, mut rng) = (unix_now(), rand::thread_rng());
        for id in unresponsive {
            // An unresponsive peer is replaced: it is closed here, its slot
            // is refilled by the next pass, and its address backs off before
            // it is tried again.
            let Some(p) = st.peers.get(&id) else { continue };
            tracing::debug!("peer {} does not answer pings; dropping it", p.addr);
            if let Some(e) = p.endpoint() {
                st.book.adjust_score(e, Report::Timeout.book_delta());
            }
            match p.ticket.as_ref().map(|t| &t.key) {
                Some(CandidateKey::Addr(a)) => st.book.mark_failure(*a, unix, &mut rng),
                Some(CandidateKey::Fixed(f)) => st.book.fixed_failure(f, unix, &mut rng),
                None => {}
            }
            self.drop_peer(st, id, DisconnectReason::Timeout);
        }
    }

    fn reap_probes(&self, st: &mut State, now: Instant) {
        let old: Vec<PeerId> = st
            .peers
            .iter()
            .filter(|(_, p)| {
                p.dir == Direction::Probe && now.saturating_duration_since(p.connected) >= PROBE_TTL
            })
            .map(|(id, _)| *id)
            .collect();
        for id in old {
            self.drop_peer(st, id, DisconnectReason::Done);
        }
    }

    fn queue_lookup(st: &mut State, target: NodeId) {
        if st.lookup_queue.len() < MAX_LOOKUP_QUEUE {
            st.lookup_queue.push_back(target);
        }
    }

    /// Looks for new peers from every source at once: asks the connected
    /// peers for addresses, looks up random identifiers in the DHT, and
    /// (when asked to) resolves the DNS seeds again and opens the built-in
    /// fallback addresses for dialing.
    fn discovery_round(
        &self,
        st: &mut State,
        now: Instant,
        with_seeds: bool,
        actions: &mut Vec<Action>,
    ) {
        st.last_discovery = Some(now);
        st.counters.discovery_rounds += 1;
        let peers: Vec<PeerId> = st
            .peers
            .iter()
            .filter(|(_, p)| p.public())
            .map(|(id, _)| *id)
            .collect();
        for id in peers {
            self.ask_for_addresses(st, id);
        }
        let mut rng = rand::thread_rng();
        for _ in 0..DISCOVERY_LOOKUPS {
            Self::queue_lookup(st, rng.r#gen());
        }
        if with_seeds {
            st.seeds_until = Some(now + SEEDS_WINDOW);
            if !self.cfg.network.dns_seeds.is_empty() && !st.resolving_seeds {
                st.resolving_seeds = true;
                st.last_seed_resolve = Some(now);
                actions.push(Action::ResolveSeeds);
            }
        }
    }

    /// Registers a chosen candidate as being dialed.
    fn begin_dial(
        &self,
        st: &mut State,
        busy: &mut Busy,
        c: Candidate,
        now: u64,
        actions: &mut Vec<Action>,
    ) {
        let exempt = c.source == Source::Manual && matches!(c.key, CandidateKey::Fixed(_));
        let addr = match &c.key {
            CandidateKey::Addr(a) => Some(*a),
            CandidateKey::Fixed(f) => {
                busy.fixed.insert(f.clone());
                f.parse::<SocketAddr>().ok().map(canonical)
            }
        };
        if let Some(a) = addr {
            busy.addrs.insert(a);
            if !exempt {
                if self.policy.limits_apply(a.ip()) {
                    busy.out_ips.insert(ip_key(a.ip()));
                }
                *busy.groups.entry(NetGroup::of(a)).or_default() += 1;
            }
        }
        if !exempt {
            *busy.sources.entry(c.source).or_default() += 1;
        }
        st.book.mark_attempt(&c.key, now);
        st.dialing.insert(
            c.key.clone(),
            DialInfo {
                addr,
                source: c.source,
                exempt,
            },
        );
        st.counters.dials += 1;
        actions.push(Action::Dial(DialTicket {
            key: c.key,
            source: c.source,
            exempt,
        }));
    }

    /// Chooses addresses for the free outbound slots, and dials the
    /// operator's manual peers, which need no slot.
    fn fill_outbound(&self, st: &mut State, now: u64, now_i: Instant, actions: &mut Vec<Action>) {
        let t = &self.cfg.timing;
        if self.cfg.max_outbound == 0 {
            return;
        }
        let extra = if st.partition.is_some() {
            PARTITION_EXTRA_OUTBOUND
        } else {
            0
        };
        let target = self.cfg.max_outbound + extra;

        // What is connected or being dialed already. Manual peers are the
        // operator's choice: they take no slot and are exempt from the
        // diversity rules.
        let mut busy = Busy {
            addrs: st.self_addrs.clone(),
            ..Busy::default()
        };
        let mut slots_used = 0usize;
        let mut ready_outbound = 0usize;
        for p in st.peers.values() {
            if let Some(e) = p.endpoint() {
                busy.addrs.insert(e);
            }
            if p.dir != Direction::Outbound {
                continue;
            }
            ready_outbound += p.ready as usize;
            let Some(ticket) = &p.ticket else { continue };
            if let CandidateKey::Fixed(f) = &ticket.key {
                busy.fixed.insert(f.clone());
            }
            if !ticket.exempt {
                slots_used += 1;
                // One connection out to each address: two names of one node
                // would otherwise take two of its inbound slots.
                if self.policy.limits_apply(p.addr.ip()) {
                    busy.out_ips.insert(ip_key(p.addr.ip()));
                }
                *busy.groups.entry(NetGroup::of(p.addr)).or_default() += 1;
                *busy.sources.entry(ticket.source).or_default() += 1;
            }
        }
        for (key, d) in &st.dialing {
            match key {
                CandidateKey::Addr(a) => {
                    busy.addrs.insert(*a);
                }
                CandidateKey::Fixed(f) => {
                    busy.fixed.insert(f.clone());
                }
            }
            if let Some(a) = d.addr {
                busy.addrs.insert(a);
            }
            if !d.exempt {
                slots_used += 1;
                if let Some(a) = d.addr {
                    if self.policy.limits_apply(a.ip()) {
                        busy.out_ips.insert(ip_key(a.ip()));
                    }
                    *busy.groups.entry(NetGroup::of(a)).or_default() += 1;
                }
                *busy.sources.entry(d.source).or_default() += 1;
            }
        }
        let mut free = target.saturating_sub(slots_used);
        let mut dial_room = self
            .cfg
            .max_concurrent_dials
            .saturating_sub(st.dialing.len());

        // Seeds are a last resort: a node with working peers of its own
        // never touches them. And they come in order: the built-in fallback
        // addresses are dialed only once the DNS seeds have been asked (or
        // there are none), so that DNS answers are tried before them.
        // A node that has candidates of its own (a peer book, manual peers)
        // gives them a short head start before it turns to seeds; a node
        // with nothing at all asks at once.
        let short = ready_outbound < MIN_OUTBOUND_BEFORE_SEEDS;
        let own_candidates = st.book.tried_len() + st.book.new_len() > 0
            || st.book.fixed().iter().any(|f| f.source == Source::Manual);
        let waited = !own_candidates || self.started.elapsed() >= t.seed_grace;
        let dns_asked = self.cfg.network.dns_seeds.is_empty()
            || (st.last_seed_resolve.is_some() && !st.resolving_seeds);
        let use_seeds = (short && waited && dns_asked) || st.seeds_until.is_some_and(|u| now_i < u);
        let max_per_source = self.cfg.max_outbound.div_ceil(2).max(1);
        let mut starved = false;
        while free > 0 && dial_room > 0 {
            let picked = {
                let bans = &st.bans;
                let policy = &self.policy;
                let out_ips = &busy.out_ips;
                let banned = |a: SocketAddr| {
                    bans.is_banned(&BanKey::of_endpoint(a), now_i)
                        || (policy.limits_apply(a.ip()) && out_ips.contains(&ip_key(a.ip())))
                };
                st.book.select(
                    &SelectContext {
                        now,
                        busy_addrs: &busy.addrs,
                        busy_fixed: &busy.fixed,
                        outbound_groups: &busy.groups,
                        outbound_sources: &busy.sources,
                        banned: &banned,
                        max_per_group: MAX_OUTBOUND_PER_GROUP,
                        max_per_source,
                        use_seeds,
                        prefer_unrepresented: st.partition.is_some(),
                    },
                    &mut rand::thread_rng(),
                )
            };
            let Some(c) = picked else {
                starved = true;
                break;
            };
            if c.tier != Tier::Manual {
                free -= 1;
            }
            dial_room -= 1;
            self.begin_dial(st, &mut busy, c, now, actions);
        }
        // The operator's peers are dialed whether or not a slot is free.
        while dial_room > 0 {
            let picked = {
                let bans = &st.bans;
                let banned = |a: SocketAddr| bans.is_banned(&BanKey::of_endpoint(a), now_i);
                st.book
                    .select_manual(now, &busy.addrs, &busy.fixed, &banned)
            };
            let Some(c) = picked else { break };
            dial_room -= 1;
            self.begin_dial(st, &mut busy, c, now, actions);
        }
        if !starved {
            return;
        }

        // Slots are free and the book has nothing to offer right now.
        let seeds = &self.cfg.network.dns_seeds;
        if short
            && waited
            && !seeds.is_empty()
            && !st.resolving_seeds
            && st
                .last_seed_resolve
                .is_none_or(|l| now_i.saturating_duration_since(l) >= t.seed_retry)
        {
            st.resolving_seeds = true;
            st.last_seed_resolve = Some(now_i);
            actions.push(Action::ResolveSeeds);
        }
        let have_peers = st.peers.values().any(|p| p.public());
        if have_peers
            && st
                .last_starved
                .is_none_or(|l| now_i.saturating_duration_since(l) >= t.discovery_cooldown)
        {
            st.last_starved = Some(now_i);
            let peers: Vec<PeerId> = st
                .peers
                .iter()
                .filter(|(_, p)| p.public())
                .map(|(id, _)| *id)
                .collect();
            for id in peers {
                self.ask_for_addresses(st, id);
            }
            Self::queue_lookup(st, rand::thread_rng().r#gen());
        }
    }

    /// Joins the DHT, refreshes it, and starts the next queued lookup.
    fn maintain_dht(&self, st: &mut State, now: Instant, actions: &mut Vec<Action>) {
        if !st.peers.values().any(|p| p.public()) {
            // With nobody to ask there is nothing to look up; the queue
            // keeps until there is.
            st.joined_dht = false;
            return;
        }
        if !st.joined_dht {
            // The Kademlia join: a lookup of this node's own identifier.
            st.joined_dht = true;
            st.last_refresh = now;
            Self::queue_lookup(st, self.identity.id());
        }
        if now.saturating_duration_since(st.last_refresh) >= self.cfg.timing.dht_refresh_interval {
            st.last_refresh = now;
            Self::queue_lookup(st, self.identity.id());
            Self::queue_lookup(st, rand::thread_rng().r#gen());
        }
        if !st.lookup_active
            && let Some(target) = st.lookup_queue.pop_front()
        {
            st.lookup_active = true;
            st.counters.dht_lookups_started += 1;
            actions.push(Action::Lookup(target));
        }
    }

    // ---- Dialing ---------------------------------------------------------

    async fn connect(&self, addr: SocketAddr) -> Result<Session, ConnectError> {
        let stream =
            match tokio::time::timeout(self.cfg.timing.connect_timeout, TcpStream::connect(addr))
                .await
            {
                Ok(Ok(s)) => s,
                _ => return Err(ConnectError::Unreachable),
            };
        let _ = stream.set_nodelay(true);
        session::initiate(stream, &self.hs_cfg, &self.hs_stats)
            .await
            .map_err(ConnectError::Handshake)
    }

    async fn resolve_target(&self, target: &str) -> Option<SocketAddr> {
        if let Ok(a) = target.parse::<SocketAddr>() {
            return Some(canonical(a));
        }
        let found = tokio::time::timeout(
            self.cfg.timing.connect_timeout,
            tokio::net::lookup_host(target.to_string()),
        )
        .await
        .ok()?
        .ok()?;
        let all: Vec<SocketAddr> = found.map(canonical).take(MAX_DNS_ANSWER).collect();
        all.into_iter().find(|a| self.policy.accepts_configured(*a))
    }

    /// The dial did not produce a peer: count it and back the address off.
    fn dial_failed(&self, ticket: &DialTicket, addr: Option<SocketAddr>, wrong_network: bool) {
        let (now, mut rng) = (unix_now(), rand::thread_rng());
        let mut st = self.state.lock();
        st.dialing.remove(&ticket.key);
        st.counters.dial_failures += 1;
        match &ticket.key {
            CandidateKey::Addr(a) if wrong_network => st.book.mark_wrong_network(*a, now, &mut rng),
            CandidateKey::Addr(a) => st.book.mark_failure(*a, now, &mut rng),
            CandidateKey::Fixed(f) => st.book.fixed_failure(f, now, &mut rng),
        }
        if let Some(a) = addr {
            st.table.note_failed_endpoint(a);
        }
        drop(st);
        self.wake.notify_one();
    }

    async fn dial(self: Arc<Self>, ticket: DialTicket) {
        let addr = match &ticket.key {
            CandidateKey::Addr(a) => Some(canonical(*a)),
            CandidateKey::Fixed(t) => self.resolve_target(t).await,
        };
        let Some(addr) = addr else {
            self.dial_failed(&ticket, None, false);
            return;
        };
        let (own, connected) = {
            let st = self.state.lock();
            (
                st.self_addrs.contains(&addr)
                    || self.banned_endpoint(&st, addr)
                    || self.is_shutdown(),
                st.peers.values().any(|p| p.endpoint() == Some(addr)),
            )
        };
        if own {
            self.dial_failed(&ticket, None, false);
            return;
        }
        if connected {
            // The node behind this name is a peer already (it connected to
            // this node, say): no failure, just not now.
            let mut st = self.state.lock();
            st.dialing.remove(&ticket.key);
            st.book
                .cool_down(&ticket.key, unix_now(), &mut rand::thread_rng());
            return;
        }
        match self.connect(addr).await {
            Ok(session) => {
                self.run_peer(session, addr, Direction::Outbound, Some(ticket), None)
                    .await
            }
            Err(e) => {
                let wrong_network = matches!(
                    e,
                    ConnectError::Handshake(
                        SessionError::WrongNetwork | SessionError::UnsupportedVersion(_)
                    )
                );
                tracing::debug!("dial to {addr} failed");
                self.dial_failed(&ticket, Some(addr), wrong_network);
            }
        }
    }

    /// Opens a short-lived connection to `addr` and returns the peer once
    /// its `Hello` was accepted. The caller closes it.
    pub(crate) async fn probe(self: &Arc<Self>, addr: SocketAddr) -> Option<PeerId> {
        let addr = canonical(addr);
        let slot = {
            let mut st = self.state.lock();
            let probes = st.probing
                + st.peers
                    .values()
                    .filter(|p| p.dir == Direction::Probe)
                    .count();
            if probes >= MAX_PROBES
                || self.is_shutdown()
                || !self.policy.accepts_advertised(addr)
                || st.self_addrs.contains(&addr)
                || self.banned_endpoint(&st, addr)
                || st.peers.values().any(|p| p.endpoint() == Some(addr))
            {
                return None;
            }
            st.probing += 1;
            st.counters.probes += 1;
            ProbeSlot(self.clone())
        };
        let session = match self.connect(addr).await {
            Ok(s) => s,
            Err(e) => {
                let wrong = matches!(
                    e,
                    ConnectError::Handshake(
                        SessionError::WrongNetwork | SessionError::UnsupportedVersion(_)
                    )
                );
                let (now, mut rng) = (unix_now(), rand::thread_rng());
                let mut st = self.state.lock();
                if wrong {
                    st.book.mark_wrong_network(addr, now, &mut rng);
                } else {
                    st.book.mark_failure(addr, now, &mut rng);
                }
                st.table.note_failed_endpoint(addr);
                return None;
            }
        };
        let (tx, rx) = oneshot::channel();
        let ticket = DialTicket {
            key: CandidateKey::Addr(addr),
            source: Source::Dht,
            exempt: false,
        };
        let me = self.clone();
        tokio::spawn(async move {
            // The slot is held until the peer is in the table of peers (where
            // probes are counted) and beyond; it is released with the task.
            let _slot = slot;
            me.run_peer(session, addr, Direction::Probe, Some(ticket), Some(tx))
                .await
        });
        let wait = self.cfg.timing.hello_timeout + Duration::from_secs(1);
        tokio::time::timeout(wait, rx).await.ok()?.ok()
    }

    /// Asks the DNS seeds. A seed that fails or answers with nothing changes
    /// nothing: there is no path from here to removing an address.
    async fn resolve_seeds(self: Arc<Self>) {
        let net = &self.cfg.network;
        // All seeds at once: a seed that does not answer costs no more time
        // than one timeout, however many are configured.
        let mut answers: JoinSet<Vec<SocketAddr>> = JoinSet::new();
        for seed in &net.dns_seeds {
            let has_port = seed
                .rsplit_once(':')
                .is_some_and(|(_, p)| p.parse::<u16>().is_ok());
            let target = if has_port {
                seed.clone()
            } else {
                format!("{seed}:{}", net.default_port)
            };
            let wait = self.cfg.timing.connect_timeout;
            answers.spawn(async move {
                match tokio::time::timeout(wait, tokio::net::lookup_host(target)).await {
                    Ok(Ok(found)) => found.map(canonical).take(MAX_DNS_ANSWER).collect(),
                    _ => Vec::new(),
                }
            });
        }
        while let Some(answer) = answers.join_next().await {
            let addrs = answer.unwrap_or_default();
            let now = unix_now();
            let mut st = self.state.lock();
            st.counters.seed_resolutions += 1;
            if !addrs.is_empty() {
                st.counters.seed_answers += 1;
            }
            for a in addrs {
                if st.self_addrs.contains(&a) {
                    continue;
                }
                st.book.add_advertised(
                    Advert {
                        endpoint: a,
                        source: Source::Dns,
                        origin: None,
                        capabilities: Capabilities::NONE,
                        last_seen: now,
                    },
                    now,
                );
            }
        }
        self.state.lock().resolving_seeds = false;
        self.wake.notify_one();
    }

    // ---- DHT lookups -----------------------------------------------------

    /// Asks a connected peer for the nodes closest to `target` and takes in
    /// what it returns.
    async fn query_peer(self: &Arc<Self>, id: PeerId, target: NodeId) -> Option<Box<Nodes>> {
        let mut nodes = self.find_node(id, target).await?;
        let forged = self.consider_nodes(id, &nodes).await;
        if !forged.is_empty() {
            // Records already found to be forged are not offered to the
            // lookup, which would otherwise check them a second time.
            nodes
                .nodes
                .retain(|r| !forged.contains(&(r.node_id, r.seq)));
            if nodes
                .responder
                .as_ref()
                .is_some_and(|r| forged.contains(&(r.node_id, r.seq)))
            {
                nodes.responder = None;
            }
        }
        Some(nodes)
    }

    /// Asks the node of a record: over an existing connection when there is
    /// one, otherwise over a probe connection. A record is verified before
    /// its node is dialed.
    async fn query_record(
        self: &Arc<Self>,
        rec: Arc<NodeRecord>,
        target: NodeId,
    ) -> Option<Box<Nodes>> {
        let mut rec = rec;
        let (existing, held) = {
            let st = self.state.lock();
            let existing = st
                .peers
                .iter()
                .find(|(_, p)| {
                    p.ready
                        && (p.node_id == Some(rec.node_id)
                            || p.endpoint().is_some_and(|e| rec.endpoints.contains(&e)))
                })
                .map(|(id, _)| *id);
            // A record the table holds for this node, the same or a newer
            // one, has been verified already and is the one to use.
            let mut held = false;
            if let Some(entry) = st.table.get(&rec.node_id)
                && entry.record.seq >= rec.seq
            {
                rec = entry.record.record().clone();
                held = true;
            } else if st.table.seq_of(&rec.node_id).is_some_and(|s| s >= rec.seq) {
                // Older than a record verified earlier: a replay.
                return None;
            }
            (existing, held)
        };
        if let Some(id) = existing {
            return self.query_peer(id, target).await;
        }
        if !held {
            // The cheap checks first; then, since this node is about to be
            // dialed, the signature.
            let (binding, now) = (self.binding, unix_now());
            if rec.check(now, &self.policy).is_err() {
                return None;
            }
            let candidate = rec.clone();
            let ok = tokio::task::spawn_blocking(move || candidate.verify_signature(&binding))
                .await
                .unwrap_or(false);
            let mut st = self.state.lock();
            if ok {
                st.counters.records_verified += 1;
            } else {
                st.counters.records_rejected += 1;
                return None;
            }
        }
        for endpoint in rec.endpoints.iter().take(2) {
            if let Some(id) = self.probe(*endpoint).await {
                let answer = self.query_peer(id, target).await;
                self.disconnect(id, DisconnectReason::Done);
                if answer.is_some() {
                    self.state.lock().table.note_seen(&rec.node_id, unix_now());
                }
                return answer;
            }
        }
        self.state.lock().table.note_failed(&rec.node_id);
        None
    }

    /// One iterative lookup: at most `ALPHA` queries in flight, converging
    /// on the `K` nodes closest to `target`.
    pub(crate) async fn run_lookup(self: Arc<Self>, target: NodeId) {
        let deadline = tokio::time::Instant::now() + self.cfg.timing.lookup_timeout;
        let mut shutdown = self.shutdown.subscribe();
        let (seeds, mut peers) = {
            let st = self.state.lock();
            let peers: Vec<(PeerId, bool)> = st
                .peers
                .iter()
                .filter(|(_, p)| p.public())
                .map(|(id, p)| (*id, p.dir == Direction::Outbound))
                .collect();
            (st.table.closest(&target, K), peers)
        };
        let mut lookup = Lookup::new(target, seeds);
        let mut queries: JoinSet<(Option<NodeId>, Option<Box<Nodes>>)> = JoinSet::new();
        // First the peers this node is connected to. They cost no dial, and
        // for a node whose table is still empty they are the only way in.
        peers.shuffle(&mut rand::thread_rng());
        peers.sort_by_key(|(_, outbound)| !*outbound);
        for (id, _) in peers.into_iter().take(ALPHA) {
            let me = self.clone();
            queries.spawn(async move { (None, me.query_peer(id, target).await) });
        }
        loop {
            while let Some(rec) = lookup.next_query() {
                let me = self.clone();
                let asked = rec.node_id;
                queries.spawn(async move { (Some(asked), me.query_record(rec, target).await) });
            }
            let joined = tokio::select! {
                j = queries.join_next() => j,
                _ = tokio::time::sleep_until(deadline) => break,
                _ = stopped(&mut shutdown) => break,
            };
            let Some(joined) = joined else { break };
            let Ok((asked, answer)) = joined else {
                continue;
            };
            match answer {
                Some(nodes) => {
                    for rec in nodes.responder.iter().chain(nodes.nodes.iter()) {
                        if rec.node_id != self.identity.id() {
                            lookup.add(Arc::new(rec.clone()));
                        }
                    }
                    if let Some(id) = asked {
                        lookup.responded(&id);
                    }
                }
                None => {
                    if let Some(id) = asked {
                        lookup.failed(&id);
                    }
                }
            }
        }
        // Queries cut off by the deadline may leave a probe open; probes
        // have their own time limit and are closed by the manager.
        queries.abort_all();
        let mut st = self.state.lock();
        st.lookup_active = false;
        st.counters.dht_lookups_finished += 1;
        drop(st);
        self.wake.notify_one();
    }
}
