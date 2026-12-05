//! `qubiqoind self-update`: one check, and the installation of a newer
//! release, from outside the running node.
//!
//! On Linux this is what `qubiqoin-update.service` runs as root, started by
//! `qubiqoin-update.timer` 2 minutes after boot and then every 15 minutes
//! plus up to 5 at random (`RandomizedDelaySec`, drawn anew every time):
//!
//! ```text
//! qubiqoind self-update --service qubiqoind.service --miner-service qubiqoin-miner.service
//! ```
//!
//! 1. Nothing is done with `QUBIQOIN_AUTO_UPDATE=off` (read from
//!    `/etc/qubiqoin/qubiqoind.env`), in a build without the production
//!    release key, or while an earlier failure's back-off lasts (the same
//!    rule as the node's own schedule: 15, 30, 60, 120, then 240 minutes).
//! 2. The check, the download, the verification and the extraction are
//!    those of the node's own updater ([`super::agent::one_cycle`]); the new
//!    node must pass [`super::probe::ProcessProber`] before anything is
//!    replaced.
//! 3. `qubiqoind` (and `qubiqoin-miner` next to it, if installed) are
//!    replaced atomically, keeping the previous programs as
//!    `<name>.previous`.
//! 4. If the node's service was running, it is restarted, and within 180
//!    seconds the new main process of the unit (systemd's `MainPID`, which
//!    must differ from the one before) must prove on the API that it runs
//!    the new version and owns every socket listening on the API port
//!    ([`super::probe::Restart`], QBQ-A2-2). If it does not, the previous
//!    programs are put back, the service is restarted again, and the attempt
//!    is recorded ([`Failures`]). A running miner service is restarted after
//!    the node is confirmed.
//!
//! Exit status: 0 nothing to do or installed; 1 the installation failed
//! (the unit shows as failed); 2 wrong arguments.

use super::agent::{Cycle, CycleContext, lock, one_cycle};
use super::probe::{self, Prober, ProcessProber};
use super::*;
use qubiqoin_update::FileSequenceStore;
use qubiqoin_update::schedule;
use std::net::SocketAddr;

#[derive(clap::Args, Debug, Clone)]
pub struct SelfUpdateArgs {
    /// mainnet, testnet or devnet
    #[arg(long, default_value = "mainnet", env = "QUBIQOIN_NETWORK")]
    pub network: String,
    /// Folder of the update record, the back-off state and downloads (systemd sets
    /// STATE_DIRECTORY; default: <data dir>/update)
    #[arg(long, env = "STATE_DIRECTORY")]
    pub state_dir: Option<PathBuf>,
    /// The node's data directory, for the default state folder
    #[arg(long, env = "QUBIQOIN_DATA_DIR")]
    pub data_dir: Option<PathBuf>,
    /// The program to replace (default: this program)
    #[arg(long)]
    pub program: Option<PathBuf>,
    /// systemd service of the node: restarted after the program was replaced, if it was
    /// running, and checked
    #[arg(long)]
    pub service: Option<String>,
    /// systemd service of the miner: restarted after the node answers, if it was running.
    /// Also replaces qubiqoin-miner next to the program.
    #[arg(long)]
    pub miner_service: Option<String>,
    /// The node's API for the check after the restart (default: --rpc in
    /// QUBIQOIN_EXTRA_ARGS, else 127.0.0.1:<network API port>)
    #[arg(long)]
    pub api: Option<SocketAddr>,
    /// Only check and report; download and change nothing
    #[arg(long)]
    pub check_only: bool,
    /// install, notify or off: the node's own setting, which this command follows
    #[arg(
        long,
        value_enum,
        default_value = "install",
        env = "QUBIQOIN_AUTO_UPDATE"
    )]
    pub auto_update: Mode,
    /// Take every staged rollout at its first step: for the project's own
    /// nodes (the node's own setting, which this command follows)
    #[arg(long, env = "QUBIQOIN_UPDATE_FIRST")]
    pub update_first: bool,
}

/// The back-off state between runs: failed runs in a row and when the last
/// one ended (Unix seconds). In the file `backoff` of the state folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backoff {
    pub failures: u32,
    pub last: u64,
}

impl Backoff {
    pub fn load(state_dir: &Path) -> Self {
        let text = std::fs::read_to_string(state_dir.join("backoff")).unwrap_or_default();
        let mut b = Backoff::default();
        for line in text.lines() {
            match line.split_once(' ') {
                Some(("failures", n)) => b.failures = n.trim().parse().unwrap_or(0),
                Some(("last", n)) => b.last = n.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
        b
    }

    pub fn save(&self, state_dir: &Path) {
        let path = state_dir.join("backoff");
        if self.failures == 0 {
            let _ = std::fs::remove_file(path);
        } else {
            let _ = std::fs::write(
                path,
                format!("failures {}\nlast {}\n", self.failures, self.last),
            );
        }
    }

    /// Until when (Unix seconds) runs are skipped. The timer itself adds
    /// the interval and the jitter, so the run that ends the back-off is the
    /// first one at or after `last + delay - interval`.
    pub fn until(&self) -> u64 {
        if self.failures == 0 {
            return 0;
        }
        let wait = schedule::delay(schedule::CHECK_INTERVAL, self.failures, Duration::ZERO)
            .saturating_sub(schedule::CHECK_INTERVAL);
        self.last.saturating_add(wait.as_secs())
    }

    pub fn record(&mut self, outcome: schedule::Outcome, now: u64) {
        match outcome {
            schedule::Outcome::Success => *self = Backoff::default(),
            schedule::Outcome::Failure => {
                self.failures = self.failures.saturating_add(1);
                self.last = now;
            }
        }
    }
}

/// Starts, stops and asks about a service. The real one is systemd.
pub trait ServiceControl {
    fn is_active(&self, unit: &str) -> bool;
    fn restart(&self, unit: &str) -> Result<(), String>;
    /// The main process of the unit, as the service manager knows it.
    fn main_pid(&self, unit: &str) -> Option<u32>;
}

pub struct Systemd;

fn systemctl() -> &'static str {
    if Path::new("/usr/bin/systemctl").exists() {
        "/usr/bin/systemctl"
    } else {
        "/bin/systemctl"
    }
}

impl ServiceControl for Systemd {
    fn is_active(&self, unit: &str) -> bool {
        std::process::Command::new(systemctl())
            .args(["is-active", "--quiet", unit])
            .status()
            .is_ok_and(|s| s.success())
    }

    fn restart(&self, unit: &str) -> Result<(), String> {
        let out = std::process::Command::new(systemctl())
            .args(["restart", unit])
            .output()
            .map_err(|e| format!("systemctl: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "systemctl restart {unit}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    fn main_pid(&self, unit: &str) -> Option<u32> {
        let out = std::process::Command::new(systemctl())
            .args(["show", "--property=MainPID", "--value", unit])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|pid| *pid != 0)
    }
}

/// The node's API address: `--rpc <addr>` in `extra_args`
/// (`QUBIQOIN_EXTRA_ARGS`), else the network's default.
pub fn api_address(network: qubiqoin_core::Network, extra_args: Option<&str>) -> SocketAddr {
    let words: Vec<&str> = extra_args.unwrap_or("").split_whitespace().collect();
    for (i, w) in words.iter().enumerate() {
        let value = if *w == "--rpc" {
            words.get(i + 1).copied()
        } else {
            w.strip_prefix("--rpc=")
        };
        if let Some(addr) = value.and_then(|v| v.parse().ok()) {
            return addr;
        }
    }
    SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, network.params().api_port))
}

/// What [`apply`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    /// Nothing newer, or nothing to do: the line says what.
    Nothing(String),
    /// Could not check; the back-off grows.
    CouldNotCheck(String),
    Installed(Version),
    Failed(String),
}

/// What [`apply`] works with.
pub struct ApplyContext<'a> {
    pub cycle: CycleContext<'a>,
    pub service: Option<&'a str>,
    pub miner_service: Option<&'a str>,
    pub api: SocketAddr,
    pub control: &'a dyn ServiceControl,
    pub ready: &'a dyn Fn(SocketAddr, &Version) -> bool,
}

/// One check and, if a newer release is staged, its installation with the
/// restart and the readiness check (see the module text).
pub fn apply<T: Transport, S: SequenceStore>(
    updater: &Updater<T, S>,
    cx: &ApplyContext<'_>,
    prober: &dyn Prober,
) -> Applied {
    let cycle = one_cycle(updater, &cx.cycle, prober);
    let staged = match cycle {
        Cycle::Staged(staged) => staged,
        Cycle::CouldNotCheck(_) => return Applied::CouldNotCheck(cycle.describe()),
        Cycle::Failed { .. } => return Applied::Failed(cycle.describe()),
        Cycle::UpToDate | Cycle::Available { .. } | Cycle::Deferred { .. } | Cycle::Notice(_) => {
            return Applied::Nothing(cycle.describe());
        }
    };
    let version = staged.version.clone();
    let digest = staged.manifest_digest;
    let node_was_running = cx.service.is_some_and(|s| cx.control.is_active(s));
    let miner_was_running = cx.miner_service.is_some_and(|s| cx.control.is_active(s));
    let swaps = match install_staged(&staged) {
        Ok(swaps) => swaps,
        Err(e) => {
            return Applied::Failed(format!("the new programs could not be put in place: {e}"));
        }
    };
    drop(staged);
    if let (Some(service), true) = (cx.service, node_was_running) {
        let before = cx.control.main_pid(service);
        let restarted = cx.control.restart(service).and_then(|()| {
            // QBQ-A2-2: the confirmation must come from the main process
            // systemd started for this restart, not from whatever answers
            // on the port.
            match cx.control.main_pid(service) {
                Some(pid) if Some(pid) != before => Ok(pid),
                Some(_) => Err("the service kept its old main process".to_string()),
                None => Err("the service has no main process".to_string()),
            }
        });
        let confirmed = match &restarted {
            Ok(pid) => {
                let armed = probe::Restart {
                    version: version.clone(),
                    pid: *pid,
                    token: None,
                }
                .arm();
                let ok = (cx.ready)(cx.api, &version);
                drop(armed);
                ok
            }
            Err(_) => false,
        };
        if !confirmed {
            let back = rollback(&swaps);
            let f = Failures::record(cx.cycle.state_dir, &version, digest, cx.cycle.now);
            let again = cx.control.restart(service);
            return Applied::Failed(format!(
                "{version} was not confirmed by the restarted service on {} (failed attempt \
                 {}){}; {}{}",
                cx.api,
                f.count,
                restarted
                    .err()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default(),
                match back {
                    Ok(()) => "the previous programs were put back".to_string(),
                    Err(e) => format!("putting the previous programs back failed: {e}"),
                },
                match again {
                    Ok(()) => " and the service was restarted".to_string(),
                    Err(e) => format!(", but the service did not restart: {e}"),
                }
            ));
        }
    }
    if let (Some(miner), true) = (cx.miner_service, miner_was_running) {
        let _ = cx.control.restart(miner);
    }
    Failures::clear(cx.cycle.state_dir);
    Applied::Installed(version)
}

/// Runs the command. Returns the exit status.
pub fn run(a: SelfUpdateArgs) -> u8 {
    let say = |line: &str| println!("qubiqoind self-update: {line}");
    let Some(network) = qubiqoin_core::Network::parse(&a.network) else {
        eprintln!("qubiqoind self-update: unknown network {:?}", a.network);
        return 2;
    };
    if a.auto_update == Mode::Off && !a.check_only {
        say("automatic update is off (QUBIQOIN_AUTO_UPDATE=off); nothing was checked");
        return 0;
    }
    if let Err(why) = key_permits(qubiqoin_update::trust_root_kind()) {
        say(&why);
        return 0;
    }
    let Some(platform) = platform() else {
        say("there is no automatic update for this system");
        return 0;
    };
    let program = match a
        .program
        .clone()
        .map(Ok)
        .unwrap_or_else(std::env::current_exe)
    {
        Ok(p) => p,
        Err(e) => {
            eprintln!("qubiqoind self-update: which program to replace: {e}");
            return 2;
        }
    };
    if in_wallet_installation(&program) {
        say("this node is part of the desktop wallet; the wallet's installer updates it");
        return 0;
    }
    let state_dir = a
        .state_dir
        .clone()
        .and_then(|s| {
            // STATE_DIRECTORY may list several folders separated by ':'.
            s.to_str()
                .and_then(|t| t.split(':').next().map(PathBuf::from))
                .or(Some(s))
        })
        .unwrap_or_else(|| {
            a.data_dir
                .clone()
                .unwrap_or_else(|| crate::cli::default_data_dir(network))
                .join("update")
        });
    if let Err(e) = private_dir(&state_dir) {
        eprintln!(
            "qubiqoind self-update: state folder {}: {e}",
            state_dir.display()
        );
        return 1;
    }
    let Some(_lock) = lock(&state_dir) else {
        say("another update of this node is running");
        return 0;
    };
    let mut backoff = Backoff::load(&state_dir);
    let now = unix_now();
    if !a.check_only && now < backoff.until() {
        say(&format!(
            "{} failed attempts in a row; the next one is not before {}",
            backoff.failures,
            qubiqoin_update::utc_text(backoff.until())
        ));
        return 0;
    }
    let transport = match qubiqoin_update::http::HttpTransport::new() {
        Ok(t) => t,
        Err(e) => {
            say(&e.to_string());
            return 1;
        }
    };
    let updater = Updater::new(
        transport,
        FileSequenceStore::new(state_dir.join("update-state")),
    )
    .first_in_rollouts(a.update_first);
    let Ok(current) = Version::parse(env!("CARGO_PKG_VERSION")) else {
        return 1;
    };
    let mode = if a.check_only {
        Mode::Notify
    } else {
        a.auto_update
    };
    let api = a.api.unwrap_or_else(|| {
        api_address(
            network,
            std::env::var("QUBIQOIN_EXTRA_ARGS").ok().as_deref(),
        )
    });
    let prober = ProcessProber {
        scratch_base: state_dir.join("probe"),
    };
    let ready =
        |api: SocketAddr, v: &Version| probe::wait_ready(api, v, probe::READY_AFTER_RESTART);
    let applied = apply(
        &updater,
        &ApplyContext {
            cycle: CycleContext {
                current: &current,
                network,
                platform,
                mode,
                state_dir: &state_dir,
                program: &program,
                with_miner: a.miner_service.is_some(),
                now: unix_now(),
            },
            service: a.service.as_deref(),
            miner_service: a.miner_service.as_deref(),
            api,
            control: &Systemd,
            ready: &ready,
        },
        &prober,
    );
    let (line, outcome, status) = match &applied {
        Applied::Nothing(line) => (line.clone(), schedule::Outcome::Success, 0),
        Applied::CouldNotCheck(line) => (line.clone(), schedule::Outcome::Failure, 0),
        Applied::Installed(v) => (
            format!(
                "QUBIQOIN {v} is installed{}",
                match &a.service {
                    Some(s) => format!(" and {s} answers with it"),
                    None => String::new(),
                }
            ),
            schedule::Outcome::Success,
            0,
        ),
        Applied::Failed(line) => (line.clone(), schedule::Outcome::Failure, 1),
    };
    say(&line);
    if !a.check_only {
        backoff.record(outcome, unix_now());
        backoff.save(&state_dir);
    }
    status
}
