// Derived from Genoryn Krypton (kryptond/src/node.rs, including the sync
// fixes of 1.0.53, 1.0.60 and 1.0.61); see NOTICE.

//! Node state and peer protocol logic: sync, relay, shares, reorganizations.
//!
//! Everything a peer sends is validated here on its own merits. What this
//! node thinks of a peer is reported to the local connection manager with
//! [`Report`] and stays on this node: there is no message that carries a
//! score or a ban, and none is handled here. A block that is merely early
//! ([`Report::TooEarly`]) or that this node failed to process
//! ([`Report::LocalError`]) is never held against the peer that sent it.

use crate::chain::{Chain, ChainError, Outcome};
use crate::mempool::{Mempool, Policy, TxReject};
use parking_lot::Mutex;
use qubiqoin_core::params::{MAX_SHARES_PER_BLOCK, SHARE_WINDOW};
use qubiqoin_core::{Block, BlockHeader, CoreError, Hash32, Transaction};
use qubiqoin_p2p::{
    Capabilities, ChainHealth, Event, Handle, Handler, Message, PeerId, PeerInfo, Report, Tip,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

pub const USER_AGENT: &str = concat!("qubiqoind/", env!("CARGO_PKG_VERSION"));

/// The node's clock: Unix seconds.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The wall clock.
pub fn system_clock() -> Clock {
    Arc::new(qubiqoin_core::now)
}

pub struct Job {
    pub block: Block,
    pub created: Instant,
    /// Encoded size, for the jobs memory budget.
    pub bytes: usize,
}

/// Shares waiting to be credited by a block.
#[derive(Default)]
pub struct SharePool {
    pub shares: HashMap<Hash32, (BlockHeader, Instant)>,
    pub revision: u64,
    /// Shares accepted since the start.
    pub accepted: u64,
}

const MAX_POOL_SHARES: usize = 4096;
const IN_FLIGHT_TTL: Duration = Duration::from_secs(30);
const MAX_IN_FLIGHT: usize = 4096;
const MAX_IN_FLIGHT_PER_PEER: usize = 1024;
/// Locator entries read from a peer (ours have about 30).
const MAX_LOCATOR: usize = 101;
/// Requests of one peer waiting to be served (one at a time, in order).
const MAX_SERVING_EACH: usize = 32;
/// Blocks kept while their parent is missing: in all, per peer, in bytes, and how long.
const MAX_ORPHANS: usize = 128;
const MAX_ORPHANS_EACH: usize = 32;
const MAX_ORPHAN_BYTES: usize = 64 * 1024 * 1024;
const ORPHAN_TTL: Duration = Duration::from_secs(20 * 60);
/// Blocks that were not stored, remembered so a peer replaying them costs nothing.
const MAX_DROPPED: usize = 8192;
/// A peer that sends this many blocks leading nowhere within ten minutes is disconnected.
const MAX_USELESS_BLOCKS: u32 = 500;
/// Transactions of one peer waiting for their signatures to be checked; more are dropped.
const MAX_TX_CHECKS_EACH: usize = 16;
/// Transactions whose signatures failed, remembered by wtxid so the same
/// bytes cost nothing again.
const MAX_REJECTED_TXS: usize = 8192;
/// Invalid signatures from one connection before the peer is banned locally.
pub const INVALID_SIGNATURE_BAN_AFTER: u32 = 3;
/// How long that local ban lasts.
pub const INVALID_SIGNATURE_BAN: Duration = Duration::from_secs(3600);
/// Signature verifications of peers' transactions running at once.
const PEER_TX_VERIFIERS: usize = 4;
/// The same for transactions submitted over the API (apart, so peers cannot
/// crowd out this machine's wallet).
const API_TX_VERIFIERS: usize = 4;
/// Blocks one announcement may make this node ask for (new blocks come one or two at a
/// time; catching up goes through `GetHashes`).
const MAX_INV_BLOCKS: usize = 64;
/// How far below our tip a peer's unknown tip still makes us ask for its branch. A branch
/// of more work can have as many blocks as ours, or fewer: it ran at a higher difficulty.
const SYNC_TIE_WINDOW: u64 = 100;
/// How often one peer is asked for the same unknown tip that is not above ours (the
/// first ask, and retries in case a request was lost).
const SYNC_TIE_ASKS: u8 = 3;
/// Hashes asked for in one `GetHashes`.
const SYNC_BATCH: u32 = 500;
/// Reorganizations remembered for `/v1/health`.
const MAX_REORG_LOG: usize = 1024;

/// The locator for asking a peer for hashes: our main chain's, led by the last block of
/// that peer's previous batch that we hold together with everything before it in the batch,
/// when that block is on a side branch. The peer answers from the first entry it has on its
/// main chain: with that block first, a branch longer than one batch comes in batch after
/// batch, instead of the same first batch again and again while the branch is still lighter
/// than ours (upstream 1.0.61).
fn sync_locator(main: Vec<Hash32>, after: Option<Hash32>) -> Vec<Hash32> {
    match after {
        Some(h) if !main.contains(&h) => std::iter::once(h).chain(main).collect(),
        _ => main,
    }
}

/// Whether a peer's chain is worth asking for: it is higher than ours, or its tip is a
/// block we neither have nor dropped as cheap and it is at most [`SYNC_TIE_WINDOW`] below
/// ours (upstream 1.0.60). Which chain is followed is still decided by work when its
/// blocks arrive.
fn worth_asking(ours: u64, peer: u64, peer_best_known: bool, peer_best_dropped: bool) -> bool {
    peer > ours
        || (!peer_best_known && !peer_best_dropped && peer.saturating_add(SYNC_TIE_WINDOW) >= ours)
}

/// Messages a peer may send per minute and in a burst; honest peers stay far below.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Ask {
    Hashes,
    Blocks,
    Shares,
    Txs,
    Inv,
    GetTxs,
    Headers,
}

impl Ask {
    fn budget(self) -> (f64, f64) {
        match self {
            Ask::Hashes => (120.0, 60.0),
            Ask::Blocks => (1200.0, 400.0),
            // The network finds about 32 shares a minute, each relayed on its own.
            Ask::Shares => (240.0, 60.0),
            // One verification costs 2 to 4 ms whether it succeeds or not.
            Ask::Txs => (120.0, 60.0),
            Ask::Inv => (240.0, 120.0),
            Ask::GetTxs => (240.0, 120.0),
            // One answer is up to 2,000 headers.
            Ask::Headers => (60.0, 30.0),
        }
    }
}

/// A request of a peer waiting to be served.
type Request = Box<dyn FnOnce(&Node) + Send>;
/// Per peer: its requests waiting, in the order they came, and whether a task serves them.
type Turn = (VecDeque<Request>, bool);

/// Blocks waiting for their parent; they are tried again when it connects.
#[derive(Default)]
struct Orphans {
    blocks: HashMap<Hash32, (Block, PeerId, Instant, usize)>,
    by_prev: HashMap<Hash32, Vec<Hash32>>,
    bytes: usize,
}

impl Orphans {
    fn remove(&mut self, h: &Hash32) -> Option<(Block, PeerId, usize)> {
        let (b, from, _, size) = self.blocks.remove(h)?;
        self.bytes = self.bytes.saturating_sub(size);
        if let Some(v) = self.by_prev.get_mut(&b.header.prev) {
            v.retain(|x| x != h);
            if v.is_empty() {
                self.by_prev.remove(&b.header.prev);
            }
        }
        Some((b, from, size))
    }

    /// Keeps `b` until its parent arrives; false when it was not kept.
    fn add(&mut self, b: Block, from: PeerId, size: usize) -> bool {
        let h = b.hash();
        if self.blocks.contains_key(&h) || size > MAX_ORPHAN_BYTES {
            return false;
        }
        let old: Vec<Hash32> = self
            .blocks
            .iter()
            .filter(|(_, x)| x.2.elapsed() > ORPHAN_TTL)
            .map(|(k, _)| *k)
            .collect();
        for k in old {
            self.remove(&k);
        }
        if self.blocks.values().filter(|x| x.1 == from).count() >= MAX_ORPHANS_EACH {
            return false;
        }
        while self.blocks.len() >= MAX_ORPHANS || self.bytes + size > MAX_ORPHAN_BYTES {
            let Some(oldest) = self.blocks.iter().min_by_key(|(_, x)| x.2).map(|(k, _)| *k) else {
                break;
            };
            self.remove(&oldest);
        }
        self.by_prev.entry(b.header.prev).or_default().push(h);
        self.blocks.insert(h, (b, from, Instant::now(), size));
        self.bytes += size;
        true
    }

    fn children(&mut self, parent: &Hash32) -> Vec<(Block, PeerId, usize)> {
        let ids = self.by_prev.get(parent).cloned().unwrap_or_default();
        ids.iter().filter_map(|h| self.remove(h)).collect()
    }
}

impl SharePool {
    /// Oldest first (closest to leaving the inclusion window), at most one block's worth.
    pub fn for_template(&self) -> Vec<BlockHeader> {
        let mut v: Vec<&BlockHeader> = self.shares.values().map(|(h, _)| h).collect();
        v.sort_by_key(|h| (h.height, h.hash()));
        v.into_iter().take(MAX_SHARES_PER_BLOCK).cloned().collect()
    }
    pub fn recent(&self, n: usize) -> Vec<BlockHeader> {
        let mut v: Vec<&(BlockHeader, Instant)> = self.shares.values().collect();
        v.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
        v.into_iter().take(n).map(|(h, _)| h.clone()).collect()
    }
}

pub enum ShareOutcome {
    Accepted,
    Known,
}

#[derive(Debug)]
pub enum ShareError {
    /// Not creditable on top of the current tip (stale, duplicate, wrong context).
    Stale(String),
    /// Mined on a block this node does not have on its main chain: the sender follows
    /// another branch, or is ahead of this node.
    OtherBranch,
    /// For a height above this node's next block: the sender is ahead of this node.
    Ahead,
    /// Fails the share target: the sender did no work.
    BadWork,
    /// This node could not check it.
    Local(String),
}

impl std::fmt::Display for ShareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShareError::Stale(m) => write!(f, "share not creditable: {m}"),
            ShareError::OtherBranch => write!(f, "share not creditable: not on the main chain"),
            ShareError::Ahead => write!(f, "share not creditable: outside the inclusion window"),
            ShareError::BadWork => write!(f, "share does not meet the share target"),
            ShareError::Local(m) => write!(f, "share could not be checked: {m}"),
        }
    }
}

/// Where a transaction came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxOrigin {
    /// This machine (the API): relayed stem first.
    Local,
    Peer(PeerId),
}

/// Settings of a node that tests shorten.
#[derive(Clone)]
pub struct NodeOptions {
    pub clock: Clock,
    pub policy: Policy,
    /// How often the housekeeping runs (sync retries, fluff, expiry, health).
    pub housekeeping: Duration,
    /// How long a local transaction is known to one peer only.
    pub stem_embargo: Duration,
    /// A tip older than this is reported to the connection manager as
    /// stalled.
    pub stall_after: Duration,
    pub capabilities: Capabilities,
    /// Answer `GET /v1/reach`.
    pub reach: bool,
    /// The DNS seeds in use (none with `--no-seeds`).
    pub seeds: Vec<String>,
    /// Headers asked for in one `GetHeaders` (at most 2,000).
    pub header_batch: u32,
    /// How often one peer is asked for headers at most.
    pub header_retry: Duration,
    /// Serve the public API only (`--public-api`): no mining work, no
    /// list of peers, nothing about this computer.
    pub public_api: bool,
    /// Reverse proxies, besides this machine, whose `X-Real-IP` names the
    /// client (`--trusted-proxy`).
    pub trusted_proxies: Vec<std::net::IpAddr>,
    /// Countries for the network map (`--geo-db`), and the attribution the
    /// source of that data asks for.
    pub geo: Option<Arc<crate::geo::GeoDb>>,
    pub geo_attribution: Option<String>,
    /// How long a block template is handed out again although the mempool
    /// or the share pool changed (a new tip always ends it at once).
    pub template_reuse: Duration,
}

impl std::fmt::Debug for NodeOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeOptions")
            .field("policy", &self.policy)
            .field("housekeeping", &self.housekeeping)
            .field("stem_embargo", &self.stem_embargo)
            .field("stall_after", &self.stall_after)
            .field("capabilities", &self.capabilities)
            .field("reach", &self.reach)
            .field("seeds", &self.seeds)
            .field("header_batch", &self.header_batch)
            .field("header_retry", &self.header_retry)
            .field("public_api", &self.public_api)
            .field("trusted_proxies", &self.trusted_proxies.len())
            .field("geo", &self.geo.as_ref().map(|g| g.len()))
            .field("template_reuse", &self.template_reuse)
            .finish_non_exhaustive()
    }
}

impl Default for NodeOptions {
    fn default() -> Self {
        Self {
            clock: system_clock(),
            policy: Policy::default(),
            housekeeping: Duration::from_secs(15),
            stem_embargo: Duration::from_secs(20),
            // Fifteen target spacings: with blocks arriving at the target
            // rate this happens by chance about once in three million.
            stall_after: Duration::from_secs(15 * qubiqoin_core::difficulty::TARGET_SPACING),
            capabilities: Capabilities::FULL,
            reach: false,
            seeds: Vec::new(),
            header_batch: qubiqoin_p2p::message::MAX_HEADERS as u32,
            header_retry: Duration::from_secs(30),
            public_api: false,
            trusted_proxies: Vec::new(),
            geo: None,
            geo_attribution: None,
            template_reuse: crate::mining::TEMPLATE_REUSE,
        }
    }
}

/// The names of capability bits as the API writes them: lower case.
pub fn cap_names(c: Capabilities) -> Vec<String> {
    c.names().iter().map(|n| n.to_ascii_lowercase()).collect()
}

/// One reorganization this node went through.
#[derive(Clone, Copy, Debug)]
pub struct ReorgRecord {
    pub time: u64,
    pub depth: u64,
    pub height: u64,
}

/// A bounded set of hashes with the order they were added in.
type HashQueue = (HashSet<Hash32>, VecDeque<Hash32>);

pub struct Node {
    pub chain: Chain,
    pub net: Handle,
    pub options: NodeOptions,
    pub mempool: Mutex<Mempool>,
    pub shares: Mutex<SharePool>,
    pub stats: Arc<Mutex<crate::stats::Stats>>,
    pub events: broadcast::Sender<String>,
    pub jobs: Mutex<HashMap<u64, Job>>,
    /// Per payout address: (tip, revision, built, job).
    pub templates: Mutex<HashMap<Hash32, (Hash32, u64, Instant, u64)>>,
    pub template_budget: Mutex<Vec<Instant>>,
    /// Templates built for each client in the last minute.
    pub template_each: Mutex<HashMap<std::net::IpAddr, Vec<Instant>>>,
    /// Proof-of-work checks of submitted solutions running at once.
    pub pow_checks: tokio::sync::Semaphore,
    /// Per-client HTTP budgets and connection caps.
    pub guard: Arc<crate::guard::Guard>,
    /// The last answer of `/v1/distribution`: (tip, built, answer).
    pub distribution: Mutex<Option<(Hash32, Instant, serde_json::Value)>>,
    /// Proof-of-work checks in epochs this node holds no cache for.
    pub cold_pow: crate::powgate::ColdBudget,
    /// At most a few API-submitted transactions are verified at once.
    pub tx_verify: tokio::sync::Semaphore,
    /// The same for transactions from peers.
    peer_tx_verify: Arc<tokio::sync::Semaphore>,
    /// Per peer: its transactions waiting for their signatures to be checked.
    tx_checks: Mutex<HashMap<PeerId, usize>>,
    /// Invalid signatures per connection.
    sig_strikes: Mutex<HashMap<PeerId, u32>>,
    rejected_txs: Mutex<(HashSet<Hash32>, VecDeque<Hash32>)>,
    pub started: Instant,
    peer_heights: Mutex<HashMap<PeerId, u64>>,
    /// The tip each peer announced (its Hello).
    peer_best: Mutex<HashMap<PeerId, Hash32>>,
    /// Per peer: how often it was asked for its tip while that tip was not above ours.
    tie_asks: Mutex<HashMap<PeerId, (Hash32, u8)>>,
    /// Per peer: the batch of hashes it sent us last (see [`sync_locator`]).
    sync_batch: Mutex<HashMap<PeerId, Vec<Hash32>>>,
    /// Blocks requested and not yet received: who was asked and when.
    in_flight: Mutex<HashMap<Hash32, (PeerId, Instant)>>,
    /// When we last asked each peer for hashes; unsolicited `Hashes` are ignored.
    hash_requests: Mutex<HashMap<PeerId, Instant>>,
    /// Peers whose last batch of hashes was full: they have more.
    more: Mutex<HashSet<PeerId>>,
    /// Per peer: the blocks this node asked it for and has not received from
    /// it yet (bounded, oldest first). A block that was asked for is never
    /// held against the peer that sends it, however late it arrives.
    asked_of: Mutex<HashMap<PeerId, HashQueue>>,
    /// The proof by headers in progress or parked (see `headersync`).
    pub(crate) header_sync: Mutex<Option<crate::headersync::HeaderSync>>,
    /// When each peer was last asked for headers.
    pub(crate) header_asks: Mutex<HashMap<PeerId, Instant>>,
    pub(crate) header_stats: Mutex<crate::headersync::HeaderSyncStats>,
    /// Our own transactions in the stem phase: (txid, first seen).
    stem: Mutex<Vec<(Hash32, Instant)>>,
    orphans: Mutex<Orphans>,
    /// Blocks that were too early for this node's clock, offered again when
    /// it admits them (QBQ-A2-3, [`crate::early`]).
    pub(crate) early: Mutex<crate::early::EarlyBlocks>,
    /// Per peer: its requests' turn (one served at a time, in order).
    serving: Mutex<HashMap<PeerId, Turn>>,
    /// Per peer and kind of message: (tokens, last refill).
    asks: Mutex<HashMap<(PeerId, Ask), (f64, Instant)>>,
    /// Per peer: blocks leading nowhere in the current ten minutes.
    useless: Mutex<HashMap<PeerId, (u32, Instant)>>,
    dropped: Mutex<HashQueue>,
    /// When the tip last changed, and whether a stall was reported since.
    tip_changed: Mutex<(Instant, bool)>,
    pub reorgs: Mutex<VecDeque<ReorgRecord>>,
    /// Listings and offers of the name market (`/v1/names/market`).
    pub market: crate::namemarket::Market,
    /// State of the router port mapping (`--portmap`).
    pub portmap: Arc<crate::portmap::PortMap>,
    /// Addresses asked to be tested by `/v1/reach` lately.
    pub reach: crate::reach::Reach,
    /// Mount point of the swap board (`/v1/swap/*`). The board is not part
    /// of this node yet; see `api::router`.
    pub swap_board: (),
    /// Set once by [`Node::stop`]; background work and subscriptions end.
    stopped: tokio::sync::watch::Sender<bool>,
}

/// The node as the peer-to-peer layer sees it. The node itself is created
/// after the network has started (it owns the network's handle), so events
/// wait for it.
pub struct NodeHandler {
    chain: Chain,
    /// Weak: the node owns the network's handle, which owns this handler.
    node: Arc<OnceLock<std::sync::Weak<Node>>>,
}

impl NodeHandler {
    pub fn new(chain: Chain) -> (Self, Arc<OnceLock<std::sync::Weak<Node>>>) {
        let slot = Arc::new(OnceLock::new());
        (
            Self {
                chain,
                node: slot.clone(),
            },
            slot,
        )
    }
}

impl Handler for NodeHandler {
    fn tip(&self) -> Tip {
        let t = self.chain.tip();
        Tip {
            height: t.height(),
            best: t.hash,
        }
    }

    async fn on_event(&self, event: Event) {
        // The node is attached right after the network starts; an event that
        // arrives in between waits for it, briefly.
        let mut waited = 0u32;
        let node = loop {
            if let Some(n) = self.node.get() {
                // The node is gone: it is shutting down.
                let Some(n) = n.upgrade() else { return };
                break n;
            }
            if waited >= 500 {
                return;
            }
            waited += 1;
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        node.on_event(event).await;
    }
}

impl Node {
    pub fn new(chain: Chain, net: Handle, options: NodeOptions) -> Arc<Self> {
        let (events, _) = broadcast::channel(1024);
        let policy = options.policy.clone();
        let trusted_proxies = options.trusted_proxies.clone();
        Arc::new(Self {
            chain,
            net,
            options,
            mempool: Mutex::new(Mempool::new(policy)),
            shares: Mutex::new(SharePool::default()),
            stats: Arc::new(Mutex::new(crate::stats::Stats::default())),
            events,
            jobs: Mutex::new(HashMap::new()),
            templates: Mutex::new(HashMap::new()),
            template_budget: Mutex::new(Vec::new()),
            template_each: Mutex::new(HashMap::new()),
            pow_checks: tokio::sync::Semaphore::new(
                std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1)),
            ),
            guard: Arc::new(crate::guard::Guard::new(trusted_proxies)),
            distribution: Mutex::new(None),
            cold_pow: crate::powgate::ColdBudget::default(),
            tx_verify: tokio::sync::Semaphore::new(API_TX_VERIFIERS),
            peer_tx_verify: Arc::new(tokio::sync::Semaphore::new(PEER_TX_VERIFIERS)),
            tx_checks: Mutex::new(HashMap::new()),
            sig_strikes: Mutex::new(HashMap::new()),
            rejected_txs: Mutex::new((HashSet::new(), VecDeque::new())),
            started: Instant::now(),
            peer_heights: Mutex::new(HashMap::new()),
            peer_best: Mutex::new(HashMap::new()),
            tie_asks: Mutex::new(HashMap::new()),
            sync_batch: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashMap::new()),
            hash_requests: Mutex::new(HashMap::new()),
            more: Mutex::new(HashSet::new()),
            asked_of: Mutex::new(HashMap::new()),
            header_sync: Mutex::new(None),
            header_asks: Mutex::new(HashMap::new()),
            header_stats: Mutex::new(Default::default()),
            stem: Mutex::new(Vec::new()),
            orphans: Mutex::new(Orphans::default()),
            early: Mutex::new(crate::early::EarlyBlocks::default()),
            serving: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            useless: Mutex::new(HashMap::new()),
            dropped: Mutex::new((HashSet::new(), VecDeque::new())),
            tip_changed: Mutex::new((Instant::now(), false)),
            reorgs: Mutex::new(VecDeque::new()),
            market: crate::namemarket::Market::default(),
            portmap: Arc::new(crate::portmap::PortMap::default()),
            reach: crate::reach::Reach::default(),
            swap_board: (),
            stopped: tokio::sync::watch::channel(false).0,
        })
    }

    pub fn now(&self) -> u64 {
        (self.options.clock)()
    }

    /// Stops the background work of this node (not the network).
    pub fn stop(&self) {
        self.stopped.send_replace(true);
    }

    fn stopping(&self) -> bool {
        *self.stopped.borrow()
    }

    /// Resolves when [`Node::stop`] was called.
    pub fn stop_signal(&self) -> tokio::sync::watch::Receiver<bool> {
        self.stopped.subscribe()
    }

    pub fn emit(&self, event: serde_json::Value) {
        let _ = self.events.send(event.to_string());
    }

    /// Takes one message of kind `a` from the peer's budget.
    fn allow(&self, p: PeerId, a: Ask) -> bool {
        let (per_min, burst) = a.budget();
        let now = Instant::now();
        let mut m = self.asks.lock();
        let e = m.entry((p, a)).or_insert((burst, now));
        e.0 = (e.0 + now.duration_since(e.1).as_secs_f64() * per_min / 60.0).min(burst);
        e.1 = now;
        if e.0 >= 1.0 {
            e.0 -= 1.0;
            true
        } else {
            false
        }
    }

    /// Runs a peer's request on the blocking pool, after its earlier ones: one peer's
    /// requests never hold up the messages of the others. Beyond a few waiting, dropped.
    fn serve(self: &Arc<Self>, p: PeerId, job: impl FnOnce(&Node) + Send + 'static) {
        // One task per peer takes its requests one after another, in the order they came:
        // blocks asked for in order go out in order.
        let start = {
            let mut m = self.serving.lock();
            let e = m.entry(p).or_insert_with(|| (VecDeque::new(), false));
            if e.0.len() >= MAX_SERVING_EACH {
                return;
            }
            e.0.push_back(Box::new(job));
            !std::mem::replace(&mut e.1, true)
        };
        if !start {
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let job = {
                    let mut m = me.serving.lock();
                    let Some(e) = m.get_mut(&p) else { return };
                    match e.0.pop_front() {
                        Some(j) => j,
                        None => {
                            e.1 = false;
                            return;
                        }
                    }
                };
                let n = me.clone();
                let _ = tokio::task::spawn_blocking(move || job(&n)).await;
            }
        });
    }

    /// A block from `p` that led nowhere (known, not stored, no parent).
    fn useless(&self, p: PeerId) {
        self.net.report(p, Report::Useless);
        let mut m = self.useless.lock();
        let e = m.entry(p).or_insert((0, Instant::now()));
        if e.1.elapsed() > Duration::from_secs(600) {
            *e = (0, Instant::now());
        }
        e.0 += 1;
        if e.0 > MAX_USELESS_BLOCKS {
            drop(m);
            tracing::warn!("peer {p} keeps sending blocks that lead nowhere");
            self.net.disconnect(p);
        }
    }

    fn was_dropped(&self, h: &Hash32) -> bool {
        self.dropped.lock().0.contains(h)
    }

    fn remember_rejected(&self, wtxid: Hash32) {
        let mut d = self.rejected_txs.lock();
        if d.0.insert(wtxid) {
            d.1.push_back(wtxid);
            if d.1.len() > MAX_REJECTED_TXS
                && let Some(old) = d.1.pop_front()
            {
                d.0.remove(&old);
            }
        }
    }

    /// Blocks that may be fetched after all (their branch was proven heavier).
    pub(crate) fn forget_dropped(&self, hashes: &[Hash32]) {
        let mut d = self.dropped.lock();
        for h in hashes {
            d.0.remove(h);
        }
        let (set, order) = &mut *d;
        order.retain(|h| set.contains(h));
    }

    pub(crate) fn remember_dropped(&self, h: Hash32) {
        let mut d = self.dropped.lock();
        if d.0.insert(h) {
            d.1.push_back(h);
            if d.1.len() > MAX_DROPPED
                && let Some(old) = d.1.pop_front()
            {
                d.0.remove(&old);
            }
        }
    }

    /// One more invalid signature from `p`: scored, and after
    /// [`INVALID_SIGNATURE_BAN_AFTER`] of them the peer is banned on this
    /// node (and only on this node).
    fn invalid_signature(&self, p: PeerId, why: &str) {
        let strikes = {
            let mut m = self.sig_strikes.lock();
            let e = m.entry(p).or_insert(0);
            *e += 1;
            *e
        };
        tracing::warn!("peer {p} sent a transaction with an invalid signature ({strikes}): {why}");
        if strikes >= INVALID_SIGNATURE_BAN_AFTER {
            self.net
                .ban(p, "repeated invalid signatures", INVALID_SIGNATURE_BAN);
        } else {
            self.net.report(p, Report::Spam);
        }
    }

    /// Checks a peer's transaction off the message loop (one signature pair takes
    /// milliseconds): at most a few at once from all peers and from each, the rest dropped.
    fn check_peer_tx(self: &Arc<Self>, p: PeerId, tx: Transaction) {
        {
            let mut m = self.tx_checks.lock();
            let n = m.entry(p).or_insert(0);
            if *n >= MAX_TX_CHECKS_EACH {
                return;
            }
            *n += 1;
        }
        let me = self.clone();
        tokio::spawn(async move {
            let wtxid = tx.wtxid();
            let permit = me.peer_tx_verify.clone().acquire_owned().await;
            let result = if me.net.is_connected(p) {
                Some(me.accept_tx(tx, TxOrigin::Peer(p)).await)
            } else {
                None
            };
            drop(permit);
            if let Some(m) = me.tx_checks.lock().get_mut(&p) {
                *m = m.saturating_sub(1);
            }
            match result {
                Some(Ok(_)) => me.net.report(p, Report::UsefulTx),
                // Honest nodes only relay transactions whose signatures they verified.
                Some(Err(TxReject::InvalidSignature(e))) => {
                    me.remember_rejected(wtxid);
                    me.invalid_signature(p, &e);
                }
                Some(Err(TxReject::Internal(e))) => {
                    tracing::error!("could not check a transaction: {e}");
                    me.net.report(p, Report::LocalError);
                }
                Some(Err(e)) => tracing::debug!("rejected tx from {p}: {e}"),
                None => {}
            }
        });
    }

    pub fn best_peer_height(&self) -> u64 {
        self.peer_heights
            .lock()
            .values()
            .copied()
            .max()
            .unwrap_or(0)
    }

    /// Whether this node believes it is at the tip of the network.
    pub fn synced(&self) -> bool {
        self.chain.tip().height() >= self.best_peer_height()
    }

    /// A peer whose tip is unknown to us and not above ours, but close enough to be worth
    /// asking for (see [`worth_asking`]), not asked in the last minute, and not asked for
    /// this tip [`SYNC_TIE_ASKS`] times already. Counts the ask.
    fn tie_peer(&self) -> Option<PeerId> {
        let ours = self.chain.tip().height();
        let heights = self.peer_heights.lock().clone();
        let bests = self.peer_best.lock().clone();
        for (p, best) in bests {
            let Some(&h) = heights.get(&p) else { continue };
            if h > ours
                || !worth_asking(
                    ours,
                    h,
                    self.chain.has_block(&best).unwrap_or(true),
                    self.was_dropped(&best),
                )
            {
                continue;
            }
            let recent = self
                .hash_requests
                .lock()
                .get(&p)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(60));
            if recent || !self.count_tie_ask(p, best) {
                continue;
            }
            return Some(p);
        }
        None
    }

    /// Counts one ask of `p` for its tip `best`; false once it was asked often enough.
    fn count_tie_ask(&self, p: PeerId, best: Hash32) -> bool {
        let mut m = self.tie_asks.lock();
        let e = m.entry(p).or_insert((best, 0));
        if e.0 != best {
            *e = (best, 0);
        }
        if e.1 >= SYNC_TIE_ASKS {
            return false;
        }
        e.1 += 1;
        true
    }

    pub(crate) fn request_hashes(&self, peer: PeerId) {
        // Only a block we stored on a side branch leads the locator: one on our main chain
        // is in it already, and one we do not have (dropped as cheap, still on its way)
        // would only bring blocks without a parent.
        let after = self
            .sync_batch
            .lock()
            .get(&peer)
            .and_then(|v| {
                v.iter()
                    .take_while(|h| self.chain.has_block(h).unwrap_or(false))
                    .last()
                    .copied()
            })
            .filter(|h| !self.chain.is_main(h).unwrap_or(true));
        match self.chain.locator() {
            Ok(main) => {
                let locator = sync_locator(main, after);
                self.hash_requests.lock().insert(peer, Instant::now());
                self.net.send(
                    peer,
                    &Message::GetHashes {
                        locator,
                        max: SYNC_BATCH,
                    },
                );
            }
            Err(e) => tracing::error!("storage error: {e}"),
        }
    }

    /// Asks `p` for blocks and remembers that it was asked.
    fn ask_blocks(&self, p: PeerId, hashes: Vec<Hash32>) {
        {
            let mut m = self.asked_of.lock();
            let (set, order) = m.entry(p).or_default();
            for h in &hashes {
                if set.insert(*h) {
                    order.push_back(*h);
                }
            }
            while order.len() > 2 * MAX_IN_FLIGHT_PER_PEER {
                if let Some(old) = order.pop_front() {
                    set.remove(&old);
                }
            }
        }
        self.net.send(p, &Message::GetBlocks(hashes));
    }

    /// Whether `p` was asked for `h` (and forgets that it was).
    fn take_asked(&self, p: PeerId, h: &Hash32) -> bool {
        let mut m = self.asked_of.lock();
        let Some((set, order)) = m.get_mut(&p) else {
            return false;
        };
        if !set.remove(h) {
            return false;
        }
        if order.front() == Some(h) {
            order.pop_front();
        } else {
            // At most twice MAX_IN_FLIGHT_PER_PEER entries.
            order.retain(|x| x != h);
        }
        true
    }

    /// Marks `h` as requested from `p` unless another request for it is still fresh.
    /// Bounded in total and per peer; entries expire so a peer that never delivers
    /// cannot stall the download.
    fn claim_block(&self, h: Hash32, p: PeerId) -> bool {
        let mut f = self.in_flight.lock();
        let now = Instant::now();
        if let Some((_, t)) = f.get(&h)
            && now.duration_since(*t) < IN_FLIGHT_TTL
        {
            return false;
        }
        if f.len() >= MAX_IN_FLIGHT {
            f.retain(|_, (_, t)| now.duration_since(*t) < IN_FLIGHT_TTL);
            if f.len() >= MAX_IN_FLIGHT {
                // Full: the peer holding the most requests gives up its older half, so
                // announcements that are never delivered cannot crowd out real blocks.
                let mut per: HashMap<PeerId, usize> = HashMap::new();
                for (q, _) in f.values() {
                    *per.entry(*q).or_default() += 1;
                }
                let Some((top, _)) = per.into_iter().max_by_key(|x| x.1) else {
                    return false;
                };
                if top == p {
                    return false;
                }
                let mut theirs: Vec<(Hash32, Instant)> = f
                    .iter()
                    .filter(|(_, (q, _))| *q == top)
                    .map(|(h, (_, t))| (*h, *t))
                    .collect();
                theirs.sort_by_key(|x| x.1);
                let n = theirs.len().div_ceil(2);
                for (h, _) in theirs.into_iter().take(n) {
                    f.remove(&h);
                }
            }
        }
        if f.values().filter(|(q, _)| *q == p).count() >= MAX_IN_FLIGHT_PER_PEER {
            return false;
        }
        f.insert(h, (p, now));
        true
    }

    /// Extends the statistics cache off the async runtime.
    pub fn refresh_stats(&self) {
        let (chain, stats) = (self.chain.clone(), self.stats.clone());
        tokio::task::spawn_blocking(move || stats.lock().refresh(&*chain));
    }

    /// Runs until [`Node::stop`]: once a second, offers again the kept blocks
    /// that this node's clock now admits ([`crate::early`]).
    pub async fn early_blocks(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if self.stopping() {
                return;
            }
            self.retry_early_blocks().await;
        }
    }

    /// How many too-early blocks are kept.
    pub fn early_len(&self) -> usize {
        self.early.lock().len()
    }

    /// Offers again every kept block that is due now. A retried block is
    /// handled as one this node asked for: it was found valid but for its
    /// time, and is never held against the peer that sent it.
    pub async fn retry_early_blocks(self: &Arc<Self>) {
        let due = self.early.lock().take_due(self.now());
        for (block, from, size) in due {
            self.block_from(from, block, size, true).await;
        }
    }

    /// Runs until [`Node::stop`]: sync retries, the fluff phase of local
    /// transactions, expiry, and the chain-health report.
    pub async fn housekeeping(self: Arc<Self>) {
        self.refresh_stats();
        let mut last_discovery = Instant::now();
        loop {
            tokio::time::sleep(self.options.housekeeping).await;
            if self.stopping() {
                return;
            }
            let ours = self.chain.tip().height();
            let behind: Vec<PeerId> = self
                .peer_heights
                .lock()
                .iter()
                .filter(|(_, h)| **h > ours)
                .map(|(p, _)| *p)
                .collect();
            self.in_flight
                .lock()
                .retain(|_, (_, t)| t.elapsed() < IN_FLIGHT_TTL);
            // Of the peers that are ahead, the one asked longest ago: a peer
            // whose chain is of no use cannot keep the others from being asked.
            let next = {
                let asked = self.hash_requests.lock();
                behind.iter().copied().min_by_key(|p| asked.get(p).copied())
            };
            if let Some(p) = next {
                // Blocks this peer is sending now (asked for within the last half minute)
                // would only be asked for twice, and arrive twice: it is asked again once
                // they are in, or once they are overdue.
                // What another peer was asked for stays asked of it until it
                // arrives or is overdue: asking a second peer for the same
                // blocks would only bring them twice.
                let busy = self.in_flight.lock().values().any(|(q, _)| *q == p);
                if !busy {
                    self.request_hashes(p);
                }
            } else if let Some(p) = self.tie_peer() {
                self.request_hashes(p);
            }
            {
                // A peer whose last batch of hashes was full, or that announced a
                // block this node does not have, has more, whatever height it
                // once claimed.
                let more: Vec<PeerId> = self.more.lock().iter().copied().collect();
                for p in more {
                    let busy = self.in_flight.lock().values().any(|(q, _)| *q == p);
                    let recent = self
                        .hash_requests
                        .lock()
                        .get(&p)
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                    if !busy && !recent {
                        self.request_hashes(p);
                    }
                }
            }
            self.fluff();
            self.jobs
                .lock()
                .retain(|_, j| j.created.elapsed() < Duration::from_secs(600));
            let now = self.now();
            let expired = self.mempool.lock().expire(now);
            if !expired.is_empty() {
                tracing::debug!("{} transactions expired from the mempool", expired.len());
            }
            // The name market runs on the wall clock, as the network layer does.
            self.market.expire(qubiqoin_core::now());
            self.market.revalidate(&*self.chain);
            self.reach.sweep();
            if self.net.ready_peers().len() < 3
                && last_discovery.elapsed() >= Duration::from_secs(60)
            {
                last_discovery = Instant::now();
                self.net.request_addresses();
            }
            self.report_health();
        }
    }

    /// Dandelion-style fluff: after the stem embargo, announce our own
    /// transactions to everyone.
    fn fluff(&self) {
        let embargo = self.options.stem_embargo;
        let due: Vec<Hash32> = {
            let mut s = self.stem.lock();
            let due = s
                .iter()
                .filter(|(_, t)| t.elapsed() > embargo)
                .map(|x| x.0)
                .collect();
            s.retain(|(_, t)| t.elapsed() <= embargo);
            due
        };
        let due: Vec<Hash32> = {
            let mp = self.mempool.lock();
            due.into_iter().filter(|id| mp.contains(id)).collect()
        };
        if !due.is_empty() {
            self.net.broadcast(
                &Message::Inv {
                    blocks: vec![],
                    txs: due,
                },
                None,
            );
        }
    }

    /// Tells the connection manager whether the chain advances. A tip that
    /// has not moved for [`NodeOptions::stall_after`] makes the manager
    /// look for peers from other sources; nothing is banned or dropped.
    fn report_health(&self) {
        let (since, _) = *self.tip_changed.lock();
        let stalled_for = since.elapsed();
        if stalled_for < self.options.stall_after {
            return;
        }
        let ours = self.chain.tip().height();
        let heights = self.peer_heights.lock();
        let all_share = !heights.is_empty() && heights.values().all(|h| *h <= ours);
        drop(heights);
        let health = if all_share {
            ChainHealth::PeersShareStaleTip
        } else {
            ChainHealth::TipStalled { stalled_for }
        };
        self.tip_changed.lock().1 = true;
        self.net.report_chain_health(health);
    }

    fn tip_advanced(&self) {
        let mut t = self.tip_changed.lock();
        let was_stalled = t.1;
        *t = (Instant::now(), false);
        drop(t);
        if was_stalled {
            self.net.report_chain_health(ChainHealth::Healthy);
        }
    }

    pub async fn on_event(self: &Arc<Self>, ev: Event) {
        match ev {
            Event::PeerConnected { peer, info } => self.peer_connected(peer, info),
            Event::PeerDisconnected { peer, .. } => {
                let p = peer;
                self.peer_heights.lock().remove(&p);
                self.peer_best.lock().remove(&p);
                self.tie_asks.lock().remove(&p);
                self.sync_batch.lock().remove(&p);
                self.hash_requests.lock().remove(&p);
                self.more.lock().remove(&p);
                self.asked_of.lock().remove(&p);
                self.cold_pow.forget(p);
                self.forget_header_sync(p);
                self.serving.lock().remove(&p);
                self.asks.lock().retain(|(q, _), _| *q != p);
                self.useless.lock().remove(&p);
                self.tx_checks.lock().remove(&p);
                self.sig_strikes.lock().remove(&p);
                // Whatever it was asked for may be asked from others right away.
                self.in_flight.lock().retain(|_, (q, _)| *q != p);
                self.emit(
                    serde_json::json!({"type": "peers", "count": self.net.ready_peers().len()}),
                );
            }
            // A peer dropped or banned since: what it queued before is not handled.
            Event::Message { peer, .. } if !self.net.is_connected(peer) => {}
            Event::Message { peer, message } => {
                if let Err(e) = self.handle(peer, message).await {
                    tracing::error!("storage error while handling peer {peer}: {e}");
                    self.net.report(peer, Report::LocalError);
                }
            }
        }
    }

    /// The greatest height a peer can plausibly have: what the time since
    /// genesis allows at twice the target rate, and some.
    fn plausible_height(&self) -> u64 {
        let elapsed = self.now().saturating_sub(self.chain.params().genesis_time);
        elapsed / (qubiqoin_core::difficulty::TARGET_SPACING / 2) + 1_000
    }

    fn peer_connected(self: &Arc<Self>, p: PeerId, info: PeerInfo) {
        // A claimed height can't exceed what the time since genesis allows
        // (blocks every 60 s on average; twice as fast is already implausible).
        let height = info.height.min(self.plausible_height());
        self.peer_heights.lock().insert(p, height);
        self.peer_best.lock().insert(p, info.best);
        let tip = self.chain.tip();
        // A peer on another branch at our height, or a little below, may carry
        // more work (blocks of a higher difficulty): its branch is asked for too.
        let known = self.chain.has_block(&info.best).unwrap_or(true);
        if worth_asking(tip.height(), height, known, self.was_dropped(&info.best)) {
            if height <= tip.height() {
                self.count_tie_ask(p, info.best);
            }
            self.request_hashes(p);
        }
        // Our pending shares only help a peer on our chain near our tip; to one on
        // another branch or far behind they are uncreditable (upstream 1.0.53: sending
        // them kept a partition from healing).
        let same_chain = info.best == tip.hash
            || (info.height.saturating_add(SHARE_WINDOW) > tip.height()
                && self.chain.is_main(&info.best).unwrap_or(false));
        if same_chain {
            let pending: Vec<Vec<u8>> = self
                .shares
                .lock()
                .recent(qubiqoin_p2p::message::MAX_SHARES_PER_MESSAGE)
                .iter()
                .map(|s| s.to_bytes())
                .collect();
            if !pending.is_empty() {
                self.net.send(p, &Message::Shares(pending));
            }
        }
        for (expiry, payload) in self.market.for_new_peer(qubiqoin_core::now()) {
            self.net.send(p, &Message::NameMarket { expiry, payload });
        }
        self.emit(serde_json::json!({"type": "peers", "count": self.net.ready_peers().len()}));
    }

    async fn handle(self: &Arc<Self>, p: PeerId, m: Message) -> anyhow::Result<()> {
        match m {
            Message::Shares(v) => {
                if !self.allow(p, Ask::Shares) {
                    return Ok(());
                }
                for raw in v {
                    let Ok(s) = BlockHeader::from_bytes(&raw) else {
                        self.net.report(p, Report::InvalidData);
                        return Ok(());
                    };
                    match self.accept_share(s, Some(p), false).await {
                        Ok(_) => {}
                        // The one thing a share can prove against its sender:
                        // it is creditable here by everything but its work.
                        Err(ShareError::BadWork) => {
                            tracing::warn!("peer {p} sent a share without work");
                            self.net.report(p, Report::InvalidData);
                            return Ok(());
                        }
                        Err(ShareError::Local(e)) => {
                            tracing::error!("could not check a share: {e}");
                            self.net.report(p, Report::LocalError);
                        }
                        // A share of another branch, for a height above this
                        // node's next block, or outside the inclusion window
                        // (four blocks) says nothing against its sender: the
                        // peer may be on the other side of a partition, ahead
                        // of this node, or a block behind. It is not pooled,
                        // not relayed, and never scored (finding QBQ-N-1: the
                        // old count of "uncreditable shares" disconnected
                        // honest peers of the heavier branch).
                        Err(e) => tracing::debug!("share from {p} not pooled: {e}"),
                    }
                }
            }
            Message::GetHashes { mut locator, max } => {
                if !self.allow(p, Ask::Hashes) {
                    return Ok(());
                }
                locator.truncate(MAX_LOCATOR);
                let max = (max as usize).min(qubiqoin_p2p::message::MAX_HASHES);
                self.serve(p, move |n| match n.chain.hashes_after(&locator, max) {
                    Ok(v) => {
                        n.net.send(p, &Message::Hashes(v));
                    }
                    Err(e) => tracing::error!("storage error: {e}"),
                });
            }
            Message::Hashes(v) => {
                let asked = self
                    .hash_requests
                    .lock()
                    .get(&p)
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(120));
                if !asked {
                    return Ok(());
                }
                let v: Vec<Hash32> = v
                    .into_iter()
                    .take(qubiqoin_p2p::message::MAX_HASHES)
                    .collect();
                self.sync_batch.lock().insert(p, v.clone());
                {
                    // A full batch: the peer has more after it.
                    let mut more = self.more.lock();
                    if v.len() >= SYNC_BATCH as usize {
                        more.insert(p);
                    } else {
                        more.remove(&p);
                    }
                }
                let declined_branch = self.declined_branch_of(p);
                let mut want = Vec::new();
                let mut declined = false;
                for h in v {
                    if self.chain.has_block(&h)? {
                        continue;
                    }
                    // A block this node declined to store (its difficulty is far
                    // below the tip's and its branch is not proven heavier): it is
                    // not fetched again, and neither is what builds on it, which
                    // would only arrive without its parent. The headers decide.
                    if self.was_dropped(&h) || declined_branch == Some(h) {
                        declined = true;
                        break;
                    }
                    if self.claim_block(h, p) {
                        want.push(h);
                    }
                }
                for c in want.chunks(32) {
                    self.ask_blocks(p, c.to_vec());
                }
                if declined {
                    self.start_header_sync(p);
                }
            }
            Message::GetBlocks(v) => {
                if !self.allow(p, Ask::Blocks) {
                    return Ok(());
                }
                // Requests beyond what the peer is reading are dropped; it asks again.
                self.serve(p, move |n| {
                    for h in v.iter().take(64) {
                        if n.net.queued_bytes(p) > qubiqoin_p2p::SOFT_QUEUED_BYTES {
                            break;
                        }
                        match n.chain.block(h) {
                            Ok(Some(b)) => {
                                n.net.send(p, &Message::Block(b.to_bytes()));
                            }
                            Ok(None) => {}
                            Err(e) => {
                                tracing::error!("storage error: {e}");
                                break;
                            }
                        }
                    }
                });
            }
            Message::Block(raw) => {
                let block = match Block::from_bytes(&raw) {
                    Ok(b) => b,
                    Err(e) => {
                        tracing::warn!("peer {p} sent a block that does not decode: {e}");
                        self.net.report(p, Report::InvalidData);
                        return Ok(());
                    }
                };
                let hash = block.hash();
                let claimed = self
                    .in_flight
                    .lock()
                    .remove(&hash)
                    .is_some_and(|(q, _)| q == p);
                let asked = self.take_asked(p, &hash) || claimed;
                if self.was_dropped(&hash) {
                    // Asked for before it was declined: this node's doing.
                    if !asked {
                        self.useless(p);
                    }
                    return Ok(());
                }
                self.block_from(p, block, raw.len(), asked).await;
            }
            Message::Inv { blocks, txs } => {
                // The newest block a peer announces is its tip as far as this node
                // knows, also when the announcement itself is over the budget:
                // the housekeeping asks for a tip this node does not have.
                if let Some(last) = blocks.last() {
                    self.peer_best.lock().insert(p, *last);
                    if !self.chain.has_block(last)? && !self.was_dropped(last) {
                        self.more.lock().insert(p);
                    }
                }
                if !self.allow(p, Ask::Inv) {
                    return Ok(());
                }
                let mut want_b = Vec::new();
                for h in blocks.into_iter().take(MAX_INV_BLOCKS) {
                    if !self.chain.has_block(&h)? && !self.was_dropped(&h) && self.claim_block(h, p)
                    {
                        want_b.push(h);
                    }
                }
                if !want_b.is_empty() {
                    self.ask_blocks(p, want_b);
                }
                let want_t: Vec<Hash32> = {
                    let mp = self.mempool.lock();
                    txs.into_iter()
                        .take(500)
                        .filter(|t| !mp.contains(t))
                        .collect()
                };
                let mut ask = Vec::new();
                for t in want_t {
                    if self.chain.tx_location(&t)?.is_none() {
                        ask.push(t);
                    }
                }
                if !ask.is_empty() {
                    self.net.send(p, &Message::GetTxs(ask));
                }
            }
            Message::GetTxs(v) => {
                if !self.allow(p, Ask::GetTxs) {
                    return Ok(());
                }
                let found: Vec<Arc<Transaction>> = {
                    let mp = self.mempool.lock();
                    v.iter()
                        .take(500)
                        .filter_map(|id| mp.get(id).map(|e| e.tx.clone()))
                        .collect()
                };
                for tx in found {
                    if self.net.queued_bytes(p) > qubiqoin_p2p::SOFT_QUEUED_BYTES {
                        break;
                    }
                    self.net.send(p, &Message::Tx(tx.to_bytes()));
                }
            }
            Message::Tx(raw) => {
                if !self.allow(p, Ask::Txs) {
                    return Ok(());
                }
                let Ok(tx) = Transaction::from_bytes(&raw) else {
                    tracing::warn!("peer {p} sent a transaction that does not decode");
                    self.net.report(p, Report::InvalidData);
                    return Ok(());
                };
                // The same invalid bytes again: known already, nothing to verify.
                if self.rejected_txs.lock().0.contains(&tx.wtxid()) {
                    self.invalid_signature(p, "sent again");
                    return Ok(());
                }
                self.check_peer_tx(p, tx);
            }
            Message::NameMarket { expiry, payload } => {
                // The network layer bounded, rate-limited and deduplicated it.
                match self.accept_market(&payload, expiry, Some(p)) {
                    Ok(_) => self.net.report(p, Report::UsefulData),
                    Err(e) => tracing::debug!("name-market payload from {p} not kept: {e}"),
                }
            }
            Message::GetHeaders { mut locator, max } => {
                if !self.allow(p, Ask::Headers) {
                    return Ok(());
                }
                locator.truncate(MAX_LOCATOR);
                let max = (max as usize).min(qubiqoin_p2p::message::MAX_HEADERS);
                self.serve(p, move |n| {
                    let headers = || -> anyhow::Result<Vec<Vec<u8>>> {
                        let mut out = Vec::new();
                        for h in n.chain.hashes_after(&locator, max)? {
                            match n.chain.header_record(&h)? {
                                Some(rec) => out.push(rec.header.to_bytes()),
                                None => break,
                            }
                        }
                        Ok(out)
                    };
                    match headers() {
                        Ok(v) => {
                            n.net.send(p, &Message::Headers(v));
                        }
                        Err(e) => tracing::error!("storage error: {e}"),
                    }
                });
            }
            Message::Headers(v) => self.on_headers(p, v).await?,
            // Handled inside the network layer; never delivered here.
            Message::Hello(_)
            | Message::Ping(_)
            | Message::Pong(_)
            | Message::GetAddr
            | Message::Addr(_)
            | Message::FindNode { .. }
            | Message::Nodes(_) => {}
        }
        Ok(())
    }

    /// What to do with a header from `from` before its proof of work is
    /// checked. A check in the tip's epoch, or in one whose cache is held,
    /// is always made. One that would build the cache of an epoch far from
    /// the tip is made only for what this node asked for, within a budget;
    /// it is never made for what nobody asked for. A header whose parent
    /// this node does not know is not gated: nothing is checked for it (it
    /// waits for its parent or is dropped), and consensus ties a header's
    /// height to its parent before any proof of work, so the claimed
    /// height of a header with a known parent cannot be far from it.
    pub(crate) fn pow_gate(
        &self,
        from: PeerId,
        header: &BlockHeader,
        asked: bool,
    ) -> crate::powgate::Gate {
        use crate::powgate::{Cost, Gate, classify};
        let pow = self.chain.pow();
        let cost = classify(self.chain.tip().height(), header.height, |e| {
            pow.has_cache(e)
        });
        if cost == Cost::Free {
            return Gate::Check;
        }
        match self.chain.header_record(&header.prev) {
            Ok(Some(_)) => self.cold_pow.gate(cost, from, asked, Instant::now()),
            // No parent here: no proof of work will be computed.
            Ok(None) => Gate::Check,
            // Unreadable: do nothing expensive on its account.
            Err(_) => Gate::Wait,
        }
    }

    /// A block from peer `p`, and then any waiting blocks it is the parent of. `asked`: we
    /// asked `p` for this block. A block asked for that arrives known already (asked twice)
    /// or before its parent (the peer skipped blocks while its send queue was full) is our
    /// request's doing, not the peer's, and is not counted against it.
    async fn block_from(self: &Arc<Self>, p: PeerId, block: Block, size: usize, asked: bool) {
        let mut queue = vec![(block, p, size, asked)];
        while let Some((block, from, size, asked)) = queue.pop() {
            let hash = block.hash();
            let height = block.header.height;
            let ready = |q: &mut Vec<(Block, PeerId, usize, bool)>| {
                for (b, f, n) in self.orphans.lock().children(&hash) {
                    q.push((b, f, n, false));
                }
            };
            // Before any proof of work is checked: is this one this node
            // pays for? (Audit finding QBQ-C-3, see `powgate`.)
            match self.pow_gate(from, &block.header, asked) {
                crate::powgate::Gate::Check => {}
                crate::powgate::Gate::Wait => {
                    tracing::debug!(
                        "peer {from}: block {height} is in an epoch far from the tip; its check waits"
                    );
                    continue;
                }
                crate::powgate::Gate::Unasked => {
                    tracing::debug!(
                        "peer {from}: an unasked block in an epoch far from the tip, not checked"
                    );
                    self.useless(from);
                    continue;
                }
            }
            match self.submit_block(block.clone()).await {
                Ok(Outcome::Connected { .. }) => {
                    self.net.report(from, Report::UsefulBlock);
                    let mut ph = self.peer_heights.lock();
                    let e = ph.entry(from).or_insert(0);
                    *e = (*e).max(height);
                    drop(ph);
                    ready(&mut queue);
                    // Go on when everything asked for is in and a peer is known
                    // to be ahead, or this peer's last batch of hashes was full.
                    let idle = self.in_flight.lock().is_empty()
                        && self.best_peer_height() > self.chain.tip().height();
                    let more = self.more.lock().contains(&from)
                        && !self.in_flight.lock().values().any(|(q, _)| *q == from);
                    if queue.is_empty() && (idle || more) {
                        self.request_hashes(from);
                    }
                }
                Ok(Outcome::Orphan { missing }) => {
                    // The peer has a block at this height (a claim, like the
                    // height in its hello): it is ahead of what this node holds.
                    {
                        let claimed = height.min(self.plausible_height());
                        let mut ph = self.peer_heights.lock();
                        let e = ph.entry(from).or_insert(0);
                        *e = (*e).max(claimed);
                    }
                    if !self.orphans.lock().add(block, from, size) && !asked {
                        tracing::debug!("peer {from}: a block without its parent, not kept");
                        self.useless(from);
                    }
                    // A peer sends what it is asked for in order: a parent asked from it and
                    // not here was skipped. It is asked for again with the next hashes.
                    if asked {
                        let mut f = self.in_flight.lock();
                        if f.get(&missing).is_some_and(|(q, _)| *q == from) {
                            f.remove(&missing);
                        }
                    }
                    // Ask for what leads to it, at most every few seconds.
                    let recent = self
                        .hash_requests
                        .lock()
                        .get(&from)
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(5));
                    if !recent {
                        self.request_hashes(from);
                    }
                }
                Ok(Outcome::SideChain) => {
                    if self.chain.has_block(&hash).unwrap_or(false) {
                        // A branch with real work, kept: what builds on it may follow.
                        ready(&mut queue);
                        // The batch from this peer is in: its branch may go on.
                        if queue.is_empty()
                            && !self.in_flight.lock().values().any(|(q, _)| *q == from)
                            && self
                                .sync_batch
                                .lock()
                                .get(&from)
                                .is_some_and(|v| v.contains(&hash))
                        {
                            self.request_hashes(from);
                        }
                    } else {
                        // Declined: its own difficulty is far below this tip's and
                        // its branch is not (yet) proven to carry more work. That is
                        // not a verdict on the branch. A block this node asked for is
                        // never held against the peer that sent it; the headers of
                        // the peer's chain decide whether the branch is fetched.
                        self.remember_dropped(hash);
                        if asked {
                            tracing::debug!(
                                "peer {from}: a block far below this tip's difficulty; asking for headers"
                            );
                            self.start_header_sync(from);
                        } else {
                            tracing::debug!("peer {from}: an unasked block of a cheap branch");
                            self.useless(from);
                        }
                    }
                }
                Ok(Outcome::AlreadyKnown) => {
                    if !asked {
                        tracing::debug!("peer {from}: a block known already");
                        self.useless(from);
                    }
                }
                // Too early for this node's clock: not the peer's fault, and
                // the block is not remembered as invalid. It is kept and
                // offered again when the clock admits it (QBQ-A2-3).
                Err(ChainError::Invalid(CoreError::Future)) => {
                    self.net.report(from, Report::TooEarly);
                    let now = self.now();
                    if self.early.lock().add(block, from, size, now) {
                        tracing::debug!(
                            "peer {from}: block {height} is dated ahead of this clock; kept until it is due"
                        );
                    }
                }
                Err(e) if e.is_local() => {
                    tracing::error!("storage error: {e}");
                    self.net.report(from, Report::LocalError);
                }
                Err(e) => {
                    tracing::warn!("invalid block from peer {from}: {e}");
                    self.net.report(from, Report::InvalidData);
                }
            }
        }
    }

    /// Validates and stores a block (from a peer or a miner); relays it on success.
    /// After a reorganization the transactions of the dropped blocks go back
    /// to the mempool if they are still valid.
    pub async fn submit_block(self: &Arc<Self>, block: Block) -> Result<Outcome, ChainError> {
        let me = self.clone();
        let now = self.now();
        let txs = block.txs.len();
        let out = tokio::task::spawn_blocking(move || -> Result<Outcome, ChainError> {
            let out = me.chain.process_block(&block, now)?;
            if let Outcome::Connected { .. } = out {
                let returned = me.chain.take_disconnected_txs();
                let (kept, dropped) = me.mempool.lock().rebuild(&*me.chain, returned, now);
                if dropped > 0 {
                    tracing::debug!(kept, dropped, "mempool brought in line with the new tip");
                }
                let next = me.chain.tip().height() + 1;
                let mut sp = me.shares.lock();
                let chain = me.chain.clone();
                sp.shares.retain(|h, (s, _)| {
                    s.height.saturating_add(SHARE_WINDOW) > next
                        && !chain.share_height(h).ok().flatten().is_some()
                });
                sp.revision += 1;
            }
            Ok(out)
        })
        .await
        .map_err(|e| ChainError::Storage(anyhow::anyhow!("{e}")))??;
        if let Outcome::Connected { reorg_depth } = out {
            self.refresh_stats();
            self.tip_advanced();
            let tip = self.chain.tip();
            self.net.broadcast(
                &Message::Inv {
                    blocks: vec![tip.hash],
                    txs: vec![],
                },
                None,
            );
            if reorg_depth > 0 {
                let rec = ReorgRecord {
                    time: self.now(),
                    depth: reorg_depth,
                    height: tip.height(),
                };
                let mut r = self.reorgs.lock();
                r.push_back(rec);
                while r.len() > MAX_REORG_LOG {
                    r.pop_front();
                }
                drop(r);
                self.emit(serde_json::json!({
                    "type": "reorg",
                    "depth": reorg_depth,
                    "height": tip.height(),
                    "tip": hex::encode(tip.hash),
                }));
            }
            self.emit(serde_json::json!({
                "type": "block",
                "height": tip.height(),
                "hash": hex::encode(tip.hash),
                "txs": txs,
                "reorg_depth": reorg_depth,
                "time": tip.header.timestamp,
            }));
            if tip.height().is_multiple_of(100) || reorg_depth > 0 {
                tracing::info!(height = tip.height(), reorg_depth, "new tip");
            } else {
                tracing::debug!(height = tip.height(), "new tip");
            }
        }
        Ok(out)
    }

    /// Validates a share against the tip, pools it and relays it to peers.
    pub async fn accept_share(
        self: &Arc<Self>,
        s: BlockHeader,
        from: Option<PeerId>,
        work_checked: bool,
    ) -> Result<ShareOutcome, ShareError> {
        let hash = s.hash();
        if self.shares.lock().shares.contains_key(&hash) {
            return Ok(ShareOutcome::Known);
        }
        // Cheap window check before any storage access.
        let next = self.chain.tip().height() + 1;
        if s.height > next {
            return Err(ShareError::Ahead);
        }
        if s.height == 0 || s.height.saturating_add(SHARE_WINDOW) <= next {
            return Err(ShareError::Stale("outside the inclusion window".into()));
        }
        // Creditable shares extend the main chain: one lookup rejects the rest cheaply.
        match self.chain.main_hash(s.height - 1) {
            Ok(h) if h == Some(s.prev) => {}
            Ok(_) => return Err(ShareError::OtherBranch),
            Err(e) => return Err(ShareError::Local(e.to_string())),
        }
        let chain = self.chain.clone();
        let s2 = s.clone();
        tokio::task::spawn_blocking(move || {
            match chain.share_includable(&s2) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(ShareError::Stale(
                        "outside the window, already credited or not on the main chain".into(),
                    ));
                }
                Err(e) => return Err(ShareError::Local(e.to_string())),
            }
            if work_checked {
                return Ok(());
            }
            qubiqoin_core::consensus::check_share_pow(&chain.pow(), &s2)
                .map_err(|_| ShareError::BadWork)
        })
        .await
        .map_err(|e| ShareError::Local(e.to_string()))??;
        {
            let mut sp = self.shares.lock();
            if sp.shares.len() >= MAX_POOL_SHARES
                && let Some(oldest) = sp
                    .shares
                    .iter()
                    .min_by_key(|(_, (h, t))| (h.height, *t))
                    .map(|(k, _)| *k)
            {
                sp.shares.remove(&oldest);
            }
            if sp
                .shares
                .insert(hash, (s.clone(), Instant::now()))
                .is_some()
            {
                return Ok(ShareOutcome::Known);
            }
            sp.revision += 1;
            sp.accepted += 1;
        }
        if let Some(p) = from {
            self.net.report(p, Report::UsefulData);
        }
        self.net
            .broadcast(&Message::Shares(vec![s.to_bytes()]), from);
        self.emit(serde_json::json!({
            "type": "share",
            "hash": hex::encode(hash),
            "height": s.height,
            "miner": hex::encode(s.miner),
        }));
        Ok(ShareOutcome::Accepted)
    }

    /// Validates a transaction for the pool: cheap checks first, the
    /// signatures last and off the async runtime. On success the
    /// transaction is relayed: to everyone but its sender when it came from
    /// a peer, stem first when it came from this machine.
    pub async fn accept_tx(
        self: &Arc<Self>,
        tx: Transaction,
        origin: TxOrigin,
    ) -> Result<Hash32, TxReject> {
        let me = self.clone();
        let now = self.now();
        let (txid, size, fee) = tokio::task::spawn_blocking(move || {
            let tx = Arc::new(tx);
            let adm = me.mempool.lock().check(&*me.chain, &tx)?;
            // One PQ-DUAL-v1 verification costs 2 to 4 ms, valid or not: it
            // runs here, outside the pool's lock.
            adm.pending
                .clone()
                .verify_signatures(&tx)
                .map_err(|e| TxReject::InvalidSignature(e.to_string()))?;
            let (txid, size, fee) = (adm.txid, adm.size, adm.fee);
            me.mempool.lock().insert(&*me.chain, tx, adm, now)?;
            Ok::<_, TxReject>((txid, size, fee))
        })
        .await
        .map_err(|e| TxReject::Internal(e.to_string()))??;
        self.emit(serde_json::json!({
            "type": "tx",
            "txid": hex::encode(txid),
            "size": size,
            "fee": fee,
        }));
        match origin {
            TxOrigin::Peer(p) => self.net.broadcast(
                &Message::Inv {
                    blocks: vec![],
                    txs: vec![txid],
                },
                Some(p),
            ),
            TxOrigin::Local => self.relay_local(txid),
        }
        Ok(txid)
    }

    /// Our own transaction: stem to one random peer, fluff to all after the embargo.
    pub fn relay_local(&self, id: Hash32) {
        use rand::seq::SliceRandom;
        let peers = self.net.ready_peers();
        if let Some(p) = peers.choose(&mut rand::thread_rng()) {
            self.net.send(
                *p,
                &Message::Inv {
                    blocks: vec![],
                    txs: vec![id],
                },
            );
        }
        self.stem.lock().push((id, Instant::now()));
    }

    /// Height each connected peer claims (for tests and the local view).
    pub fn peer_heights(&self) -> Vec<(PeerId, u64)> {
        self.peer_heights
            .lock()
            .iter()
            .map(|(p, h)| (*p, *h))
            .collect()
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn a_higher_peer_is_always_asked() {
        assert!(worth_asking(100, 101, false, false));
        assert!(worth_asking(100, 101, true, false));
        assert!(worth_asking(100, 101, true, true));
        assert!(worth_asking(0, u64::MAX, true, true));
    }

    #[test]
    fn a_peer_at_our_height_on_another_branch_is_asked() {
        assert!(worth_asking(100, 100, false, false));
        // Its tip is ours, or a block we have: nothing to fetch.
        assert!(!worth_asking(100, 100, true, false));
        // Its tip was dropped as a cheap branch: not asked again.
        assert!(!worth_asking(100, 100, false, true));
    }

    #[test]
    fn a_peer_a_little_below_on_another_branch_is_asked_and_one_far_below_is_not() {
        assert!(worth_asking(1_000, 1_000 - SYNC_TIE_WINDOW, false, false));
        assert!(!worth_asking(
            1_000,
            1_000 - SYNC_TIE_WINDOW - 1,
            false,
            false
        ));
        // A peer behind us on our own chain (its tip is a block we have) is never asked.
        assert!(!worth_asking(1_000, 990, true, false));
        assert!(!worth_asking(1_000, 0, true, false));
        // Near genesis the window does not underflow.
        assert!(worth_asking(5, 0, false, false));
        assert!(worth_asking(0, 0, false, false));
        // A peer that claims the largest height is higher, and nothing overflows.
        assert!(worth_asking(u64::MAX, u64::MAX, false, false));
        assert!(worth_asking(
            u64::MAX,
            u64::MAX - SYNC_TIE_WINDOW,
            false,
            false
        ));
        assert!(!worth_asking(
            u64::MAX,
            u64::MAX - SYNC_TIE_WINDOW - 1,
            false,
            false
        ));
    }

    #[test]
    fn a_long_branch_is_asked_for_after_the_part_we_hold() {
        let h = |b: u8| [b; 32];
        let main = vec![h(9), h(8), h(1), h(0)];
        // Nothing of the peer's branch held yet: our main chain's locator, as before.
        assert_eq!(sync_locator(main.clone(), None), main);
        // Part of its branch held on a side branch: that block leads, so the peer answers
        // from there on (the first entry it has on its main chain).
        assert_eq!(
            sync_locator(main.clone(), Some(h(77))),
            vec![h(77), h(9), h(8), h(1), h(0)]
        );
        // A block that is on our main chain is in the locator already: nothing is added.
        assert_eq!(sync_locator(main.clone(), Some(h(8))), main);
    }

    #[test]
    fn the_window_and_the_retries_stay_small() {
        const { assert!(SYNC_TIE_WINDOW >= 32 && SYNC_TIE_WINDOW <= 500) };
        const { assert!(SYNC_TIE_ASKS >= 1 && SYNC_TIE_ASKS <= 5) };
    }

    #[test]
    fn orphans_are_bounded_per_peer() {
        let params = qubiqoin_core::Network::Devnet.params();
        let genesis = qubiqoin_core::types::genesis_block(&params);
        let mut o = Orphans::default();
        for i in 0..(MAX_ORPHANS_EACH as u64 + 5) {
            let mut b = genesis.clone();
            b.header.nonce = i;
            b.header.prev = [7; 32];
            let kept = o.add(b, 1, 400);
            assert_eq!(kept, i < MAX_ORPHANS_EACH as u64);
        }
        assert_eq!(o.children(&[7; 32]).len(), MAX_ORPHANS_EACH);
        assert_eq!(o.bytes, 0);
    }
}
