//! Configuration of a node's networking.
//!
//! The network identity (magic, chain id, genesis hash, port, seeds, whether
//! private addresses are allowed) is passed in: this crate does not depend on
//! `qubiqoin-core` and has no built-in knowledge of any network.

use crate::message::{Capabilities, PayloadLimits};
use crate::session::MAX_FRAME;
use qubiqoin_crypto::Hash32;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

/// Inbound peers a node accepts unless it declares itself a relay.
pub const DEFAULT_MAX_INBOUND: usize = 64;
/// The most inbound peers any configuration may ask for.
pub const HARD_MAX_INBOUND: usize = 4096;
pub const DEFAULT_MAX_OUTBOUND: usize = 8;
/// The shortest ping interval a configuration may ask for.
pub const MIN_PING_INTERVAL: Duration = Duration::from_secs(5);
/// The most outbound peers any configuration may ask for.
pub const HARD_MAX_OUTBOUND: usize = 64;

/// What makes a network this network.
#[derive(Clone, Debug)]
pub struct NetworkIdentity {
    /// First four bytes of every handshake.
    pub magic: [u8; 4],
    pub chain_id: String,
    pub genesis_hash: Hash32,
    /// Port appended to a DNS seed name that has none.
    pub default_port: u16,
    /// Names that resolve to nodes (`host` or `host:port`). Only asked when
    /// the node is short of peers; the network does not depend on them.
    pub dns_seeds: Vec<String>,
    /// Built-in fallback addresses, used like seeds.
    pub fallback_addrs: Vec<SocketAddr>,
    /// Accept loopback, private and link-local addresses from advertisements
    /// and exempt them from per-address limits. For development networks.
    pub allow_private_addresses: bool,
}

/// Intervals and deadlines. The defaults are the protocol's recommended
/// values; tests shorten them.
#[derive(Clone, Debug)]
pub struct Timing {
    /// How often the connection manager looks at its state.
    pub tick: Duration,
    /// The six-byte handshake prefix must arrive within this.
    pub prefix_timeout: Duration,
    pub handshake_timeout: Duration,
    pub connect_timeout: Duration,
    /// The peer's `Hello` must arrive within this after the handshake.
    pub hello_timeout: Duration,
    /// A connection that delivers no frame for this long is closed.
    pub idle_timeout: Duration,
    pub ping_interval: Duration,
    /// A `Ping` not answered within this makes the peer unresponsive.
    pub ping_timeout: Duration,
    /// Deadline of this crate's own requests (`FindNode`).
    pub request_timeout: Duration,
    pub backoff_base: Duration,
    pub backoff_cap: Duration,
    /// How often connected outbound peers are asked for addresses.
    pub addr_interval: Duration,
    pub save_interval: Duration,
    /// How often the routing table is refreshed by lookups.
    pub dht_refresh_interval: Duration,
    /// The longest one lookup may run.
    pub lookup_timeout: Duration,
    /// Shortest time between two discovery rounds.
    pub discovery_cooldown: Duration,
    /// Shortest time between two resolutions of the DNS seeds.
    pub seed_retry: Duration,
    /// The head start a node gives its own candidates (its peer book, its
    /// manual peers) before it turns to seeds.
    pub seed_grace: Duration,
    /// How often one unverified address is tested by a short connection.
    pub feeler_interval: Duration,
    /// How long a local ban lasts unless the caller says otherwise.
    pub ban_duration: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(1),
            prefix_timeout: Duration::from_secs(3),
            handshake_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(10),
            hello_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(180),
            ping_interval: Duration::from_secs(60),
            ping_timeout: Duration::from_secs(20),
            request_timeout: Duration::from_secs(15),
            backoff_base: crate::backoff::BACKOFF_BASE,
            backoff_cap: crate::backoff::BACKOFF_CAP,
            addr_interval: Duration::from_secs(600),
            save_interval: Duration::from_secs(600),
            dht_refresh_interval: Duration::from_secs(1800),
            lookup_timeout: Duration::from_secs(30),
            discovery_cooldown: Duration::from_secs(60),
            seed_retry: Duration::from_secs(300),
            seed_grace: Duration::from_secs(11),
            feeler_interval: Duration::from_secs(120),
            ban_duration: Duration::from_secs(3600),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub network: NetworkIdentity,
    /// Where to accept connections; `None` for a node that only dials.
    pub listen: Option<SocketAddr>,
    /// Endpoints other nodes can reach this node at, when the operator knows
    /// them. Left empty, a node listening on a specific address advertises
    /// that address, and one listening on all addresses learns its public
    /// address from what its outbound peers observe.
    pub external_endpoints: Vec<SocketAddr>,
    /// Peers named by the operator (`host:port`). Never evicted.
    pub manual_peers: Vec<String>,
    /// Directory of the peer book and the node identity key. `None`: both
    /// live in memory only and a new identity is made at every start.
    pub data_dir: Option<PathBuf>,
    pub user_agent: String,
    pub capabilities: Capabilities,
    pub max_outbound: usize,
    pub max_inbound: usize,
    /// Connections of one address (IPv4 address or IPv6 /64).
    pub max_inbound_per_ip: usize,
    /// Dials in progress at once.
    pub max_concurrent_dials: usize,
    pub payload_limits: PayloadLimits,
    pub timing: Timing,
    /// The country of an address, from data the operator supplied; `None`:
    /// the network map carries no geography.
    pub locator: Option<crate::api::Locator>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("chain id must be 1 to 64 printable ASCII characters without spaces")]
    ChainId,
    #[error("more than {DEFAULT_MAX_INBOUND} inbound peers requires the RELAY capability")]
    InboundNeedsRelay,
    #[error("peer limits are out of range")]
    PeerLimits,
    #[error("payload limits do not fit into a frame of {MAX_FRAME} bytes")]
    PayloadLimits,
    #[error("too many configured peers or seeds")]
    TooManyConfigured,
    #[error("a timing value is zero")]
    Timing,
    #[error("the ping interval is below {MIN_PING_INTERVAL:?}")]
    PingInterval,
}

impl Config {
    /// A configuration with the default limits for `network`.
    pub fn new(network: NetworkIdentity) -> Self {
        Self {
            network,
            listen: None,
            external_endpoints: Vec::new(),
            manual_peers: Vec::new(),
            data_dir: None,
            user_agent: concat!("qubiqoin-p2p/", env!("CARGO_PKG_VERSION")).to_string(),
            capabilities: Capabilities::FULL,
            max_outbound: DEFAULT_MAX_OUTBOUND,
            max_inbound: DEFAULT_MAX_INBOUND,
            // A home or an office has one address for all its computers:
            // room for eight of them (as upstream).
            max_inbound_per_ip: 8,
            max_concurrent_dials: 8,
            payload_limits: PayloadLimits::default(),
            timing: Timing::default(),
            locator: None,
        }
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let id = self.network.chain_id.as_bytes();
        if id.is_empty()
            || id.len() > crate::message::MAX_CHAIN_ID
            || !id.iter().all(|c| c.is_ascii_graphic())
        {
            return Err(ConfigError::ChainId);
        }
        if self.max_inbound > DEFAULT_MAX_INBOUND
            && !self.capabilities.contains(Capabilities::RELAY)
        {
            return Err(ConfigError::InboundNeedsRelay);
        }
        if self.max_inbound > HARD_MAX_INBOUND
            || self.max_outbound > HARD_MAX_OUTBOUND
            || self.max_concurrent_dials == 0
            || self.max_inbound_per_ip == 0
        {
            return Err(ConfigError::PeerLimits);
        }
        if self.payload_limits.max_message_len() > MAX_FRAME {
            return Err(ConfigError::PayloadLimits);
        }
        if self.manual_peers.len() + self.network.fallback_addrs.len() > 256
            || self.network.dns_seeds.len() > 32
            || self.external_endpoints.len() > crate::record::MAX_RECORD_ENDPOINTS
        {
            return Err(ConfigError::TooManyConfigured);
        }
        let t = &self.timing;
        if [
            t.tick,
            t.prefix_timeout,
            t.handshake_timeout,
            t.connect_timeout,
            t.hello_timeout,
            t.idle_timeout,
            t.ping_interval,
            t.ping_timeout,
            t.request_timeout,
            t.backoff_base,
            t.backoff_cap,
            t.lookup_timeout,
        ]
        .iter()
        .any(Duration::is_zero)
        {
            return Err(ConfigError::Timing);
        }
        // A peer answers twelve pings a minute; pinging faster would be
        // scored against this node as a flood.
        if t.ping_interval < MIN_PING_INTERVAL {
            return Err(ConfigError::PingInterval);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network() -> NetworkIdentity {
        NetworkIdentity {
            magic: *b"QBD1",
            chain_id: "qubiqoin-devnet-1".into(),
            genesis_hash: [0; 32],
            default_port: 42333,
            dns_seeds: vec![],
            fallback_addrs: vec![],
            allow_private_addresses: true,
        }
    }

    #[test]
    fn defaults_are_the_documented_ones() {
        let c = Config::new(network());
        assert_eq!(c.max_outbound, 8);
        assert_eq!(c.max_inbound, 64);
        assert_eq!(c.timing.backoff_base, Duration::from_secs(5));
        assert_eq!(c.timing.backoff_cap, Duration::from_secs(3600));
        assert!(c.validate().is_ok());
    }

    #[test]
    fn only_a_relay_may_raise_the_inbound_limit() {
        let mut c = Config::new(network());
        c.max_inbound = 65;
        assert_eq!(c.validate(), Err(ConfigError::InboundNeedsRelay));
        c.capabilities = Capabilities::FULL | Capabilities::RELAY;
        assert!(c.validate().is_ok());
        c.max_inbound = HARD_MAX_INBOUND + 1;
        assert_eq!(c.validate(), Err(ConfigError::PeerLimits));
    }

    #[test]
    fn nonsense_is_refused() {
        let mut c = Config::new(network());
        c.network.chain_id = "has space".into();
        assert_eq!(c.validate(), Err(ConfigError::ChainId));
        let mut c = Config::new(network());
        c.payload_limits.max_block_bytes = MAX_FRAME;
        assert_eq!(c.validate(), Err(ConfigError::PayloadLimits));
        let mut c = Config::new(network());
        c.timing.tick = Duration::ZERO;
        assert_eq!(c.validate(), Err(ConfigError::Timing));
        let mut c = Config::new(network());
        c.max_outbound = 1000;
        assert_eq!(c.validate(), Err(ConfigError::PeerLimits));
    }
}
