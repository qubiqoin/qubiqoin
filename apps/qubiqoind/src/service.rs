// Derived from Genoryn Krypton (kryptond/src/main.rs: start-up order and
// shutdown); see NOTICE.

//! Starting and stopping a node: the chain store, the peer-to-peer network,
//! the node logic and the HTTP interface, in that order, and a graceful
//! stop that saves the peer book.
//!
//! # Data directory
//!
//! ```text
//! <data dir>/
//!   node.lock            held while a node runs on this directory
//!   chain.redb           the chain database (`qubiqoin-store`)
//!   peers.dat            the peer book (written by the network layer)
//!   node-identity.key    the node's network identity (not a wallet key)
//! ```
//!
//! A node refuses to start on a network that has not been launched: the
//! mainnet genesis block is not frozen, and a chain built on a placeholder
//! genesis would not be QUBIQOIN mainnet.

use crate::api::ApiAccess;
use crate::chain::{Chain, StoreMode};
use crate::memstore::MemStore;
use crate::node::{Node, NodeHandler, NodeOptions, USER_AGENT};
use crate::store::StoreChain;
use qubiqoin_core::Network;
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_TX_BYTES};
use qubiqoin_p2p::{Capabilities, Config, NetworkIdentity, PayloadLimits, Timing};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Inbound peers a node started with `--relay` accepts.
pub const RELAY_MAX_INBOUND: usize = 512;
/// Fewest blocks a pruned node keeps (the store's bound: two days).
pub const MIN_PRUNE_KEEP: u64 = qubiqoin_store::MIN_PRUNE_KEEP;
/// Blocks a pruned node keeps unless told otherwise (about a week).
pub const DEFAULT_PRUNE_KEEP: u64 = 10_080;

#[derive(Clone, Debug)]
pub struct NodeConfig {
    pub network: Network,
    /// `None`: the chain is kept in memory and nothing is written to disk
    /// (tests and experiments).
    pub data_dir: Option<PathBuf>,
    /// Where to accept peers; `None` for a node that only dials.
    pub listen: Option<SocketAddr>,
    /// Where the HTTP interface listens.
    pub rpc: SocketAddr,
    /// Peers named by the operator (`host:port`).
    pub peers: Vec<String>,
    pub no_seeds: bool,
    pub mode: StoreMode,
    /// Accept many inbound peers and say so.
    pub relay: bool,
    pub portmap: bool,
    pub reach: bool,
    /// Accept loopback and private addresses as peers. Development
    /// networks only.
    pub allow_private_peers: bool,
    pub api: ApiAccess,
    /// Serve the public API only (`--public-api`): see
    /// `crate::api::PUBLIC_MODE_DISABLED`. Turns routes off; opens and
    /// binds nothing.
    pub public_api: bool,
    /// Reverse proxies on other machines whose `X-Real-IP` names the
    /// client (`--trusted-proxy`). This machine always is one.
    pub trusted_proxies: Vec<std::net::IpAddr>,
    /// A table of address ranges by country for the network map
    /// (`--geo-db`, see `crate::geo`).
    pub geo_db: Option<PathBuf>,
    /// The credit the source of that table asks for (`--geo-attribution`).
    pub geo_attribution: Option<String>,
    pub options: NodeOptions,
    /// The network layer's intervals; `None` for the protocol's.
    pub p2p_timing: Option<Timing>,
}

impl NodeConfig {
    /// A configuration with the defaults of `network`.
    pub fn new(network: Network) -> Self {
        let p = network.params();
        Self {
            network,
            data_dir: None,
            listen: Some(SocketAddr::from((Ipv4Addr::UNSPECIFIED, p.p2p_port))),
            rpc: SocketAddr::from((Ipv4Addr::LOCALHOST, p.api_port)),
            peers: Vec::new(),
            no_seeds: false,
            mode: StoreMode::Full,
            relay: false,
            portmap: false,
            reach: false,
            allow_private_peers: false,
            api: ApiAccess::default(),
            public_api: false,
            trusted_proxies: Vec::new(),
            geo_db: None,
            geo_attribution: None,
            options: NodeOptions::default(),
            p2p_timing: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(
        "{0} has not been launched: its genesis block is not frozen yet, so this software refuses to run it. Use --network testnet or --network devnet."
    )]
    NotLaunched(&'static str),
    #[error("--allow-private-peers is for the development network only (--network devnet)")]
    PrivatePeersOutsideDevnet,
    #[error("a pruned node keeps at least {MIN_PRUNE_KEEP} blocks (--prune-keep)")]
    PruneKeep,
    #[error("the data directory {0} is in use by another node")]
    Locked(String),
    #[error("data directory: {0}")]
    DataDir(String),
    #[error("chain store: {0}")]
    Store(String),
    #[error("the chain parameters of {0} are not a valid QUBIQOIN network: {1}")]
    Params(&'static str, String),
    #[error("--geo-db {0}: {1}")]
    GeoDb(String, crate::geo::GeoError),
    #[error("cannot listen for the API on {0}: {1}")]
    BindApi(SocketAddr, std::io::Error),
    #[error("network: {0}")]
    Network(#[from] qubiqoin_p2p::StartError),
}

/// What must hold before anything is opened or bound.
pub fn check_config(cfg: &NodeConfig) -> Result<(), StartError> {
    let p = cfg.network.params();
    if !p.is_launched() {
        return Err(StartError::NotLaunched(p.name));
    }
    // The parameters themselves (specification section 2: an initial
    // difficulty below the minimum is not a QUBIQOIN network). Consensus
    // checks this for every header; a node says so before it opens anything.
    p.validate()
        .map_err(|e| StartError::Params(p.name, e.to_string()))?;
    if cfg.allow_private_peers && cfg.network != Network::Devnet {
        return Err(StartError::PrivatePeersOutsideDevnet);
    }
    if let StoreMode::Pruned { keep } = cfg.mode
        && keep < MIN_PRUNE_KEEP
    {
        return Err(StartError::PruneKeep);
    }
    Ok(())
}

/// The capability bits a node with this configuration announces.
pub fn capabilities(cfg: &NodeConfig) -> Capabilities {
    let mut c = match cfg.mode {
        StoreMode::Full => Capabilities::FULL,
        StoreMode::Archive => Capabilities::FULL.union(Capabilities::ARCHIVE),
        StoreMode::Pruned { .. } => Capabilities::PRUNED,
    };
    if cfg.relay {
        c = c.union(Capabilities::RELAY);
    }
    // Every node pools and relays shares and serves block templates.
    c.union(Capabilities::MINING)
}

/// A running node.
pub struct Running {
    pub node: Arc<Node>,
    pub api_addr: SocketAddr,
    pub p2p_addr: Option<SocketAddr>,
    stop_api: tokio::sync::watch::Sender<bool>,
    api_task: tokio::task::JoinHandle<()>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    _lock: Option<std::fs::File>,
}

impl Running {
    /// Stops the node: the background work, the router mapping, the HTTP
    /// interface and the network, which saves the peer book. Returns when
    /// everything is closed and flushed.
    pub async fn stop(self) {
        self.node.stop();
        for t in &self.tasks {
            t.abort();
        }
        crate::portmap::release(&self.node.portmap).await;
        let _ = self.stop_api.send(true);
        // Open subscriptions do not hold the node up for long.
        let mut api = self.api_task;
        if tokio::time::timeout(Duration::from_secs(3), &mut api)
            .await
            .is_err()
        {
            api.abort();
        }
        self.node.net.shutdown().await;
        // The chain database closes when the last holder of the node lets go:
        // tasks that were stopped just now, or that finish a request. Wait for
        // them, so the data directory is free when this returns.
        let node = self.node;
        for _ in 0..250 {
            if Arc::strong_count(&node) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if Arc::strong_count(&node) > 1 {
            tracing::warn!("some tasks did not end; the chain database closes when they do");
        }
        drop(node);
    }
}

/// Starts a node. Nothing is opened, bound or dialed when the
/// configuration is refused.
pub async fn start(cfg: NodeConfig) -> Result<Running, StartError> {
    check_config(&cfg)?;
    let params = cfg.network.params();
    let mut options = cfg.options.clone();
    options.capabilities = capabilities(&cfg);
    options.reach = cfg.reach && !cfg.public_api;
    options.public_api = cfg.public_api;
    options.trusted_proxies = cfg.trusted_proxies.clone();
    if let Some(path) = &cfg.geo_db {
        let path = path.clone();
        let shown = path.display().to_string();
        let db = tokio::task::spawn_blocking(move || crate::geo::GeoDb::load(&path))
            .await
            .map_err(|e| StartError::DataDir(e.to_string()))?
            .map_err(|e| StartError::GeoDb(shown, e))?;
        tracing::info!(
            ranges = db.len(),
            "countries for the network map loaded; nothing finer than a country is derived from an address"
        );
        options.geo = Some(Arc::new(db));
        options.geo_attribution = cfg.geo_attribution.clone();
    }
    options.seeds = if cfg.no_seeds {
        Vec::new()
    } else {
        params.seeds.iter().map(|s| s.to_string()).collect()
    };

    // The data directory and its lock.
    let mut lock = None;
    if let Some(dir) = &cfg.data_dir {
        std::fs::create_dir_all(dir).map_err(|e| StartError::DataDir(e.to_string()))?;
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("node.lock"))
            .map_err(|e| StartError::DataDir(e.to_string()))?;
        if f.try_lock().is_err() {
            return Err(StartError::Locked(dir.display().to_string()));
        }
        lock = Some(f);
    }

    // The chain: the database in the data directory, or memory without one.
    let (dir, p2, mode) = (cfg.data_dir.clone(), params.clone(), cfg.mode);
    let chain: Chain = tokio::task::spawn_blocking(move || -> Result<Chain, StartError> {
        match dir {
            Some(d) => {
                let store = StoreChain::open(&d, p2, mode).map_err(|e| {
                    if e.is_corruption() {
                        StartError::Store(format!(
                            "{e}. The chain database in {} is damaged and cannot be repaired from its own contents. Move the file chain.redb aside and start again: the node synchronizes from its peers",
                            d.display()
                        ))
                    } else {
                        StartError::Store(e.to_string())
                    }
                })?;
                for note in store.open_notes() {
                    tracing::info!("chain database: {note}");
                }
                Ok(Arc::new(store))
            }
            None => Ok(Arc::new(MemStore::new(p2, mode))),
        }
    })
    .await
    .map_err(|e| StartError::Store(e.to_string()))??;
    let tip = chain.tip();
    tracing::info!(
        height = tip.height(),
        tip = %hex::encode(tip.hash),
        genesis = %hex::encode(chain.genesis_hash()),
        mode = cfg.mode.as_str(),
        "chain loaded"
    );

    // The API first: a node whose port is taken ends here, before it dials
    // anyone or asks the router for anything.
    let listener = tokio::net::TcpListener::bind(cfg.rpc)
        .await
        .map_err(|e| StartError::BindApi(cfg.rpc, e))?;
    let api_addr = listener
        .local_addr()
        .map_err(|e| StartError::BindApi(cfg.rpc, e))?;

    // The network.
    let mut net_cfg = Config::new(NetworkIdentity {
        magic: params.magic,
        chain_id: params.chain_id.to_string(),
        genesis_hash: chain.genesis_hash(),
        default_port: params.p2p_port,
        dns_seeds: options.seeds.clone(),
        fallback_addrs: Vec::new(),
        allow_private_addresses: cfg.allow_private_peers,
    });
    net_cfg.listen = cfg.listen;
    net_cfg.manual_peers = cfg.peers.clone();
    net_cfg.data_dir = cfg.data_dir.clone();
    net_cfg.user_agent = USER_AGENT.to_string();
    net_cfg.capabilities = options.capabilities;
    if cfg.relay {
        net_cfg.max_inbound = RELAY_MAX_INBOUND;
    }
    net_cfg.payload_limits = PayloadLimits {
        max_block_bytes: MAX_BLOCK_BYTES + 1024,
        max_tx_bytes: MAX_TX_BYTES + 1024,
        max_share_bytes: 512,
    };
    if let Some(t) = cfg.p2p_timing.clone() {
        net_cfg.timing = t;
    }
    if let Some(db) = options.geo.clone() {
        net_cfg.locator = Some(qubiqoin_p2p::Locator(Arc::new(move |ip| db.country(ip))));
    }
    let (handler, slot) = NodeHandler::new(chain.clone());
    let net = qubiqoin_p2p::start(net_cfg, handler).await?;
    let p2p_addr = net.local_addr();
    let node = Node::new(chain, net.clone(), options);
    let _ = slot.set(Arc::downgrade(&node));

    let mut tasks = Vec::new();
    tasks.push(tokio::spawn(node.clone().housekeeping()));
    tasks.push(tokio::spawn(node.clone().early_blocks()));
    // Only for a node listening on this computer's network address (all of
    // them, or one), never on loopback: nobody outside could reach it there.
    if cfg.portmap
        && let Some(l) = p2p_addr
        && l.port() != 0
        && !l.ip().is_loopback()
    {
        tasks.push(tokio::spawn(crate::portmap::run(
            node.portmap.clone(),
            l.port(),
            net,
        )));
    }

    let (stop_api, mut stopped) = tokio::sync::watch::channel(false);
    let router = crate::api::router(node.clone(), cfg.api.clone());
    let api_task = tokio::spawn(async move {
        let served = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = stopped.wait_for(|s| *s).await;
        })
        .await;
        if let Err(e) = served {
            tracing::error!("the API stopped: {e}");
        }
    });
    tracing::info!("API on http://{api_addr} (REST /v1, JSON-RPC /rpc, WebSocket /v1/ws)");
    Ok(Running {
        node,
        api_addr,
        p2p_addr,
        stop_api,
        api_task,
        tasks,
        _lock: lock,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mainnet_is_refused_while_it_is_not_launched() {
        let cfg = NodeConfig::new(Network::Mainnet);
        assert!(!Network::Mainnet.params().is_launched());
        let e = check_config(&cfg).unwrap_err();
        assert!(matches!(e, StartError::NotLaunched(_)));
        let text = e.to_string();
        assert!(text.contains("not been launched") && text.contains("refuses"));
    }

    #[test]
    fn private_peers_are_for_the_development_network() {
        let mut cfg = NodeConfig::new(Network::Testnet);
        cfg.allow_private_peers = true;
        assert!(matches!(
            check_config(&cfg),
            Err(StartError::PrivatePeersOutsideDevnet)
        ));
        let mut cfg = NodeConfig::new(Network::Devnet);
        cfg.allow_private_peers = true;
        assert!(check_config(&cfg).is_ok());
        assert!(check_config(&NodeConfig::new(Network::Testnet)).is_ok());
    }

    #[test]
    fn a_pruned_node_keeps_enough_blocks() {
        let mut cfg = NodeConfig::new(Network::Devnet);
        cfg.mode = StoreMode::Pruned { keep: 10 };
        assert!(matches!(check_config(&cfg), Err(StartError::PruneKeep)));
        cfg.mode = StoreMode::Pruned {
            keep: MIN_PRUNE_KEEP,
        };
        assert!(check_config(&cfg).is_ok());
    }

    #[test]
    fn the_mode_and_the_flags_become_capability_bits() {
        let mut cfg = NodeConfig::new(Network::Devnet);
        assert_eq!(
            crate::node::cap_names(capabilities(&cfg)),
            ["full", "mining"]
        );
        cfg.mode = StoreMode::Archive;
        cfg.relay = true;
        let c = capabilities(&cfg);
        assert!(c.contains(Capabilities::ARCHIVE) && c.contains(Capabilities::RELAY));
        cfg.mode = StoreMode::Pruned { keep: 5000 };
        let c = capabilities(&cfg);
        assert!(c.contains(Capabilities::PRUNED) && !c.contains(Capabilities::FULL));
    }

    #[test]
    fn the_defaults_are_the_networks_ports_and_a_loopback_api() {
        let cfg = NodeConfig::new(Network::Devnet);
        assert_eq!(cfg.rpc, "127.0.0.1:42334".parse().unwrap());
        assert_eq!(cfg.listen, Some("0.0.0.0:42333".parse().unwrap()));
        let cfg = NodeConfig::new(Network::Testnet);
        assert_eq!(cfg.rpc, "127.0.0.1:41334".parse().unwrap());
    }
}
