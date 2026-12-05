//! The node's own updater, for a node that may replace its own program.
//!
//! A thread of the node checks on the schedule of
//! `qubiqoin_update::schedule` (at start, then every 15 minutes plus up to 5
//! at random, longer after failures). When a newer release is verified, it
//! is downloaded, the new node is taken out of it and passes its check
//! ([`super::probe`]); then the thread hands it to the main task and ends.
//! The main task stops the node cleanly (P2P, API, chain database flushed
//! and closed, data folder unlocked) and calls [`finish`], which replaces
//! the program and:
//!
//! * under systemd, exits with [`UPDATE_RESTART_EXIT`]; the unit starts the
//!   new version;
//! * otherwise, starts the new version itself with the same arguments and a
//!   one-time token, waits until that process proves that it runs the new
//!   version ([`probe::Restart`]), and exits. If it does not, it is stopped,
//!   the previous program is put back, the attempt is recorded
//!   ([`Failures`]: tried again after 1 and 6 hours, then held for 7 days or
//!   until a newer manifest), and the node starts again in the version it
//!   was.

use super::probe::{self, Prober, ProcessProber};
use super::*;
use qubiqoin_update::schedule::{Outcome, Schedule, random_jitter};
use qubiqoin_update::{FileSequenceStore, Source};
use std::ffi::OsString;
use std::net::SocketAddr;
use std::time::Instant;

/// The marker a node leaves in its state folder when it exits to be
/// restarted in a new version; the next start reports on it.
pub const PENDING_RESTART_FILE: &str = "pending-restart";

/// What one check found and did.
#[derive(Debug)]
pub enum Cycle {
    /// Signed release information was obtained; nothing newer.
    UpToDate,
    /// No signed release information was obtained.
    CouldNotCheck(String),
    /// A newer release that is not installed here, and why.
    Available {
        version: Version,
        mandatory: bool,
        why: String,
    },
    /// A newer release whose staged rollout has not reached this node yet
    /// (QBQ-A2-1): from when, or `None` if the rollout is held below it.
    Deferred {
        version: Version,
        mandatory: bool,
        from: Option<u64>,
    },
    /// Signed release information that is worth a line in the log and
    /// changes nothing here: the publisher halted a release, or a manifest
    /// of a format this version cannot read was signed.
    Notice(String),
    /// A newer release that could not be staged.
    Failed { version: Version, error: StageError },
    /// A newer release, verified, taken out and checked.
    Staged(Staged),
}

impl Cycle {
    /// What the schedule makes of it.
    pub fn outcome(&self) -> Outcome {
        match self {
            Cycle::CouldNotCheck(_) | Cycle::Failed { .. } => Outcome::Failure,
            Cycle::UpToDate
            | Cycle::Available { .. }
            | Cycle::Deferred { .. }
            | Cycle::Notice(_)
            | Cycle::Staged(_) => Outcome::Success,
        }
    }

    /// One line for the log.
    pub fn describe(&self) -> String {
        let kind = |mandatory: bool| {
            if mandatory {
                " (a mandatory release: a node that stays on an older version falls behind the network)"
            } else {
                ""
            }
        };
        match self {
            Cycle::UpToDate => format!(
                "QUBIQOIN {} is the newest release",
                env!("CARGO_PKG_VERSION")
            ),
            Cycle::CouldNotCheck(why) => format!("could not check for a newer release: {why}"),
            Cycle::Available {
                version,
                mandatory,
                why,
            } => format!(
                "QUBIQOIN {version} is available{}; not installed: {why}",
                kind(*mandatory)
            ),
            Cycle::Deferred {
                version,
                mandatory,
                from,
            } => match from {
                Some(t) => format!(
                    "QUBIQOIN {version}{} is being released in stages; this node installs it \
                     from {}",
                    kind(*mandatory),
                    qubiqoin_update::utc_text(*t)
                ),
                None => format!(
                    "QUBIQOIN {version}{} is being released in stages, and the rollout as \
                     published does not reach this node yet",
                    kind(*mandatory)
                ),
            },
            Cycle::Notice(line) => line.clone(),
            Cycle::Failed { version, error } => {
                format!("QUBIQOIN {version} is available but was not installed: {error}")
            }
            Cycle::Staged(s) => format!(
                "QUBIQOIN {} is downloaded, verified and passed its check{}",
                s.version,
                kind(s.mandatory)
            ),
        }
    }
}

/// What a check is for.
pub struct CycleContext<'a> {
    pub current: &'a Version,
    pub network: qubiqoin_core::Network,
    pub platform: Platform,
    /// [`Mode::Install`] stages a newer release; any other mode only
    /// reports it.
    pub mode: Mode,
    pub state_dir: &'a Path,
    pub program: &'a Path,
    pub with_miner: bool,
    /// Unix seconds, for [`Failures`].
    pub now: u64,
}

/// One check and, in [`Mode::Install`], the download, verification,
/// extraction and check of a newer release. Nothing installed is changed.
pub fn one_cycle<T: Transport, S: SequenceStore>(
    updater: &Updater<T, S>,
    cx: &CycleContext<'_>,
    prober: &dyn Prober,
) -> Cycle {
    let report = match updater.check_detailed(
        cx.current,
        update_network(cx.network),
        cx.platform,
        &Source::defaults(),
    ) {
        Ok(report) => report,
        Err(e) => return Cycle::CouldNotCheck(e.to_string()),
    };
    if let Ok(freshness) = updater.freshness()
        && let Some(warning) = freshness.warning()
    {
        tracing::warn!("automatic update: {warning}");
    }
    if let Some(why) = &report.ignored_state {
        tracing::warn!("automatic update: {why}; the keys of this build apply");
    }
    let Some(release) = report.release else {
        if let Some(d) = report.deferred {
            return Cycle::Deferred {
                version: d.version,
                mandatory: d.mandatory,
                from: d.from,
            };
        }
        if let Some(format) = report.newer_format {
            return Cycle::Notice(format!(
                "the release key signed release information in manifest format {format}, which \
                 QUBIQOIN {} cannot read: a newer release may exist; install the current release \
                 by hand",
                cx.current
            ));
        }
        if let Some(halted) = report.withdrawn {
            if halted == *cx.current {
                return Cycle::Notice(format!(
                    "the publisher halted the rollout of QUBIQOIN {halted}, which this node runs; \
                     it keeps running and installs the corrected release when it is published"
                ));
            }
            if halted > *cx.current {
                return Cycle::Notice(format!(
                    "the publisher halted the rollout of QUBIQOIN {halted}; it is not installed"
                ));
            }
        }
        if report.signed_manifests == 0 {
            return Cycle::CouldNotCheck(
                report
                    .rejections
                    .first()
                    .map(|r| r.reason.to_string())
                    .unwrap_or_else(|| "no update source answered".into()),
            );
        }
        return Cycle::UpToDate;
    };
    let version = release.version().clone();
    let mandatory = release.mandatory();
    if cx.mode != Mode::Install {
        return Cycle::Available {
            version,
            mandatory,
            why: "automatic installation is off (--auto-update notify)".into(),
        };
    }
    if let Some(until) = Failures::load(cx.state_dir)
        .and_then(|f| f.holds(&version, release.manifest_digest(), mandatory, cx.now))
    {
        return Cycle::Available {
            version,
            mandatory,
            why: format!(
                "it failed its check or did not confirm after a restart on this computer; it is \
                 tried again from {} (or when a newer manifest is published; remove {} to try \
                 at once)",
                qubiqoin_update::utc_text(until),
                cx.state_dir.join(FAILED_VERSION_FILE).display()
            ),
        };
    }
    match stage(
        updater,
        &release,
        &cx.state_dir.join("downloads"),
        cx.program,
        cx.network.as_str(),
        prober,
        cx.with_miner,
    ) {
        Ok(staged) => Cycle::Staged(staged),
        Err(error) => {
            if matches!(error, StageError::Probe(_)) {
                Failures::record(cx.state_dir, &version, release.manifest_digest(), cx.now);
            }
            Cycle::Failed { version, error }
        }
    }
}

/// How the node's own updater is set up (`--auto-update`,
/// `--update-interval`, the network, the data folder, the program).
#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub mode: Mode,
    pub interval: Option<Duration>,
    /// `--update-first`: [`Updater::first_in_rollouts`].
    pub first_in_rollouts: bool,
    pub network: qubiqoin_core::Network,
    pub data_dir: PathBuf,
    pub program: PathBuf,
}

impl AgentConfig {
    pub fn state_dir(&self) -> PathBuf {
        self.data_dir.join("update")
    }
}

/// Why this node does not check for updates by itself; `None` if it does.
pub fn refusal(cfg: &AgentConfig, kind: TrustRootKind) -> Option<String> {
    if cfg.mode == Mode::Off {
        return Some("automatic update is off (--auto-update off)".into());
    }
    if let Err(why) = key_permits(kind) {
        return Some(why);
    }
    if platform().is_none() {
        return Some("there is no automatic update for this system".into());
    }
    if cfg.interval.is_none() {
        return Some("automatic checks are off (--update-interval off)".into());
    }
    if cfg.mode == Mode::Install {
        if in_wallet_installation(&cfg.program) {
            return Some(
                "this node is part of the desktop wallet; the wallet's installer updates it".into(),
            );
        }
        let dir = cfg.program.parent().unwrap_or(Path::new("."));
        if !can_write_dir(dir) {
            return Some(format!(
                "this node cannot replace its own program ({} is not writable by this account); \
                 on Linux the root-owned qubiqoin-update.timer installs updates, see \
                 docs/operations/running-a-dna.md",
                dir.display()
            ));
        }
    }
    None
}

/// The lock that keeps two updaters of one state folder (this node and a
/// `qubiqoind self-update` started by hand) from working at once. `None`
/// while another one holds it.
pub fn lock(state_dir: &Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state_dir.join("update.lock"))
        .ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// Starts the node's own updater. The receiver yields a staged release when
/// one is ready to replace the running program; `None` when this node does
/// not update itself (the reason is logged).
pub fn start(cfg: AgentConfig) -> Option<tokio::sync::oneshot::Receiver<Staged>> {
    if let Some(why) = refusal(&cfg, qubiqoin_update::trust_root_kind()) {
        tracing::info!("automatic update: {why}");
        return None;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("auto-update".into())
        .spawn(move || run_loop(cfg, tx))
        .ok()?;
    Some(rx)
}

/// What the last start for an update left behind, said once.
fn report_pending(state_dir: &Path) {
    let marker = state_dir.join(PENDING_RESTART_FILE);
    let Ok(text) = std::fs::read_to_string(&marker) else {
        return;
    };
    let _ = std::fs::remove_file(&marker);
    let wanted = text.trim();
    if wanted == env!("CARGO_PKG_VERSION") {
        tracing::info!("automatic update: the update to {wanted} is complete");
    } else {
        tracing::warn!(
            "automatic update: a restart into {wanted} was prepared, but this is {}",
            env!("CARGO_PKG_VERSION")
        );
    }
}

fn run_loop(cfg: AgentConfig, tx: tokio::sync::oneshot::Sender<Staged>) {
    let state_dir = cfg.state_dir();
    if let Err(e) = private_dir(&state_dir) {
        tracing::warn!(
            "automatic update: no state folder {}: {e}",
            state_dir.display()
        );
        return;
    }
    report_pending(&state_dir);
    let transport = match qubiqoin_update::http::HttpTransport::new() {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("automatic update: {e}");
            return;
        }
    };
    let Ok(current) = Version::parse(env!("CARGO_PKG_VERSION")) else {
        return;
    };
    let Some(platform) = platform() else {
        return;
    };
    let updater = Updater::new(
        transport,
        FileSequenceStore::new(state_dir.join("update-state")),
    )
    .first_in_rollouts(cfg.first_in_rollouts);
    let prober = ProcessProber {
        scratch_base: state_dir.join("probe"),
    };
    let mut schedule = Schedule::new(cfg.interval, Instant::now());
    tracing::info!(
        "automatic update: {} on, checking now and every {} minutes (plus up to {} at random)",
        if cfg.mode == Mode::Install {
            "installation"
        } else {
            "notification"
        },
        cfg.interval.unwrap_or_default().as_secs() / 60,
        qubiqoin_update::schedule::CHECK_JITTER.as_secs() / 60
    );
    loop {
        if tx.is_closed() {
            return;
        }
        if !schedule.due(Instant::now()) {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let cycle = match lock(&state_dir) {
            None => Cycle::CouldNotCheck("another update of this node is running".into()),
            Some(_held) => one_cycle(
                &updater,
                &CycleContext {
                    current: &current,
                    network: cfg.network,
                    platform,
                    mode: cfg.mode,
                    state_dir: &state_dir,
                    program: &cfg.program,
                    with_miner: false,
                    now: unix_now(),
                },
                &prober,
            ),
        };
        match &cycle {
            Cycle::UpToDate => tracing::debug!("automatic update: {}", cycle.describe()),
            Cycle::Available {
                mandatory: true, ..
            }
            | Cycle::Notice(_)
            | Cycle::Failed { .. } => {
                tracing::warn!("automatic update: {}", cycle.describe())
            }
            _ => tracing::info!("automatic update: {}", cycle.describe()),
        }
        if let Cycle::Staged(staged) = cycle {
            let _ = tx.send(staged);
            return;
        }
        schedule.record(cycle.outcome(), Instant::now(), random_jitter());
    }
}

/// How [`finish`] ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Finished {
    /// The process ends with this status: the new version runs, or will run
    /// when systemd starts it.
    Exit(i32),
    /// Nothing was changed, or the change was undone: the node starts again
    /// in the version it was. The reason.
    Resume(String),
}

/// Starts the replaced program. Tests record instead of starting.
pub trait Launcher {
    /// Starts `program` with `args` and, in addition to this process's
    /// environment, `env`; returns a handle to stop it again.
    fn launch(
        &self,
        program: &Path,
        args: &[OsString],
        env: &[(&str, String)],
    ) -> Result<Box<dyn Launched>, String>;
}

/// A started program.
pub trait Launched {
    fn id(&self) -> u32;
    fn running(&mut self) -> bool;
    fn stop(&mut self);
}

/// Starts the real program, with this process's standard streams.
pub struct OsLauncher;

impl Launched for std::process::Child {
    fn id(&self) -> u32 {
        std::process::Child::id(self)
    }
    fn running(&mut self) -> bool {
        matches!(self.try_wait(), Ok(None))
    }
    fn stop(&mut self) {
        let _ = self.kill();
        let _ = self.wait();
    }
}

impl Launcher for OsLauncher {
    fn launch(
        &self,
        program: &Path,
        args: &[OsString],
        env: &[(&str, String)],
    ) -> Result<Box<dyn Launched>, String> {
        std::process::Command::new(program)
            .args(args)
            .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
            .spawn()
            .map(|c| Box::new(c) as Box<dyn Launched>)
            .map_err(|e| format!("cannot start {}: {e}", program.display()))
    }
}

/// Where and how the stopped node is replaced and started again.
pub struct FinishContext<'a> {
    pub state_dir: &'a Path,
    /// The API address the node was configured with.
    pub api: SocketAddr,
    /// The arguments the node was started with (without the program).
    pub args: Vec<OsString>,
    /// systemd started this node (`INVOCATION_ID` is set) and starts it
    /// again on [`UPDATE_RESTART_EXIT`].
    pub under_systemd: bool,
    pub launcher: &'a dyn Launcher,
    /// Whether the started node answers with the new version, within the
    /// time allowed.
    pub ready: &'a dyn Fn(SocketAddr, &Version) -> bool,
}

/// Replaces the program of a node that has stopped cleanly, and starts the
/// new version (see the module text).
pub fn finish(staged: Staged, cx: &FinishContext<'_>) -> Finished {
    let version = staged.version.clone();
    let swaps = match install_staged(&staged) {
        Ok(swaps) => swaps,
        Err(e) => {
            return Finished::Resume(format!("the new program could not be put in place: {e}"));
        }
    };
    if cx.under_systemd {
        let _ = std::fs::write(
            cx.state_dir.join(PENDING_RESTART_FILE),
            format!("{version}\n"),
        );
        tracing::info!(
            "automatic update: {version} is installed; exiting with status {UPDATE_RESTART_EXIT} \
             so that systemd starts it (the previous program is kept as {})",
            swaps[0].previous.display()
        );
        return Finished::Exit(UPDATE_RESTART_EXIT);
    }
    let node = &staged.programs[0];
    let undo = |why: String| -> Finished {
        let back = rollback(&swaps);
        let f = Failures::record(cx.state_dir, &version, staged.manifest_digest, unix_now());
        Finished::Resume(match back {
            Ok(()) => format!(
                "{why}; the previous program was put back (failed attempt {} of {version})",
                f.count
            ),
            Err(e) => format!("{why}; putting the previous program back failed: {e}"),
        })
    };
    let held = match replace::hold_verified(&node.target, &node.digests) {
        Ok(held) => held,
        Err(e) => return undo(e),
    };
    // QBQ-A2-2: the new process gets a one-time token, and only the process
    // with that token and the id of the child confirms the update.
    let token = probe::new_restart_token();
    let launched = cx.launcher.launch(
        held.path(),
        &cx.args,
        &[(probe::RESTART_TOKEN_ENV, hex::encode(token))],
    );
    drop(held);
    let mut child = match launched {
        Ok(child) => child,
        Err(e) => return undo(e),
    };
    let armed = probe::Restart {
        version: version.clone(),
        pid: child.id(),
        token: Some(token),
    }
    .arm();
    let confirmed = (cx.ready)(cx.api, &version);
    drop(armed);
    if confirmed && child.running() {
        tracing::info!(
            "automatic update: {version} runs as process {}; this process ends",
            child.id()
        );
        Failures::clear(cx.state_dir);
        Finished::Exit(0)
    } else {
        child.stop();
        undo(format!(
            "{version} did not answer on {} within {} s",
            cx.api,
            probe::READY_AFTER_RESTART.as_secs()
        ))
    }
}

/// The readiness check of [`finish`] for the real node: the API answers
/// with the new version within [`probe::READY_AFTER_RESTART`]. A node
/// configured with port 0 has no known address; then it must still be
/// running after 20 seconds.
pub fn api_ready(api: SocketAddr, version: &Version) -> bool {
    if api.port() == 0 {
        std::thread::sleep(Duration::from_secs(20));
        return true;
    }
    probe::wait_ready(api, version, probe::READY_AFTER_RESTART)
}
