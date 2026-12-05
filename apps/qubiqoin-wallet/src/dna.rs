// Derived from Genoryn Krypton (apps/krypton-wallet/src/node.rs: the watch
// loop and its restart rule); see NOTICE.

//! The wallet's own DNA: the `qubiqoind` process the wallet runs as a child,
//! with its data under the wallet's data directory.
//!
//! The supervisor starts it, notices when it ends, starts it again (less and
//! less often while it keeps ending) for as long as the owner wants it, and
//! stops it in order: a `stop` line on its standard input, a wait, and a kill
//! only as the last resort.

use crate::proc::{ChildProc, Launcher, StopOutcome, read_lines, stop_politely};
use parking_lot::Mutex;
use qubiqoin_core::Network;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A DNA that keeps ending is started again after 10 s, then less and less
/// often (at most every 5 minutes) until it runs for 2 minutes.
pub const RESTART_FIRST: Duration = Duration::from_secs(10);
pub const RESTART_MOST: Duration = Duration::from_secs(5 * 60);
pub const RAN_LONG: Duration = Duration::from_secs(2 * 60);
/// How long a DNA that was asked to stop may take (it flushes its store and
/// writes its peer book) before it is killed.
pub const STOP_PATIENCE: Duration = Duration::from_secs(20);

/// The country table of the DNA Map, relative to the wallet's folder: the
/// DB-IP "IP to Country Lite" table the Windows packages carry. The DNA
/// reads it once at start and counts the DNAs it observes per country; it
/// never asks anybody about an address.
pub const GEO_TABLE: [&str; 2] = ["geo", "dbip-country-lite.csv"];
/// The credit its licence (CC BY 4.0) asks for wherever its data is shown.
pub const GEO_ATTRIBUTION: &str = "IP Geolocation by DB-IP (https://db-ip.com)";

/// The country table in `dir` (the wallet's folder), if it is there. A
/// development build has none, and its DNA's map then has no countries.
pub fn geo_table(dir: &Path) -> Option<PathBuf> {
    let path = GEO_TABLE
        .iter()
        .fold(dir.to_path_buf(), |p, part| p.join(part));
    path.is_file().then_some(path)
}

/// How the DNA is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DnaConfig {
    pub program: PathBuf,
    pub network: Network,
    pub data_dir: PathBuf,
    pub api_port: u16,
    pub p2p_port: u16,
    /// Other DNAs may connect (listen on every interface). Never on a
    /// development network, which stays on loopback.
    pub allow_inbound: bool,
    /// Ask the router to open the port. Only together with `allow_inbound`.
    pub upnp: bool,
    pub peers: Vec<String>,
    /// The country table for the DNA Map ([`geo_table`]).
    pub geo_db: Option<PathBuf>,
}

impl DnaConfig {
    /// A development network is a private chain on this computer: loopback
    /// only, no seeds, private peers allowed.
    fn private_network(&self) -> bool {
        self.network == Network::Devnet
    }

    pub fn api_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.api_port)
    }

    /// The command line of `qubiqoind` for this configuration.
    pub fn args(&self) -> Vec<String> {
        let public = self.allow_inbound && !self.private_network();
        let listen_ip = if public { "0.0.0.0" } else { "127.0.0.1" };
        let mut a = vec![
            "--network".to_string(),
            self.network.as_str().to_string(),
            "--data-dir".to_string(),
            self.data_dir.display().to_string(),
            "--rpc".to_string(),
            format!("127.0.0.1:{}", self.api_port),
            "--listen".to_string(),
            format!("{listen_ip}:{}", self.p2p_port),
            "--mode".to_string(),
            "full".to_string(),
            "--log-level".to_string(),
            "warn".to_string(),
            "--stdin-control".to_string(),
            // The wallet's installer replaces the DNA together with the
            // wallet; the DNA never replaces itself here.
            "--auto-update".to_string(),
            "off".to_string(),
        ];
        if self.private_network() {
            a.push("--no-seeds".into());
            a.push("--allow-private-peers".into());
        }
        if public && self.upnp {
            a.push("--portmap".into());
        }
        for p in &self.peers {
            a.push("--peer".into());
            a.push(p.clone());
        }
        if let Some(db) = &self.geo_db {
            a.push("--geo-db".into());
            a.push(db.display().to_string());
            a.push("--geo-attribution".into());
            a.push(GEO_ATTRIBUTION.into());
        }
        a
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DnaPhase {
    /// Not running and not wanted (Light DNA mode, or stopped).
    Off,
    /// The process runs but has not said it is ready.
    Starting,
    /// The process said `qubiqoind ready`.
    Running,
    /// It ended although it is wanted; it is started again after a wait.
    Restarting,
    /// It could not be started at all (the program is missing).
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct DnaView {
    pub phase: DnaPhase,
    pub wanted: bool,
    pub pid: Option<u32>,
    pub uptime_secs: Option<u64>,
    /// How many times in a row it ended soon after its start.
    pub quick_exits: u32,
    /// Seconds until the next start, while restarting.
    pub restart_in_secs: Option<u64>,
    /// Why it is not running, in plain words.
    pub problem: Option<String>,
}

struct Inner {
    cfg: Option<DnaConfig>,
    wanted: bool,
    child: Option<Box<dyn ChildProc>>,
    ready: Arc<AtomicBool>,
    started: Option<Instant>,
    quick_exits: u32,
    not_before: Option<Instant>,
    problem: Option<String>,
    failed: bool,
    tail: Arc<Mutex<VecDeque<String>>>,
}

pub struct Dna {
    launcher: Arc<dyn Launcher>,
    inner: Mutex<Inner>,
    stop_patience: Duration,
}

/// How long to wait before starting the DNA again after it ended `quick`
/// times in a row within [`RAN_LONG`] of its start.
pub fn restart_after(quick: u32) -> Duration {
    RESTART_FIRST
        .saturating_mul(1u32 << quick.min(5))
        .min(RESTART_MOST)
}

impl Dna {
    pub fn new(launcher: Arc<dyn Launcher>) -> Self {
        Self::with_patience(launcher, STOP_PATIENCE)
    }

    pub fn with_patience(launcher: Arc<dyn Launcher>, stop_patience: Duration) -> Self {
        Self {
            launcher,
            stop_patience,
            inner: Mutex::new(Inner {
                cfg: None,
                wanted: false,
                child: None,
                ready: Arc::new(AtomicBool::new(false)),
                started: None,
                quick_exits: 0,
                not_before: None,
                problem: None,
                failed: false,
                tail: Arc::new(Mutex::new(VecDeque::new())),
            }),
        }
    }

    fn running(inner: &mut Inner) -> bool {
        inner.child.as_mut().is_some_and(|c| c.exited().is_none())
    }

    fn spawn(&self, inner: &mut Inner, now: Instant) {
        let Some(cfg) = inner.cfg.clone() else {
            return;
        };
        inner.ready = Arc::new(AtomicBool::new(false));
        inner.tail.lock().clear();
        if let Err(e) = std::fs::create_dir_all(&cfg.data_dir) {
            inner.failed = true;
            inner.problem = Some(format!("The DNA's data directory cannot be created: {e}"));
            return;
        }
        match self.launcher.launch(&cfg.program, &cfg.args()) {
            Ok(spawned) => {
                if let Some(out) = spawned.stdout {
                    let ready = inner.ready.clone();
                    read_lines(out, move |line| {
                        if line.starts_with("qubiqoind ready") {
                            ready.store(true, Ordering::SeqCst);
                        }
                    });
                }
                if let Some(err) = spawned.stderr {
                    let tail = inner.tail.clone();
                    read_lines(err, move |line| {
                        let mut t = tail.lock();
                        if t.len() >= 20 {
                            t.pop_front();
                        }
                        t.push_back(crate::chain::clean_text(&line, 300));
                    });
                }
                inner.child = Some(spawned.child);
                inner.started = Some(now);
                inner.failed = false;
                inner.problem = None;
                inner.not_before = None;
            }
            Err(e) => {
                inner.failed = true;
                inner.problem = Some(format!(
                    "The DNA program ({}) could not be started: {e}. Reinstall QUBIQOIN, or switch to Light DNA.",
                    cfg.program
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                ));
                inner.not_before = Some(now + restart_after(inner.quick_exits));
                inner.quick_exits = inner.quick_exits.saturating_add(1);
            }
        }
    }

    /// The owner wants the DNA to run with this configuration. A DNA that
    /// runs with another configuration is stopped first.
    pub fn start(&self, cfg: DnaConfig) {
        let mut inner = self.inner.lock();
        if inner.cfg.as_ref() != Some(&cfg)
            && Self::running(&mut inner)
            && let Some(mut c) = inner.child.take()
        {
            stop_politely(&mut *c, self.stop_patience);
        }
        inner.cfg = Some(cfg);
        inner.wanted = true;
        inner.quick_exits = 0;
        if !Self::running(&mut inner) {
            self.spawn(&mut inner, Instant::now());
        }
    }

    /// The owner no longer wants the DNA to run. Its data stays.
    pub fn stop(&self) -> StopOutcome {
        let child = {
            let mut inner = self.inner.lock();
            inner.wanted = false;
            inner.not_before = None;
            inner.problem = None;
            inner.failed = false;
            inner.started = None;
            inner.ready.store(false, Ordering::SeqCst);
            inner.child.take()
        };
        // Waited for outside the lock: the page keeps getting answers.
        match child {
            Some(mut c) => stop_politely(&mut *c, self.stop_patience),
            None => StopOutcome::AlreadyGone,
        }
    }

    /// One look at the process: notices that it ended and starts it again
    /// when its wait is over. Called every few seconds.
    pub fn tick(&self, now: Instant) {
        let mut inner = self.inner.lock();
        if !inner.wanted {
            return;
        }
        if Self::running(&mut inner) {
            return;
        }
        if let Some(mut child) = inner.child.take() {
            // It ended by itself.
            let code = child.exited().unwrap_or(-1);
            let ran = inner
                .started
                .take()
                .map(|t| now.saturating_duration_since(t));
            inner.ready.store(false, Ordering::SeqCst);
            inner.quick_exits = if ran.is_some_and(|d| d >= RAN_LONG) {
                0
            } else {
                inner.quick_exits.saturating_add(1)
            };
            let wait = restart_after(inner.quick_exits.saturating_sub(1));
            inner.not_before = Some(now + wait);
            let last = inner.tail.lock().back().cloned().unwrap_or_default();
            inner.problem = Some(if last.is_empty() {
                format!("The DNA stopped by itself (exit code {code}).")
            } else {
                format!("The DNA stopped by itself (exit code {code}): {last}")
            });
            return;
        }
        if inner.not_before.is_none_or(|t| now >= t) {
            self.spawn(&mut inner, now);
        }
    }

    /// The process said it is ready and still runs.
    pub fn is_ready(&self) -> bool {
        let mut inner = self.inner.lock();
        Self::running(&mut inner) && inner.ready.load(Ordering::SeqCst)
    }

    pub fn config(&self) -> Option<DnaConfig> {
        self.inner.lock().cfg.clone()
    }

    pub fn view(&self) -> DnaView {
        let mut inner = self.inner.lock();
        let running = Self::running(&mut inner);
        let now = Instant::now();
        let phase = if !inner.wanted {
            DnaPhase::Off
        } else if running && inner.ready.load(Ordering::SeqCst) {
            DnaPhase::Running
        } else if running {
            DnaPhase::Starting
        } else if inner.failed {
            DnaPhase::Failed
        } else {
            DnaPhase::Restarting
        };
        DnaView {
            phase,
            wanted: inner.wanted,
            pid: if running {
                inner.child.as_ref().map(|c| c.id())
            } else {
                None
            },
            uptime_secs: if running {
                inner
                    .started
                    .map(|t| now.saturating_duration_since(t).as_secs())
            } else {
                None
            },
            quick_exits: inner.quick_exits,
            restart_in_secs: if running {
                None
            } else {
                inner
                    .not_before
                    .map(|t| t.saturating_duration_since(now).as_secs())
            },
            problem: inner.problem.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc::testing::FakeLauncher;

    fn cfg(dir: &std::path::Path, network: Network) -> DnaConfig {
        DnaConfig {
            program: PathBuf::from("qubiqoind-fake"),
            network,
            data_dir: dir.join("dna"),
            api_port: 42701,
            p2p_port: 42700,
            allow_inbound: true,
            upnp: false,
            peers: vec![],
            geo_db: None,
        }
    }

    fn wait_for(mut f: impl FnMut() -> bool) -> bool {
        for _ in 0..200 {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_devnet_dna_stays_on_loopback_and_never_asks_the_router() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cfg(dir.path(), Network::Devnet);
        c.upnp = true;
        c.peers = vec!["127.0.0.1:42710".into()];
        let a = c.args();
        let joined = a.join(" ");
        assert!(joined.contains("--network devnet"));
        assert!(joined.contains("--rpc 127.0.0.1:42701"));
        assert!(joined.contains("--listen 127.0.0.1:42700"));
        assert!(joined.contains("--no-seeds") && joined.contains("--allow-private-peers"));
        assert!(joined.contains("--stdin-control"));
        assert!(
            joined.contains("--auto-update off"),
            "the wallet's installer updates its DNA"
        );
        assert!(joined.contains("--mode full"));
        assert!(joined.contains("--peer 127.0.0.1:42710"));
        assert!(!joined.contains("--portmap"));
        assert!(!joined.contains("0.0.0.0"));
        assert_eq!(c.api_url(), "http://127.0.0.1:42701");
    }

    #[test]
    fn a_public_dna_listens_and_asks_the_router_only_when_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cfg(dir.path(), Network::Testnet);
        let a = c.args().join(" ");
        assert!(a.contains("--listen 0.0.0.0:42700"), "it helps the network");
        assert!(
            !a.contains("--portmap"),
            "UPnP is off until the user allows it"
        );
        assert!(!a.contains("--no-seeds"));
        assert!(a.contains("--rpc 127.0.0.1:"), "the API is never public");
        c.upnp = true;
        assert!(c.args().join(" ").contains("--portmap"));
        c.allow_inbound = false;
        let a = c.args().join(" ");
        assert!(a.contains("--listen 127.0.0.1:42700"));
        assert!(!a.contains("--portmap"), "no inbound, no port mapping");
    }

    #[test]
    fn the_country_table_next_to_the_wallet_is_passed_with_its_credit() {
        let dir = tempfile::tempdir().unwrap();
        // A development build: no table, no geography, no flag.
        assert_eq!(geo_table(dir.path()), None);
        let mut c = cfg(dir.path(), Network::Testnet);
        c.geo_db = geo_table(dir.path());
        let a = c.args();
        assert!(!a.iter().any(|x| x.starts_with("--geo")), "{a:?}");

        // The installed layout: <wallet folder>\geo\dbip-country-lite.csv.
        std::fs::create_dir_all(dir.path().join("geo")).unwrap();
        // A folder of that name is not a table.
        std::fs::create_dir_all(dir.path().join("geo").join("dbip-country-lite.csv")).unwrap();
        assert_eq!(geo_table(dir.path()), None);
        std::fs::remove_dir(dir.path().join("geo").join("dbip-country-lite.csv")).unwrap();
        let table = dir.path().join("geo").join("dbip-country-lite.csv");
        std::fs::write(&table, "1.0.0.0,1.0.0.255,AU\n").unwrap();
        assert_eq!(geo_table(dir.path()), Some(table.clone()));
        c.geo_db = geo_table(dir.path());
        let a = c.args();
        let at = a.iter().position(|x| x == "--geo-db").unwrap();
        assert_eq!(a[at + 1], table.display().to_string());
        assert_eq!(a[at + 2], "--geo-attribution");
        assert_eq!(
            a[at + 3],
            "IP Geolocation by DB-IP (https://db-ip.com)",
            "the credit CC BY 4.0 asks for, as one argument"
        );
        // On every network, the private one included: the table is local
        // and the node asks no service about an address.
        c.network = Network::Devnet;
        assert!(c.args().iter().any(|x| x == "--geo-db"));
    }

    #[test]
    fn a_table_that_appears_or_goes_restarts_the_dna_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(200));
        let mut c = cfg(dir.path(), Network::Devnet);
        dna.start(c.clone());
        c.geo_db = Some(dir.path().join("geo").join("dbip-country-lite.csv"));
        dna.start(c.clone());
        assert_eq!(launcher.count(), 2);
        assert!(
            launcher.launched.lock()[1]
                .args
                .iter()
                .any(|x| x == "--geo-db")
        );
    }

    #[test]
    fn the_dna_goes_from_starting_to_running_when_it_says_ready() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(200));
        assert_eq!(dna.view().phase, DnaPhase::Off);
        dna.start(cfg(dir.path(), Network::Devnet));
        assert_eq!(launcher.count(), 1);
        let v = dna.view();
        assert_eq!(v.phase, DnaPhase::Starting);
        assert!(v.wanted && v.pid.is_some());
        assert!(!dna.is_ready());
        launcher.launched.lock()[0].say("some other line");
        launcher.launched.lock()[0].say("qubiqoind ready api=127.0.0.1:42701 p2p=127.0.0.1:42700");
        assert!(wait_for(|| dna.is_ready()));
        assert_eq!(dna.view().phase, DnaPhase::Running);
        // Starting it again with the same configuration starts nothing.
        dna.start(cfg(dir.path(), Network::Devnet));
        assert_eq!(launcher.count(), 1);
    }

    #[test]
    fn stopping_asks_first_and_the_data_directory_stays() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(200));
        dna.start(cfg(dir.path(), Network::Devnet));
        assert_eq!(dna.stop(), StopOutcome::Clean);
        let l = launcher.launched.lock();
        assert_eq!(l[0].state.lock().lines, ["stop"]);
        assert!(!l[0].state.lock().killed);
        drop(l);
        let v = dna.view();
        assert_eq!(v.phase, DnaPhase::Off);
        assert!(!v.wanted);
        assert!(dir.path().join("dna").is_dir(), "the chain data is kept");
        // Not wanted: a tick starts nothing.
        dna.tick(Instant::now() + Duration::from_secs(3600));
        assert_eq!(launcher.count(), 1);
        assert_eq!(dna.stop(), StopOutcome::AlreadyGone);
    }

    #[test]
    fn a_dna_that_ignores_stop_is_killed_as_the_last_resort() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = Arc::new(FakeLauncher::default());
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(80));
        dna.start(cfg(dir.path(), Network::Devnet));
        assert_eq!(dna.stop(), StopOutcome::Killed);
        let l = launcher.launched.lock();
        assert_eq!(l[0].state.lock().lines, ["stop"], "it was asked first");
        assert!(l[0].state.lock().killed);
    }

    #[test]
    fn a_dna_that_ends_is_started_again_less_and_less_often() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(200));
        dna.start(cfg(dir.path(), Network::Devnet));
        let t0 = Instant::now();
        launcher.launched.lock()[0].exit(1);
        dna.tick(t0);
        let v = dna.view();
        assert_eq!(v.phase, DnaPhase::Restarting);
        assert_eq!(v.quick_exits, 1);
        assert!(v.problem.as_deref().unwrap().contains("exit code 1"));
        assert!(v.restart_in_secs.is_some());
        // Before the wait is over nothing is started.
        dna.tick(t0 + RESTART_FIRST - Duration::from_secs(1));
        assert_eq!(launcher.count(), 1);
        dna.tick(t0 + RESTART_FIRST);
        assert_eq!(launcher.count(), 2);
        assert_eq!(dna.view().phase, DnaPhase::Starting);
        // It ends again at once: the next wait is twice as long.
        let t1 = t0 + RESTART_FIRST;
        launcher.launched.lock()[1].exit(1);
        dna.tick(t1);
        assert_eq!(dna.view().quick_exits, 2);
        dna.tick(t1 + RESTART_FIRST);
        assert_eq!(
            launcher.count(),
            2,
            "ten seconds are not enough the second time"
        );
        dna.tick(t1 + RESTART_FIRST * 2);
        assert_eq!(launcher.count(), 3);
        assert_eq!(restart_after(0), RESTART_FIRST);
        assert_eq!(restart_after(3), RESTART_FIRST * 8);
        assert_eq!(restart_after(20), RESTART_MOST);
    }

    #[test]
    fn a_missing_program_is_said_in_plain_words() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = Arc::new(FakeLauncher::default());
        *launcher.fail.lock() = true;
        let dna = Dna::new(launcher.clone());
        dna.start(cfg(dir.path(), Network::Devnet));
        let v = dna.view();
        assert_eq!(v.phase, DnaPhase::Failed);
        assert!(v.pid.is_none());
        let why = v.problem.unwrap();
        assert!(why.contains("could not be started"), "{why}");
        assert!(why.contains("Light DNA"), "{why}");
        assert!(!dna.is_ready());
    }

    #[test]
    fn a_changed_configuration_restarts_the_dna() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let dna = Dna::with_patience(launcher.clone(), Duration::from_millis(200));
        let mut c = cfg(dir.path(), Network::Devnet);
        dna.start(c.clone());
        c.peers = vec!["127.0.0.1:42710".into()];
        dna.start(c.clone());
        assert_eq!(launcher.count(), 2);
        let l = launcher.launched.lock();
        assert_eq!(
            l[0].state.lock().lines,
            ["stop"],
            "the old one ended in order"
        );
        assert!(l[1].args.join(" ").contains("--peer 127.0.0.1:42710"));
        assert_eq!(dna.config(), Some(c));
    }
}
