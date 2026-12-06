// Derived from Genoryn Krypton (apps/krypton-wallet/src/main.rs:
// `spawn_miner`, `stop_miner_process`); see NOTICE.

//! The wallet's miner: `qubiqoin-miner` as a child process, followed through
//! the JSON events it writes (`docs/mining/README.md`).
//!
//! The miner is given a node address and a payout **address**, and nothing
//! else. It is never given a key, a phrase or a password: none of those is
//! ever passed to this module.
//!
//! What the page shows is the miner's own state, taken from its events, not
//! a guess: there is no hashrate while it is not searching, and a share
//! counts as accepted only when the miner says the node accepted it.

use crate::proc::{ChildProc, Launcher, StopOutcome, read_lines, stop_politely};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a miner that was asked to stop may take before it is killed
/// (it finishes the GPU launch that is running and releases the card).
pub const STOP_PATIENCE: Duration = Duration::from_secs(12);

/// How the miner is started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinerConfig {
    pub program: PathBuf,
    pub node_url: String,
    /// The file the payout address is written to (one address, nothing
    /// else).
    pub address_file: PathBuf,
    pub address: String,
    /// `auto`, `cpu`, `cuda` or `opencl`.
    pub backend: String,
    pub max_cpu: u32,
    /// 0: derived from `max_cpu` by the miner.
    pub threads: u32,
}

impl MinerConfig {
    pub fn args(&self) -> Vec<String> {
        let mut a = vec![
            "--node".to_string(),
            self.node_url.clone(),
            "--address-file".to_string(),
            self.address_file.display().to_string(),
            "--backend".to_string(),
            self.backend.clone(),
            "--max-cpu".to_string(),
            self.max_cpu.clamp(1, 100).to_string(),
            "--json".to_string(),
            "--stdin-control".to_string(),
            "--report-interval".to_string(),
            "5".to_string(),
        ];
        if self.threads > 0 {
            a.push("--threads".into());
            a.push(self.threads.to_string());
        }
        a
    }
}

pub fn backend_ok(b: &str) -> bool {
    ["auto", "cpu", "cuda", "opencl"].contains(&b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MinerPhase {
    Stopped,
    /// The process was started and has not reported a state yet.
    Starting,
    CheckingNode,
    WaitingForWork,
    PreparingDataset,
    Mining,
    Paused,
    Stopping,
    Error,
}

impl MinerPhase {
    /// The state in the words the page shows.
    pub fn words(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Starting => "Starting",
            Self::CheckingNode => "Checking network",
            Self::WaitingForWork => "Waiting for work",
            Self::PreparingDataset => "Preparing mining data",
            Self::Mining => "Mining",
            Self::Paused => "Paused",
            Self::Stopping => "Stopping",
            Self::Error => "Error",
        }
    }
}

/// What went wrong and what to do next, in plain words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MinerProblem {
    pub code: String,
    pub message: String,
    pub next_step: String,
    pub fatal: bool,
}

/// The next step for an error code of the miner, in plain words.
pub fn next_step(code: &str) -> &'static str {
    match code {
        "node_unreachable" => {
            "The DNA is not answering yet. Nothing to do: mining continues by itself once it answers."
        }
        "bad_address" => "The payout address was refused. Unlock the wallet and press Start again.",
        "bad_node_url" => "The address of the DNA is not usable. Check the DNA tab.",
        "no_usable_device" => {
            "No device of the chosen kind can mine. Choose another device (the CPU always works) and press Start."
        }
        "gpu_unavailable" | "gpu_failed" => {
            "The graphics card could not be used. Mining continues on the CPU; choose CPU to make that permanent, or update the graphics driver."
        }
        "mining_failed" => {
            "The miner stopped. Press Start to try again; if it repeats, choose another device."
        }
        "submit_failed" => {
            "The DNA was too busy to take a result. Nothing to do: the miner carries on."
        }
        "work_pays_another_address" => {
            "The node offered work that pays someone else, and the miner refused it. If you use Light DNA, choose another node."
        }
        "wrong_network" => "The node is on another network. Check the network in Settings.",
        "malformed_template"
        | "inconsistent_template"
        | "implausible_height"
        | "epoch_out_of_order" => {
            "The node sent work the miner cannot trust, and it was refused. If you use Light DNA, choose another node."
        }
        "syncing" | "not_synced" => {
            "The DNA is still verifying the chain. Mining starts by itself when it has caught up."
        }
        "exited" => "The miner program ended unexpectedly. Press Start to try again.",
        "not_started" => "The miner program could not be started. Reinstall QUBIQOIN.",
        _ => "Press Stop, then Start to try again.",
    }
}

/// One NVIDIA card as the miner's `telemetry` event reports it (read-only
/// NVML readings; `docs/mining/README.md`, "GPU telemetry"). A reading the
/// card did not give, or one out of any plausible range, is `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GpuStats {
    pub index: u64,
    pub name: String,
    pub pci_bus_id: Option<String>,
    /// Whether this miner mines on the card; `None`: cannot be told.
    pub mining: Option<bool>,
    pub cuda_index: Option<u64>,
    pub temperature_c: Option<u64>,
    pub power_w: Option<f64>,
    pub power_limit_w: Option<f64>,
    pub fan_percent: Option<u64>,
    pub clock_sm_mhz: Option<u64>,
    pub clock_mem_mhz: Option<u64>,
    pub utilization_gpu_percent: Option<u64>,
    pub utilization_mem_percent: Option<u64>,
    pub memory_used_mib: Option<u64>,
    pub memory_total_mib: Option<u64>,
}

/// The most cards one `telemetry` event is read for.
pub const MAX_GPUS: usize = 16;

impl GpuStats {
    fn from_json(v: &Value) -> Option<Self> {
        let n = |k: &str, max: u64| v[k].as_u64().filter(|x| *x <= max);
        let w = |k: &str| {
            v[k].as_f64()
                .filter(|x| x.is_finite() && *x > 0.0 && *x <= 5000.0)
        };
        let (used, total) = match (
            n("memory_used_mib", 1 << 24),
            n("memory_total_mib", 1 << 24),
        ) {
            (Some(u), Some(t)) if u <= t => (Some(u), Some(t)),
            _ => (None, None),
        };
        Some(Self {
            index: v["index"].as_u64().filter(|i| *i < 256)?,
            name: text(&v["name"], 80).unwrap_or_default(),
            pci_bus_id: text(&v["pci_bus_id"], 20),
            mining: v["mining"].as_bool(),
            cuda_index: n("cuda_index", 255),
            temperature_c: n("temperature_c", 150),
            power_w: w("power_w"),
            power_limit_w: w("power_limit_w"),
            fan_percent: n("fan_percent", 100),
            clock_sm_mhz: n("clock_sm_mhz", 20_000),
            clock_mem_mhz: n("clock_mem_mhz", 50_000),
            utilization_gpu_percent: n("utilization_gpu_percent", 100),
            utilization_mem_percent: n("utilization_mem_percent", 100),
            memory_used_mib: used,
            memory_total_mib: total,
        })
    }
}

/// Everything the page shows about the miner.
#[derive(Clone, Debug, Serialize)]
pub struct MinerView {
    pub phase: MinerPhase,
    pub phase_words: &'static str,
    /// The backend that was asked for.
    pub backend: String,
    pub address: String,
    pub node: String,
    pub devices: Vec<String>,
    /// Retries while checking the node or waiting for work.
    pub attempt: u64,
    pub retry_in_ms: Option<u64>,
    /// Why it is waiting, as the miner says it.
    pub reason: Option<String>,
    pub reason_code: Option<String>,
    pub next_step: Option<String>,
    pub problem: Option<MinerProblem>,
    /// Hashes per second over the last report; `None` while not searching.
    pub hashrate_hs: Option<f64>,
    pub accepted_shares: u64,
    pub stale_shares: u64,
    pub rejected_shares: u64,
    pub blocks: u64,
    pub height: Option<u64>,
    pub difficulty: Option<String>,
    pub share_difficulty: Option<String>,
    pub epoch: Option<u64>,
    pub network_hashrate_hs: Option<f64>,
    pub network_fraction: Option<f64>,
    /// Unpaid credits as the node reports them to the miner, in qubit.
    pub unpaid: Option<u64>,
    pub uptime_secs: u64,
    pub mining_secs: f64,
    /// Unix time of the last accepted share, 0 before the first.
    pub last_share_at: u64,
    pub last_event: Option<String>,
    pub dataset_secs: Option<f64>,
    pub version: Option<String>,
    pub pid: Option<u32>,
    /// The NVIDIA cards of the last `telemetry` event; empty without NVML.
    pub gpus: Vec<GpuStats>,
    /// Unix time of that event.
    pub telemetry_at: Option<u64>,
}

impl Default for MinerView {
    fn default() -> Self {
        Self {
            phase: MinerPhase::Stopped,
            phase_words: MinerPhase::Stopped.words(),
            backend: String::new(),
            address: String::new(),
            node: String::new(),
            devices: Vec::new(),
            attempt: 0,
            retry_in_ms: None,
            reason: None,
            reason_code: None,
            next_step: None,
            problem: None,
            hashrate_hs: None,
            accepted_shares: 0,
            stale_shares: 0,
            rejected_shares: 0,
            blocks: 0,
            height: None,
            difficulty: None,
            share_difficulty: None,
            epoch: None,
            network_hashrate_hs: None,
            network_fraction: None,
            unpaid: None,
            uptime_secs: 0,
            mining_secs: 0.0,
            last_share_at: 0,
            last_event: None,
            dataset_secs: None,
            version: None,
            pid: None,
            gpus: Vec::new(),
            telemetry_at: None,
        }
    }
}

fn text(v: &Value, max: usize) -> Option<String> {
    v.as_str().map(|s| crate::chain::clean_text(s, max))
}

impl MinerView {
    fn set_phase(&mut self, phase: MinerPhase) {
        self.phase = phase;
        self.phase_words = phase.words();
        if phase != MinerPhase::Mining {
            // There is no hashrate while the miner is not searching.
            self.hashrate_hs = None;
        }
        if matches!(phase, MinerPhase::Stopped | MinerPhase::Error) {
            // Readings of a miner that ended are not current.
            self.gpus.clear();
            self.telemetry_at = None;
        }
    }

    fn totals(&mut self, v: &Value) {
        if let Some(n) = v["accepted_shares"].as_u64() {
            self.accepted_shares = n;
        }
        if let Some(n) = v["stale_shares"].as_u64() {
            self.stale_shares = n;
        }
        if let Some(n) = v["rejected_shares"].as_u64() {
            self.rejected_shares = n;
        }
        if let Some(n) = v["blocks"].as_u64() {
            self.blocks = n;
        }
        if let Some(n) = v["uptime_secs"].as_u64() {
            self.uptime_secs = n;
        }
        if let Some(n) = v["mining_secs"].as_f64() {
            self.mining_secs = n;
        }
        if let Some(n) = v["last_share_at"].as_u64() {
            self.last_share_at = n;
        }
        if let Some(n) = v["height"].as_u64() {
            self.height = Some(n);
        }
    }

    /// Applies one line of the miner's standard output. A line that is not a
    /// JSON event of the documented schema changes nothing.
    pub fn apply_line(&mut self, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        match v["event"].as_str() {
            Some("started") => {
                self.version = text(&v["version"], 40);
                if let Some(b) = text(&v["backend"], 16) {
                    self.backend = b;
                }
                if let Some(n) = text(&v["node"], 200) {
                    self.node = n;
                }
            }
            Some("device") => {
                let backend = text(&v["backend"], 16).unwrap_or_default();
                let name = text(&v["name"], 80).unwrap_or_default();
                let label = match (backend.as_str(), v["threads"].as_u64()) {
                    ("cpu", Some(t)) => format!("CPU, {t} threads"),
                    ("cpu", None) => format!("CPU ({name})"),
                    _ => format!("{} {}", backend.to_uppercase(), name),
                };
                if !self.devices.contains(&label) {
                    self.devices.push(label);
                }
            }
            Some("state") => {
                let phase = match v["state"].as_str() {
                    Some("checking_node") => MinerPhase::CheckingNode,
                    Some("waiting_for_work") => MinerPhase::WaitingForWork,
                    Some("preparing_dataset") => MinerPhase::PreparingDataset,
                    Some("mining") => MinerPhase::Mining,
                    Some("paused") => MinerPhase::Paused,
                    Some("stopped") => MinerPhase::Stopped,
                    Some("error") => MinerPhase::Error,
                    _ => return,
                };
                self.set_phase(phase);
                self.attempt = v["attempt"].as_u64().unwrap_or(0);
                self.retry_in_ms = v["retry_in_ms"].as_u64();
                self.reason = text(&v["reason"], 300);
                self.reason_code = text(&v["code"], 60);
                self.next_step = self
                    .reason_code
                    .as_deref()
                    .map(|c| next_step(c).to_string());
                if phase == MinerPhase::Mining {
                    self.height = v["height"].as_u64();
                    self.difficulty = text(&v["difficulty"], 60);
                    self.share_difficulty = text(&v["share_difficulty"], 60);
                    self.epoch = v["epoch"].as_u64();
                    // A problem that did not end the miner is over once it mines.
                    if self.problem.as_ref().is_some_and(|p| !p.fatal) {
                        self.problem = None;
                    }
                }
                if phase == MinerPhase::PreparingDataset {
                    self.epoch = v["epoch"].as_u64();
                }
            }
            Some("dataset") => {
                self.dataset_secs = v["seconds"].as_f64();
            }
            Some("telemetry") => {
                let Some(list) = v["gpus"].as_array() else {
                    return;
                };
                self.gpus = list
                    .iter()
                    .take(MAX_GPUS)
                    .filter_map(GpuStats::from_json)
                    .collect();
                self.telemetry_at = Some(qubiqoin_core::now());
            }
            Some("hashrate") => {
                self.totals(&v);
                if self.phase == MinerPhase::Mining {
                    self.hashrate_hs = v["hashrate_hs"].as_f64().filter(|h| h.is_finite());
                }
                self.network_hashrate_hs = v["network_hashrate_hs"].as_f64();
                self.network_fraction = v["network_fraction"].as_f64();
                self.unpaid = v["unpaid"].as_u64();
            }
            Some("share") => {
                let height = v["height"].as_u64().unwrap_or(0);
                match v["result"].as_str() {
                    Some("accepted") => {
                        self.accepted_shares += 1;
                        self.last_share_at = qubiqoin_core::now();
                        self.last_event = Some(format!("Share accepted at height {height}"));
                    }
                    Some("stale") => {
                        self.stale_shares += 1;
                        self.last_event =
                            Some(format!("Share at height {height} came too late (stale)"));
                    }
                    Some("rejected") => {
                        self.rejected_shares += 1;
                        let why = text(&v["reason"], 200).unwrap_or_default();
                        self.last_event =
                            Some(format!("Share at height {height} was rejected: {why}"));
                    }
                    _ => {}
                }
            }
            Some("block") => {
                self.blocks += 1;
                let height = v["height"].as_u64().unwrap_or(0);
                self.last_event = Some(format!("Block {height} found"));
            }
            Some("error") => {
                let code = text(&v["code"], 60).unwrap_or_default();
                let fatal = v["fatal"].as_bool().unwrap_or(false);
                self.problem = Some(MinerProblem {
                    next_step: next_step(&code).to_string(),
                    message: text(&v["message"], 400).unwrap_or_default(),
                    code,
                    fatal,
                });
                if fatal {
                    self.set_phase(MinerPhase::Error);
                }
            }
            Some("stopped") => {
                self.totals(&v);
                if v["reason"].as_str() == Some("error") {
                    self.set_phase(MinerPhase::Error);
                } else {
                    self.set_phase(MinerPhase::Stopped);
                }
            }
            _ => {}
        }
    }
}

struct Inner {
    child: Option<Box<dyn ChildProc>>,
    wanted: bool,
    started: Option<Instant>,
}

pub struct Miner {
    launcher: Arc<dyn Launcher>,
    inner: Mutex<Inner>,
    view: Arc<Mutex<MinerView>>,
    stop_patience: Duration,
}

impl Miner {
    pub fn new(launcher: Arc<dyn Launcher>) -> Self {
        Self::with_patience(launcher, STOP_PATIENCE)
    }

    pub fn with_patience(launcher: Arc<dyn Launcher>, stop_patience: Duration) -> Self {
        Self {
            launcher,
            stop_patience,
            inner: Mutex::new(Inner {
                child: None,
                wanted: false,
                started: None,
            }),
            view: Arc::new(Mutex::new(MinerView::default())),
        }
    }

    fn running(inner: &mut Inner) -> bool {
        inner.child.as_mut().is_some_and(|c| c.exited().is_none())
    }

    pub fn is_running(&self) -> bool {
        Self::running(&mut self.inner.lock())
    }

    /// The owner pressed Start (or asked for mining to resume after a
    /// restart): nothing else ever calls this.
    pub fn start(&self, cfg: &MinerConfig) -> Result<(), String> {
        if !backend_ok(&cfg.backend) {
            return Err("Unknown mining device.".into());
        }
        // A miner that still runs is stopped first.
        let old = self.inner.lock().child.take();
        if let Some(mut c) = old {
            stop_politely(&mut *c, self.stop_patience);
        }
        std::fs::write(&cfg.address_file, format!("{}\n", cfg.address))
            .map_err(|e| format!("The payout address could not be written for the miner: {e}"))?;
        let mut inner = self.inner.lock();
        *self.view.lock() = MinerView {
            backend: cfg.backend.clone(),
            address: cfg.address.clone(),
            node: cfg.node_url.clone(),
            ..MinerView::default()
        };
        match self.launcher.launch(&cfg.program, &cfg.args()) {
            Ok(spawned) => {
                {
                    let mut v = self.view.lock();
                    v.set_phase(MinerPhase::Starting);
                    v.pid = Some(spawned.child.id());
                }
                if let Some(out) = spawned.stdout {
                    let view = self.view.clone();
                    read_lines(out, move |line| view.lock().apply_line(&line));
                }
                if let Some(err) = spawned.stderr {
                    // Human-readable progress goes to standard error; the
                    // state comes from the JSON events alone.
                    read_lines(err, |_| {});
                }
                inner.child = Some(spawned.child);
                inner.wanted = true;
                inner.started = Some(Instant::now());
                Ok(())
            }
            Err(e) => {
                inner.wanted = false;
                let mut v = self.view.lock();
                v.set_phase(MinerPhase::Error);
                v.problem = Some(MinerProblem {
                    code: "not_started".into(),
                    message: format!("The miner program could not be started: {e}"),
                    next_step: next_step("not_started").into(),
                    fatal: true,
                });
                Err(format!("The miner program could not be started: {e}"))
            }
        }
    }

    /// The owner pressed Stop, or the wallet quits. Answers when the miner
    /// has ended.
    pub fn stop(&self) -> StopOutcome {
        let child = {
            let mut inner = self.inner.lock();
            inner.wanted = false;
            inner.started = None;
            inner.child.take()
        };
        let Some(mut c) = child else {
            return StopOutcome::AlreadyGone;
        };
        self.view.lock().set_phase(MinerPhase::Stopping);
        let outcome = stop_politely(&mut *c, self.stop_patience);
        let mut v = self.view.lock();
        v.set_phase(MinerPhase::Stopped);
        v.pid = None;
        v.problem = None;
        v.reason = None;
        v.reason_code = None;
        v.next_step = None;
        outcome
    }

    /// `pause` or `resume` on the miner's standard input.
    pub fn send(&self, line: &str) -> bool {
        if !["pause", "resume"].contains(&line) {
            return false;
        }
        self.inner
            .lock()
            .child
            .as_mut()
            .is_some_and(|c| c.send_line(line))
    }

    /// Notices a miner that ended by itself. It is not started again: the
    /// page says why it stopped and the owner decides.
    pub fn tick(&self) {
        let mut inner = self.inner.lock();
        if !inner.wanted || Self::running(&mut inner) {
            return;
        }
        let code = inner.child.take().and_then(|mut c| c.exited());
        inner.wanted = false;
        inner.started = None;
        let mut v = self.view.lock();
        v.pid = None;
        if v.phase != MinerPhase::Error {
            v.set_phase(MinerPhase::Error);
        }
        if v.problem.as_ref().is_none_or(|p| !p.fatal) {
            v.problem = Some(MinerProblem {
                code: "exited".into(),
                message: format!(
                    "The miner ended by itself (exit code {}).",
                    code.unwrap_or(-1)
                ),
                next_step: next_step("exited").into(),
                fatal: true,
            });
        }
    }

    pub fn view(&self) -> MinerView {
        self.view.lock().clone()
    }
}

/// The devices `qubiqoin-miner --list-devices --json` reports, and the
/// conservative default the wallet proposes: a usable GPU if there is one,
/// otherwise the CPU at half its cores.
pub fn devices_from_json(text: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(text.trim())
        .map_err(|_| "The miner's device list could not be read.".to_string())?;
    let cpu_threads = v["cpu_threads"].as_u64().unwrap_or(0);
    let mut gpus = Vec::new();
    for g in v["gpus"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        gpus.push(serde_json::json!({
            "backend": text_of(&g["backend"], 16),
            "index": g["index"].as_u64().unwrap_or(0),
            "name": text_of(&g["name"], 80),
            "memory_mib": g["memory_mib"].as_u64(),
            "usable": g["usable"].as_bool().unwrap_or(false),
            "error": g["error"].as_str().map(|s| crate::chain::clean_text(s, 200)),
        }));
    }
    let usable_gpu = gpus.iter().any(|g| g["usable"].as_bool() == Some(true));
    let notes: Vec<String> = v["notes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|n| n.as_str().map(|s| crate::chain::clean_text(s, 200)))
        .collect();
    Ok(serde_json::json!({
        "cpu_threads": cpu_threads,
        "gpus": gpus,
        "notes": notes,
        "suggested": {
            "backend": if usable_gpu { "auto" } else { "cpu" },
            "max_cpu": 50,
            "why": if usable_gpu {
                "A usable graphics card was found: it mines much faster than the CPU."
            } else {
                "No usable graphics card was found: the CPU at half its cores."
            },
        },
    }))
}

fn text_of(v: &Value, max: usize) -> String {
    v.as_str()
        .map(|s| crate::chain::clean_text(s, max))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proc::testing::FakeLauncher;

    fn cfg(dir: &std::path::Path) -> MinerConfig {
        MinerConfig {
            program: PathBuf::from("qubiqoin-miner-fake"),
            node_url: "http://127.0.0.1:42701".into(),
            address_file: dir.join("miner-address.txt"),
            address: "dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk".into(),
            backend: "cpu".into(),
            max_cpu: 50,
            threads: 2,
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

    // Lines taken from docs/mining/README.md ("Real lines").
    const STARTED: &str = r#"{"address":"dqbq1qf4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4x56n2df4xs6x2exk","backend":"cpu","event":"started","network":"devnet","node":"http://127.0.0.1:59202","pid":47456,"version":"0.1.0"}"#;
    const DEVICE: &str = r#"{"backend":"cpu","event":"device","index":0,"memory_mib":null,"name":"32 logical cores","threads":2}"#;
    const CHECKING: &str =
        r#"{"attempt":0,"event":"state","node":"http://127.0.0.1:59202","state":"checking_node"}"#;
    const UNREACHABLE: &str = r#"{"attempt":2,"code":"node_unreachable","event":"state","reason":"the node cannot be reached: connection failed","retry_in_ms":2000,"state":"checking_node"}"#;
    const PREPARING: &str =
        r#"{"backend":"cpu","epoch":0,"event":"state","state":"preparing_dataset"}"#;
    const DATASET: &str = r#"{"backend":"cpu","dataset_bytes":8388608,"epoch":0,"event":"dataset","seconds":0.1317864}"#;
    const MINING: &str = r#"{"difficulty":"200","epoch":0,"event":"state","height":1,"job_id":1,"share_difficulty":"6","state":"mining"}"#;
    const SHARE: &str = r#"{"event":"share","hash":"ebfb15c9826d4dff87a1a949135ff4fe1d0662799297ac994603b84ad63205b4","height":1,"result":"accepted"}"#;
    const BLOCK: &str = r#"{"event":"block","hash":"28a0038a0e233cf1140d8e4bf4af07d32aa9baa595de7cd343c773b2ce666f7f","height":1}"#;
    const STALE: &str = r#"{"event":"share","height":1,"reason":"stale","result":"stale"}"#;
    const HASHRATE: &str = r#"{"accepted_shares":3,"blocks":1,"device":"CPU x2 threads","event":"hashrate","hashes":409600,"hashrate_hs":490902.2486103488,"height":1,"interval_hashes":409600,"interval_mining_secs":0.834382,"interval_secs":1.0007135,"last_share_at":0,"mining_secs":0.834382,"network_fraction":1.0,"network_hashrate_hs":1000.0,"rejected_shares":0,"stale_shares":1,"unpaid":0,"uptime_secs":1}"#;
    const WAITING: &str = r#"{"attempt":1,"code":"work_pays_another_address","event":"state","reason":"the node's work pays another address: refusing to mine it","retry_in_ms":1000,"state":"waiting_for_work"}"#;
    const FATAL: &str = r#"{"code":"no_usable_device","event":"error","fatal":true,"message":"no usable NVIDIA GPU found"}"#;
    const FALLBACK: &str = r#"{"code":"gpu_unavailable","event":"error","fallback":"cpu","fatal":false,"message":"no GPU could mine, using the CPU (--backend auto)"}"#;
    const STOPPED: &str = r#"{"accepted_shares":12,"blocks":2,"clean":true,"event":"stopped","hashes":24,"height":3,"last_share_at":1796346962,"mining_secs":0.178181,"reason":"stop","rejected_shares":0,"stale_shares":0,"uptime_secs":0}"#;

    #[test]
    fn the_miner_is_given_an_address_and_never_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let c = cfg(dir.path());
        let a = c.args();
        let joined = a.join(" ");
        assert!(joined.contains("--node http://127.0.0.1:42701"));
        assert!(joined.contains("--address-file"));
        assert!(joined.contains("--backend cpu"));
        assert!(joined.contains("--max-cpu 50"));
        assert!(joined.contains("--threads 2"));
        assert!(joined.contains("--json") && joined.contains("--stdin-control"));
        for forbidden in ["key", "phrase", "password", "seed", "secret"] {
            assert!(
                !joined.to_lowercase().contains(forbidden),
                "no argument may carry a {forbidden}"
            );
        }
        // The configuration has no field a secret could travel in.
        let launcher = FakeLauncher::obedient();
        let miner = Miner::with_patience(launcher.clone(), Duration::from_millis(200));
        miner.start(&c).unwrap();
        let file = std::fs::read_to_string(&c.address_file).unwrap();
        assert_eq!(
            file.trim(),
            c.address,
            "the file holds the address and nothing else"
        );
    }

    #[test]
    fn the_state_follows_the_miners_own_events() {
        let mut v = MinerView::default();
        assert_eq!(v.phase, MinerPhase::Stopped);
        v.apply_line(STARTED);
        v.apply_line(DEVICE);
        assert_eq!(v.version.as_deref(), Some("0.1.0"));
        assert_eq!(v.devices, ["CPU, 2 threads"]);
        v.apply_line(CHECKING);
        assert_eq!(v.phase, MinerPhase::CheckingNode);
        assert_eq!(v.phase_words, "Checking network");
        assert!(v.hashrate_hs.is_none());
        v.apply_line(UNREACHABLE);
        assert_eq!(v.attempt, 2);
        assert_eq!(v.retry_in_ms, Some(2000));
        assert_eq!(v.reason_code.as_deref(), Some("node_unreachable"));
        assert!(v.next_step.as_deref().unwrap().contains("Nothing to do"));
        v.apply_line(PREPARING);
        assert_eq!(v.phase, MinerPhase::PreparingDataset);
        assert_eq!(v.phase_words, "Preparing mining data");
        v.apply_line(DATASET);
        assert!(v.dataset_secs.unwrap() > 0.1);
        v.apply_line(MINING);
        assert_eq!(v.phase, MinerPhase::Mining);
        assert_eq!(v.height, Some(1));
        assert_eq!(v.difficulty.as_deref(), Some("200"));
        assert!(v.reason.is_none() && v.next_step.is_none());
        assert!(
            v.hashrate_hs.is_none(),
            "no hashrate before the first report"
        );
        v.apply_line(SHARE);
        v.apply_line(BLOCK);
        v.apply_line(STALE);
        assert_eq!((v.accepted_shares, v.stale_shares, v.blocks), (1, 1, 1));
        assert!(v.last_event.as_deref().unwrap().contains("stale"));
        v.apply_line(HASHRATE);
        assert!((v.hashrate_hs.unwrap() - 490_902.25).abs() < 1.0);
        assert_eq!(v.accepted_shares, 3, "the miner's totals win");
        assert_eq!(v.network_hashrate_hs, Some(1000.0));
        assert_eq!(v.unpaid, Some(0));
        v.apply_line(WAITING);
        assert_eq!(v.phase, MinerPhase::WaitingForWork);
        assert!(
            v.hashrate_hs.is_none(),
            "no hashrate while it is not searching"
        );
        assert!(v.next_step.as_deref().unwrap().contains("refused"));
        v.apply_line(STOPPED);
        assert_eq!(v.phase, MinerPhase::Stopped);
        assert_eq!((v.accepted_shares, v.blocks), (12, 2));
    }

    // A line the miner wrote on the machine of docs/mining/README.md.
    const TELEMETRY: &str = r#"{"event":"telemetry","gpus":[{"clock_mem_mhz":10501,"clock_sm_mhz":2655,"cuda_index":0,"fan_percent":37,"index":0,"memory_total_mib":24564,"memory_used_mib":4676,"mining":true,"name":"NVIDIA GeForce RTX 4090","pci_bus_id":"00000000:01:00.0","power_limit_w":450.0,"power_w":199.5,"temperature_c":63,"utilization_gpu_percent":99,"utilization_mem_percent":32}],"source":"nvml"}"#;

    #[test]
    fn gpu_telemetry_is_read_bounded_and_dropped_when_the_miner_ends() {
        let mut v = MinerView::default();
        assert!(
            v.gpus.is_empty() && v.telemetry_at.is_none(),
            "absent until reported"
        );
        v.apply_line(MINING);
        v.apply_line(TELEMETRY);
        assert_eq!(v.gpus.len(), 1);
        let g = &v.gpus[0];
        assert_eq!(g.name, "NVIDIA GeForce RTX 4090");
        assert_eq!(g.pci_bus_id.as_deref(), Some("00000000:01:00.0"));
        assert_eq!((g.mining, g.cuda_index), (Some(true), Some(0)));
        assert_eq!(g.temperature_c, Some(63));
        assert_eq!((g.power_w, g.power_limit_w), (Some(199.5), Some(450.0)));
        assert_eq!(g.fan_percent, Some(37));
        assert_eq!(
            (g.clock_sm_mhz, g.clock_mem_mhz),
            (Some(2655), Some(10_501))
        );
        assert_eq!(g.utilization_gpu_percent, Some(99));
        assert_eq!(
            (g.memory_used_mib, g.memory_total_mib),
            (Some(4676), Some(24_564))
        );
        assert!(v.telemetry_at.is_some());
        // Garbage is no reading; a card without an index is no card.
        let junk = serde_json::json!({"event": "telemetry", "gpus": [
            {"index": 1, "name": "bad\u{1b}card", "temperature_c": 4_294_967_295u64, "power_w": -5.0,
             "fan_percent": 255, "utilization_gpu_percent": 101, "memory_used_mib": 9, "memory_total_mib": 2,
             "mining": "yes", "power_limit_w": "450"},
            {"name": "no index"},
        ]});
        v.apply_line(&junk.to_string());
        assert_eq!(v.gpus.len(), 1);
        let g = &v.gpus[0];
        assert_eq!(g.name, "badcard");
        assert_eq!(
            (
                g.temperature_c,
                g.power_w,
                g.power_limit_w,
                g.fan_percent,
                g.utilization_gpu_percent
            ),
            (None, None, None, None, None)
        );
        assert_eq!(
            (g.memory_used_mib, g.memory_total_mib, g.mining),
            (None, None, None)
        );
        // At most MAX_GPUS cards are kept.
        let many: Vec<_> = (0..40)
            .map(|i| serde_json::json!({"index": i, "name": "x"}))
            .collect();
        v.apply_line(&serde_json::json!({"event": "telemetry", "gpus": many}).to_string());
        assert_eq!(v.gpus.len(), MAX_GPUS);
        // A telemetry event without cards leaves what was there.
        v.apply_line(r#"{"event":"telemetry"}"#);
        assert_eq!(v.gpus.len(), MAX_GPUS);
        // Once the miner has ended its readings are not shown as current.
        v.apply_line(STOPPED);
        assert!(v.gpus.is_empty() && v.telemetry_at.is_none());
        v.apply_line(TELEMETRY);
        v.apply_line(FATAL);
        assert!(v.gpus.is_empty());
    }

    #[test]
    fn a_fatal_error_is_an_error_with_a_next_step_and_a_fallback_is_not() {
        let mut v = MinerView::default();
        v.apply_line(CHECKING);
        v.apply_line(FALLBACK);
        assert_eq!(v.phase, MinerPhase::CheckingNode, "the miner carries on");
        let p = v.problem.clone().unwrap();
        assert!(!p.fatal);
        assert!(p.next_step.contains("CPU"));
        v.apply_line(MINING);
        assert!(v.problem.is_none(), "over once it mines");
        v.apply_line(FATAL);
        assert_eq!(v.phase, MinerPhase::Error);
        let p = v.problem.clone().unwrap();
        assert!(p.fatal);
        assert_eq!(p.code, "no_usable_device");
        assert!(p.next_step.contains("Choose another device"));
        assert!(v.hashrate_hs.is_none());
    }

    #[test]
    fn lines_that_are_not_events_change_nothing() {
        let mut v = MinerView::default();
        v.apply_line(MINING);
        let before = format!("{v:?}");
        for junk in [
            "",
            "not json",
            "{}",
            r#"{"event":"state","state":"flying"}"#,
            r#"{"event":"unknown"}"#,
            r#"[1,2,3]"#,
        ] {
            v.apply_line(junk);
        }
        assert_eq!(format!("{v:?}"), before);
        // Text from the node is bounded and has no control characters.
        v.apply_line(
            &serde_json::json!({"event":"share","result":"rejected","height":2,
                "reason": format!("bad\u{1b}[31m{}", "x".repeat(900))})
            .to_string(),
        );
        let last = v.last_event.unwrap();
        assert!(!last.contains('\u{1b}'));
        assert!(last.len() < 300);
    }

    #[test]
    fn every_state_has_words_and_every_code_a_next_step() {
        for p in [
            MinerPhase::Stopped,
            MinerPhase::Starting,
            MinerPhase::CheckingNode,
            MinerPhase::WaitingForWork,
            MinerPhase::PreparingDataset,
            MinerPhase::Mining,
            MinerPhase::Paused,
            MinerPhase::Stopping,
            MinerPhase::Error,
        ] {
            assert!(!p.words().is_empty());
        }
        for code in [
            "bad_address",
            "bad_node_url",
            "no_usable_device",
            "mining_failed",
            "gpu_unavailable",
            "gpu_failed",
            "submit_failed",
            "epoch_out_of_order",
            "work_pays_another_address",
            "malformed_template",
            "inconsistent_template",
            "wrong_network",
            "implausible_height",
            "node_unreachable",
            "something_new",
        ] {
            assert!(next_step(code).ends_with('.'), "{code}");
        }
    }

    #[test]
    fn start_follow_and_stop_with_a_fake_process() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let miner = Miner::with_patience(launcher.clone(), Duration::from_millis(300));
        assert_eq!(miner.view().phase, MinerPhase::Stopped);
        assert!(!miner.is_running());
        miner.start(&cfg(dir.path())).unwrap();
        assert!(miner.is_running());
        assert_eq!(miner.view().phase, MinerPhase::Starting);
        {
            let l = launcher.launched.lock();
            l[0].say(STARTED);
            l[0].say(CHECKING);
            l[0].say(PREPARING);
            l[0].say(MINING);
            l[0].say(SHARE);
        }
        assert!(wait_for(|| miner.view().accepted_shares == 1));
        assert_eq!(miner.view().phase, MinerPhase::Mining);
        assert!(miner.send("pause"));
        assert!(!miner.send("rm -rf"), "only pause and resume are passed on");
        assert_eq!(miner.stop(), StopOutcome::Clean);
        let l = launcher.launched.lock();
        assert_eq!(l[0].state.lock().lines, ["pause", "stop"]);
        assert!(!l[0].state.lock().killed);
        drop(l);
        let v = miner.view();
        assert_eq!(v.phase, MinerPhase::Stopped);
        assert!(v.hashrate_hs.is_none());
        assert!(!miner.is_running());
        assert_eq!(miner.stop(), StopOutcome::AlreadyGone);
    }

    #[test]
    fn a_miner_that_ignores_stop_is_killed_as_the_last_resort() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = Arc::new(FakeLauncher::default());
        let miner = Miner::with_patience(launcher.clone(), Duration::from_millis(80));
        miner.start(&cfg(dir.path())).unwrap();
        assert_eq!(miner.stop(), StopOutcome::Killed);
        let l = launcher.launched.lock();
        assert_eq!(l[0].state.lock().lines, ["stop"]);
        assert!(l[0].state.lock().killed);
    }

    #[test]
    fn a_miner_that_ends_by_itself_is_an_error_and_is_not_started_again() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let miner = Miner::with_patience(launcher.clone(), Duration::from_millis(200));
        miner.start(&cfg(dir.path())).unwrap();
        launcher.launched.lock()[0].exit(1);
        miner.tick();
        let v = miner.view();
        assert_eq!(v.phase, MinerPhase::Error);
        let p = v.problem.unwrap();
        assert_eq!(p.code, "exited");
        assert!(p.message.contains("exit code 1"));
        miner.tick();
        miner.tick();
        assert_eq!(launcher.count(), 1, "mining never starts by itself");
    }

    #[test]
    fn a_program_that_cannot_start_is_said_so() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = Arc::new(FakeLauncher::default());
        *launcher.fail.lock() = true;
        let miner = Miner::new(launcher);
        let e = miner.start(&cfg(dir.path())).unwrap_err();
        assert!(e.contains("could not be started"));
        assert_eq!(miner.view().phase, MinerPhase::Error);
        let mut bad = cfg(dir.path());
        bad.backend = "quantum".into();
        assert!(miner.start(&bad).is_err());
    }

    #[test]
    fn the_default_device_is_conservative() {
        // Output of `qubiqoin-miner --list-devices --json` from docs/mining/README.md.
        let with_gpu = r#"{"cpu_threads":32,"gpus":[{"backend":"cuda","error":null,"index":0,"memory_mib":24563,"name":"NVIDIA GeForce RTX 4090","usable":true},{"backend":"opencl","error":null,"index":1,"memory_mib":30207,"name":"Intel(R) UHD Graphics 770","usable":true}],"notes":[]}"#;
        let v = devices_from_json(with_gpu).unwrap();
        assert_eq!(v["cpu_threads"], 32);
        assert_eq!(v["gpus"].as_array().unwrap().len(), 2);
        assert_eq!(v["suggested"]["backend"], "auto");
        let none = r#"{"cpu_threads":8,"gpus":[{"backend":"cuda","error":"driver too old","index":0,"memory_mib":2048,"name":"Old card","usable":false}],"notes":["n"]}"#;
        let v = devices_from_json(none).unwrap();
        assert_eq!(v["suggested"]["backend"], "cpu");
        assert_eq!(v["suggested"]["max_cpu"], 50);
        assert_eq!(v["gpus"][0]["error"], "driver too old");
        assert!(devices_from_json("CPU: 32 logical cores").is_err());
    }
}
