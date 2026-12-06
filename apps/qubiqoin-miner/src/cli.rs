// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `Args`,
// `Backend`, `payout_address`); see NOTICE.

//! The command line.
//!
//! The flags are upstream's with QUBIQOIN names. Two things differ on
//! purpose:
//!
//! * The payout address must be a full Bech32m address. Upstream resolved a
//!   short address through the node; QUBIQOIN has no short addresses, and a
//!   Q-ID name (`name.q`) is **not** accepted in their place: a name can be
//!   transferred, and a miner must keep paying the address its operator
//!   chose, not whoever owns a name later.
//! * There is no flag, environment variable or file through which the miner
//!   takes a private key or a recovery phrase, and input that looks like
//!   one is refused without being repeated. Mining needs neither: rewards
//!   are credited by consensus to the address inside the mined header.

use clap::{Parser, ValueEnum};
use qubiqoin_core::address::{Address, qid_parse};
use std::path::PathBuf;

/// The default node: the mainnet API port on this computer.
pub const DEFAULT_NODE: &str = "http://127.0.0.1:40334";

/// The most an address file may hold. An address is under 100 bytes.
const MAX_ADDRESS_FILE: u64 = 4096;

const AFTER_HELP: &str = "\
The miner never needs, reads or accepts a private key or a recovery phrase.
It is given a payout address and nothing else: there is no flag, environment
variable or file for a key, and a miner that asks for one is not this program.
A Q-ID name (name.q) is not accepted as a payout address either: a name can
change owner. Pass the address itself.

With --stdin-control the lines `stop`, `pause` and `resume` on standard input
control the miner; `stop` ends it in order with exit status 0.";

#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum Backend {
    /// Use every NVIDIA GPU (CUDA), else OpenCL GPUs, else the CPU
    Auto,
    /// Mine on the CPU only
    Cpu,
    /// Mine on NVIDIA GPUs through CUDA only; never fall back to the CPU
    Cuda,
    /// Mine on GPUs through OpenCL only; never fall back to the CPU
    Opencl,
}

impl Backend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cpu => "cpu",
            Self::Cuda => "cuda",
            Self::Opencl => "opencl",
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "qubiqoin-miner",
    version,
    about = "QUBIQOIN miner (CPU or GPU). Needs a node and a payout address; never a key.",
    after_help = AFTER_HELP
)]
pub struct Args {
    /// Node API URL
    #[arg(long, default_value = DEFAULT_NODE, env = "QUBIQOIN_NODE")]
    pub node: String,
    /// Payout address: a QUBIQOIN address (qbq1... on mainnet, tqbq1... on
    /// testnet, dqbq1... on devnet). Not a Q-ID name
    #[arg(long, env = "QUBIQOIN_MINER_ADDRESS", conflicts_with = "address_file")]
    pub address: Option<String>,
    /// Read the payout address from a file (one address, nothing else)
    #[arg(long)]
    pub address_file: Option<PathBuf>,
    /// Where to mine. With `auto` a GPU that cannot be used is skipped and
    /// the CPU is the last resort; with `cuda` or `opencl` the miner stops
    /// with an error instead of using the CPU
    #[arg(long, value_enum, default_value_t = Backend::Auto)]
    pub backend: Backend,
    /// CPU threads (default: from --max-cpu)
    #[arg(long)]
    pub threads: Option<usize>,
    /// Upper bound on CPU usage in percent when mining on the CPU
    #[arg(long, default_value_t = 100)]
    pub max_cpu: u32,
    /// GPU device indices (default: all)
    #[arg(long, value_delimiter = ',')]
    pub devices: Vec<usize>,
    /// Nonces per GPU launch, at least 256 (auto-tuned on CUDA when omitted)
    #[arg(long, value_parser = clap::value_parser!(u32).range(256..))]
    pub batch: Option<u32>,
    /// Print machine-readable JSON event lines on standard output
    #[arg(long)]
    pub json: bool,
    /// List devices and exit
    #[arg(long)]
    pub list_devices: bool,
    /// End cleanly when the line `stop` arrives on standard input: the
    /// search ends after the launch that is running and the graphics card is
    /// released in order (the wallet stops its miner this way). `pause` and
    /// `resume` are understood too
    #[arg(long)]
    pub stdin_control: bool,
    /// Seconds between hashrate reports
    #[arg(long, default_value_t = 10, value_name = "SECONDS")]
    pub report_interval: u64,
    /// Do not read the temperature, power, fan and clocks of NVIDIA cards.
    /// They are read through the driver's NVML, read-only, every report
    /// interval, and reported in `telemetry` events; nothing is ever set
    #[arg(long)]
    pub no_gpu_telemetry: bool,
}

impl Args {
    /// CPU threads to mine with: `--threads`, or the share of the logical
    /// cores `--max-cpu` allows; at least one.
    pub fn cpu_threads(&self) -> usize {
        self.threads
            .unwrap_or_else(|| threads_for(num_cpus::get(), self.max_cpu))
            .max(1)
    }
}

/// The share `max_cpu` percent of `cores` logical cores, rounded up.
pub fn threads_for(cores: usize, max_cpu: u32) -> usize {
    ((cores as u64 * u64::from(max_cpu.clamp(1, 100))).div_ceil(100) as usize).max(1)
}

/// Why the given payout address is not used. The text never repeats the
/// input: what was typed there may have been a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    Missing,
    /// A Q-ID name was given.
    Name,
    /// More than one word: not an address, possibly a recovery phrase.
    NotAnAddress,
    /// One word that does not decode as an address.
    Invalid(String),
    /// The address is for a network that does not exist yet.
    NotLaunched(&'static str),
    /// The address file could not be read.
    File(String),
}

impl std::fmt::Display for AddressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str(
                "pass --address <your address> (or --address-file); the miner needs an address to pay",
            ),
            Self::Name => f.write_str(
                "a Q-ID name is not accepted as a payout address: a name can change owner. \
                 Pass the address the name resolves to",
            ),
            Self::NotAnAddress => f.write_str(
                "this is not an address. The miner takes a payout address and nothing else: \
                 never give it a recovery phrase or a private key",
            ),
            Self::Invalid(why) => write!(f, "the payout address is not valid: {why}"),
            Self::NotLaunched(network) => write!(
                f,
                "the address is a {network} address, and {network} has not launched: \
                 its genesis block is not frozen, so there is nothing to mine"
            ),
            Self::File(why) => write!(f, "the address file cannot be used: {why}"),
        }
    }
}

impl std::error::Error for AddressError {}

/// Parses what was given as the payout address.
pub fn parse_payout(input: &str) -> Result<Address, AddressError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(AddressError::Missing);
    }
    // More than one word is never an address. It may be a recovery phrase:
    // say what the miner takes, and repeat none of it.
    if s.split_whitespace().count() > 1 {
        return Err(AddressError::NotAnAddress);
    }
    if s.ends_with(".q") || qid_parse(s).is_ok() {
        return Err(AddressError::Name);
    }
    let address = Address::decode(s).map_err(|e| AddressError::Invalid(e.to_string()))?;
    // `qubiqoin_core::params`: software must refuse to run a network whose
    // genesis is not frozen.
    if !address.network.params().is_launched() {
        return Err(AddressError::NotLaunched(address.network.as_str()));
    }
    Ok(address)
}

/// The payout address of this run: `--address` (or its environment
/// variable), else the content of `--address-file`.
pub fn payout_address(args: &Args) -> Result<Address, AddressError> {
    match (&args.address, &args.address_file) {
        (Some(a), _) => parse_payout(a),
        (None, Some(path)) => {
            use std::io::Read as _;
            let file = std::fs::File::open(path).map_err(|e| AddressError::File(e.to_string()))?;
            let mut text = String::new();
            file.take(MAX_ADDRESS_FILE + 1)
                .read_to_string(&mut text)
                .map_err(|_| AddressError::File("it is not text".into()))?;
            if text.len() as u64 > MAX_ADDRESS_FILE {
                return Err(AddressError::File(
                    "it is too large to be an address".into(),
                ));
            }
            parse_payout(&text)
        }
        (None, None) => Err(AddressError::Missing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory as _;
    use qubiqoin_core::Network;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(std::iter::once("qubiqoin-miner").chain(args.iter().copied()))
    }

    #[test]
    fn the_command_line_definition_is_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn defaults() {
        // The environment of the test run must not leak into the defaults.
        if std::env::var_os("QUBIQOIN_NODE").is_some()
            || std::env::var_os("QUBIQOIN_MINER_ADDRESS").is_some()
        {
            return;
        }
        let a = parse(&[]).unwrap();
        assert_eq!(a.node, "http://127.0.0.1:40334");
        assert_eq!(a.node, DEFAULT_NODE);
        assert_eq!(a.address, None);
        assert_eq!(a.backend, Backend::Auto);
        assert_eq!(a.max_cpu, 100);
        assert!(a.devices.is_empty());
        assert_eq!(a.batch, None);
        assert_eq!(a.report_interval, 10);
        assert!(!a.json && !a.list_devices && !a.stdin_control);
        assert!(!a.no_gpu_telemetry, "telemetry is read unless turned off");
        assert!(parse(&["--no-gpu-telemetry"]).unwrap().no_gpu_telemetry);
        assert!(a.cpu_threads() >= 1);
    }

    #[test]
    fn flags_parse() {
        let a = parse(&[
            "--node",
            "http://127.0.0.1:42334",
            "--address",
            "dqbq1x",
            "--backend",
            "opencl",
            "--threads",
            "3",
            "--max-cpu",
            "50",
            "--devices",
            "0,2",
            "--batch",
            "65536",
            "--json",
            "--stdin-control",
            "--report-interval",
            "2",
        ])
        .unwrap();
        assert_eq!(a.node, "http://127.0.0.1:42334");
        assert_eq!(a.address.as_deref(), Some("dqbq1x"));
        assert_eq!(a.backend, Backend::Opencl);
        assert_eq!(a.cpu_threads(), 3);
        assert_eq!(a.devices, vec![0, 2]);
        assert_eq!(a.batch, Some(65536));
        assert!(a.json && a.stdin_control && !a.list_devices);
        assert_eq!(a.report_interval, 2);
        for (name, b) in [
            ("auto", Backend::Auto),
            ("cpu", Backend::Cpu),
            ("cuda", Backend::Cuda),
            ("opencl", Backend::Opencl),
        ] {
            assert_eq!(parse(&["--backend", name]).unwrap().backend, b);
            assert_eq!(b.as_str(), name);
        }
        assert!(parse(&["--backend", "gpu"]).is_err());
        // A launch of no nonces is not a launch: the smallest is one block
        // of 256 GPU threads.
        for bad in ["0", "255", "-1", "4294967296", "many"] {
            assert!(parse(&["--batch", bad]).is_err(), "--batch {bad}");
        }
        assert_eq!(parse(&["--batch", "256"]).unwrap().batch, Some(256));
        assert!(parse(&["--address", "a", "--address-file", "f"]).is_err());
        assert!(parse(&["--list-devices"]).unwrap().list_devices);
    }

    #[test]
    fn threads_follow_max_cpu() {
        assert_eq!(threads_for(16, 100), 16);
        assert_eq!(threads_for(16, 50), 8);
        assert_eq!(threads_for(16, 1), 1);
        assert_eq!(threads_for(16, 0), 1, "at least one percent");
        assert_eq!(threads_for(16, 250), 16, "at most all of them");
        assert_eq!(threads_for(3, 50), 2, "rounded up");
        assert_eq!(threads_for(1, 10), 1);
        // --threads wins over --max-cpu; zero threads is one thread.
        let a = parse(&["--threads", "5", "--max-cpu", "10"]).unwrap();
        assert_eq!(a.cpu_threads(), 5);
        assert_eq!(parse(&["--threads", "0"]).unwrap().cpu_threads(), 1);
    }

    /// There is no way to hand the miner a key or a recovery phrase, and the
    /// help says so.
    #[test]
    fn there_is_no_flag_for_a_key_or_a_phrase() {
        const FORBIDDEN: [&str; 11] = [
            "key",
            "seed",
            "phrase",
            "mnemonic",
            "secret",
            "private",
            "password",
            "passphrase",
            "wallet",
            "sign",
            "spend",
        ];
        let cmd = Args::command();
        let mut seen = 0;
        for arg in cmd.get_arguments() {
            seen += 1;
            let mut names = vec![arg.get_id().to_string()];
            names.extend(arg.get_long().map(str::to_string));
            names.extend(
                arg.get_env()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase()),
            );
            names.extend(
                arg.get_all_aliases()
                    .unwrap_or_default()
                    .into_iter()
                    .map(str::to_string),
            );
            for name in &names {
                let name = name.to_ascii_lowercase();
                for word in FORBIDDEN {
                    assert!(
                        !name.contains(word),
                        "the miner has an argument named {name:?}"
                    );
                }
            }
        }
        assert_eq!(seen, 13, "a new argument: check it against this test");
        assert!(cmd.get_subcommands().next().is_none());
        // Such flags are not silently ignored either: they are errors.
        for flag in [
            "--private-key",
            "--key",
            "--key-file",
            "--seed",
            "--recovery-phrase",
            "--phrase",
            "--mnemonic",
            "--secret",
            "--wallet",
            "--wallet-file",
            "--password",
        ] {
            assert!(parse(&[flag, "x"]).is_err(), "{flag} is accepted");
            assert!(parse(&[flag]).is_err(), "{flag} is accepted");
        }
        // No positional arguments: nothing can be passed without naming it.
        assert!(parse(&["something"]).is_err());
        // The help states it.
        let help = Args::command().render_long_help().to_string();
        assert!(
            help.contains("never needs, reads or accepts a private key or a recovery phrase"),
            "{help}"
        );
        assert!(help.contains("Q-ID name"), "{help}");
        let short = Args::command().render_help().to_string();
        assert!(short.contains("never needs, reads or accepts a private key"));
    }

    fn devnet_address() -> String {
        Address::new(Network::Devnet, [0x4d; 32]).encode()
    }

    #[test]
    fn a_payout_address_is_a_bech32m_address_of_a_launched_network() {
        let a = parse_payout(&devnet_address()).unwrap();
        assert_eq!(a.network, Network::Devnet);
        assert_eq!(a.commitment, [0x4d; 32]);
        assert!(devnet_address().starts_with("dqbq1"));
        // Surrounding white space (a file's final newline) is not part of it.
        assert_eq!(parse_payout(&format!("  {}\r\n", devnet_address())), Ok(a));
        // Upper case is the same address.
        assert_eq!(parse_payout(&devnet_address().to_uppercase()), Ok(a));
        let t = parse_payout(&Address::new(Network::Testnet, [1; 32]).encode()).unwrap();
        assert_eq!(t.network, Network::Testnet);
        // Mainnet is launched: its addresses are accepted.
        let mainnet = Address::new(Network::Mainnet, [1; 32]).encode();
        assert!(mainnet.starts_with("qbq1"));
        assert!(Network::Mainnet.params().is_launched());
        let m = parse_payout(&mainnet).unwrap();
        assert_eq!((m.network, m.commitment), (Network::Mainnet, [1; 32]));
    }

    #[test]
    fn names_phrases_and_garbage_are_refused_without_being_repeated() {
        assert_eq!(parse_payout(""), Err(AddressError::Missing));
        assert_eq!(parse_payout("  \n"), Err(AddressError::Missing));
        for name in ["alice.q", "my-rig.q", "ALICE.q", "a.q", "dqbq1.q"] {
            assert_eq!(parse_payout(name), Err(AddressError::Name), "{name}");
        }
        // Words of a recovery phrase (the format is 24 `word-NN` tokens).
        let phrase = "abandon-00 ability-01 able-02 about-03 above-04 absent-05";
        assert_eq!(parse_payout(phrase), Err(AddressError::NotAnAddress));
        assert_eq!(
            parse_payout(&format!("{} extra", devnet_address())),
            Err(AddressError::NotAnAddress)
        );
        // A hex string (what a private key might look like), a damaged
        // address, an address of an unknown network.
        let hexish = "7f".repeat(32);
        let mut damaged = devnet_address();
        let last = damaged.pop().unwrap();
        damaged.push(if last == 'q' { 'p' } else { 'q' });
        for bad in [
            hexish.as_str(),
            damaged.as_str(),
            "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4",
            "dqbq1",
        ] {
            let e = parse_payout(bad).unwrap_err();
            assert!(matches!(e, AddressError::Invalid(_)), "{bad}: {e:?}");
        }
        // No error text repeats what was given.
        for input in [phrase, hexish.as_str(), damaged.as_str(), "alice.q"] {
            let text = parse_payout(input).unwrap_err().to_string();
            assert!(!text.contains(input), "{text}");
            for token in input.split_whitespace() {
                assert!(!text.contains(token), "{text}");
            }
        }
        let text = AddressError::NotAnAddress.to_string();
        assert!(text.contains("never give it a recovery phrase or a private key"));
    }

    #[test]
    fn the_address_can_come_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("payout.txt");
        std::fs::write(&path, format!("{}\n", devnet_address())).unwrap();
        let args = parse(&["--address-file", path.to_str().unwrap()]).unwrap();
        assert_eq!(payout_address(&args).unwrap().commitment, [0x4d; 32]);
        // A file with anything else in it is not used, and not repeated.
        std::fs::write(&path, "abandon-00 ability-01 able-02\n").unwrap();
        let e = payout_address(&args).unwrap_err();
        assert_eq!(e, AddressError::NotAnAddress);
        assert!(!e.to_string().contains("abandon"));
        std::fs::write(&path, vec![b'q'; 5000]).unwrap();
        assert!(matches!(
            payout_address(&args).unwrap_err(),
            AddressError::File(_)
        ));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(
            payout_address(&args).unwrap_err(),
            AddressError::File(_)
        ));
        let missing = parse(&["--address-file", dir.path().join("none").to_str().unwrap()]);
        assert!(matches!(
            payout_address(&missing.unwrap()).unwrap_err(),
            AddressError::File(_)
        ));
        // Neither given (unless the test run's environment names one).
        if std::env::var_os("QUBIQOIN_MINER_ADDRESS").is_none() {
            assert_eq!(
                payout_address(&parse(&[]).unwrap()),
                Err(AddressError::Missing)
            );
        }
    }
}
