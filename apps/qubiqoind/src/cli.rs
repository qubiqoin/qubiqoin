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
    /// Automatic update: install (check, download, verify, install and restart), notify (check
    /// and log only) or off. Only releases signed by the project's release key are accepted.
    /// A node that cannot write its own program's folder (a Linux package) leaves installing
    /// to qubiqoin-update.timer
    #[arg(
        long,
        value_enum,
        default_value = "install",
        env = "QUBIQOIN_AUTO_UPDATE"
    )]
    pub auto_update: crate::selfupdate::Mode,
    /// Minutes between checks for an update, at least 15 (plus up to 5 at random), or off
    #[arg(long, default_value = "15", env = "QUBIQOIN_UPDATE_INTERVAL")]
    pub update_interval: String,
    /// Take every staged rollout at its first step, before most other nodes:
    /// for the project's own nodes. A halted release stays halted
    #[arg(long, env = "QUBIQOIN_UPDATE_FIRST")]
    pub update_first: bool,
    /// MiB of unconfirmed transactions the node keeps (64 to 16384); when it is full the
    /// lowest fee rate is dropped first
    #[arg(long, default_value_t = (crate::mempool::MAX_POOL_BYTES >> 20) as u64, env = "QUBIQOIN_MAX_MEMPOOL")]
    pub max_mempool: u64,
    /// Disable adaptive relay pricing and require the legacy minimum for all payments
    #[arg(long)]
    pub legacy_fees: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Commands other than running the node.
#[derive(clap::Subcommand, Debug, Clone)]
pub enum Command {
    /// Check for a release signed by the project's release key and install it: replace this
    /// program (and qubiqoin-miner next to it), restart the services and check that the node
    /// answers, or put the previous programs back. What qubiqoin-update.timer runs
    SelfUpdate(crate::selfupdate::command::SelfUpdateArgs),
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
    UpdateInterval(String),
    #[error("--max-mempool {0} is outside 64 to 16384 MiB")]
    MaxMempool(u64),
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
    crate::selfupdate::parse_interval(&a.update_interval).map_err(ArgError::UpdateInterval)?;
    if !crate::mempool::POOL_MIB_RANGE.contains(&a.max_mempool) {
        return Err(ArgError::MaxMempool(a.max_mempool));
    }
    let mut cfg = NodeConfig::new(network);
    cfg.options.policy.max_pool_bytes = (a.max_mempool << 20) as usize;
    cfg.options.policy.adaptive =
        !a.legacy_fees && matches!(network, Network::Mainnet | Network::Devnet);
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
    let mut running = match crate::service::start(cfg.clone()).await {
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
    let agent = agent_config(&a, &cfg);
    let mut updates = agent.clone().and_then(crate::selfupdate::agent::start);
    let mut stdin_line = stdin_control.then(stdin_stop);
    loop {
        let event = tokio::select! {
            _ = stop_signal() => Event::Stop,
            r = next(&mut stdin_line) => match r {
                Ok(()) => Event::Stop,
                // The reader ended without a stop: wait for the signal.
                Err(_) => Event::InputClosed,
            },
            u = next(&mut updates) => match u {
                Ok(staged) => Event::Update(Box::new(staged)),
                Err(_) => Event::UpdaterEnded,
            },
        };
        match event {
            Event::Stop => break,
            Event::InputClosed => stdin_line = None,
            Event::UpdaterEnded => updates = None,
            Event::Update(staged) => {
                tracing::info!(
                    "automatic update: stopping the node to install {}",
                    staged.version
                );
                drop(updates.take());
                running.stop().await;
                let Some(state_dir) = agent.as_ref().map(|c| c.state_dir()) else {
                    return 1;
                };
                let api = cfg.rpc;
                let finished = tokio::task::spawn_blocking(move || {
                    crate::selfupdate::agent::finish(
                        *staged,
                        &crate::selfupdate::agent::FinishContext {
                            state_dir: &state_dir,
                            api,
                            args: std::env::args_os().skip(1).collect(),
                            under_systemd: std::env::var_os("INVOCATION_ID").is_some(),
                            launcher: &crate::selfupdate::agent::OsLauncher,
                            ready: &crate::selfupdate::agent::api_ready,
                        },
                    )
                })
                .await;
                match finished {
                    Ok(crate::selfupdate::agent::Finished::Exit(code)) => {
                        println!("qubiqoind stopped for an update");
                        return code;
                    }
                    Ok(crate::selfupdate::agent::Finished::Resume(why)) => {
                        tracing::warn!("automatic update: {why}; starting again");
                    }
                    Err(e) => tracing::error!("automatic update: {e}; starting again"),
                }
                running = match crate::service::start(cfg.clone()).await {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("qubiqoind: {e}");
                        return 1;
                    }
                };
                updates = agent.clone().and_then(crate::selfupdate::agent::start);
            }
        }
    }
    tracing::info!("shutting down");
    running.stop().await;
    println!("qubiqoind stopped");
    0
}

/// What ends the wait of a running node.
enum Event {
    Stop,
    InputClosed,
    UpdaterEnded,
    Update(Box<crate::selfupdate::Staged>),
}

/// The next value of an optional one-shot channel; never, when there is
/// none. The caller drops the channel after it yielded.
async fn next<T>(
    rx: &mut Option<tokio::sync::oneshot::Receiver<T>>,
) -> Result<T, tokio::sync::oneshot::error::RecvError> {
    match rx {
        Some(rx) => rx.await,
        None => std::future::pending().await,
    }
}

/// The node's own updater for these arguments: `None` for a node without a
/// data directory or a known program.
pub fn agent_config(a: &Args, cfg: &NodeConfig) -> Option<crate::selfupdate::agent::AgentConfig> {
    Some(crate::selfupdate::agent::AgentConfig {
        mode: a.auto_update,
        interval: crate::selfupdate::parse_interval(&a.update_interval).ok()?,
        first_in_rollouts: a.update_first,
        network: cfg.network,
        data_dir: cfg.data_dir.clone()?,
        program: std::env::current_exe().ok()?,
    })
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
    fn the_default_network_is_mainnet_and_mainnet_is_launched() {
        let a = args(&[]);
        assert_eq!(a.network, "mainnet");
        for a in [a, args(&["--network", "mainnet"])] {
            assert!(!matches!(
                config(&a),
                Err(ArgError::Refused(StartError::NotLaunched(_)))
            ));
        }
    }

    #[test]
    fn adaptive_fees_are_a_cli_default_with_a_legacy_opt_out() {
        for network in ["mainnet", "devnet"] {
            let normal = config(&args(&["--network", network])).unwrap();
            let legacy = config(&args(&["--network", network, "--legacy-fees"])).unwrap();
            assert!(normal.options.policy.adaptive);
            assert!(!legacy.options.policy.adaptive);
            for cfg in [normal, legacy] {
                assert_eq!(cfg.options.policy.min_relay_fee_per_kb, 1_000);
                assert_eq!(cfg.options.policy.dust_threshold, 37_156);
            }
        }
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
    fn the_pool_holds_1_gib_unless_told_otherwise() {
        let c = config(&args(&["--network", "devnet"])).unwrap();
        assert_eq!(c.options.policy.max_pool_bytes, 1 << 30);
        let c = config(&args(&["--network", "devnet", "--max-mempool", "300"])).unwrap();
        assert_eq!(c.options.policy.max_pool_bytes, 300 << 20);
        for refused in ["63", "16385"] {
            assert!(matches!(
                config(&args(&["--network", "devnet", "--max-mempool", refused])),
                Err(ArgError::MaxMempool(_))
            ));
        }
    }

    #[test]
    fn automatic_update_is_on_by_default_and_can_be_lengthened_or_turned_off() {
        use crate::selfupdate::Mode;
        let a = args(&["--network", "devnet"]);
        assert_eq!(a.auto_update, Mode::Install);
        assert_eq!(a.update_interval, "15");
        assert!(a.command.is_none());
        let a = args(&["--auto-update", "notify", "--update-interval", "60"]);
        assert_eq!(a.auto_update, Mode::Notify);
        assert_eq!(args(&["--auto-update", "off"]).auto_update, Mode::Off);
        assert!(Args::try_parse_from(["qubiqoind", "--auto-update", "sometimes"]).is_err());
        assert!(matches!(
            config(&args(&["--network", "devnet", "--update-interval", "5"])),
            Err(ArgError::UpdateInterval(_))
        ));
        assert!(config(&args(&["--network", "devnet", "--update-interval", "off"])).is_ok());
        let cfg = config(&args(&["--network", "devnet", "--data-dir", "d"])).unwrap();
        let agent = agent_config(&args(&["--network", "devnet", "--data-dir", "d"]), &cfg).unwrap();
        assert_eq!(agent.mode, Mode::Install);
        assert_eq!(
            agent.interval,
            Some(qubiqoin_update::schedule::CHECK_INTERVAL)
        );
        assert_eq!(agent.state_dir(), PathBuf::from("d").join("update"));
        // The command the root timer runs.
        let a = Args::parse_from([
            "qubiqoind",
            "self-update",
            "--service",
            "qubiqoind.service",
            "--miner-service",
            "qubiqoin-miner.service",
        ]);
        match a.command {
            Some(Command::SelfUpdate(s)) => {
                assert_eq!(s.service.as_deref(), Some("qubiqoind.service"));
                assert_eq!(s.miner_service.as_deref(), Some("qubiqoin-miner.service"));
                assert!(!s.check_only);
            }
            None => panic!("no command"),
        }
    }

    #[test]
    fn the_data_directory_is_per_network() {
        let a = default_data_dir(Network::Devnet);
        let b = default_data_dir(Network::Testnet);
        assert_ne!(a, b);
        assert!(a.ends_with("devnet"));
    }
}
