// Derived from Genoryn Krypton (kryptond/src/main.rs: arguments, data
// directory, stop signal); see NOTICE.

//! The command line of `qubiqoind`.
//!
//! The node stops on Ctrl-C (and on SIGTERM on Unix), and, when started
//! with `--stdin-control`, on a line `stop` on its standard input, so a
//! script can stop it cleanly on every platform. Nothing else stops it:
//! there is no remote stop, by design.

use crate::api::ApiAccess;
use crate::chain::StoreMode;
use crate::service::{DEFAULT_PRUNE_KEEP, NodeConfig, StartError};
use clap::Parser;
use qubiqoin_core::Network;
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "qubiqoind",
    version,
    about = "QUBIQOIN full node (DNA)",
    long_about = "QUBIQOIN full node (DNA): validates and stores the chain, relays blocks, transactions and shares, and serves the REST and JSON-RPC API."
)]
pub struct Args {
    /// mainnet, testnet or devnet
    #[arg(long, default_value = "mainnet", env = "QUBIQOIN_NETWORK")]
    pub network: String,
    /// Data directory (default: the user's QUBIQOIN directory, per network)
    #[arg(long, env = "QUBIQOIN_DATA_DIR")]
    pub data_dir: Option<PathBuf>,
    /// P2P listen address (default 0.0.0.0:<network port>)
    #[arg(long)]
    pub listen: Option<SocketAddr>,
    /// API listen address (default 127.0.0.1:<network API port>)
    #[arg(long)]
    pub rpc: Option<SocketAddr>,
    /// A peer to connect to (host:port), repeatable
    #[arg(long = "peer")]
    pub peers: Vec<String>,
    /// Do not use the built-in DNS seeds
    #[arg(long)]
    pub no_seeds: bool,
    /// What to keep: full (every block), archive (every block and the address indexes),
    /// pruned (recent blocks only)
    #[arg(long, default_value = "full")]
    pub mode: String,
    /// Blocks a pruned node keeps
    #[arg(long, default_value_t = DEFAULT_PRUNE_KEEP)]
    pub prune_keep: u64,
    /// Accept many inbound peers and announce this node as a relay
    #[arg(long)]
    pub relay: bool,
    /// Open the P2P port on the home router (NAT-PMP, then UPnP), so other nodes can connect
    /// to this node behind it. For a node at home; a server has its port open already.
    #[arg(long)]
    pub portmap: bool,
    /// Answer GET /v1/reach: try to connect back to the asking node and say whether that
    /// worked. For a public node behind a proxy that sets X-Real-IP to the client's address.
    #[arg(long)]
    pub reach: bool,
    /// Accept loopback and private addresses as peers (development network only)
    #[arg(long)]
    pub allow_private_peers: bool,
    /// error, warn, info, debug or trace
    #[arg(long, default_value = "info", env = "QUBIQOIN_LOG_LEVEL")]
    pub log_level: String,
    /// Stop cleanly when a line `stop` arrives on standard input
    #[arg(long)]
    pub stdin_control: bool,
    /// Host names the API also answers to when a reverse proxy on this computer passes no
    /// X-Real-IP (better: let the proxy set X-Real-IP to the client's address)
    #[arg(long = "api-host", env = "QUBIQOIN_API_HOSTS", value_delimiter = ',')]
    pub api_hosts: Vec<String>,
    /// Web origins whose pages may send POST requests to the API, such as
    /// https://explorer.example.org. None by default.
    #[arg(
        long = "api-origin",
        env = "QUBIQOIN_API_ORIGINS",
        value_delimiter = ','
    )]
    pub api_origins: Vec<String>,
    /// Serve the public API only, for a node behind a public reverse proxy: no mining
    /// template and no work submission, no list of peers (counts only), nothing about this
    /// computer. Turns routes off; opens and binds nothing.
    #[arg(long)]
    pub public_api: bool,
    /// Address of a reverse proxy on another machine whose X-Real-IP header names the
    /// client, repeatable. A proxy on this computer is always trusted; from anyone else the
    /// header is ignored.
    #[arg(
        long = "trusted-proxy",
        env = "QUBIQOIN_TRUSTED_PROXIES",
        value_delimiter = ','
    )]
    pub trusted_proxies: Vec<std::net::IpAddr>,
    /// A file of address ranges by country (first,last,country per line) for the network
    /// map. With it the map shows the country of a node and the centre of that country,
    /// never anything finer. Without it the map has no geography.
    #[arg(long, env = "QUBIQOIN_GEO_DB")]
    pub geo_db: Option<PathBuf>,
    /// The credit the source of the --geo-db file asks for; shown with the network map.
    #[arg(long, env = "QUBIQOIN_GEO_ATTRIBUTION")]
    pub geo_attribution: Option<String>,
}

pub fn default_data_dir(network: Network) -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("Qubiqoin"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".qubiqoin")))
        .unwrap_or_else(|| PathBuf::from(".qubiqoin"));
    base.join(network.as_str())
}

/// Why the arguments were refused.
#[derive(Debug, thiserror::Error)]
pub enum ArgError {
    #[error("unknown network {0:?}: use mainnet, testnet or devnet")]
    Network(String),
    #[error("unknown mode {0:?}: use full, archive or pruned")]
    Mode(String),
    #[error("unknown log level {0:?}: use error, warn, info, debug or trace")]
    LogLevel(String),
    #[error("{0}")]
    Refused(#[from] StartError),
}

pub fn log_level(s: &str) -> Result<&'static str, ArgError> {
    match s.to_ascii_lowercase().as_str() {
        "error" => Ok("error"),
        "warn" | "warning" => Ok("warn"),
        "info" => Ok("info"),
        "debug" => Ok("debug"),
        "trace" => Ok("trace"),
        _ => Err(ArgError::LogLevel(s.to_string())),
    }
}

/// The node configuration the arguments describe. Refuses a network that
/// is not launched and `--allow-private-peers` outside the development
/// network before anything is opened.
pub fn config(a: &Args) -> Result<NodeConfig, ArgError> {
    let network = Network::parse(&a.network).ok_or_else(|| ArgError::Network(a.network.clone()))?;
    let mode = match a.mode.as_str() {
        "full" => StoreMode::Full,
        "archive" => StoreMode::Archive,
        "pruned" => StoreMode::Pruned { keep: a.prune_keep },
        other => return Err(ArgError::Mode(other.to_string())),
    };
    log_level(&a.log_level)?;
    let mut cfg = NodeConfig::new(network);
    cfg.data_dir = Some(
        a.data_dir
            .clone()
            .unwrap_or_else(|| default_data_dir(network)),
    );
    if let Some(l) = a.listen {
        cfg.listen = Some(l);
    }
    if let Some(r) = a.rpc {
        cfg.rpc = r;
    }
    cfg.peers = a.peers.clone();
    cfg.no_seeds = a.no_seeds;
    cfg.mode = mode;
    cfg.relay = a.relay;
    cfg.portmap = a.portmap;
    cfg.reach = a.reach;
    cfg.allow_private_peers = a.allow_private_peers;
    cfg.api = ApiAccess {
        hosts: a
            .api_hosts
            .iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .collect(),
        origins: a
            .api_origins
            .iter()
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty())
            .collect(),
    };
    cfg.public_api = a.public_api;
    cfg.trusted_proxies = a.trusted_proxies.clone();
    cfg.geo_db = a.geo_db.clone();
    cfg.geo_attribution = a
        .geo_attribution
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(200).collect());
    crate::service::check_config(&cfg)?;
    Ok(cfg)
}

/// Ctrl-C, or (on Unix) the service manager's stop.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Resolves when a line `stop` arrives on standard input. The end of the
/// input is not a stop: a node whose input is closed keeps running.
fn stdin_stop() -> tokio::sync::oneshot::Receiver<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    // A plain thread: a read blocked on the console must not hold the
    // runtime open when the node ends for another reason.
    let spawned = std::thread::Builder::new()
        .name("stdin-control".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        // Keep the sender alive: dropping it would look like a stop.
                        std::mem::forget(tx);
                        return;
                    }
                    Ok(_) if line.trim() == "stop" => {
                        let _ = tx.send(());
                        return;
                    }
                    Ok(_) => {}
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("cannot read standard input; --stdin-control is ignored");
    }
    rx
}

/// Runs the node until it is told to stop. Returns the process exit code.
pub async fn run(a: Args) -> i32 {
    let level = match log_level(&a.log_level) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("qubiqoind: {e}");
            return 2;
        }
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(level))
        .with_writer(std::io::stderr)
        .try_init();
    let cfg = match config(&a) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("qubiqoind: {e}");
            return 2;
        }
    };
    let p = cfg.network.params();
    tracing::info!(
        "{} node {} starting, data in {}",
        p.name,
        env!("CARGO_PKG_VERSION"),
        cfg.data_dir
            .as_deref()
            .map(|d| d.display().to_string())
            .unwrap_or_default()
    );
    let stdin_control = a.stdin_control;
    let running = match crate::service::start(cfg).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("qubiqoind: {e}");
            return 1;
        }
    };
    // One line a script can wait for. The addresses are this node's own
    // listening sockets.
    println!(
        "qubiqoind ready api={} p2p={}",
        running.api_addr,
        running
            .p2p_addr
            .map(|a| a.to_string())
            .unwrap_or_else(|| "none".into())
    );
    if stdin_control {
        let line = stdin_stop();
        tokio::select! {
            _ = stop_signal() => {}
            r = line => {
                if r.is_err() {
                    // The reader ended without a stop: wait for the signal.
                    stop_signal().await;
                }
            }
        }
    } else {
        stop_signal().await;
    }
    tracing::info!("shutting down");
    running.stop().await;
    println!("qubiqoind stopped");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Args {
        let mut all = vec!["qubiqoind"];
        all.extend_from_slice(v);
        Args::parse_from(all)
    }

    #[test]
    fn the_default_network_is_mainnet_and_mainnet_is_refused() {
        let a = args(&[]);
        assert_eq!(a.network, "mainnet");
        let e = config(&a).unwrap_err();
        assert!(e.to_string().contains("not been launched"), "{e}");
        let e = config(&args(&["--network", "mainnet"])).unwrap_err();
        assert!(matches!(e, ArgError::Refused(StartError::NotLaunched(_))));
    }

    #[test]
    fn private_peers_only_on_devnet() {
        let e = config(&args(&["--network", "testnet", "--allow-private-peers"])).unwrap_err();
        assert!(matches!(
            e,
            ArgError::Refused(StartError::PrivatePeersOutsideDevnet)
        ));
        assert!(config(&args(&["--network", "devnet", "--allow-private-peers"])).is_ok());
    }

    #[test]
    fn every_flag_reaches_the_configuration() {
        let c = config(&args(&[
            "--network",
            "devnet",
            "--data-dir",
            "x",
            "--listen",
            "127.0.0.1:1234",
            "--rpc",
            "127.0.0.1:1235",
            "--peer",
            "127.0.0.1:1",
            "--peer",
            "127.0.0.1:2",
            "--no-seeds",
            "--mode",
            "archive",
            "--relay",
            "--portmap",
            "--reach",
            "--allow-private-peers",
            "--log-level",
            "debug",
            "--stdin-control",
            "--api-host",
            "Node.Example.org",
            "--api-origin",
            "https://explorer.example.org",
            "--public-api",
            "--trusted-proxy",
            "10.0.0.5",
            "--trusted-proxy",
            "fd00::5",
            "--geo-db",
            "ranges.csv",
            "--geo-attribution",
            " IP Geolocation by DB-IP ",
        ]))
        .unwrap();
        assert!(c.public_api);
        assert_eq!(
            c.trusted_proxies,
            [
                "10.0.0.5".parse::<std::net::IpAddr>().unwrap(),
                "fd00::5".parse().unwrap()
            ]
        );
        assert_eq!(c.geo_db, Some(PathBuf::from("ranges.csv")));
        assert_eq!(
            c.geo_attribution.as_deref(),
            Some("IP Geolocation by DB-IP")
        );
        assert_eq!(c.network, Network::Devnet);
        assert_eq!(c.data_dir, Some(PathBuf::from("x")));
        assert_eq!(c.listen, Some("127.0.0.1:1234".parse().unwrap()));
        assert_eq!(c.rpc, "127.0.0.1:1235".parse().unwrap());
        assert_eq!(c.peers, ["127.0.0.1:1", "127.0.0.1:2"]);
        assert!(c.no_seeds && c.relay && c.portmap && c.reach && c.allow_private_peers);
        assert_eq!(c.mode, StoreMode::Archive);
        assert_eq!(c.api.hosts, ["node.example.org"]);
        assert_eq!(c.api.origins, ["https://explorer.example.org"]);
    }

    #[test]
    fn modes_levels_and_networks_are_checked() {
        let c = config(&args(&[
            "--network",
            "devnet",
            "--mode",
            "pruned",
            "--prune-keep",
            "5000",
        ]))
        .unwrap();
        assert_eq!(c.mode, StoreMode::Pruned { keep: 5000 });
        assert!(matches!(
            config(&args(&["--network", "devnet", "--mode", "light"])),
            Err(ArgError::Mode(_))
        ));
        assert!(matches!(
            config(&args(&["--network", "moon"])),
            Err(ArgError::Network(_))
        ));
        assert!(matches!(
            config(&args(&["--network", "devnet", "--log-level", "loud"])),
            Err(ArgError::LogLevel(_))
        ));
        assert!(matches!(
            config(&args(&[
                "--network",
                "devnet",
                "--mode",
                "pruned",
                "--prune-keep",
                "5"
            ])),
            Err(ArgError::Refused(StartError::PruneKeep))
        ));
    }

    #[test]
    fn the_public_mode_and_the_proxy_list_are_off_by_default() {
        let c = config(&args(&["--network", "devnet"])).unwrap();
        assert!(!c.public_api && c.trusted_proxies.is_empty());
        assert!(c.geo_db.is_none() && c.geo_attribution.is_none());
        // A proxy is named by its address, not by a name that could change.
        assert!(
            Args::try_parse_from(["qubiqoind", "--trusted-proxy", "proxy.example.org"]).is_err()
        );
    }

    #[test]
    fn the_data_directory_is_per_network() {
        let a = default_data_dir(Network::Devnet);
        let b = default_data_dir(Network::Testnet);
        assert_ne!(a, b);
        assert!(a.ends_with("devnet"));
    }
}
