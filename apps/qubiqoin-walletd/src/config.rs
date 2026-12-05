//! The command line and the configuration file of `qubiqoin-walletd`.
//!
//! The configuration file has one `key=value` per line, as `bitcoin.conf`
//! does; `#` starts a comment. A value given on the command line wins over
//! the file. An unknown key is an error: a daemon that holds money does not
//! guess what a misspelled option meant.

use clap::Parser;
use qubiqoin_client::Mode;
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_core::Network;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zeroize::Zeroizing;

/// The name of the configuration file inside the data directory.
pub const CONF_FILE: &str = "walletd.conf";
/// The relay minimum of the mempool policy every node ships with
/// (`docs/spec/mempool-policy.md`), qubit per 1000 bytes. What this
/// software knows without asking a node.
pub const DEFAULT_RELAY_FEE_RATE: u64 = 1_000;
/// The default of `maxfeerate`: ten times the default relay minimum.
pub const DEFAULT_MAX_FEE_RATE: u64 = 10 * DEFAULT_RELAY_FEE_RATE;
/// The default of `lookahead`.
pub const DEFAULT_LOOKAHEAD: u32 = 1_000;

#[derive(Parser, Debug, Clone)]
#[command(
    name = "qubiqoin-walletd",
    version,
    about = "QUBIQOIN wallet daemon: a JSON-RPC wallet service for exchanges",
    long_about = "QUBIQOIN wallet daemon. Serves a JSON-RPC interface with Bitcoin Core's method names on this computer only, follows a node, and signs only while it is unlocked with walletpassphrase. Never publish its port."
)]
pub struct Args {
    /// mainnet, testnet or devnet
    #[arg(long, env = "QUBIQOIN_NETWORK")]
    pub network: Option<String>,
    /// Data directory: state, cookie file and walletd.conf
    #[arg(long, env = "QUBIQOIN_WALLETD_DATADIR")]
    pub datadir: PathBuf,
    /// The encrypted wallet file (made with `qubiqoin-wallet-cli new`)
    #[arg(long)]
    pub wallet: Option<PathBuf>,
    /// Node API URL, repeatable
    #[arg(long = "node")]
    pub nodes: Vec<String>,
    /// Configuration file (default: walletd.conf in the data directory)
    #[arg(long)]
    pub conf: Option<PathBuf>,
    /// Address to serve JSON-RPC on (default 127.0.0.1)
    #[arg(long)]
    pub rpcbind: Option<IpAddr>,
    /// Port to serve JSON-RPC on (default 40335, testnet 41335, devnet 42335)
    #[arg(long)]
    pub rpcport: Option<u16>,
    /// Addresses kept ready for getnewaddress while the wallet is locked
    #[arg(long)]
    pub keypool: Option<u32>,
    /// Addresses watched beyond the highest one that ever received a
    /// payment (default 1000). A wallet restored from its recovery phrase
    /// finds a payment only if fewer than this many addresses in a row
    /// before it were never paid
    #[arg(long)]
    pub lookahead: Option<u32>,
    /// Milliseconds between two looks at the node
    #[arg(long)]
    pub poll_interval_ms: Option<u64>,
    /// local (the node is your own full node on this computer) or light
    /// (verify the node as a light client does). Default: local for one
    /// node on a loopback address, else light
    #[arg(long)]
    pub mode: Option<String>,
    /// The most one transaction may pay in fees, in QBQ
    #[arg(long)]
    pub maxtxfee: Option<String>,
    /// The highest fee rate the daemon pays, in QBQ per 1000 bytes
    /// (default 0.00010000, ten times the default relay minimum). It bounds
    /// what a node's fee estimate can make a transaction cost
    #[arg(long)]
    pub maxfeerate: Option<String>,
    /// Write backups (backupwallet) only into this directory; the method
    /// then takes a file name, not a path
    #[arg(long)]
    pub backupdir: Option<PathBuf>,
    /// Allow --rpcbind to be an address that is not this computer. The
    /// interface can move all funds; anyone who reaches it and has the
    /// credentials can. Use a private network and a firewall
    #[arg(long = "i-understand-the-risk-bind")]
    pub risk_bind: bool,
    /// Refuse sendtoaddress and sendmany without a request id (-8). Without
    /// an id a repeated send is a second payment, as in Bitcoin Core
    #[arg(long)]
    pub require_request_id: bool,
    /// Stop cleanly when a line `stop` arrives on standard input
    #[arg(long)]
    pub stdin_control: bool,
    /// error, warn, info, debug or trace
    #[arg(long, default_value = "info", env = "QUBIQOIN_LOG_LEVEL")]
    pub log_level: String,
}

/// What the daemon runs with.
#[derive(Clone)]
pub struct Config {
    pub network: Network,
    pub datadir: PathBuf,
    pub wallet: PathBuf,
    pub nodes: Vec<String>,
    pub mode: Mode,
    pub bind: SocketAddr,
    pub rpcuser: Option<String>,
    pub rpcpassword: Option<Zeroizing<String>>,
    pub keypool: u32,
    /// Keys watched beyond the highest receiving address that was paid.
    pub lookahead: u32,
    pub poll: Duration,
    /// Qubit; `None` keeps the wallet's own ceiling (1 QBQ).
    pub max_tx_fee: Option<u64>,
    /// Qubit per 1000 bytes: the highest rate a transaction is planned at.
    pub max_fee_rate: u64,
    /// Where `backupwallet` writes, if the operator confined it.
    pub backup_dir: Option<PathBuf>,
    pub risk_bind: bool,
    pub stdin_control: bool,
    pub log_level: String,
    /// `sendtoaddress` and `sendmany` need a request id.
    pub require_request_id: bool,
    /// The armed test pause point (`QUBIQOIN_WALLETD_TEST_PAUSE`); always
    /// `None` outside the development network.
    pub test_pause: Option<String>,
}

/// The environment variable that arms a test pause point
/// ([`crate::engine::pause_point`]). Ignored outside the development
/// network.
pub const TEST_PAUSE_ENV: &str = "QUBIQOIN_WALLETD_TEST_PAUSE";

impl core::fmt::Debug for Config {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Config")
            .field("network", &self.network)
            .field("datadir", &self.datadir)
            .field("wallet", &self.wallet)
            .field("nodes", &self.nodes)
            .field("mode", &self.mode)
            .field("bind", &self.bind)
            .field("rpcuser", &self.rpcuser)
            .field("rpcpassword", &self.rpcpassword.as_ref().map(|_| "<set>"))
            .field("keypool", &self.keypool)
            .field("lookahead", &self.lookahead)
            .field("max_fee_rate", &self.max_fee_rate)
            .field("backup_dir", &self.backup_dir)
            .field("require_request_id", &self.require_request_id)
            .finish()
    }
}

/// Why the daemon does not start.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("configuration file, line {line}: {message}")]
    File { line: usize, message: String },
    #[error("cannot read the configuration file: {0}")]
    Read(String),
    #[error("{0}")]
    Invalid(String),
    /// A bind address that is not this computer, without the explicit flag.
    #[error(
        "refusing to serve JSON-RPC on {0}: it is not an address of this computer only. The interface can move all funds. If you know what you are doing, pass --i-understand-the-risk-bind"
    )]
    PublicBind(IpAddr),
}

/// The values a configuration file may set.
#[derive(Default, Clone)]
pub struct FileValues {
    pub network: Option<String>,
    pub wallet: Option<PathBuf>,
    pub nodes: Vec<String>,
    pub rpcbind: Option<IpAddr>,
    pub rpcport: Option<u16>,
    pub rpcuser: Option<String>,
    pub rpcpassword: Option<Zeroizing<String>>,
    pub keypool: Option<u32>,
    pub lookahead: Option<u32>,
    pub pollinterval: Option<u64>,
    pub mode: Option<String>,
    pub maxtxfee: Option<String>,
    pub maxfeerate: Option<String>,
    pub backupdir: Option<PathBuf>,
    pub requirerequestid: Option<bool>,
}

/// Parses the text of a configuration file.
pub fn parse_conf(text: &str) -> Result<FileValues, ConfigError> {
    let mut v = FileValues::default();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let err = |message: &str| ConfigError::File {
            line,
            message: message.to_string(),
        };
        let content = raw.trim();
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        let Some((key, value)) = content.split_once('=') else {
            return Err(err("expected key=value"));
        };
        let (key, value) = (key.trim(), value.trim());
        // The value is never repeated in an error: it may be the password.
        match key {
            "network" => v.network = Some(value.to_string()),
            "wallet" => v.wallet = Some(PathBuf::from(value)),
            "node" => v.nodes.push(value.to_string()),
            "rpcbind" => {
                v.rpcbind = Some(
                    value
                        .parse()
                        .map_err(|_| err("rpcbind is not an IP address"))?,
                )
            }
            "rpcport" => v.rpcport = Some(value.parse().map_err(|_| err("rpcport is not a port"))?),
            "rpcuser" => v.rpcuser = Some(value.to_string()),
            "rpcpassword" => v.rpcpassword = Some(Zeroizing::new(value.to_string())),
            "keypool" => {
                v.keypool = Some(value.parse().map_err(|_| err("keypool is not a number"))?)
            }
            "pollinterval" => {
                v.pollinterval = Some(
                    value
                        .parse()
                        .map_err(|_| err("pollinterval is not a number"))?,
                )
            }
            "lookahead" => {
                v.lookahead = Some(
                    value
                        .parse()
                        .map_err(|_| err("lookahead is not a number"))?,
                )
            }
            "mode" => v.mode = Some(value.to_string()),
            "maxtxfee" => v.maxtxfee = Some(value.to_string()),
            "maxfeerate" => v.maxfeerate = Some(value.to_string()),
            "backupdir" => v.backupdir = Some(PathBuf::from(value)),
            "requirerequestid" => {
                v.requirerequestid = Some(match value {
                    "1" => true,
                    "0" => false,
                    _ => return Err(err("requirerequestid is 0 or 1")),
                })
            }
            _ => return Err(err("unknown option")),
        }
    }
    Ok(v)
}

/// The default JSON-RPC port of a network (`docs/spec/api.md` section 1).
pub fn default_rpc_port(network: Network) -> u16 {
    match network {
        Network::Mainnet => 40335,
        Network::Testnet => 41335,
        Network::Devnet => 42335,
    }
}

/// The default node API of a network on this computer.
pub fn default_node(network: Network) -> String {
    format!("http://127.0.0.1:{}", default_rpc_port(network) - 1)
}

fn is_local_url(url: &str) -> bool {
    qubiqoin_client::NodeClient::new(url).is_ok_and(|c| c.is_loopback())
}

/// Reads the configuration file named by the arguments, if there is one.
pub fn read_conf(args: &Args) -> Result<FileValues, ConfigError> {
    let (path, required): (PathBuf, bool) = match &args.conf {
        Some(p) => (p.clone(), true),
        None => (args.datadir.join(CONF_FILE), false),
    };
    read_conf_file(&path, required)
}

pub fn read_conf_file(path: &Path, required: bool) -> Result<FileValues, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_conf(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !required => {
            Ok(FileValues::default())
        }
        Err(e) => Err(ConfigError::Read(format!(
            "{}: {}",
            path.display(),
            e.kind()
        ))),
    }
}

/// The configuration the arguments and the file describe.
pub fn resolve(args: &Args, file: FileValues) -> Result<Config, ConfigError> {
    let invalid = |m: &str| ConfigError::Invalid(m.to_string());
    let network_name = args
        .network
        .clone()
        .or(file.network)
        .unwrap_or_else(|| "mainnet".to_string());
    let network = Network::parse(&network_name)
        .ok_or_else(|| invalid("unknown network: use mainnet, testnet or devnet"))?;
    if !network.params().is_launched() {
        return Err(ConfigError::Invalid(format!(
            "{} has not been launched: its genesis block is not frozen",
            network.as_str()
        )));
    }
    let wallet =
        args.wallet.clone().or(file.wallet).ok_or_else(|| {
            invalid("no wallet file: pass --wallet or set wallet= in walletd.conf")
        })?;
    let mut nodes = if args.nodes.is_empty() {
        file.nodes
    } else {
        args.nodes.clone()
    };
    if nodes.is_empty() {
        nodes.push(default_node(network));
    }
    let mode = match args.mode.clone().or(file.mode).as_deref() {
        Some("local") => Mode::LocalFullNode,
        Some("light") => Mode::RemoteLight,
        Some(_) => return Err(invalid("unknown mode: use local or light")),
        None if nodes.len() == 1 && nodes.iter().all(|n| is_local_url(n)) => Mode::LocalFullNode,
        None => Mode::RemoteLight,
    };
    let ip = args
        .rpcbind
        .or(file.rpcbind)
        .unwrap_or(IpAddr::from([127, 0, 0, 1]));
    if !ip.is_loopback() && !args.risk_bind {
        return Err(ConfigError::PublicBind(ip));
    }
    let port = args
        .rpcport
        .or(file.rpcport)
        .unwrap_or_else(|| default_rpc_port(network));
    let (rpcuser, rpcpassword) = match (file.rpcuser, file.rpcpassword) {
        (Some(u), Some(p)) if !u.is_empty() && !p.is_empty() => {
            if u.contains(':') {
                return Err(invalid("rpcuser must not contain a colon"));
            }
            (Some(u), Some(p))
        }
        (None, None) => (None, None),
        _ => {
            return Err(invalid(
                "rpcuser and rpcpassword must both be set and not empty, or neither (cookie authentication)",
            ));
        }
    };
    let keypool = args.keypool.or(file.keypool).unwrap_or(100);
    if !(1..=100_000).contains(&keypool) {
        return Err(invalid("keypool must be between 1 and 100000"));
    }
    let lookahead = args
        .lookahead
        .or(file.lookahead)
        .unwrap_or(DEFAULT_LOOKAHEAD);
    if lookahead > 1_000_000 {
        return Err(invalid("lookahead must be at most 1000000"));
    }
    let poll_ms = args.poll_interval_ms.or(file.pollinterval).unwrap_or(2_000);
    if !(50..=600_000).contains(&poll_ms) {
        return Err(invalid(
            "the poll interval must be between 50 and 600000 milliseconds",
        ));
    }
    let max_tx_fee = match args.maxtxfee.clone().or(file.maxtxfee) {
        Some(text) => Some(
            parse_qbq(&text)
                .ok()
                .filter(|v| *v > 0)
                .ok_or_else(|| invalid("maxtxfee is not an amount in QBQ"))?,
        ),
        None => None,
    };
    let max_fee_rate = match args.maxfeerate.clone().or(file.maxfeerate) {
        Some(text) => parse_qbq(&text)
            .ok()
            .filter(|v| *v >= DEFAULT_RELAY_FEE_RATE)
            .ok_or_else(|| {
                invalid(
                    "maxfeerate is not a fee rate in QBQ per 1000 bytes of at least the relay minimum (0.00001000)",
                )
            })?,
        None => DEFAULT_MAX_FEE_RATE,
    };
    Ok(Config {
        network,
        datadir: args.datadir.clone(),
        wallet,
        nodes,
        mode,
        bind: SocketAddr::new(ip, port),
        rpcuser,
        rpcpassword,
        keypool,
        lookahead,
        poll: Duration::from_millis(poll_ms),
        max_tx_fee,
        max_fee_rate,
        backup_dir: args.backupdir.clone().or(file.backupdir),
        risk_bind: args.risk_bind,
        stdin_control: args.stdin_control,
        log_level: args.log_level.clone(),
        require_request_id: args.require_request_id || file.requirerequestid.unwrap_or(false),
        test_pause: if network == Network::Devnet {
            std::env::var(TEST_PAUSE_ENV).ok().filter(|v| !v.is_empty())
        } else {
            None
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Args {
        let mut all = vec!["qubiqoin-walletd", "--datadir", "d"];
        all.extend_from_slice(v);
        Args::parse_from(all)
    }

    fn devnet(v: &[&str]) -> Args {
        let mut all = vec!["--network", "devnet", "--wallet", "w.qbq"];
        all.extend_from_slice(v);
        args(&all)
    }

    #[test]
    fn defaults_are_loopback_cookie_and_the_own_node() {
        let c = resolve(&devnet(&[]), FileValues::default()).unwrap();
        assert_eq!(c.network, Network::Devnet);
        assert_eq!(c.bind, "127.0.0.1:42335".parse().unwrap());
        assert_eq!(c.nodes, ["http://127.0.0.1:42334"]);
        assert_eq!(c.mode, Mode::LocalFullNode);
        assert!(c.rpcuser.is_none() && c.rpcpassword.is_none());
        assert_eq!(c.keypool, 100);
        assert_eq!(c.lookahead, 1000);
        assert_eq!(c.max_fee_rate, 10_000);
        assert!(c.backup_dir.is_none());
        assert_eq!(c.poll, Duration::from_millis(2000));
        assert_eq!(default_rpc_port(Network::Mainnet), 40335);
        assert_eq!(default_rpc_port(Network::Testnet), 41335);
    }

    #[test]
    fn a_bind_address_that_is_not_this_computer_needs_the_explicit_flag() {
        let e = resolve(&devnet(&["--rpcbind", "0.0.0.0"]), FileValues::default()).unwrap_err();
        assert!(matches!(e, ConfigError::PublicBind(_)), "{e}");
        let e = resolve(
            &devnet(&["--rpcbind", "192.168.1.5"]),
            FileValues::default(),
        )
        .unwrap_err();
        assert!(matches!(e, ConfigError::PublicBind(_)), "{e}");
        // The file cannot grant it either.
        let file = parse_conf("rpcbind=0.0.0.0\n").unwrap();
        assert!(matches!(
            resolve(&devnet(&[]), file),
            Err(ConfigError::PublicBind(_))
        ));
        let c = resolve(
            &devnet(&["--rpcbind", "0.0.0.0", "--i-understand-the-risk-bind"]),
            FileValues::default(),
        )
        .unwrap();
        assert!(c.risk_bind);
        assert!(resolve(&devnet(&["--rpcbind", "::1"]), FileValues::default()).is_ok());
    }

    #[test]
    fn the_file_is_parsed_strictly_and_the_command_line_wins() {
        let file = parse_conf(
            "# a comment\n\nnetwork=devnet\nwallet=hot.qbq\nnode=http://127.0.0.1:1\nnode=http://127.0.0.1:2\nrpcuser=exchange\nrpcpassword=TEST-pw=with=equals\nrpcport=42660\nkeypool=7\nlookahead=5000\npollinterval=300\nmaxtxfee=0.5\nmaxfeerate=0.0005\nbackupdir=backups\n",
        )
        .unwrap();
        assert_eq!(file.nodes.len(), 2);
        assert_eq!(
            file.rpcpassword.as_deref().map(String::as_str),
            Some("TEST-pw=with=equals")
        );
        let c = resolve(&args(&[]), file.clone()).unwrap();
        assert_eq!(c.network, Network::Devnet);
        assert_eq!(c.wallet, PathBuf::from("hot.qbq"));
        assert_eq!(c.bind.port(), 42660);
        assert_eq!(c.keypool, 7);
        assert_eq!(
            c.mode,
            Mode::RemoteLight,
            "two nodes are never the own node"
        );
        assert_eq!(c.max_tx_fee, Some(50_000_000));
        assert_eq!(c.lookahead, 5000);
        assert_eq!(c.max_fee_rate, 50_000);
        assert_eq!(c.backup_dir, Some(PathBuf::from("backups")));
        assert_eq!(c.rpcuser.as_deref(), Some("exchange"));
        let c = resolve(
            &args(&[
                "--rpcport",
                "42661",
                "--keypool",
                "9",
                "--lookahead",
                "30",
                "--maxfeerate",
                "0.00002",
            ]),
            file,
        )
        .unwrap();
        assert_eq!((c.bind.port(), c.keypool), (42661, 9));
        assert_eq!((c.lookahead, c.max_fee_rate), (30, 2_000));
        // The debug form does not show the password.
        assert!(!format!("{c:?}").contains("TEST-pw"));

        // A misspelled option is an error, and the error names the line only.
        match parse_conf("rpcuser=x\nrpcpasword=TEST-secret\n") {
            Err(e @ ConfigError::File { line: 2, .. }) => {
                assert!(!e.to_string().contains("TEST-secret"), "{e}");
            }
            _ => panic!("an unknown option must be refused"),
        }
        assert!(parse_conf("no equals sign\n").is_err());
        assert!(parse_conf("rpcport=abc\n").is_err());
    }

    #[test]
    fn a_request_id_is_optional_unless_the_operator_requires_it() {
        let none = FileValues::default;
        assert!(!resolve(&devnet(&[]), none()).unwrap().require_request_id);
        assert!(
            resolve(&devnet(&["--require-request-id"]), none())
                .unwrap()
                .require_request_id
        );
        let file = parse_conf("requirerequestid=1\n").unwrap();
        assert!(resolve(&devnet(&[]), file).unwrap().require_request_id);
        let file = parse_conf("requirerequestid=0\n").unwrap();
        assert!(!resolve(&devnet(&[]), file).unwrap().require_request_id);
        assert!(parse_conf("requirerequestid=yes\n").is_err());
    }

    #[test]
    fn what_is_refused() {
        let none = FileValues::default;
        assert!(
            resolve(&args(&["--network", "devnet"]), none()).is_err(),
            "no wallet"
        );
        assert!(
            resolve(&args(&["--wallet", "w"]), none()).is_err(),
            "mainnet is not launched"
        );
        assert!(resolve(&devnet(&["--mode", "fast"]), none()).is_err());
        assert!(resolve(&devnet(&["--keypool", "0"]), none()).is_err());
        assert!(resolve(&devnet(&["--poll-interval-ms", "1"]), none()).is_err());
        assert!(resolve(&devnet(&["--maxtxfee", "1e-3"]), none()).is_err());
        // A rate ceiling below what every node relays would stop every send.
        assert!(resolve(&devnet(&["--maxfeerate", "0.00000999"]), none()).is_err());
        assert!(resolve(&devnet(&["--maxfeerate", "0.00001"]), none()).is_ok());
        assert!(resolve(&devnet(&["--maxfeerate", "much"]), none()).is_err());
        assert!(resolve(&devnet(&["--lookahead", "1000001"]), none()).is_err());
        assert!(resolve(&devnet(&["--lookahead", "0"]), none()).is_ok());
        // A remote node is never treated as the user's own without being told.
        let c = resolve(&devnet(&["--node", "https://node.example.org"]), none()).unwrap();
        assert_eq!(c.mode, Mode::RemoteLight);
        // Half a credential pair is a mistake, not cookie authentication.
        let half = parse_conf("rpcuser=x\n").unwrap();
        assert!(resolve(&devnet(&[]), half).is_err());
        let colon = parse_conf("rpcuser=a:b\nrpcpassword=TEST\n").unwrap();
        assert!(resolve(&devnet(&[]), colon).is_err());
    }
}
