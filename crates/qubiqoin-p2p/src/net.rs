// Derived from Genoryn Krypton (krypton-p2p/src/lib.rs: `Net`, `Peer`,
// the listener, `run_peer`, the send queue); see NOTICE.

//! The running network: listener, peer sessions, and the state they share.
//!
//! Changes from upstream: the `Hello` exchange, heartbeat, address exchange
//! and DHT messages are handled here instead of in the node; peers carry a
//! local misbehaviour score instead of being banned for a day on the first
//! fault; inbound admission counts handshakes per address before any byte is
//! read; and the dial loop is replaced by the connection manager in
//! `manager.rs`.

use crate::api::{
    ChainHealth, Counters, DetailedPeer, DisconnectReason, Event, Handle, Handler, MapObservation,
    MapState, NameMarketError, NetworkState, NetworkStatus, NodeKind, PeerId, PeerInfo, PublicPeer,
    StartError, Tip, display_agent, peer_info_of,
};
use crate::backoff::BackoffPolicy;
use crate::book::{Advert, BookLimits, CandidateKey, LoadOutcome, PeerBook, Source};
use crate::config::Config;
use crate::dht::RoutingTable;
use crate::evict::{EvictionCandidate, max_inbound_per_group, pick_eviction};
use crate::manager::stopped;
use crate::message::{
    Capabilities, HELLO_VERSION, Hello, MAX_ADDRS, MAX_NAME_MARKET_PAYLOAD, MAX_NODES_PER_MESSAGE,
    MIN_HELLO_VERSION, Message, Nodes, round_to_hour,
};
use crate::netaddr::{AddrPolicy, NetGroup, canonical, ip_key, routable};
use crate::record::{
    IdentityFile, NetworkBinding, NodeId, NodeIdentity, NodeRecord, VerifiedRecord,
};
use crate::score::{BanKey, BanList, Misbehaviour, Report, TokenBucket};
use crate::session::{
    self, HandshakeConfig, HandshakeLimiter, HandshakePermit, HandshakeStats, Session, SessionError,
};
use crate::tags;
use parking_lot::Mutex;
use qubiqoin_crypto::Hash32;
use qubiqoin_crypto::hash::tagged_parts;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc, oneshot, watch};

/// A peer whose unsent data exceeds this is not reading: it is disconnected.
pub const MAX_QUEUED_BYTES: usize = 128 * 1024 * 1024;
/// Serving bulk data should pause while a peer has this much unsent.
pub const SOFT_QUEUED_BYTES: usize = 32 * 1024 * 1024;
/// Inbound connections still in the transport handshake, in total.
pub const MAX_PENDING_HANDSHAKES: usize = 64;
/// ...and from one address.
pub const MAX_PENDING_PER_IP: usize = 2;
/// Largest frame accepted before the peer's `Hello` has been checked.
pub const PRE_HELLO_MAX_FRAME: usize = 1024;
/// Messages queued for one peer.
const SEND_QUEUE: usize = 1024;
/// A name-market payload may ask to be relayed for at most this long.
pub const MAX_NAME_MARKET_LIFETIME_SECS: u64 = 7 * 24 * 3600;
/// Name-market payloads remembered for duplicate suppression.
const MARKET_SEEN_MAX: usize = 8192;
/// An `Addr` message is accepted this long after it was asked for.
const ADDR_REPLY_WINDOW: Duration = Duration::from_secs(120);
/// Addresses of this node itself remembered, so they are not dialed again.
const MAX_SELF_ADDRS: usize = 64;
/// Network-map observations returned at most.
const MAX_MAP_OBSERVATIONS: usize = 1000;

/// Per-peer rate limits: `(per minute, burst)`.
pub mod rate {
    /// `Ping` messages answered.
    pub const PING: (f64, f64) = (12.0, 6.0);
    /// `GetAddr` requests answered.
    pub const GET_ADDR: (f64, f64) = (1.0, 3.0);
    /// `FindNode` requests answered.
    pub const FIND_NODE: (f64, f64) = (16.0, 16.0);
    /// `NameMarket` payloads accepted.
    pub const NAME_MARKET: (f64, f64) = (30.0, 30.0);
    /// Messages of unknown reserved types tolerated.
    pub const UNKNOWN: (f64, f64) = (60.0, 60.0);
    /// Node record signatures verified on a peer's behalf.
    pub const RECORD_VERIFY: (f64, f64) = (34.0, 34.0);
    /// `GetAddr` requests this node sends to one peer: below what the peer
    /// answers, so an honest node never runs into the peer's limit.
    pub const ASK_ADDR: (f64, f64) = (1.0, 2.0);
    /// `FindNode` requests this node sends to one peer, likewise.
    pub const ASK_FIND_NODE: (f64, f64) = (12.0, 12.0);
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Inbound,
    Outbound,
    /// A short-lived outbound connection of this node's own: one DHT query
    /// or one test of an unverified address. The node layer never sees it.
    Probe,
}

/// What an outbound connection was dialed as.
#[derive(Clone, Debug)]
pub(crate) struct DialTicket {
    pub key: CandidateKey,
    pub source: Source,
    /// A manual peer: exempt from the diversity rules.
    pub exempt: bool,
}

pub(crate) struct Buckets {
    pub ping: TokenBucket,
    pub get_addr: TokenBucket,
    pub find_node: TokenBucket,
    pub name_market: TokenBucket,
    pub unknown: TokenBucket,
    pub verify: TokenBucket,
    pub ask_addr: TokenBucket,
    pub ask_find_node: TokenBucket,
}

impl Buckets {
    fn new(now: Instant) -> Self {
        let b = |(per_minute, burst): (f64, f64)| TokenBucket::new(per_minute, burst, now);
        Self {
            ping: b(rate::PING),
            get_addr: b(rate::GET_ADDR),
            find_node: b(rate::FIND_NODE),
            name_market: b(rate::NAME_MARKET),
            unknown: b(rate::UNKNOWN),
            verify: b(rate::RECORD_VERIFY),
            ask_addr: b(rate::ASK_ADDR),
            ask_find_node: b(rate::ASK_FIND_NODE),
        }
    }
}

pub(crate) struct Peer {
    pub addr: SocketAddr,
    pub dir: Direction,
    pub ticket: Option<DialTicket>,
    tx: mpsc::Sender<Vec<u8>>,
    /// Bytes handed to the writer task and not yet written to the socket.
    pub queued: Arc<AtomicUsize>,
    close: Arc<Notify>,
    reason: Arc<Mutex<Option<DisconnectReason>>>,
    pub hello: Option<Hello>,
    pub ready: bool,
    pub connected: Instant,
    pub since: u64,
    pub useful_block: Option<Instant>,
    pub useful_tx: Option<Instant>,
    pub misbehaviour: Misbehaviour,
    /// The `Ping` waiting for its `Pong`: nonce and when it was sent.
    pub ping: Option<(u64, Instant)>,
    pub last_ping: Instant,
    pub rtt: Option<Duration>,
    pub node_id: Option<NodeId>,
    pub record_seq: Option<u64>,
    pub pending_find: Option<oneshot::Sender<Box<Nodes>>>,
    pub addr_requested: Option<Instant>,
    pub buckets: Buckets,
}

impl Peer {
    /// Queues a frame; false when the peer is too far behind and must be dropped.
    fn enqueue(&self, bytes: Vec<u8>) -> bool {
        let n = bytes.len();
        if self.queued.load(Ordering::Relaxed) + n > MAX_QUEUED_BYTES {
            return false;
        }
        self.queued.fetch_add(n, Ordering::Relaxed);
        if self.tx.try_send(bytes).is_err() {
            // Silently dropping a frame (a block reply, say) would stall the peer's sync.
            self.queued.fetch_sub(n, Ordering::Relaxed);
            return false;
        }
        true
    }

    /// The endpoint the peer's node can be dialed at, when known: the dialed
    /// address, or an inbound peer's address with the port its `Hello` named.
    pub fn endpoint(&self) -> Option<SocketAddr> {
        match self.dir {
            Direction::Outbound | Direction::Probe => Some(self.addr),
            Direction::Inbound => self
                .hello
                .as_ref()
                .filter(|h| h.listen_port != 0)
                .map(|h| SocketAddr::new(self.addr.ip(), h.listen_port)),
        }
    }

    pub fn group(&self) -> NetGroup {
        NetGroup::of(self.endpoint().unwrap_or(self.addr))
    }

    fn ban_key(&self) -> BanKey {
        let port = match self.dir {
            Direction::Inbound => self.hello.as_ref().map_or(0, |h| h.listen_port),
            _ => self.addr.port(),
        };
        BanKey::of(self.addr.ip(), port)
    }

    /// Ready and visible to the node layer.
    pub fn public(&self) -> bool {
        self.ready && self.dir != Direction::Probe
    }
}

pub(crate) struct DialInfo {
    /// The address, when the target is one (not a host name).
    pub addr: Option<SocketAddr>,
    pub source: Source,
    pub exempt: bool,
}

pub(crate) struct State {
    pub peers: HashMap<PeerId, Peer>,
    pub book: PeerBook,
    pub table: RoutingTable,
    pub bans: BanList,
    pub dialing: HashMap<CandidateKey, DialInfo>,
    /// Probe connections being established.
    pub probing: usize,
    pub self_addrs: HashSet<SocketAddr>,
    /// Endpoints this node advertises in its record.
    pub external: Vec<SocketAddr>,
    /// What outbound peers say this node's address is: address -> who said so.
    pub observed: crate::observed::Observed<NetGroup>,
    pub own_record: Option<Arc<NodeRecord>>,
    pub record_signed_at: u64,
    pub record_dirty: bool,
    pub last_seq: u64,
    pub partition: Option<(u64, ChainHealth)>,
    /// A discovery round was asked for; true when seeds are to be asked too.
    pub discovery_requested: Option<bool>,
    pub last_discovery: Option<Instant>,
    /// Built-in fallback addresses may be dialed until then.
    pub seeds_until: Option<Instant>,
    pub last_seed_resolve: Option<Instant>,
    pub resolving_seeds: bool,
    pub lookup_queue: VecDeque<NodeId>,
    pub lookup_active: bool,
    pub joined_dht: bool,
    pub last_refresh: Instant,
    pub last_starved: Option<Instant>,
    pub last_save: Instant,
    pub last_feeler: Instant,
    pub last_decay: Instant,
    pub last_addr_round: Instant,
    pub had_peers: bool,
    market_seen: HashSet<Hash32>,
    market_order: VecDeque<Hash32>,
    pub counters: Counters,
}

pub(crate) trait DynHandler: Send + Sync + 'static {
    fn tip(&self) -> Tip;
    fn event(&self, e: Event) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

impl<H: Handler> DynHandler for H {
    fn tip(&self) -> Tip {
        Handler::tip(self)
    }
    fn event(&self, e: Event) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.on_event(e))
    }
}

pub struct Inner {
    pub(crate) cfg: Config,
    pub(crate) handler: Arc<dyn DynHandler>,
    pub(crate) identity: NodeIdentity,
    pub(crate) binding: NetworkBinding,
    pub(crate) policy: AddrPolicy,
    /// Random per process: recognises a connection to itself.
    pub(crate) nonce: u64,
    /// This node's secret for choosing which network groups eviction keeps.
    salt: u64,
    /// Keys the names of peers in the public view.
    map_key: [u8; 32],
    pub(crate) hs_cfg: HandshakeConfig,
    pub(crate) hs_stats: Arc<HandshakeStats>,
    limiter: Arc<HandshakeLimiter>,
    pub(crate) state: Mutex<State>,
    next_peer: AtomicU64,
    pub(crate) local_addr: Option<SocketAddr>,
    pub(crate) shutdown: watch::Sender<bool>,
    /// Wakes the connection manager before its next tick.
    pub(crate) wake: Notify,
    pub(crate) started: Instant,
    pub(crate) book_path: Option<PathBuf>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

/// Starts the network of one node.
///
/// Binds the listener (when configured), loads the node identity and the
/// peer book from the data directory (when configured), and starts the
/// connection manager. Must be called inside a Tokio runtime.
pub async fn start<H: Handler>(config: Config, handler: H) -> Result<Handle, StartError> {
    config.validate()?;
    let now = unix_now();
    let policy = AddrPolicy {
        allow_private: config.network.allow_private_addresses,
    };
    let backoff = BackoffPolicy {
        base: config.timing.backoff_base,
        cap: config.timing.backoff_cap,
    };
    let magic = config.network.magic;

    // Files first (blocking, small), then the socket.
    let dir = config.data_dir.clone();
    let loaded = tokio::task::spawn_blocking(move || -> Result<_, StartError> {
        let Some(dir) = dir else {
            let book = PeerBook::new(policy, BookLimits::default(), backoff);
            return Ok((NodeIdentity::generate(), book, None));
        };
        std::fs::create_dir_all(&dir).map_err(StartError::DataDir)?;
        let (identity, how) = NodeIdentity::load_or_create(&dir.join("node-identity.key"), now)
            .map_err(|e| StartError::Identity(e.to_string()))?;
        match how {
            IdentityFile::Loaded => {}
            IdentityFile::Created => tracing::info!("created a new node identity"),
            IdentityFile::Recreated(aside) => tracing::warn!(
                "the node identity file was damaged; kept as {aside:?}, a new identity was created"
            ),
        }
        let path = dir.join("peers.dat");
        let (book, outcome) =
            PeerBook::load(&path, &magic, policy, BookLimits::default(), backoff, now);
        match outcome {
            LoadOutcome::Missing => tracing::info!("no peer book yet"),
            LoadOutcome::Loaded { tried, new, fixed } => {
                tracing::info!("peer book loaded: {tried} tried, {new} new, {fixed} manual")
            }
            LoadOutcome::Unusable { error, kept_as } => tracing::warn!(
                "the peer book could not be used ({error}); starting with an empty book, \
                 the file is kept as {kept_as:?}"
            ),
        }
        Ok((identity, book, Some(path)))
    })
    .await
    .map_err(|e| StartError::Identity(e.to_string()))??;
    let (identity, mut book, book_path) = loaded;

    for a in &config.network.fallback_addrs {
        book.add_fixed(&a.to_string(), Source::Seed, now);
    }
    for t in &config.manual_peers {
        if !book.add_fixed(t, Source::Manual, now) {
            tracing::warn!("manual peer {t:?} was not added");
        }
    }

    let listener = match config.listen {
        Some(a) => Some(
            TcpListener::bind(a)
                .await
                .map_err(|e| StartError::Bind(a, e))?,
        ),
        None => None,
    };
    let local_addr = listener.as_ref().and_then(|l| l.local_addr().ok());
    if let Some(a) = local_addr {
        tracing::info!("p2p listening on {a}");
    }

    // What this node tells others about how to reach it.
    let mut external: Vec<SocketAddr> = config
        .external_endpoints
        .iter()
        .map(|a| canonical(*a))
        .filter(|a| policy.accepts_advertised(*a))
        .collect();
    if external.is_empty()
        && let Some(a) = local_addr
        && !a.ip().is_unspecified()
        && policy.accepts_advertised(canonical(a))
    {
        external.push(canonical(a));
    }
    let mut self_addrs: HashSet<SocketAddr> = external.iter().copied().collect();
    if let Some(a) = local_addr
        && !a.ip().is_unspecified()
    {
        self_addrs.insert(canonical(a));
    }

    let binding = NetworkBinding {
        magic,
        genesis: config.network.genesis_hash,
    };
    let hs_cfg = HandshakeConfig {
        magic,
        prefix_timeout: config.timing.prefix_timeout,
        handshake_timeout: config.timing.handshake_timeout,
        max_frame: config.payload_limits.max_message_len(),
    };
    let started = Instant::now();
    let (shutdown, _) = watch::channel(false);
    let table = RoutingTable::new(identity.id(), policy);
    let inner = Arc::new(Inner {
        handler: Arc::new(handler),
        identity,
        binding,
        policy,
        nonce: rand::random(),
        salt: rand::random(),
        map_key: rand::random(),
        hs_cfg,
        hs_stats: Arc::new(HandshakeStats::default()),
        limiter: HandshakeLimiter::new(MAX_PENDING_HANDSHAKES, MAX_PENDING_PER_IP),
        state: Mutex::new(State {
            peers: HashMap::new(),
            book,
            table,
            bans: BanList::default(),
            dialing: HashMap::new(),
            probing: 0,
            self_addrs,
            external,
            observed: crate::observed::Observed::default(),
            own_record: None,
            record_signed_at: 0,
            record_dirty: true,
            last_seq: 0,
            partition: None,
            discovery_requested: None,
            last_discovery: None,
            seeds_until: None,
            last_seed_resolve: None,
            resolving_seeds: false,
            lookup_queue: VecDeque::new(),
            lookup_active: false,
            joined_dht: false,
            last_refresh: started,
            last_starved: None,
            last_save: started,
            last_feeler: started,
            last_decay: started,
            last_addr_round: started,
            had_peers: false,
            market_seen: HashSet::new(),
            market_order: VecDeque::new(),
            counters: Counters::default(),
        }),
        next_peer: AtomicU64::new(1),
        local_addr,
        shutdown,
        wake: Notify::new(),
        started,
        book_path,
        tasks: Mutex::new(Vec::new()),
        cfg: config,
    });
    inner.refresh_own_record(&mut inner.state.lock(), now);

    let mut tasks = Vec::new();
    if let Some(l) = listener {
        let me = inner.clone();
        tasks.push(tokio::spawn(async move { me.listen_loop(l).await }));
    }
    let me = inner.clone();
    tasks.push(tokio::spawn(async move { me.manager_loop().await }));
    *inner.tasks.lock() = tasks;
    Ok(Handle { inner })
}

impl Inner {
    pub(crate) fn is_shutdown(&self) -> bool {
        *self.shutdown.borrow()
    }

    fn listen_port(&self) -> u16 {
        self.local_addr.map_or(0, |a| a.port())
    }

    fn our_hello(&self) -> Hello {
        let tip = self.handler.tip();
        Hello {
            version: HELLO_VERSION,
            chain_id: self.cfg.network.chain_id.clone(),
            genesis: self.cfg.network.genesis_hash,
            height: tip.height,
            best: tip.best,
            user_agent: self.cfg.user_agent.clone(),
            listen_port: self.listen_port(),
            nonce: self.nonce,
            capabilities: self.cfg.capabilities,
        }
    }

    /// Signs a fresh record when the endpoints changed or the current one is
    /// a quarter of its lifetime old.
    pub(crate) fn refresh_own_record(&self, st: &mut State, now: u64) {
        let lifetime = crate::record::RECORD_LIFETIME_SECS;
        let due = st.own_record.is_none()
            || st.record_dirty
            || now.saturating_sub(st.record_signed_at) >= lifetime / 4;
        if !due {
            return;
        }
        // The sequence number follows the clock, and never goes back within
        // one run even if the clock does.
        let seq = now.max(st.last_seq.saturating_add(1));
        let endpoints: Vec<SocketAddr> = st
            .external
            .iter()
            .copied()
            .filter(|a| self.policy.accepts_advertised(*a))
            .take(crate::record::MAX_RECORD_ENDPOINTS)
            .collect();
        match self.identity.sign_record(
            &self.binding,
            &endpoints,
            self.cfg.capabilities,
            seq,
            now.saturating_add(lifetime),
        ) {
            Ok(rec) => {
                st.own_record = Some(Arc::new(rec));
                st.record_signed_at = now;
                st.record_dirty = false;
                st.last_seq = seq;
            }
            Err(e) => tracing::error!("cannot sign this node's record: {e}"),
        }
    }

    async fn listen_loop(self: Arc<Self>, l: TcpListener) {
        let mut shutdown = self.shutdown.subscribe();
        loop {
            let accepted = tokio::select! {
                r = l.accept() => r,
                _ = stopped(&mut shutdown) => break,
            };
            let (s, peer) = match accepted {
                Ok(x) => x,
                Err(e) => {
                    // Transient (out of file descriptors, say): keep listening.
                    tracing::warn!("p2p accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
            };
            if self.is_shutdown() {
                break;
            }
            // Every limit is checked here, before a task exists for the
            // connection and before a byte of it is read.
            let Some(permit) = self.admit_inbound(peer) else {
                continue;
            };
            let me = self.clone();
            tokio::spawn(async move {
                let _ = s.set_nodelay(true);
                let res = session::respond(s, &me.hs_cfg, &me.hs_stats).await;
                drop(permit);
                match res {
                    Ok(session) => {
                        me.run_peer(session, canonical(peer), Direction::Inbound, None, None)
                            .await
                    }
                    Err(e) => tracing::debug!("inbound handshake with {peer} failed: {e}"),
                }
            });
        }
    }

    fn admit_inbound(&self, peer: SocketAddr) -> Option<HandshakePermit> {
        let ip = peer.ip().to_canonical();
        let limited = self.policy.limits_apply(ip);
        let st = self.state.lock();
        if self.cfg.max_inbound == 0 {
            return None;
        }
        if routable(ip) && st.bans.is_banned(&BanKey::Ip(ip_key(ip)), Instant::now()) {
            return None;
        }
        let inbound = st
            .peers
            .values()
            .filter(|p| p.dir == Direction::Inbound)
            .count();
        if inbound >= self.cfg.max_inbound + MAX_PENDING_HANDSHAKES {
            return None;
        }
        if limited {
            let key = ip_key(ip);
            let same_ip = st
                .peers
                .values()
                .filter(|p| ip_key(p.addr.ip()) == key)
                .count()
                + self.limiter.in_progress_from(ip);
            if same_ip >= self.cfg.max_inbound_per_ip {
                return None;
            }
        }
        if routable(ip) {
            let g = NetGroup::of(canonical(peer));
            let same_group = st
                .peers
                .values()
                .filter(|p| p.dir == Direction::Inbound && NetGroup::of(p.addr) == g)
                .count();
            if same_group >= max_inbound_per_group(self.cfg.max_inbound) {
                return None;
            }
        }
        self.limiter.try_acquire(ip, limited)
    }

    /// When the inbound slots are full, a peer makes room for one that has
    /// just completed its handshake and `Hello`, so whoever holds the slots
    /// cannot keep new nodes out (useful, long-lived and diverse peers
    /// stay). False: no room, the newcomer is refused.
    fn make_room(&self, st: &mut State, newcomer: PeerId) -> bool {
        let inbound = st
            .peers
            .iter()
            .filter(|(id, p)| **id != newcomer && p.dir == Direction::Inbound && p.ready)
            .count();
        if inbound < self.cfg.max_inbound {
            return true;
        }
        let candidates = st
            .peers
            .iter()
            .filter(|(id, p)| **id != newcomer && p.dir == Direction::Inbound && p.ready)
            .map(|(id, p)| EvictionCandidate {
                id: *id,
                group: p.group(),
                connected: p.connected,
                block: p.useful_block,
                tx: p.useful_tx,
            })
            .collect();
        match pick_eviction(candidates, self.salt) {
            Some(id) => {
                st.counters.evictions += 1;
                self.drop_peer(st, id, DisconnectReason::Evicted);
                true
            }
            None => false,
        }
    }

    /// Removes a peer and tells its session to end.
    pub(crate) fn drop_peer(&self, st: &mut State, id: PeerId, reason: DisconnectReason) {
        if let Some(p) = st.peers.remove(&id) {
            p.reason.lock().get_or_insert(reason);
            p.close.notify_one();
            self.peer_gone(st, &p);
        }
    }

    fn peer_gone(&self, st: &mut State, p: &Peer) {
        // A peer that leaves is not redialed at once.
        if p.dir == Direction::Outbound
            && p.ready
            && let Some(t) = &p.ticket
        {
            st.book
                .cool_down(&t.key, unix_now(), &mut rand::thread_rng());
        }
        self.wake.notify_one();
    }

    /// Queues `m` for a peer, whatever its state. A peer that does not read
    /// is dropped.
    pub(crate) fn send_msg(&self, st: &mut State, id: PeerId, m: &Message) -> bool {
        let bytes = m.encode();
        if bytes.len() > self.hs_cfg.max_frame {
            tracing::warn!("a message of {} bytes exceeds the frame limit", bytes.len());
            return false;
        }
        let Some(p) = st.peers.get(&id) else {
            return false;
        };
        if p.enqueue(bytes) {
            true
        } else {
            tracing::debug!("peer {} stopped reading; disconnecting", p.addr);
            self.drop_peer(st, id, DisconnectReason::Stalled);
            false
        }
    }

    /// Adds misbehaviour points; at the threshold the peer is banned locally.
    /// True when it was.
    pub(crate) fn punish(&self, st: &mut State, id: PeerId, points: u32, why: &str) -> bool {
        if points == 0 {
            return false;
        }
        let Some(p) = st.peers.get_mut(&id) else {
            return false;
        };
        if !p.misbehaviour.add(points, Instant::now()) {
            return false;
        }
        self.ban_locked(st, id, self.cfg.timing.ban_duration, why);
        true
    }

    fn ban_locked(
        &self,
        st: &mut State,
        id: PeerId,
        duration: Duration,
        why: &str,
    ) -> Option<Duration> {
        let p = st.peers.get(&id)?;
        let (key, endpoint, addr) = (p.ban_key(), p.endpoint(), p.addr);
        let applied = st.bans.ban(key, duration, why, Instant::now());
        st.counters.bans_issued += 1;
        if let Some(e) = endpoint {
            st.book.adjust_score(e, Report::InvalidData.book_delta());
        }
        tracing::warn!("locally banned peer {addr} for {applied:?}: {why}");
        self.drop_peer(st, id, DisconnectReason::Banned);
        Some(applied)
    }

    pub(crate) fn banned_endpoint(&self, st: &State, a: SocketAddr) -> bool {
        st.bans.is_banned(&BanKey::of_endpoint(a), Instant::now())
    }

    /// Runs one connection from the end of the transport handshake to its
    /// close. `ready` is told the peer's id once its `Hello` was accepted.
    pub(crate) async fn run_peer(
        self: Arc<Self>,
        session: Session,
        addr: SocketAddr,
        dir: Direction,
        ticket: Option<DialTicket>,
        ready: Option<oneshot::Sender<PeerId>>,
    ) {
        let Session {
            mut send, mut recv, ..
        } = session;
        recv.set_max_frame(PRE_HELLO_MAX_FRAME);
        let id = self.next_peer.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(SEND_QUEUE);
        let queued = Arc::new(AtomicUsize::new(0));
        let close = Arc::new(Notify::new());
        let reason = Arc::new(Mutex::new(None::<DisconnectReason>));
        let now = Instant::now();
        {
            let mut st = self.state.lock();
            if dir == Direction::Outbound
                && let Some(t) = &ticket
            {
                st.dialing.remove(&t.key);
            }
            if self.is_shutdown() {
                return;
            }
            st.peers.insert(
                id,
                Peer {
                    addr,
                    dir,
                    ticket: ticket.clone(),
                    tx,
                    queued: queued.clone(),
                    close: close.clone(),
                    reason: reason.clone(),
                    hello: None,
                    ready: false,
                    connected: now,
                    since: unix_now(),
                    useful_block: None,
                    useful_tx: None,
                    misbehaviour: Misbehaviour::new(now),
                    ping: None,
                    last_ping: now,
                    rtt: None,
                    node_id: None,
                    record_seq: None,
                    pending_find: None,
                    addr_requested: None,
                    buckets: Buckets::new(now),
                },
            );
        }
        // Signals the reader once the socket stops accepting data.
        let writer_close = close.clone();
        let mut writer = tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                let sent = send.send(&m).await;
                queued.fetch_sub(m.len(), Ordering::Relaxed);
                if sent.is_err() {
                    break;
                }
            }
            send.shutdown().await;
            writer_close.notify_one();
        });

        let (announced, ended) = self.peer_session(id, dir, &mut recv, &close, ready).await;

        {
            let mut st = self.state.lock();
            if let Some(p) = st.peers.remove(&id) {
                self.peer_gone(&mut st, &p);
            }
            // The peer's sender is gone now: the writer drains what is queued
            // (a reply to a probe, say) and ends.
        }
        if tokio::time::timeout(Duration::from_secs(2), &mut writer)
            .await
            .is_err()
        {
            writer.abort();
        }
        drop(recv);
        let why = (*reason.lock()).unwrap_or(ended);
        tracing::debug!("peer {id} ({addr}, {dir:?}) disconnected: {why:?}");
        if announced {
            self.handler
                .event(Event::PeerDisconnected {
                    peer: id,
                    reason: why,
                })
                .await;
        }
    }

    /// The `Hello` exchange and the message loop. Returns whether the node
    /// layer was told about the peer, and why the session ended.
    async fn peer_session(
        self: &Arc<Self>,
        id: PeerId,
        dir: Direction,
        recv: &mut session::RecvHalf,
        close: &Notify,
        ready: Option<oneshot::Sender<PeerId>>,
    ) -> (bool, DisconnectReason) {
        let limits = self.cfg.payload_limits;
        let mut shutdown = self.shutdown.subscribe();
        {
            let hello = Message::Hello(self.our_hello());
            let mut st = self.state.lock();
            if !self.send_msg(&mut st, id, &hello) {
                return (false, DisconnectReason::Closed);
            }
        }
        // The peer must introduce itself first, and soon.
        let first = tokio::select! {
            f = tokio::time::timeout(self.cfg.timing.hello_timeout, recv.recv()) => f,
            _ = close.notified() => return (false, DisconnectReason::Closed),
            _ = stopped(&mut shutdown) => return (false, DisconnectReason::Shutdown),
        };
        let hello = match first {
            Ok(Ok(frame)) => match Message::decode(&frame, &limits) {
                Ok(Some(Message::Hello(h))) => h,
                _ => {
                    self.hello_failed(id, DisconnectReason::Protocol);
                    return (false, DisconnectReason::Protocol);
                }
            },
            Ok(Err(_)) => {
                self.hello_failed(id, DisconnectReason::Closed);
                return (false, DisconnectReason::Closed);
            }
            Err(_) => {
                self.hello_failed(id, DisconnectReason::Timeout);
                return (false, DisconnectReason::Timeout);
            }
        };
        let info = match self.accept_hello(id, hello) {
            Ok(info) => info,
            Err(reason) => return (false, reason),
        };
        recv.set_max_frame(limits.max_message_len());
        let announced = dir != Direction::Probe;
        if announced {
            self.handler
                .event(Event::PeerConnected { peer: id, info })
                .await;
        }
        if let Some(tx) = ready {
            let _ = tx.send(id);
        }
        self.after_ready(id, dir);

        loop {
            let frame = tokio::select! {
                f = tokio::time::timeout(self.cfg.timing.idle_timeout, recv.recv()) => f,
                _ = close.notified() => return (announced, DisconnectReason::Closed),
                _ = stopped(&mut shutdown) => return (announced, DisconnectReason::Shutdown),
            };
            let frame = match frame {
                Ok(Ok(f)) => f,
                // A frame that fails authentication or breaks the frame rules
                // closes the connection. It is not scored: the bytes on the
                // wire are not proof of what the peer sent.
                Ok(Err(SessionError::Io(_))) | Ok(Err(SessionError::Closed)) => {
                    return (announced, DisconnectReason::Closed);
                }
                Ok(Err(e)) => {
                    tracing::debug!("peer {id}: {e}");
                    return (announced, DisconnectReason::Protocol);
                }
                Err(_) => return (announced, DisconnectReason::Timeout),
            };
            match Message::decode(&frame, &limits) {
                Ok(Some(m)) => {
                    if let Some(message) = self.on_message(id, m) {
                        self.handler
                            .event(Event::Message { peer: id, message })
                            .await;
                    }
                }
                Ok(None) => {
                    // An unknown message type of the reserved range: ignored.
                    let mut st = self.state.lock();
                    let flood = st
                        .peers
                        .get_mut(&id)
                        .is_some_and(|p| !p.buckets.unknown.allow(Instant::now()));
                    if flood {
                        self.punish(&mut st, id, 2, "flood of unknown messages");
                    }
                }
                Err(e) => {
                    // An authenticated frame that is not a valid message can
                    // only have come from the peer itself.
                    tracing::debug!("peer {id} sent a malformed message: {e}");
                    let mut st = self.state.lock();
                    self.punish(
                        &mut st,
                        id,
                        Report::InvalidData.penalty(),
                        "malformed message",
                    );
                    return (announced, DisconnectReason::Banned);
                }
            }
            if !self.state.lock().peers.contains_key(&id) {
                return (announced, DisconnectReason::Closed);
            }
        }
    }

    /// An outbound connection did not get as far as a valid `Hello`.
    fn hello_failed(&self, id: PeerId, _why: DisconnectReason) {
        let mut st = self.state.lock();
        let Some(p) = st.peers.get(&id) else { return };
        let Some(t) = p.ticket.clone() else { return };
        let (now, mut rng) = (unix_now(), rand::thread_rng());
        match &t.key {
            CandidateKey::Addr(a) => st.book.mark_failure(*a, now, &mut rng),
            CandidateKey::Fixed(f) => st.book.fixed_failure(f, now, &mut rng),
        }
    }

    /// Checks a peer's `Hello` and makes the peer ready.
    fn accept_hello(&self, id: PeerId, h: Hello) -> Result<PeerInfo, DisconnectReason> {
        let (now, now_i) = (unix_now(), Instant::now());
        let mut rng = rand::thread_rng();
        let mut guard = self.state.lock();
        let st = &mut *guard;
        let Some(p) = st.peers.get(&id) else {
            return Err(DisconnectReason::Closed);
        };
        let (addr, dir, ticket) = (p.addr, p.dir, p.ticket.clone());
        let net = &self.cfg.network;
        if h.version < MIN_HELLO_VERSION {
            if let Some(t) = &ticket {
                match &t.key {
                    CandidateKey::Addr(a) => st.book.mark_failure(*a, now, &mut rng),
                    CandidateKey::Fixed(f) => st.book.fixed_failure(f, now, &mut rng),
                }
            }
            return Err(DisconnectReason::Protocol);
        }
        if h.chain_id != net.chain_id || h.genesis != net.genesis_hash {
            if let Some(t) = &ticket {
                match &t.key {
                    CandidateKey::Addr(a) => st.book.mark_wrong_network(*a, now, &mut rng),
                    CandidateKey::Fixed(f) => st.book.fixed_failure(f, now, &mut rng),
                }
            }
            return Err(DisconnectReason::WrongChain);
        }
        if h.nonce == self.nonce {
            // This node, reached through one of its own addresses.
            if dir != Direction::Inbound {
                if st.self_addrs.len() < MAX_SELF_ADDRS {
                    st.self_addrs.insert(addr);
                }
                st.book.forget(addr);
            }
            return Err(DisconnectReason::SelfConnection);
        }
        if dir == Direction::Inbound {
            // A ban of a non-public address names the node by its listening
            // port, which is only known now.
            if st
                .bans
                .is_banned(&BanKey::of(addr.ip(), h.listen_port), now_i)
            {
                return Err(DisconnectReason::Banned);
            }
            if !self.make_room(st, id) {
                return Err(DisconnectReason::Full);
            }
        }
        let info = peer_info_of(dir, &h);
        match dir {
            Direction::Outbound | Direction::Probe => {
                // The only way into `tried`: this node dialed the address and
                // found a node of its own network there.
                if let Some(t) = &ticket {
                    match &t.key {
                        CandidateKey::Addr(a) => {
                            st.book.mark_success(*a, t.source, h.capabilities, now)
                        }
                        CandidateKey::Fixed(f) => st.book.fixed_success(f, h.capabilities, now),
                    }
                }
            }
            Direction::Inbound => {
                // Only a claim: it goes to `new` like any advertisement.
                let endpoint = SocketAddr::new(addr.ip(), h.listen_port);
                if h.listen_port != 0 && !st.self_addrs.contains(&endpoint) {
                    st.book.add_advertised(
                        Advert {
                            endpoint,
                            source: Source::Inbound,
                            origin: Some(NetGroup::of(endpoint)),
                            capabilities: h.capabilities,
                            last_seen: now,
                        },
                        now,
                    );
                }
            }
        }
        let Some(p) = st.peers.get_mut(&id) else {
            return Err(DisconnectReason::Closed);
        };
        p.hello = Some(h);
        p.ready = true;
        p.last_ping = now_i;
        if dir != Direction::Probe {
            st.had_peers = true;
        }
        Ok(info)
    }

    /// First requests to a peer that just became ready.
    fn after_ready(self: &Arc<Self>, id: PeerId, dir: Direction) {
        if dir == Direction::Probe {
            return;
        }
        if dir == Direction::Outbound {
            let mut st = self.state.lock();
            self.ask_for_addresses(&mut st, id);
        }
        // Learn the peer's own record (and let it learn this node's: it asks
        // the same of this node).
        let me = self.clone();
        tokio::spawn(async move {
            let own = me.identity.id();
            if let Some(nodes) = me.find_node(id, own).await {
                me.consider_nodes(id, &nodes).await;
            }
        });
        self.wake.notify_one();
    }

    pub(crate) fn ask_for_addresses(&self, st: &mut State, id: PeerId) {
        let Some(p) = st.peers.get_mut(&id) else {
            return;
        };
        let now = Instant::now();
        if !p.public() || !p.buckets.ask_addr.allow(now) {
            return;
        }
        p.addr_requested = Some(now);
        st.counters.addr_requests_sent += 1;
        self.send_msg(st, id, &Message::GetAddr);
    }

    /// Handles one message. Returns it when it is for the node layer.
    fn on_message(self: &Arc<Self>, id: PeerId, m: Message) -> Option<Message> {
        let now_i = Instant::now();
        let mut guard = self.state.lock();
        let st = &mut *guard;
        let dir = st.peers.get(&id)?.dir;
        match m {
            Message::Hello(_) => {
                self.punish(st, id, 20, "a second hello");
                None
            }
            Message::Ping(n) => {
                if st.peers.get_mut(&id)?.buckets.ping.allow(now_i) {
                    self.send_msg(st, id, &Message::Pong(n));
                } else {
                    self.punish(st, id, 2, "ping flood");
                }
                None
            }
            Message::Pong(n) => {
                let p = st.peers.get_mut(&id)?;
                if let Some((nonce, sent)) = p.ping
                    && nonce == n
                {
                    p.rtt = Some(now_i.saturating_duration_since(sent));
                    p.ping = None;
                }
                None
            }
            Message::GetAddr => {
                if st.peers.get_mut(&id)?.buckets.get_addr.allow(now_i) {
                    let sample = st
                        .book
                        .sample(MAX_ADDRS, unix_now(), &mut rand::thread_rng());
                    self.send_msg(st, id, &Message::Addr(sample));
                } else {
                    self.punish(st, id, 1, "address request flood");
                }
                None
            }
            Message::Addr(list) => {
                let p = st.peers.get_mut(&id)?;
                let asked = p
                    .addr_requested
                    .take()
                    .is_some_and(|t| now_i.saturating_duration_since(t) <= ADDR_REPLY_WINDOW);
                if !asked {
                    // Addresses are taken only in answer to a request of
                    // this node, one list per request.
                    self.punish(st, id, 2, "unsolicited addresses");
                    return None;
                }
                let origin = p.group();
                let now = unix_now();
                for a in list {
                    // This node's own address, echoed back, is of no use.
                    if st.self_addrs.contains(&canonical(a.endpoint)) {
                        continue;
                    }
                    st.book.add_advertised(
                        Advert {
                            endpoint: a.endpoint,
                            source: Source::PeerExchange,
                            origin: Some(origin),
                            capabilities: a.capabilities,
                            last_seen: a.last_seen,
                        },
                        now,
                    );
                }
                self.wake.notify_one();
                None
            }
            Message::FindNode { target } => {
                let p = st.peers.get_mut(&id)?;
                if !p.buckets.find_node.allow(now_i) {
                    self.punish(st, id, 1, "node lookup flood");
                    return None;
                }
                let observed = Some(p.addr.ip().to_canonical());
                let nodes = Nodes {
                    observed,
                    responder: st.own_record.as_deref().cloned(),
                    nodes: st
                        .table
                        .closest(&target, MAX_NODES_PER_MESSAGE)
                        .iter()
                        .map(|r| (**r).clone())
                        .collect(),
                };
                self.send_msg(st, id, &Message::Nodes(Box::new(nodes)));
                None
            }
            Message::Nodes(n) => {
                match st.peers.get_mut(&id)?.pending_find.take() {
                    Some(tx) => {
                        let _ = tx.send(n);
                    }
                    None => {
                        self.punish(st, id, 2, "unsolicited node records");
                    }
                }
                None
            }
            Message::NameMarket { expiry, payload } => {
                if dir == Direction::Probe {
                    return None;
                }
                if !st.peers.get_mut(&id)?.buckets.name_market.allow(now_i) {
                    self.punish(st, id, 2, "name-market flood");
                    return None;
                }
                let now = unix_now();
                if expiry <= now || expiry - now > MAX_NAME_MARKET_LIFETIME_SECS {
                    return None;
                }
                if !st.market_remember(expiry, &payload) {
                    return None;
                }
                Some(Message::NameMarket { expiry, payload })
            }
            other => (dir != Direction::Probe).then_some(other),
        }
    }

    /// Sends `FindNode` to a ready peer and waits for its `Nodes`.
    pub(crate) async fn find_node(
        self: &Arc<Self>,
        id: PeerId,
        target: NodeId,
    ) -> Option<Box<Nodes>> {
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.state.lock();
            let p = st.peers.get_mut(&id)?;
            if !p.ready
                || p.pending_find.is_some()
                || !p.buckets.ask_find_node.allow(Instant::now())
            {
                return None;
            }
            p.pending_find = Some(tx);
            if !self.send_msg(&mut st, id, &Message::FindNode { target }) {
                return None;
            }
        }
        match tokio::time::timeout(self.cfg.timing.request_timeout, rx).await {
            Ok(Ok(nodes)) => Some(nodes),
            Ok(Err(_)) => None,
            Err(_) => {
                // The request deadline passed.
                let mut st = self.state.lock();
                if let Some(p) = st.peers.get_mut(&id) {
                    p.pending_find = None;
                }
                self.punish(
                    &mut st,
                    id,
                    Report::Timeout.penalty(),
                    "no answer to a lookup",
                );
                None
            }
        }
    }

    /// Takes in the records of a `Nodes` message from peer `via`.
    ///
    /// Verification is lazy and bounded. A record's signature is checked only
    /// when the record would actually be stored (the routing table's cheap
    /// precheck passes) or when it is the peer's own, and only as many per
    /// peer as that peer's verification budget allows; the rest are dropped
    /// unverified. Returns the node id and sequence number of every record
    /// whose signature turned out to be forged.
    pub(crate) async fn consider_nodes(
        self: &Arc<Self>,
        via: PeerId,
        nodes: &Nodes,
    ) -> Vec<(NodeId, u64)> {
        let (now, now_i) = (unix_now(), Instant::now());
        let to_verify: Vec<(NodeRecord, bool)>;
        let via_group;
        {
            let mut guard = self.state.lock();
            let st = &mut *guard;
            let Some(p) = st.peers.get(&via) else {
                return Vec::new();
            };
            via_group = p.group();
            let remote_ip = p.addr.ip().to_canonical();
            let outbound = p.dir == Direction::Outbound;
            let known_seq = p.record_seq;
            // Which records are worth a signature verification at all.
            let mut wanted: Vec<(&NodeRecord, bool)> = Vec::new();
            if let Some(rec) = &nodes.responder {
                // The peer's own record is believed to be the peer's only
                // when it names the address this node sees the peer at (or
                // no address at all).
                let newer = known_seq.is_none_or(|s| rec.seq > s);
                let consistent = rec.endpoints.is_empty()
                    || rec
                        .endpoints
                        .iter()
                        .any(|e| e.ip().to_canonical() == remote_ip);
                if newer && consistent && rec.check(now, &self.policy).is_ok() {
                    wanted.push((rec, true));
                }
            }
            for rec in &nodes.nodes {
                if st.table.precheck(rec, &via_group, now).is_ok() {
                    wanted.push((rec, false));
                }
            }
            // The peer's budget decides how many of them are verified; the
            // rest are dropped unverified.
            let granted = st
                .peers
                .get_mut(&via)
                .map_or(0, |p| p.buckets.verify.take(wanted.len(), now_i));
            st.counters.records_over_budget += (wanted.len() - granted) as u64;
            wanted.truncate(granted);
            to_verify = wanted
                .into_iter()
                .map(|(rec, own)| (rec.clone(), own))
                .collect();
            if outbound && let Some(ip) = nodes.observed {
                self.note_observed(st, ip, via_group);
            }
        }
        if to_verify.is_empty() {
            return Vec::new();
        }
        // The signatures, off the event loop and outside the state lock.
        let (binding, policy) = (self.binding, self.policy);
        type Checked = (Vec<(VerifiedRecord, bool)>, Vec<(NodeId, u64)>);
        let checked: Result<Checked, _> = tokio::task::spawn_blocking(move || {
            let mut verified = Vec::new();
            let mut forged = Vec::new();
            for (rec, own) in to_verify {
                let name = (rec.node_id, rec.seq);
                match rec.verify(&binding, now, &policy) {
                    Ok(v) => verified.push((v, own)),
                    Err(_) => forged.push(name),
                }
            }
            (verified, forged)
        })
        .await;
        let Ok((verified, forged)) = checked else {
            // The runtime is going down; nothing was learned either way.
            return Vec::new();
        };
        let bad = forged.len();
        {
            let mut guard = self.state.lock();
            let st = &mut *guard;
            st.counters.records_verified += verified.len() as u64;
            st.counters.records_rejected += bad as u64;
            for (v, own) in &verified {
                let _ = st.table.insert(v.clone(), via_group, now);
                for e in &v.endpoints {
                    if st.self_addrs.contains(e) {
                        continue;
                    }
                    st.book.add_advertised(
                        Advert {
                            endpoint: *e,
                            source: Source::Dht,
                            origin: Some(via_group),
                            capabilities: v.capabilities,
                            last_seen: now,
                        },
                        now,
                    );
                }
                if *own {
                    if let Some(p) = st.peers.get_mut(&via) {
                        p.node_id = Some(v.node_id);
                        p.record_seq = Some(v.seq);
                    }
                    st.table.note_seen(&v.node_id, now);
                }
            }
            if bad > 0 {
                // An honest node only passes on records it verified itself.
                self.punish(
                    st,
                    via,
                    20 * bad as u32,
                    "node records with invalid signatures",
                );
            }
        }
        self.wake.notify_one();
        forged
    }

    /// An outbound peer said how it sees this node's address. A node that
    /// listens on all addresses and was not told its public one adopts an
    /// address once two outbound peers of different network groups agree on
    /// it (one is enough for the non-public addresses of a development
    /// network). Only outbound peers are heard: this node chose them.
    fn note_observed(&self, st: &mut State, ip: IpAddr, from: NetGroup) {
        let Some(local) = self.local_addr else { return };
        if !local.ip().is_unspecified() || !self.cfg.external_endpoints.is_empty() {
            return;
        }
        let ip = ip.to_canonical();
        let endpoint = SocketAddr::new(ip, local.port());
        if !self.policy.accepts_advertised(endpoint) {
            return;
        }
        let needed = if routable(ip) { 2 } else { 1 };
        // A stable choice: a host on two networks hears two answers in turn
        // and must not change its record with each of them (see `observed`).
        let adopt = st.observed.note(ip, from, needed, Instant::now());
        if adopt && !st.external.contains(&endpoint) {
            // One address per family.
            st.external.retain(|e| e.is_ipv4() != endpoint.is_ipv4());
            st.external.push(endpoint);
            if st.self_addrs.len() < MAX_SELF_ADDRS {
                st.self_addrs.insert(endpoint);
            }
            st.record_dirty = true;
            st.counters.advertised_changes += 1;
            // At most once per `observed::MIN_CHANGE_INTERVAL` and family.
            tracing::info!("peers see this node at {ip}; advertising {endpoint}");
        }
    }

    // ---- Commands of the node layer -------------------------------------

    pub(crate) fn send_to(&self, id: PeerId, m: &Message) -> bool {
        let mut st = self.state.lock();
        if !st.peers.get(&id).is_some_and(Peer::public) {
            return false;
        }
        self.send_msg(&mut st, id, m)
    }

    pub(crate) fn broadcast(&self, m: &Message, except: Option<PeerId>) -> usize {
        let bytes = m.encode();
        if bytes.len() > self.hs_cfg.max_frame {
            return 0;
        }
        let mut st = self.state.lock();
        let mut sent = 0;
        let stalled: Vec<PeerId> = st
            .peers
            .iter()
            .filter(|(id, p)| Some(**id) != except && p.public())
            .filter(|(_, p)| {
                let ok = p.enqueue(bytes.clone());
                sent += ok as usize;
                !ok
            })
            .map(|(id, _)| *id)
            .collect();
        for id in stalled {
            self.drop_peer(&mut st, id, DisconnectReason::Stalled);
        }
        sent
    }

    pub(crate) fn disconnect(&self, id: PeerId, reason: DisconnectReason) {
        let mut st = self.state.lock();
        self.drop_peer(&mut st, id, reason);
    }

    pub(crate) fn ban(&self, id: PeerId, why: &str, duration: Duration) -> Option<Duration> {
        let mut st = self.state.lock();
        self.ban_locked(&mut st, id, duration, why)
    }

    pub(crate) fn report(&self, id: PeerId, report: Report) {
        if !report.concerns_peer() {
            // A block that is merely early, or a failure of this node's own
            // storage: nothing is held against the peer, by construction.
            return;
        }
        let now = Instant::now();
        let mut guard = self.state.lock();
        let st = &mut *guard;
        let Some(p) = st.peers.get_mut(&id) else {
            return;
        };
        match report {
            Report::UsefulBlock => p.useful_block = Some(now),
            Report::UsefulTx => p.useful_tx = Some(now),
            _ => {}
        }
        // Invalid data leads to a local ban, which lowers the address's
        // score itself; it is not counted twice.
        if report != Report::InvalidData
            && let Some(e) = p.endpoint()
        {
            st.book.adjust_score(e, report.book_delta());
        }
        let why = match report {
            Report::InvalidData => "invalid data",
            Report::Spam => "spam",
            Report::Timeout => "request timeouts",
            _ => "useless data",
        };
        self.punish(st, id, report.penalty(), why);
    }

    pub(crate) fn request_discovery(&self, with_seeds: bool) {
        let mut st = self.state.lock();
        let seeds = with_seeds || st.discovery_requested == Some(true);
        st.discovery_requested = Some(seeds);
        drop(st);
        self.wake.notify_one();
    }

    pub(crate) fn report_chain_health(&self, health: ChainHealth) {
        let mut st = self.state.lock();
        match health {
            ChainHealth::Healthy => {
                if st.partition.take().is_some() {
                    tracing::info!("the chain advances again; partition no longer suspected");
                }
            }
            suspect => {
                let since = st.partition.map_or_else(unix_now, |(s, _)| s);
                if st.partition.is_none() {
                    tracing::warn!("partition suspected ({suspect:?}); looking for new peers");
                }
                st.partition = Some((since, suspect));
                st.discovery_requested = Some(true);
            }
        }
        drop(st);
        self.wake.notify_one();
    }

    pub(crate) fn publish_name_market(
        &self,
        payload: &[u8],
        expiry: u64,
        except: Option<PeerId>,
    ) -> Result<usize, NameMarketError> {
        if payload.len() > MAX_NAME_MARKET_PAYLOAD {
            return Err(NameMarketError::TooLarge);
        }
        let now = unix_now();
        if expiry <= now || expiry - now > MAX_NAME_MARKET_LIFETIME_SECS {
            return Err(NameMarketError::Expiry);
        }
        {
            let mut st = self.state.lock();
            // A payload this node received was remembered on arrival; relaying
            // it (naming the peer it came from) is expected. Publishing the
            // same payload a second time is not.
            if !st.market_remember(expiry, payload) && except.is_none() {
                return Err(NameMarketError::Duplicate);
            }
        }
        Ok(self.broadcast(
            &Message::NameMarket {
                expiry,
                payload: payload.to_vec(),
            },
            except,
        ))
    }

    pub(crate) fn add_manual_peer(&self, target: &str) -> bool {
        let added = self
            .state
            .lock()
            .book
            .add_fixed(target, Source::Manual, unix_now());
        self.wake.notify_one();
        added
    }

    pub(crate) fn remove_manual_peer(&self, target: &str) -> bool {
        self.state.lock().book.remove_fixed(target)
    }

    pub(crate) fn is_ready(&self, id: PeerId) -> bool {
        self.state.lock().peers.get(&id).is_some_and(Peer::public)
    }

    pub(crate) fn ready_peers(&self) -> Vec<PeerId> {
        self.state
            .lock()
            .peers
            .iter()
            .filter(|(_, p)| p.public())
            .map(|(id, _)| *id)
            .collect()
    }

    pub(crate) fn peer_info(&self, id: PeerId) -> Option<PeerInfo> {
        let st = self.state.lock();
        let p = st.peers.get(&id).filter(|p| p.public())?;
        p.hello.as_ref().map(|h| peer_info_of(p.dir, h))
    }

    pub(crate) fn queued_bytes(&self, id: PeerId) -> usize {
        self.state
            .lock()
            .peers
            .get(&id)
            .map_or(0, |p| p.queued.load(Ordering::Relaxed))
    }

    pub(crate) fn is_banned_endpoint(&self, a: SocketAddr) -> bool {
        self.banned_endpoint(&self.state.lock(), canonical(a))
    }

    // ---- Snapshots -------------------------------------------------------

    pub(crate) fn status(&self) -> NetworkStatus {
        let mut st = self.state.lock();
        st.bans.purge(Instant::now());
        let outbound = st
            .peers
            .values()
            .filter(|p| p.ready && p.dir == Direction::Outbound)
            .count();
        let inbound = st
            .peers
            .values()
            .filter(|p| p.ready && p.dir == Direction::Inbound)
            .count();
        let enough = self.cfg.max_outbound.clamp(1, 2);
        let state = if st.partition.is_some() {
            NetworkState::PartitionSuspected
        } else if outbound + inbound == 0 {
            if st.had_peers {
                NetworkState::Isolated
            } else {
                NetworkState::Bootstrapping
            }
        } else if outbound < enough && self.cfg.max_outbound > 0 {
            NetworkState::Degraded
        } else {
            NetworkState::Connected
        };
        NetworkStatus {
            state,
            partition_reason: st.partition.map(|(_, r)| r),
            partition_since: st.partition.map(|(s, _)| s),
            outbound,
            inbound,
            book_tried: st.book.tried_len(),
            book_new: st.book.new_len(),
            book_fixed: st.book.fixed_len(),
            dht_nodes: st.table.len(),
            bans: st.bans.len(),
            listening: self.local_addr.is_some() && !self.is_shutdown(),
            advertised_endpoints: st.own_record.as_ref().map_or(0, |r| r.endpoints.len()),
            seeds_configured: self.cfg.network.dns_seeds.len(),
            seeds_resolving: st.resolving_seeds,
            counters: st.counters,
        }
    }

    pub(crate) fn public_peers(&self) -> Vec<PublicPeer> {
        let st = self.state.lock();
        let mut v: Vec<PublicPeer> = st
            .peers
            .values()
            .filter(|p| p.public())
            .filter_map(|p| {
                let h = p.hello.as_ref()?;
                let name = tagged_parts(
                    tags::MAP_PEER,
                    &[&self.map_key, p.addr.to_string().as_bytes()],
                );
                Some(PublicPeer {
                    id: hex::encode(&name[..4]),
                    inbound: p.dir == Direction::Inbound,
                    capabilities: h.capabilities.known(),
                    user_agent: display_agent(&h.user_agent),
                    height: h.height,
                    connected_since: round_to_hour(p.since),
                    latency_ms: p.rtt.map(crate::api::public_latency_ms),
                })
            })
            .collect();
        v.sort_by(|a, b| b.height.cmp(&a.height).then_with(|| a.id.cmp(&b.id)));
        v
    }

    pub(crate) fn detailed_peers(&self) -> Vec<DetailedPeer> {
        let now = Instant::now();
        let mut st = self.state.lock();
        let mut v: Vec<DetailedPeer> = st
            .peers
            .iter_mut()
            .filter(|(_, p)| p.dir != Direction::Probe)
            .map(|(id, p)| {
                let h = p.hello.as_ref();
                DetailedPeer {
                    peer: *id,
                    address: p.addr,
                    inbound: p.dir == Direction::Inbound,
                    source: p.ticket.as_ref().map(|t| t.source),
                    ready: p.ready,
                    capabilities: h.map_or(Capabilities::NONE, |h| h.capabilities),
                    user_agent: h.map_or_else(String::new, |h| h.user_agent.clone()),
                    height: h.map_or(0, |h| h.height),
                    best: h.map_or([0; 32], |h| h.best),
                    listen_port: h.map_or(0, |h| h.listen_port),
                    node_id: p.node_id,
                    connected_secs: now.saturating_duration_since(p.connected).as_secs(),
                    ping_ms: p.rtt.map(|d| d.as_millis() as u64),
                    misbehaviour: p.misbehaviour.points(now),
                    queued_bytes: p.queued.load(Ordering::Relaxed),
                }
            })
            .collect();
        v.sort_by_key(|p| p.peer);
        v
    }

    pub(crate) fn network_map(&self) -> Vec<MapObservation> {
        let st = self.state.lock();
        let name =
            |id: &NodeId| hex::encode(&qubiqoin_crypto::hash::tagged(tags::MAP_NODE, id)[..16]);
        let mut seen: HashMap<NodeId, MapObservation> = HashMap::new();
        let now = unix_now();
        // The country and nothing else: the address stays in this function.
        let locate = |ip: IpAddr| -> Option<[u8; 2]> {
            let l = self.cfg.locator.as_ref()?;
            (l.0)(ip.to_canonical()).filter(|c| c.iter().all(u8::is_ascii_uppercase))
        };
        for p in st.peers.values().filter(|p| p.public()) {
            let (Some(id), Some(h)) = (p.node_id, p.hello.as_ref()) else {
                continue;
            };
            seen.insert(
                id,
                MapObservation {
                    node: name(&id),
                    kind: NodeKind::of(h.capabilities),
                    capabilities: h.capabilities.known(),
                    user_agent: Some(display_agent(&h.user_agent)),
                    state: MapState::Connected,
                    last_seen: round_to_hour(now),
                    country: locate(p.addr.ip()),
                },
            );
        }
        for e in st.table.entries() {
            let id = e.record.node_id;
            if seen.contains_key(&id) {
                continue;
            }
            seen.insert(
                id,
                MapObservation {
                    node: name(&id),
                    kind: NodeKind::of(e.record.capabilities),
                    capabilities: e.record.capabilities.known(),
                    user_agent: None,
                    state: if e.fails > 0 {
                        MapState::Offline
                    } else {
                        MapState::Stale
                    },
                    last_seen: round_to_hour(e.last_seen.max(e.learned)),
                    country: e.record.endpoints.first().and_then(|a| locate(a.ip())),
                },
            );
        }
        let mut v: Vec<MapObservation> = seen.into_values().collect();
        v.sort_by(|a, b| a.node.cmp(&b.node));
        v.truncate(MAX_MAP_OBSERVATIONS);
        v
    }

    // ---- Shutdown --------------------------------------------------------

    pub(crate) async fn shutdown(self: &Arc<Self>) {
        if self.shutdown.send_replace(true) {
            return;
        }
        self.wake.notify_one();
        let book = {
            let mut st = self.state.lock();
            self.set_anchors(&mut st);
            let ids: Vec<PeerId> = st.peers.keys().copied().collect();
            for id in ids {
                self.drop_peer(&mut st, id, DisconnectReason::Shutdown);
            }
            st.dialing.clear();
            st.book.encode(&self.cfg.network.magic, unix_now())
        };
        let tasks: Vec<_> = std::mem::take(&mut *self.tasks.lock());
        for t in tasks {
            let _ = t.await;
        }
        if let Some(path) = self.book_path.clone() {
            let saved =
                tokio::task::spawn_blocking(move || crate::fsutil::write_atomic(&path, &book))
                    .await;
            match saved {
                Ok(Ok(())) => self.state.lock().counters.book_saves += 1,
                Ok(Err(e)) => tracing::error!("cannot save the peer book: {e}"),
                Err(e) => tracing::error!("cannot save the peer book: {e}"),
            }
        }
    }

    /// Remembers up to two long-lived outbound peers of different network
    /// groups as the ones to try first after a restart.
    pub(crate) fn set_anchors(&self, st: &mut State) {
        let mut outbound: Vec<&Peer> = st
            .peers
            .values()
            .filter(|p| p.ready && p.dir == Direction::Outbound)
            // Only addresses of the tables can be anchors: manual and
            // built-in peers are dialed anyway.
            .filter(|p| {
                p.ticket
                    .as_ref()
                    .is_some_and(|t| matches!(t.key, CandidateKey::Addr(_)))
            })
            .collect();
        outbound.sort_by_key(|p| p.connected);
        let mut groups = HashSet::new();
        let anchors: Vec<SocketAddr> = outbound
            .into_iter()
            .filter(|p| groups.insert(p.group()))
            .map(|p| p.addr)
            .collect();
        // The book keeps the first two that are in `tried`.
        st.book.set_anchors(&anchors);
    }
}

impl State {
    /// Remembers a name-market payload. False when it was seen before.
    fn market_remember(&mut self, expiry: u64, payload: &[u8]) -> bool {
        let id = tagged_parts(tags::NAME_MARKET_ID, &[&expiry.to_le_bytes(), payload]);
        if !self.market_seen.insert(id) {
            return false;
        }
        self.market_order.push_back(id);
        if self.market_order.len() > MARKET_SEEN_MAX
            && let Some(old) = self.market_order.pop_front()
        {
            self.market_seen.remove(&old);
        }
        true
    }
}
