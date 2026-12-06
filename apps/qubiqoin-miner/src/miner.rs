// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `main`,
// `mine_round`, the status thread); see NOTICE.

//! The mining loop.
//!
//! ```text
//!   checking_node      no answer from the node (retried with growing waits)
//!        |  the node answers
//!        |---------------------> waiting_for_work   the answer is not work
//!        |  with a template      (retried)          this miner accepts
//!        |  that verifies               |
//!        v                              | a template that verifies
//!   preparing_dataset  <----------------+
//!        |  (only when the epoch's dataset is not built yet)
//!        v
//!     mining  <----> paused        `pause` / `resume` on standard input
//!        |
//!        | a solution: submit it, ask for new work
//!        | a new tip, or an old template: take the new work
//!        | the node stops answering: back to checking_node
//!        v
//!     stopped                      `stop` on standard input
//! ```
//!
//! A round searches one verified job against the share target until a
//! solution is found, the node has new work (a new tip, or a newer template
//! once the current one is older than [`TEMPLATE_MAX_AGE`]), or the miner is
//! asked to stop or pause. Every solution is submitted: the node decides
//! whether it is a share or a block.

use crate::cli::{self, Args, Backend};
use crate::control::{self, OnDevice};
use crate::engine::{self, Engine};
use crate::events::{Output, State, fmt_qbq, fmt_rate};
use crate::node::{NetView, Node, NodeError, Submission, clean};
use crate::telemetry::{self, InUse};
use crate::work::{Chain, Work, verify_template};
use qubiqoin_pow::Cache;
use qubiqoin_pow::cpu::{self, Job};
use serde_json::json;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often a running round asks the node whether the tip moved on.
pub const TIP_POLL: Duration = Duration::from_secs(2);

/// How old a template may get before a newer one for the same tip replaces
/// it (new transactions and shares reach the next block this way).
pub const TEMPLATE_MAX_AGE: Duration = Duration::from_secs(30);

/// Waits between attempts while the node gives no usable work: 1, 2, 4, 8
/// and then 15 seconds.
const BACKOFF_SECS: [u64; 5] = [1, 2, 4, 8, 15];

/// Waits before a solution is sent again to a node that answered "not now"
/// (HTTP 429 or 503), in milliseconds.
const SUBMIT_RETRY_MS: [u64; 3] = [500, 1000, 2000];

/// Exit status for a command line the miner cannot use (as clap's).
const EXIT_USAGE: u8 = 2;

/// Counters shared by the mining loop and the reporter.
#[derive(Default)]
pub struct Shared {
    hashes: AtomicU64,
    /// Microseconds spent searching. The hashrate is hashes over this time,
    /// never over time spent waiting or preparing.
    mining_micros: AtomicU64,
    /// Submissions the node accepted (shares and blocks).
    accepted: AtomicU64,
    blocks: AtomicU64,
    stale: AtomicU64,
    rejected: AtomicU64,
    height: AtomicU64,
    /// When the node last accepted a share or block (Unix seconds; 0: not yet).
    last_share: AtomicU64,
}

impl Shared {
    fn add(&self, hashes: u64, time: Duration) {
        self.hashes.fetch_add(hashes, Ordering::Relaxed);
        self.mining_micros
            .fetch_add(time.as_micros() as u64, Ordering::Relaxed);
    }
    fn totals(&self, started: Instant) -> serde_json::Value {
        json!({
            "hashes": self.hashes.load(Ordering::Relaxed),
            "mining_secs": self.mining_micros.load(Ordering::Relaxed) as f64 / 1e6,
            "uptime_secs": started.elapsed().as_secs(),
            "height": self.height.load(Ordering::Relaxed),
            "accepted_shares": self.accepted.load(Ordering::Relaxed),
            "stale_shares": self.stale.load(Ordering::Relaxed),
            "rejected_shares": self.rejected.load(Ordering::Relaxed),
            "blocks": self.blocks.load(Ordering::Relaxed),
            "last_share_at": self.last_share.load(Ordering::Relaxed),
        })
    }
}

fn unix_now() -> u64 {
    qubiqoin_core::now()
}

/// The waits between attempts, and how many were made.
#[derive(Default)]
struct Backoff {
    attempt: u32,
}

impl Backoff {
    /// (number of this attempt, how long to wait before the next).
    fn next(&mut self) -> (u32, Duration) {
        let i = (self.attempt as usize).min(BACKOFF_SECS.len() - 1);
        self.attempt = self.attempt.saturating_add(1);
        let secs = BACKOFF_SECS.get(i).copied().unwrap_or(15);
        (self.attempt, Duration::from_secs(secs))
    }
    fn reset(&mut self) {
        self.attempt = 0;
    }
}

/// How a round ended.
enum RoundEnd {
    /// A nonce that meets the share target.
    Found(u64),
    /// The node has newer work; here it is, verified.
    NewWork(Box<Work>),
    /// The miner was asked to stop or pause.
    Interrupted,
}

/// Asks the node, at most every [`TIP_POLL`], whether a running round
/// should give way to newer work.
struct Refresher<'a> {
    node: &'a Node,
    chain: &'a Chain,
    work: &'a Work,
    started: Instant,
    last: Instant,
}

impl<'a> Refresher<'a> {
    fn new(node: &'a Node, chain: &'a Chain, work: &'a Work) -> Self {
        let now = Instant::now();
        Self {
            node,
            chain,
            work,
            started: now,
            last: now,
        }
    }

    fn poll(&mut self) -> Option<Work> {
        if self.last.elapsed() < TIP_POLL {
            return None;
        }
        self.last = Instant::now();
        // A node that does not answer, or answers with something this miner
        // refuses, does not end the round: the job at hand stays valid work.
        let v = self.node.template().ok()?;
        let w = verify_template(&v, self.chain, unix_now()).ok()?;
        replaces(self.work, &w, self.started.elapsed()).then_some(w)
    }
}

/// Whether `new` replaces `current` after `age` of mining: at once when the
/// tip moved on, and for the same tip once the template is old.
fn replaces(current: &Work, new: &Work, age: Duration) -> bool {
    let new_tip = new.height != current.height || new.header.prev != current.header.prev;
    new_tip || (age >= TEMPLATE_MAX_AGE && new.pow_hash != current.pow_hash)
}

/// Searches one job until a solution, newer work or an interruption.
fn search(
    engine: &mut Engine,
    job: &Job,
    cache: &Cache,
    shared: &Shared,
    mut refresher: Refresher<'_>,
    batch: Option<u32>,
) -> Result<RoundEnd, String> {
    let _ = (cache, batch);
    match engine {
        Engine::Cpu { threads, dataset } => {
            let ds = dataset
                .clone()
                .ok_or_else(|| "the dataset is not prepared".to_string())?;
            let stop = Arc::new(AtomicBool::new(false));
            let hashes = Arc::new(AtomicU64::new(0));
            let (st, hs, j, th) = (stop.clone(), hashes.clone(), *job, *threads);
            let worker = std::thread::spawn(move || cpu::mine(ds, j, th, st, hs));
            let mut seen = 0u64;
            let mut tick = Instant::now();
            let account = |seen: &mut u64, tick: &mut Instant| {
                let h = hashes.load(Ordering::Relaxed);
                shared.add(h.saturating_sub(*seen), tick.elapsed());
                *seen = h;
                *tick = Instant::now();
            };
            let mut end = RoundEnd::Interrupted;
            let began = Instant::now();
            loop {
                // Short steps at first (a devnet share is found in
                // microseconds), longer ones once the round lasts.
                std::thread::sleep(if began.elapsed() < Duration::from_millis(100) {
                    Duration::from_millis(2)
                } else {
                    Duration::from_millis(50)
                });
                account(&mut seen, &mut tick);
                if worker.is_finished() {
                    break;
                }
                if control::stopping() || control::paused() {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                if let Some(w) = refresher.poll() {
                    stop.store(true, Ordering::Relaxed);
                    end = RoundEnd::NewWork(Box::new(w));
                    break;
                }
            }
            let solution = worker
                .join()
                .map_err(|_| "the CPU mining thread failed".to_string())?;
            account(&mut seen, &mut tick);
            // A solution found in the same moment is still submitted.
            Ok(match solution {
                Some(s) => RoundEnd::Found(s.nonce),
                None => end,
            })
        }
        #[cfg(feature = "cuda")]
        Engine::Cuda(miners) => {
            let mut nonce = job.start_nonce;
            let mut b = batch.unwrap_or(1 << 22);
            loop {
                for (i, m) in miners.iter_mut().enumerate() {
                    let j = Job {
                        start_nonce: nonce.wrapping_add((i as u64) << 40),
                        ..*job
                    };
                    let t = Instant::now();
                    let found = {
                        let _busy = OnDevice::enter();
                        m.search_verified(&j, b, cache).map_err(|e| {
                            format!("CUDA {} ({}): {e}", m.info.ordinal, m.info.name)
                        })?
                    };
                    let took = t.elapsed();
                    // The kernel hashes the whole launch, solution or not.
                    shared.add(u64::from(b), took);
                    if let Some(s) = found {
                        return Ok(RoundEnd::Found(s.nonce));
                    }
                    // Asked to stop: the launch has ended, nothing runs on the card.
                    if control::stopping() || control::paused() {
                        return Ok(RoundEnd::Interrupted);
                    }
                    // Keep each launch near 100 ms for responsiveness.
                    if batch.is_none() {
                        let ms = took.as_millis();
                        if ms < 60 && b < 1 << 28 {
                            b *= 2;
                        } else if ms > 200 && b > 1 << 16 {
                            b /= 2;
                        }
                    }
                }
                nonce = nonce.wrapping_add(u64::from(b));
                if let Some(w) = refresher.poll() {
                    return Ok(RoundEnd::NewWork(Box::new(w)));
                }
            }
        }
        #[cfg(feature = "opencl")]
        Engine::Opencl(miners) => {
            let mut nonce = job.start_nonce;
            let b = batch.unwrap_or(1 << 21);
            loop {
                for (i, m) in miners.iter_mut().enumerate() {
                    let j = Job {
                        start_nonce: nonce.wrapping_add((i as u64) << 40),
                        ..*job
                    };
                    let t = Instant::now();
                    let found = {
                        let _busy = OnDevice::enter();
                        m.search_verified(&j, b, cache)
                            .map_err(|e| format!("OpenCL {} ({}): {e}", m.index, m.name))?
                    };
                    shared.add(u64::from(b), t.elapsed());
                    if let Some(s) = found {
                        return Ok(RoundEnd::Found(s.nonce));
                    }
                    if control::stopping() || control::paused() {
                        return Ok(RoundEnd::Interrupted);
                    }
                }
                nonce = nonce.wrapping_add(u64::from(b));
                if let Some(w) = refresher.poll() {
                    return Ok(RoundEnd::NewWork(Box::new(w)));
                }
            }
        }
    }
}

/// Everything the loop needs that does not change.
struct Run<'a> {
    args: &'a Args,
    out: &'a Output,
    node: &'a Node,
    chain: &'a Chain,
    shared: &'a Shared,
    /// The cards the engine mines on, for the GPU telemetry.
    in_use: Arc<Mutex<InUse>>,
}

impl Run<'_> {
    /// Announces the engine's devices.
    fn announce_devices(&self, engine: &Engine) {
        for d in engine.devices() {
            self.out.event("device", d.to_json(), "");
        }
        if let Ok(mut u) = self.in_use.lock() {
            *u = engine.in_use();
        }
    }

    /// After a GPU failure: with `--backend auto` the miner continues on the
    /// CPU and says so; with an explicit GPU backend the failure ends it.
    fn fall_back(&self, engine: &mut Engine, failure: String) -> Result<(), String> {
        if !engine.is_gpu() || self.args.backend != Backend::Auto {
            return Err(failure);
        }
        self.out.error(
            false,
            "gpu_failed",
            &format!("{failure}; continuing on the CPU (--backend auto)"),
            json!({ "fallback": "cpu" }),
        );
        {
            // The GPU engine is released in order before the CPU takes over.
            let _busy = OnDevice::enter();
            *engine = Engine::cpu(self.args.cpu_threads());
        }
        self.announce_devices(engine);
        Ok(())
    }

    /// One attempt to get verified work. `None` after it announced why
    /// there is none and waited.
    fn fetch_work(&self, backoff: &mut Backoff) -> Option<Work> {
        let (code, reason, state) = match self.node.template() {
            Ok(v) => match verify_template(&v, self.chain, unix_now()) {
                Ok(work) => return Some(work),
                Err(refusal) => {
                    // Work this miner must not or cannot mine. It is never
                    // mined; the node is asked again later.
                    let text = refusal.to_string();
                    self.out.error(false, refusal.code(), &text, json!({}));
                    (refusal.code(), text, State::WaitingForWork)
                }
            },
            Err(e @ NodeError::Status { .. }) => {
                ("node_error", e.to_string(), State::WaitingForWork)
            }
            Err(e) => ("node_unreachable", e.to_string(), State::CheckingNode),
        };
        let (attempt, wait) = backoff.next();
        self.out.enter(
            state,
            json!({
                "attempt": attempt,
                "retry_in_ms": wait.as_millis() as u64,
                "code": code,
                "reason": reason,
            }),
            &format!(
                "{}: {reason} (attempt {attempt}, next in {} s)",
                if state == State::CheckingNode {
                    "waiting for node"
                } else {
                    "waiting for work"
                },
                wait.as_secs()
            ),
        );
        control::sleep(wait);
        None
    }

    fn submit(&self, work: &Work, nonce: u64) {
        let s = self.shared;
        // A node that answers "not now" has decided nothing about the
        // solution: it is sent again, a few times, before it is given up.
        let mut answer = self.node.submit(&work.job_id, nonce);
        for wait in SUBMIT_RETRY_MS {
            if !matches!(answer, Ok(Submission::Busy(_))) || control::stopping() {
                break;
            }
            control::sleep(Duration::from_millis(wait));
            answer = self.node.submit(&work.job_id, nonce);
        }
        match answer {
            Ok(Submission::Busy(reason)) => self.out.error(
                false,
                "submit_failed",
                &format!("the node could not take the solution: {reason}"),
                json!({}),
            ),
            Ok(Submission::Accepted { block, hash }) => {
                s.accepted.fetch_add(1, Ordering::Relaxed);
                s.last_share.store(unix_now(), Ordering::Relaxed);
                if block {
                    s.blocks.fetch_add(1, Ordering::Relaxed);
                    self.out.event(
                        "block",
                        json!({ "height": work.height, "hash": hash }),
                        &format!("BLOCK FOUND at height {} ({hash})", work.height),
                    );
                } else {
                    self.out.event(
                        "share",
                        json!({ "result": "accepted", "height": work.height, "hash": hash }),
                        "",
                    );
                }
            }
            Ok(Submission::Stale(reason)) => {
                s.stale.fetch_add(1, Ordering::Relaxed);
                self.out.event(
                    "share",
                    json!({ "result": "stale", "reason": reason, "height": work.height }),
                    &format!("share was stale: {reason}"),
                );
            }
            Ok(Submission::Rejected(reason)) => {
                s.rejected.fetch_add(1, Ordering::Relaxed);
                self.out.event(
                    "share",
                    json!({ "result": "rejected", "reason": reason, "height": work.height }),
                    &format!("share not accepted: {reason}"),
                );
            }
            // The solution is lost; the miner is not.
            Err(e) => self.out.error(
                false,
                "submit_failed",
                &format!("submit failed: {e}"),
                json!({}),
            ),
        }
    }

    /// Mines until asked to stop. `Err` is a fatal error.
    fn mine(&self, engine: &mut Engine) -> Result<(), String> {
        let pow = &self.chain.params.pow;
        let mut cache: Option<Arc<Cache>> = None;
        // The epoch the engine's dataset is for.
        let mut prepared: Option<u64> = None;
        let mut backoff = Backoff::default();
        let mut carried: Option<Work> = None;
        self.out.enter(
            State::CheckingNode,
            json!({ "attempt": 0, "node": self.node.base() }),
            &format!("checking node {} ...", self.node.base()),
        );
        loop {
            if control::stopping() {
                return Ok(());
            }
            if control::paused() {
                if self.out.state() != Some(State::Paused) {
                    self.out.enter(State::Paused, json!({}), "paused");
                }
                carried = None;
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let work = match carried.take() {
                Some(w) => w,
                None => match self.fetch_work(&mut backoff) {
                    Some(w) => w,
                    None => continue,
                },
            };
            backoff.reset();
            // Epochs only move forward, one at a time: anything else is not
            // the chain we mine.
            if let Some(c) = &cache
                && (work.epoch < c.epoch || work.epoch > c.epoch + 1)
            {
                let reason = format!(
                    "the node's work is for epoch {} while mining epoch {}: ignoring it",
                    work.epoch, c.epoch
                );
                self.out
                    .error(false, "epoch_out_of_order", &reason, json!({}));
                self.out.enter(
                    State::WaitingForWork,
                    json!({ "attempt": 1, "retry_in_ms": 5000, "code": "epoch_out_of_order", "reason": reason }),
                    "",
                );
                control::sleep(Duration::from_secs(5));
                continue;
            }
            self.shared.height.store(work.height, Ordering::Relaxed);
            if prepared != Some(work.epoch) {
                self.out.enter(
                    State::PreparingDataset,
                    json!({ "epoch": work.epoch, "backend": engine.backend() }),
                    &format!("preparing epoch {} ...", work.epoch),
                );
                let t = Instant::now();
                let c = match &cache {
                    Some(c) if c.epoch == work.epoch => c.clone(),
                    _ => Arc::new(Cache::new(pow, &self.chain.genesis_hash, work.epoch)),
                };
                cache = Some(c.clone());
                // Asked to stop while the cache was being built: no dataset
                // is started.
                if control::stopping() {
                    return Ok(());
                }
                loop {
                    let result = if engine.is_gpu() {
                        let _busy = OnDevice::enter();
                        engine.prepare(pow, &c)
                    } else {
                        engine.prepare(pow, &c)
                    };
                    match result {
                        Ok(()) => break,
                        Err(e) => self.fall_back(engine, format!("dataset: {e}"))?,
                    }
                }
                prepared = Some(work.epoch);
                let secs = t.elapsed().as_secs_f64();
                self.out.event(
                    "dataset",
                    json!({
                        "epoch": work.epoch,
                        "backend": engine.backend(),
                        "seconds": secs,
                        "dataset_bytes": pow.dataset_items(work.epoch) * 64,
                    }),
                    &format!("epoch {} ready in {secs:.1}s", work.epoch),
                );
                // Asked to stop while the dataset was being built: no search
                // is started.
                if control::stopping() {
                    return Ok(());
                }
            }
            let Some(c) = cache.clone() else {
                return Err("no cache for the epoch".into());
            };
            self.out.enter(
                State::Mining,
                json!({
                    "height": work.height,
                    "difficulty": work.difficulty.to_string(),
                    "share_difficulty": work.share_difficulty.to_string(),
                    "epoch": work.epoch,
                    "job_id": work.job_id,
                }),
                "",
            );
            let job = Job {
                header: qubiqoin_pow::header_words(&work.pow_hash),
                target: qubiqoin_pow::target_from_difficulty(work.share_difficulty),
                start_nonce: rand::random::<u64>() & !0xffff_ffff,
            };
            let refresher = Refresher::new(self.node, self.chain, &work);
            match search(engine, &job, &c, self.shared, refresher, self.args.batch) {
                Ok(RoundEnd::Found(nonce)) => self.submit(&work, nonce),
                Ok(RoundEnd::NewWork(w)) => carried = Some(*w),
                Ok(RoundEnd::Interrupted) => {}
                Err(e) => {
                    self.fall_back(engine, e)?;
                    // The CPU needs its own dataset.
                    prepared = None;
                }
            }
        }
    }
}

/// Writes a hashrate report every `interval` for the time spent searching.
fn report(
    out: Arc<Output>,
    shared: Arc<Shared>,
    net: Arc<Mutex<Option<NetView>>>,
    started: Instant,
    interval: Duration,
    device: String,
) {
    std::thread::spawn(move || {
        let mut last_hashes = 0u64;
        let mut last_micros = 0u64;
        let mut last = Instant::now();
        loop {
            std::thread::sleep(interval);
            let hashes = shared.hashes.load(Ordering::Relaxed);
            let micros = shared.mining_micros.load(Ordering::Relaxed);
            let (dh, dt) = (
                hashes.saturating_sub(last_hashes),
                micros.saturating_sub(last_micros),
            );
            let wall = last.elapsed().as_secs_f64();
            last_hashes = hashes;
            last_micros = micros;
            last = Instant::now();
            // No search in this interval (waiting, preparing, paused), or
            // none that counted a hash (rounds that end within the first
            // few nonces, as on a development network): there is no
            // hashrate to report, and none is made up.
            if dt < 1_000 || dh == 0 {
                continue;
            }
            let rate = dh as f64 / (dt as f64 / 1e6);
            let view = net.lock().map(|v| *v).unwrap_or(None).unwrap_or_default();
            let fraction = view
                .hashrate
                .map(|h| h.max(rate))
                .filter(|total| *total > 0.0)
                .map(|total| (rate / total).clamp(0.0, 1.0));
            let mut fields = shared.totals(started);
            if let Some(obj) = fields.as_object_mut() {
                obj.insert("hashrate_hs".into(), json!(rate));
                obj.insert("interval_secs".into(), json!(wall));
                obj.insert("interval_mining_secs".into(), json!(dt as f64 / 1e6));
                obj.insert("interval_hashes".into(), json!(dh));
                obj.insert("device".into(), json!(device));
                obj.insert("network_hashrate_hs".into(), json!(view.hashrate));
                obj.insert("network_fraction".into(), json!(fraction));
                obj.insert("unpaid".into(), json!(view.unpaid));
            }
            let human = format!(
                "[{device}] {} | height {} | shares {} | blocks {} | stale {} | rejected {}{}{}",
                fmt_rate(rate),
                shared.height.load(Ordering::Relaxed),
                shared.accepted.load(Ordering::Relaxed),
                shared.blocks.load(Ordering::Relaxed),
                shared.stale.load(Ordering::Relaxed),
                shared.rejected.load(Ordering::Relaxed),
                fraction
                    .map(|f| format!(" | {:.2}% of network", f * 100.0))
                    .unwrap_or_default(),
                view.unpaid
                    .map(|u| format!(" | unpaid {} QBQ", fmt_qbq(u)))
                    .unwrap_or_default(),
            );
            out.event("hashrate", fields, &human);
        }
    });
}

/// Runs the miner for a parsed command line. Returns the process's exit
/// status: 0 after a clean stop, 1 after a fatal error, 2 for a command
/// line that cannot be used.
pub fn run(args: Args) -> ExitCode {
    if args.list_devices {
        print!("{}", engine::list_devices(args.json));
        return ExitCode::SUCCESS;
    }
    let out = Arc::new(Output::new(args.json));
    let usage = |code: &str, message: String| {
        out.error(true, code, &message, json!({}));
        out.enter(State::Error, json!({}), "");
        ExitCode::from(EXIT_USAGE)
    };
    let address = match cli::payout_address(&args) {
        Ok(a) => a,
        Err(e) => return usage("bad_address", e.to_string()),
    };
    let chain = Chain::of(&address);
    let node = match Node::new(&args.node, &chain.address) {
        Ok(n) => n,
        Err(e) => return usage("bad_node_url", e),
    };
    let shared = Arc::new(Shared::default());
    let started = Instant::now();
    if args.stdin_control {
        let (o, s) = (out.clone(), shared.clone());
        control::watch_stdin(move || {
            // The loop did not come back in time (it waits for the node, or
            // builds a dataset on the CPU): the process ends here.
            let mut fields = s.totals(started);
            if let Some(obj) = fields.as_object_mut() {
                obj.insert("reason".into(), json!("stop"));
                obj.insert("clean".into(), json!(false));
            }
            o.enter(State::Stopped, json!({}), "");
            o.event("stopped", fields, "stopped");
        });
    }
    out.event(
        "started",
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "node": node.base(),
            "address": chain.address,
            "network": chain.network.as_str(),
            "backend": args.backend.as_str(),
            "pid": std::process::id(),
        }),
        "",
    );

    let fatal = |code: &str, message: &str| {
        out.error(true, code, message, json!({}));
        out.enter(State::Error, json!({}), "");
        let mut fields = shared.totals(started);
        if let Some(obj) = fields.as_object_mut() {
            obj.insert("reason".into(), json!("error"));
            obj.insert("clean".into(), json!(true));
        }
        out.event("stopped", fields, "");
        ExitCode::FAILURE
    };

    let selection = match engine::select(args.backend, &args.devices, args.cpu_threads()) {
        Ok(s) => s,
        // An explicit GPU backend that cannot mine ends the miner. It does
        // not become CPU mining.
        Err(e) => return fatal("no_usable_device", &e),
    };
    let mut engine = selection.engine;
    if !selection.skipped.is_empty() {
        let why = clean(&selection.skipped.join("; "));
        if engine.is_gpu() {
            out.say(&format!("skipped: {why}"));
        } else {
            out.error(
                false,
                "gpu_unavailable",
                &format!("no GPU could mine, using the CPU (--backend auto): {why}"),
                json!({ "fallback": "cpu" }),
            );
        }
    }
    let run = Run {
        args: &args,
        out: &out,
        node: &node,
        chain: &chain,
        shared: &shared,
        in_use: Arc::new(Mutex::new(InUse::default())),
    };
    run.announce_devices(&engine);
    if !args.no_gpu_telemetry {
        telemetry::watch(
            out.clone(),
            run.in_use.clone(),
            Duration::from_secs(args.report_interval.max(1)),
        );
    }
    let device = engine
        .devices()
        .iter()
        .map(engine::DeviceDesc::describe)
        .collect::<Vec<_>>()
        .join(", ");
    out.say(&format!(
        "qubiqoin-miner {} | {} | node {} | paying {}",
        env!("CARGO_PKG_VERSION"),
        device,
        node.base(),
        chain.address
    ));

    let net = Arc::new(Mutex::new(None));
    {
        let (net, node) = (net.clone(), node.clone());
        std::thread::spawn(move || {
            loop {
                let view = node.net_view();
                if let Ok(mut slot) = net.lock() {
                    *slot = view;
                }
                std::thread::sleep(Duration::from_secs(30));
            }
        });
    }
    report(
        out.clone(),
        shared.clone(),
        net,
        started,
        Duration::from_secs(args.report_interval.max(1)),
        device,
    );

    let result = run.mine(&mut engine);
    // Nothing is running on the devices any more. They are released here,
    // in order, and the process ends by itself.
    {
        let _busy = OnDevice::enter();
        drop(engine);
    }
    match result {
        Ok(()) => {
            let mut fields = shared.totals(started);
            if let Some(obj) = fields.as_object_mut() {
                obj.insert("reason".into(), json!("stop"));
                obj.insert("clean".into(), json!(true));
            }
            out.enter(State::Stopped, json!({}), "");
            out.event("stopped", fields, "stopped");
            ExitCode::SUCCESS
        }
        Err(e) => fatal("mining_failed", &clean(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::address::Address;
    use qubiqoin_core::types::genesis_block;
    use qubiqoin_core::{Hash32, Network};

    #[test]
    fn the_backoff_grows_and_is_capped() {
        let mut b = Backoff::default();
        let waits: Vec<(u32, u64)> = (0..7)
            .map(|_| {
                let (n, d) = b.next();
                (n, d.as_secs())
            })
            .collect();
        assert_eq!(
            waits,
            [(1, 1), (2, 2), (3, 4), (4, 8), (5, 15), (6, 15), (7, 15)]
        );
        b.reset();
        assert_eq!(b.next(), (1, Duration::from_secs(1)));
    }

    fn work(height: u64, prev: Hash32, timestamp: u64) -> Work {
        let mut h = genesis_block(&Network::Devnet.params()).header;
        h.height = height;
        h.prev = prev;
        h.timestamp = timestamp;
        Work {
            job_id: json!(1),
            height,
            pow_hash: h.pow_hash(),
            difficulty: h.difficulty,
            share_difficulty: 6,
            epoch: 0,
            header: h,
        }
    }

    #[test]
    fn work_is_replaced_on_a_new_tip_or_when_the_template_is_old() {
        let current = work(10, [1; 32], 1000);
        let young = Duration::from_secs(1);
        // The same job again, at any age: keep mining.
        assert!(!replaces(&current, &current.clone(), young));
        assert!(!replaces(&current, &current.clone(), TEMPLATE_MAX_AGE * 10));
        // A new tip: at once, whatever the age.
        assert!(replaces(&current, &work(11, [2; 32], 1060), young));
        assert!(replaces(&current, &work(10, [9; 32], 1000), young));
        // The same tip with other content (a newer timestamp, more
        // transactions): only once the template at hand is old.
        let newer = work(10, [1; 32], 1030);
        assert_ne!(newer.pow_hash, current.pow_hash);
        assert!(!replaces(&current, &newer, young));
        assert!(!replaces(
            &current,
            &newer,
            TEMPLATE_MAX_AGE - Duration::from_millis(1)
        ));
        assert!(replaces(&current, &newer, TEMPLATE_MAX_AGE));
    }

    #[test]
    fn the_hashrate_counts_only_time_spent_searching() {
        let s = Shared::default();
        s.add(1_000, Duration::from_millis(500));
        s.add(3_000, Duration::from_millis(1_500));
        let t = s.totals(Instant::now());
        assert_eq!(t["hashes"], 4_000);
        assert_eq!(t["mining_secs"], 2.0);
        assert_eq!(t["accepted_shares"], 0);
        assert_eq!(t["last_share_at"], 0);
    }

    #[test]
    fn the_chain_of_a_run_comes_from_the_address_alone() {
        let a = Address::new(Network::Devnet, [7; 32]);
        let c = Chain::of(&a);
        assert_eq!(c.genesis_hash, genesis_block(&c.params).hash());
        assert_eq!(c.params.pow, qubiqoin_pow::PowParams::DEVNET);
        assert_eq!(c.address, a.encode());
    }
}
