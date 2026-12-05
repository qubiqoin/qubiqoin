//! The crate's interface to the node: events, commands and snapshots.
//!
//! There is deliberately no command and no message by which anyone outside
//! this process can make this node ban, drop or blacklist a peer, shut down,
//! or change its behaviour. [`Handle::ban`], [`Handle::disconnect`] and
//! [`Handle::report`] are calls made by the local node about its own
//! connections; nothing received from the network reaches them except
//! through the local node's own validation of data a peer sent to it.

use crate::book::Source;
use crate::message::{Capabilities, MAX_NAME_MARKET_PAYLOAD, Message};
use crate::net::{Direction, Inner};
use crate::record::NodeId;
use crate::score::Report;
use qubiqoin_crypto::Hash32;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// Names a connection for as long as this process runs.
pub type PeerId = u64;

/// The local chain tip, for this node's `Hello`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub height: u64,
    pub best: Hash32,
}

/// What a peer said about itself when it connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerInfo {
    pub inbound: bool,
    pub capabilities: Capabilities,
    /// The peer's `Hello` version.
    pub version: u32,
    pub height: u64,
    pub best: Hash32,
    /// Sanitised: printable ASCII only.
    pub user_agent: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisconnectReason {
    /// The peer closed the connection, or it broke.
    Closed,
    /// The peer stopped answering.
    Timeout,
    /// This node banned the peer locally.
    Banned,
    /// An inbound peer made room for a newer one.
    Evicted,
    /// The local node asked for it.
    Requested,
    /// The peer sent something that is not the protocol.
    Protocol,
    /// The peer is on another chain.
    WrongChain,
    /// The connection led back to this node.
    SelfConnection,
    /// The peer does not read what is sent to it.
    Stalled,
    /// No room for another inbound peer.
    Full,
    /// A short-lived connection of this node's own (lookup, address test).
    Done,
    /// This node is shutting down.
    Shutdown,
}

#[derive(Debug)]
pub enum Event {
    /// The peer completed the handshake and its `Hello` matched this network.
    PeerConnected { peer: PeerId, info: PeerInfo },
    PeerDisconnected {
        peer: PeerId,
        reason: DisconnectReason,
    },
    /// A message for the node layer. `Hello`, `Ping`/`Pong`, `GetAddr`/`Addr`
    /// and `FindNode`/`Nodes` are handled inside this crate and never appear
    /// here.
    Message { peer: PeerId, message: Message },
}

/// The node layer, as this crate sees it.
///
/// Events of one peer arrive in order, one at a time: the next frame of that
/// peer is not read until `on_event` returns. A slow handler therefore slows
/// only the peers it is slow for (and those are disconnected by the heartbeat
/// if it never returns).
pub trait Handler: Send + Sync + 'static {
    /// The local tip, asked for whenever a `Hello` is sent.
    fn tip(&self) -> Tip;
    fn on_event(&self, event: Event) -> impl Future<Output = ()> + Send;
}

/// What the node knows about the chain's health, for partition detection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainHealth {
    /// New blocks keep arriving.
    Healthy,
    /// The tip has not advanced for this long, which is longer than the node
    /// considers normal.
    TipStalled { stalled_for: Duration },
    /// Every connected peer reports the same tip, and that tip is old.
    PeersShareStaleTip,
}

/// The state of this node's connectivity, for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkState {
    /// No peer yet since the start.
    Bootstrapping,
    /// Enough outbound peers.
    Connected,
    /// Some peers, fewer outbound ones than a node should have.
    Degraded,
    /// The node reported a stalled chain; new peers are being looked for.
    PartitionSuspected,
    /// Peers were lost and none is left.
    Isolated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkStatus {
    pub state: NetworkState,
    /// Set while a partition is suspected.
    pub partition_reason: Option<ChainHealth>,
    /// Unix seconds since which a partition is suspected.
    pub partition_since: Option<u64>,
    /// Ready outbound peers (not counting short-lived probes).
    pub outbound: usize,
    /// Ready inbound peers.
    pub inbound: usize,
    pub book_tried: usize,
    pub book_new: usize,
    pub book_fixed: usize,
    /// Records in the routing table.
    pub dht_nodes: usize,
    /// Local bans in force.
    pub bans: usize,
    pub listening: bool,
    /// Endpoints in this node's own record.
    pub advertised_endpoints: usize,
    /// DNS seeds in the configuration (a count: the names stay here).
    pub seeds_configured: usize,
    /// Whether the seeds are being asked at this moment.
    pub seeds_resolving: bool,
    pub counters: Counters,
}

/// Running totals since the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub discovery_rounds: u64,
    pub dht_lookups_started: u64,
    pub dht_lookups_finished: u64,
    /// Questions to a DNS seed that ended (answered or not).
    pub seed_resolutions: u64,
    /// Of those, the ones answered with at least one address.
    pub seed_answers: u64,
    pub addr_requests_sent: u64,
    pub dials: u64,
    pub dial_failures: u64,
    pub probes: u64,
    pub bans_issued: u64,
    pub evictions: u64,
    /// Node record signatures that verified.
    pub records_verified: u64,
    /// Node record signatures that did not.
    pub records_rejected: u64,
    /// Node records dropped unverified because the peer that delivered them
    /// had used up its verification budget.
    pub records_over_budget: u64,
    pub book_saves: u64,
    /// Times this node changed the address it advertises because of what its
    /// peers observe (each change is one log line and one new node record).
    pub advertised_changes: u64,
}

/// A connected peer as anyone may see it: no address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicPeer {
    /// A keyed hash of the peer's address. The key is random per process, so
    /// the name says nothing after a restart and cannot be turned back into
    /// an address.
    pub id: String,
    pub inbound: bool,
    pub capabilities: Capabilities,
    /// `program/x.y.z`, or `other` for anything that does not look like one.
    pub user_agent: String,
    pub height: u64,
    /// Unix seconds, rounded down to the hour.
    pub connected_since: u64,
    /// Round trip of the last ping this node sent the peer, in
    /// milliseconds, rounded up to a multiple of [`LATENCY_STEP_MS`];
    /// `None` until the first pong. Coarse on purpose: an exact figure
    /// would help to match the two ends of a connection.
    pub latency_ms: Option<u32>,
}

/// The step the public latency of a peer is rounded up to, milliseconds.
pub const LATENCY_STEP_MS: u32 = 10;

/// A round trip as the public view shows it.
pub fn public_latency_ms(rtt: Duration) -> u32 {
    let ms = u32::try_from(rtt.as_millis()).unwrap_or(u32::MAX);
    let steps = ms.div_ceil(LATENCY_STEP_MS).max(1);
    steps.saturating_mul(LATENCY_STEP_MS)
}

/// Says in which country an address is, from data the operator of this
/// node supplied (an ISO 3166-1 alpha-2 code in upper case). The network
/// layer calls it for the network map only, and only the code leaves this
/// layer: never the address.
#[derive(Clone)]
pub struct Locator(pub std::sync::Arc<dyn Fn(IpAddr) -> Option<[u8; 2]> + Send + Sync>);

impl std::fmt::Debug for Locator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Locator")
    }
}

/// A connected peer in full, for the operator of this machine only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailedPeer {
    pub peer: PeerId,
    pub address: SocketAddr,
    pub inbound: bool,
    /// Where this node learned the address (outbound peers).
    pub source: Option<Source>,
    pub ready: bool,
    pub capabilities: Capabilities,
    pub user_agent: String,
    pub height: u64,
    pub best: Hash32,
    pub listen_port: u16,
    pub node_id: Option<NodeId>,
    pub connected_secs: u64,
    pub ping_ms: Option<u64>,
    pub misbehaviour: u32,
    pub queued_bytes: usize,
}

/// The detailed view was asked for from another machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the detailed peer view is only available to this machine")]
pub struct NotLoopback;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Archive,
    Full,
    Pruned,
    Light,
    Unknown,
}

impl NodeKind {
    pub fn of(c: Capabilities) -> Self {
        if c.contains(Capabilities::ARCHIVE) {
            NodeKind::Archive
        } else if c.contains(Capabilities::FULL) {
            NodeKind::Full
        } else if c.contains(Capabilities::PRUNED) {
            NodeKind::Pruned
        } else if c.contains(Capabilities::LIGHT) {
            NodeKind::Light
        } else {
            NodeKind::Unknown
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapState {
    /// This node has a connection to it now.
    Connected,
    /// Known from a signed record or an earlier connection; not connected.
    Stale,
    /// The last attempt to reach it failed.
    Offline,
}

/// One node as this node observes it. No address, ever.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapObservation {
    /// First 16 bytes of `H("Qubiqoin/netmap/node/v1", node_id)`, in hex:
    /// the same for every observer, so observations can be merged.
    pub node: String,
    pub kind: NodeKind,
    pub capabilities: Capabilities,
    /// Known only for nodes this node is connected to.
    pub user_agent: Option<String>,
    pub state: MapState,
    /// Unix seconds, rounded down to the hour.
    pub last_seen: u64,
    /// The country of the node's address (ISO 3166-1 alpha-2), when the
    /// operator gave this node a [`Locator`] and it knows the address.
    /// Nothing finer than the country is derived from an address.
    pub country: Option<[u8; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameMarketError {
    #[error("payload exceeds {MAX_NAME_MARKET_PAYLOAD} bytes")]
    TooLarge,
    #[error("payload has expired or expires too far in the future")]
    Expiry,
    #[error("payload was relayed already")]
    Duplicate,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("configuration: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("cannot listen on {0}: {1}")]
    Bind(SocketAddr, std::io::Error),
    #[error("data directory: {0}")]
    DataDir(std::io::Error),
    #[error("node identity: {0}")]
    Identity(String),
}

/// The running network of one node. Cheap to clone.
#[derive(Clone)]
pub struct Handle {
    pub(crate) inner: Arc<Inner>,
}

impl Handle {
    /// The address the node listens on, with the port the system chose when
    /// the configuration asked for port 0.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.inner.local_addr
    }

    /// This node's identifier. Unrelated to any wallet key.
    pub fn node_id(&self) -> NodeId {
        self.inner.identity.id()
    }

    /// Queues a message for one ready peer. False when the peer is gone, or
    /// was dropped just now because it does not read.
    pub fn send(&self, peer: PeerId, message: &Message) -> bool {
        self.inner.send_to(peer, message)
    }

    /// Queues a message for every ready peer except `except`.
    pub fn broadcast(&self, message: &Message, except: Option<PeerId>) {
        self.inner.broadcast(message, except);
    }

    /// Closes the connection to a peer. Local; says nothing to anyone else.
    pub fn disconnect(&self, peer: PeerId) {
        self.inner.disconnect(peer, DisconnectReason::Requested);
    }

    /// Bans a peer's address on this node for `duration`, at most a day, and
    /// closes the connection. The ban exists only in this process's memory.
    /// Returns the duration applied, or `None` when the peer is not connected.
    pub fn ban(&self, peer: PeerId, reason: &str, duration: Duration) -> Option<Duration> {
        self.inner.ban(peer, reason, duration)
    }

    /// Tells the manager how a peer behaved, as judged by the local node.
    /// [`Report::TooEarly`] and [`Report::LocalError`] change nothing.
    pub fn report(&self, peer: PeerId, report: Report) {
        self.inner.report(peer, report);
    }

    /// Asks the connected peers for more addresses now.
    pub fn request_addresses(&self) {
        self.inner.request_discovery(false);
    }

    /// Reports the chain's health. Anything but [`ChainHealth::Healthy`]
    /// makes the manager suspect a partition and look for peers from other
    /// sources: more addresses from peers, DHT lookups of random
    /// identifiers, the DNS seeds again, and two extra outbound connections
    /// to groups and sources it has none in.
    pub fn report_chain_health(&self, health: ChainHealth) {
        self.inner.report_chain_health(health);
    }

    /// Relays a name-market payload to every ready peer except `except`.
    /// The payload is opaque here; the node validates it before calling.
    pub fn publish_name_market(
        &self,
        payload: &[u8],
        expiry: u64,
        except: Option<PeerId>,
    ) -> Result<usize, NameMarketError> {
        self.inner.publish_name_market(payload, expiry, except)
    }

    /// Adds a peer named by the operator. It is never evicted.
    pub fn add_manual_peer(&self, target: &str) -> bool {
        self.inner.add_manual_peer(target)
    }

    pub fn remove_manual_peer(&self, target: &str) -> bool {
        self.inner.remove_manual_peer(target)
    }

    pub fn is_connected(&self, peer: PeerId) -> bool {
        self.inner.is_ready(peer)
    }

    /// Peers that completed the handshake and `Hello`.
    pub fn ready_peers(&self) -> Vec<PeerId> {
        self.inner.ready_peers()
    }

    pub fn peer_info(&self, peer: PeerId) -> Option<PeerInfo> {
        self.inner.peer_info(peer)
    }

    /// Bytes queued for a peer and not yet written.
    pub fn queued_bytes(&self, peer: PeerId) -> usize {
        self.inner.queued_bytes(peer)
    }

    pub fn status(&self) -> NetworkStatus {
        self.inner.status()
    }

    /// The connected peers without their addresses. Safe to publish.
    pub fn public_peers(&self) -> Vec<PublicPeer> {
        self.inner.public_peers()
    }

    /// The connected peers with their addresses, for a requester on this
    /// machine only: `requester` is the address the question came from, and
    /// anything but a loopback address is refused.
    pub fn detailed_peers(&self, requester: IpAddr) -> Result<Vec<DetailedPeer>, NotLoopback> {
        if !requester.to_canonical().is_loopback() {
            return Err(NotLoopback);
        }
        Ok(self.inner.detailed_peers())
    }

    /// What this node observes of the network, without any address.
    pub fn network_map(&self) -> Vec<MapObservation> {
        self.inner.network_map()
    }

    /// Whether `endpoint` is locally banned right now.
    pub fn is_banned(&self, endpoint: SocketAddr) -> bool {
        self.inner.is_banned_endpoint(endpoint)
    }

    /// Handshake counters of this node (see [`crate::session::HandshakeStats`]).
    pub fn handshake_stats(&self) -> &crate::session::HandshakeStats {
        &self.inner.hs_stats
    }

    /// Stops listening and dialing, closes every connection and saves the
    /// peer book. Returns when that is done.
    pub async fn shutdown(&self) {
        self.inner.shutdown().await;
    }
}

/// A user agent as the public views show it: `program/x.y.z` when it looks
/// like one, otherwise `other`, so that no sentence of a peer's is displayed.
pub fn display_agent(a: &str) -> String {
    let ok = a.split_once('/').is_some_and(|(name, v)| {
        (1..=24).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            && v.split('.').count() == 3
            && v.split('.')
                .all(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
    });
    if ok {
        a.to_string()
    } else {
        "other".to_string()
    }
}

pub(crate) fn peer_info_of(dir: Direction, h: &crate::message::Hello) -> PeerInfo {
    PeerInfo {
        inbound: dir == Direction::Inbound,
        capabilities: h.capabilities,
        version: h.version,
        height: h.height,
        best: h.best,
        user_agent: h.user_agent.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_program_slash_version_is_displayed() {
        assert_eq!(display_agent("qubiqoind/0.1.0"), "qubiqoind/0.1.0");
        assert_eq!(
            display_agent("qubiqoin-light/1.0.62"),
            "qubiqoin-light/1.0.62"
        );
        for bad in [
            "qubiqoind/1.0.63<script>",
            "qubiqoind 1.0.99 fix at evil.io",
            "",
            "x/1.0",
            "Upper/1.0.0",
            &"x".repeat(100),
        ] {
            assert_eq!(display_agent(bad), "other", "{bad}");
        }
    }

    #[test]
    fn the_kind_of_a_node_follows_its_capabilities() {
        assert_eq!(
            NodeKind::of(Capabilities::FULL | Capabilities::ARCHIVE),
            NodeKind::Archive
        );
        assert_eq!(
            NodeKind::of(Capabilities::FULL | Capabilities::MINING),
            NodeKind::Full
        );
        assert_eq!(NodeKind::of(Capabilities::PRUNED), NodeKind::Pruned);
        assert_eq!(NodeKind::of(Capabilities::LIGHT), NodeKind::Light);
        assert_eq!(NodeKind::of(Capabilities::RELAY), NodeKind::Unknown);
    }
}
