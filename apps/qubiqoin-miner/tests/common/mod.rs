//! Shared by the miner's integration tests: a small mock node and a handle
//! on a running `qubiqoin-miner` process.
//!
//! The mock node speaks the two mining routes of `docs/spec/api.md` over
//! plain HTTP on a loopback port chosen by the operating system. It is not
//! a toy in what matters: templates are built by the consensus code
//! (`qubiqoin_core::testutil::MemChain::template`, which is
//! `consensus::build_template`) on a real genesis block, and every
//! submission is validated by the consensus code (`check_share_pow`,
//! `check_share_context`, and for a block the full `check_block` through
//! `MemChain::accept`). What it lacks is everything else a node is: peers,
//! a mempool, storage. A run against the real `qubiqoind` is still to be
//! done.

#![allow(dead_code)]

use qubiqoin_core::address::Address;
use qubiqoin_core::consensus::{self, ShareContext};
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{Hash32, Network};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How the mock node behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// An honest node.
    Honest,
    /// Honest, with job ids that are strings instead of numbers.
    StringJobIds,
    /// Every submission is answered as stale.
    StaleAll,
    /// A dishonest node: its templates pay this commitment instead of the
    /// one asked for.
    PayOther(Hash32),
    /// The node answers every template request with 503.
    Syncing,
    /// Templates carry this difficulty instead of the chain's, so that no
    /// share is found in any reasonable time: the miner only hashes. For
    /// hashrate measurements.
    Hard(u128),
}

/// What the mock node counted.
#[derive(Clone, Debug, Default)]
pub struct Counters {
    pub templates: u64,
    pub submissions: u64,
    pub shares: u64,
    pub blocks: u64,
    pub stale: u64,
    pub rejected: u64,
    /// The addresses templates were asked for.
    pub addresses: Vec<String>,
}

pub struct NodeState {
    pub chain: MemChain,
    pub mode: Mode,
    pub counters: Counters,
    jobs: HashMap<u64, Block>,
    next_job: u64,
    /// Shares accepted and not yet credited by a block.
    pending: Vec<BlockHeader>,
    /// Submissions still to be answered with 503 `busy`, as the node daemon
    /// does while it has no room to check work.
    pub busy_left: u64,
}

impl NodeState {
    fn job_id(&self, n: u64) -> Value {
        match self.mode {
            Mode::StringJobIds => json!(format!("job-{n}")),
            _ => json!(n),
        }
    }

    fn parse_job_id(v: &Value) -> Option<u64> {
        match v {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.strip_prefix("job-")?.parse().ok(),
            _ => None,
        }
    }

    fn template(&mut self, body: &Value) -> (u16, Value) {
        self.counters.templates += 1;
        let Some(text) = body.get("address").and_then(Value::as_str) else {
            return error(400, "bad_request", "address is required");
        };
        self.counters.addresses.push(text.to_string());
        let address = match Address::decode_for(self.chain.params.network, text) {
            Ok(a) => a,
            Err(e) => return error(400, "bad_address", &e.to_string()),
        };
        if self.mode == Mode::Syncing {
            return error(503, "not_synced", "the node is still syncing");
        }
        let miner = match self.mode {
            Mode::PayOther(other) => other,
            _ => address.commitment,
        };
        let mut block = match self.chain.template(
            miner,
            self.pending.clone(),
            vec![],
            self.chain.next_timestamp(),
        ) {
            Ok(b) => b,
            Err(e) => return error(500, "internal", &e.to_string()),
        };
        if let Mode::Hard(difficulty) = self.mode {
            block.header.difficulty = difficulty;
        }
        let h = &block.header;
        let epoch = qubiqoin_pow::epoch_of(h.height);
        let n = self.next_job;
        self.next_job += 1;
        let answer = json!({
            "job_id": self.job_id(n),
            "header": hex::encode(h.to_bytes()),
            "height": h.height,
            "difficulty": h.difficulty.to_string(),
            "share_difficulty": qubiqoin_core::reward::share_difficulty(h.difficulty).to_string(),
            "epoch": epoch,
            "seed": hex::encode(qubiqoin_pow::epoch_seed(self.chain.pow.chain_seed(), epoch)),
        });
        self.jobs.insert(n, block);
        // A real node forgets old jobs too.
        if self.jobs.len() > 4096 {
            let oldest = n.saturating_sub(2048);
            self.jobs.retain(|id, _| *id >= oldest);
        }
        (200, answer)
    }

    fn submit(&mut self, body: &Value) -> (u16, Value) {
        self.counters.submissions += 1;
        if self.busy_left > 0 {
            self.busy_left -= 1;
            return error(503, "busy", "busy checking work; retry in a moment");
        }
        let (Some(id), Some(nonce)) = (
            body.get("job_id").and_then(Self::parse_job_id),
            body.get("nonce").and_then(Value::as_u64),
        ) else {
            self.counters.rejected += 1;
            return error(400, "bad_request", "job_id and nonce are required");
        };
        let Some(job) = self.jobs.get(&id).cloned() else {
            self.counters.stale += 1;
            return error(404, "unknown_job", "no such job");
        };
        if self.mode == Mode::StaleAll {
            self.counters.stale += 1;
            return (200, json!({"accepted": false, "reason": "stale"}));
        }
        let mut header = job.header.clone();
        header.nonce = nonce;
        let hash = hex::encode(header.hash());
        let on_tip = header.prev == self.chain.tip().hash();
        // A block: the header meets its own difficulty and builds on the tip.
        if on_tip
            && self
                .chain
                .pow
                .verify(header.height, &header.pow_hash(), nonce, header.difficulty)
        {
            let block = Block {
                header,
                shares: job.shares,
                txs: job.txs,
            };
            // Full validation by the consensus code, as a node does.
            return match self.chain.accept(&block) {
                Ok(fx) => {
                    self.counters.blocks += 1;
                    self.pending.retain(|s| !fx.shares.contains(&s.hash()));
                    (
                        200,
                        json!({"accepted": true, "kind": "block", "hash": hash}),
                    )
                }
                Err(e) => {
                    self.counters.rejected += 1;
                    (200, json!({"accepted": false, "reason": e.to_string()}))
                }
            };
        }
        // A share: it must meet the share target and be creditable by the
        // next block.
        if let Err(e) = consensus::check_share_pow(&self.chain.pow, &header) {
            self.counters.rejected += 1;
            return (200, json!({"accepted": false, "reason": e.to_string()}));
        }
        let ctx = self.chain.context();
        let sc = ShareContext {
            height: self.chain.height() + 1,
            prev: self.chain.tip().hash(),
            difficulty: consensus::expected_difficulty(&self.chain.params, &ctx.history),
            block_hash: None,
            history: &ctx.history,
        };
        if consensus::check_share_context(&self.chain, &sc, &header).is_err() {
            self.counters.stale += 1;
            return (200, json!({"accepted": false, "reason": "stale"}));
        }
        if self.pending.iter().any(|s| s.hash() == header.hash()) {
            self.counters.rejected += 1;
            return (200, json!({"accepted": false, "reason": "duplicate share"}));
        }
        self.pending.push(header);
        self.counters.shares += 1;
        (
            200,
            json!({"accepted": true, "kind": "share", "hash": hash}),
        )
    }

    fn route(&mut self, method: &str, path: &str, body: &[u8]) -> (u16, Value) {
        let json_body = || serde_json::from_slice::<Value>(body).ok();
        match (method, path) {
            ("POST", "/v1/mining/template") => match json_body() {
                Some(v) => self.template(&v),
                None => error(400, "bad_request", "the body is not JSON"),
            },
            ("POST", "/v1/mining/submit") => match json_body() {
                Some(v) => self.submit(&v),
                None => error(400, "bad_request", "the body is not JSON"),
            },
            ("GET", "/v1/info") => (
                200,
                json!({
                    "network": self.chain.params.network.as_str(),
                    "height": self.chain.height(),
                    "tip": hex::encode(self.chain.tip().hash()),
                    "hashrate": 1000.0,
                }),
            ),
            ("GET", p) if p.starts_with("/v1/miner/") => (200, json!({"unpaid": 0})),
            _ => error(404, "not_found", "no such route"),
        }
    }
}

fn error(status: u16, code: &str, message: &str) -> (u16, Value) {
    (status, json!({"error": {"code": code, "message": message}}))
}

/// A mock node listening on a loopback port.
pub struct MockNode {
    pub url: String,
    pub port: u16,
    pub state: Arc<Mutex<NodeState>>,
    stop: Arc<AtomicBool>,
}

impl MockNode {
    /// An honest node on `network`, on a port the operating system chooses.
    pub fn start(network: Network, mode: Mode) -> Self {
        Self::start_on(network, mode, 0)
    }

    /// As [`MockNode::start`], on a given port (0: any).
    pub fn start_on(network: Network, mode: Mode, port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind a loopback port");
        let port = listener.local_addr().unwrap().port();
        assert!(
            port != 30333 && port != 30334,
            "the tests never use the ports of the other process on this machine"
        );
        listener.set_nonblocking(true).unwrap();
        let state = Arc::new(Mutex::new(NodeState {
            chain: MemChain::new(network),
            mode,
            counters: Counters::default(),
            jobs: HashMap::new(),
            next_job: 1,
            pending: Vec::new(),
            busy_left: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            while !sp.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = st.clone();
                        std::thread::spawn(move || {
                            let _ = serve(stream, &st);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}"),
            port,
            state,
            stop,
        }
    }

    pub fn counters(&self) -> Counters {
        self.state.lock().unwrap().counters.clone()
    }

    pub fn height(&self) -> u64 {
        self.state.lock().unwrap().chain.height()
    }

    pub fn set_mode(&self, mode: Mode) {
        self.state.lock().unwrap().mode = mode;
    }

    /// Answers the next `n` submissions with 503 `busy`.
    pub fn set_busy(&self, n: u64) {
        self.state.lock().unwrap().busy_left = n;
    }
}

impl Drop for MockNode {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// One HTTP/1.1 request and its answer; the connection is closed after it.
fn serve(mut stream: TcpStream, state: &Mutex<NodeState>) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 64 * 1024 {
            return Ok(());
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let request = lines.next().unwrap_or_default().to_string();
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let length: usize = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse().ok())
        .unwrap_or(0);
    if length > 1 << 20 {
        return Ok(());
    }
    while buf.len() < head_end + length {
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = buf.get(head_end..head_end + length).unwrap_or(&[]);
    let (status, answer) = state.lock().unwrap().route(&method, &path, body);
    let text = answer.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    stream.flush()
}

/// A loopback port nothing listens on (it was free a moment ago).
pub fn free_port() -> u16 {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    assert!(port != 30333 && port != 30334);
    port
}

/// The payout commitment of the tests: any 32 bytes are a commitment, and
/// the miner needs no key for it.
pub const PAYOUT: Hash32 = [0x4d; 32];

pub fn payout_address(network: Network) -> String {
    Address::new(network, PAYOUT).encode()
}

fn miner_command() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_qubiqoin-miner"));
    // The environment of the test run must not configure the miner.
    c.env_remove("QUBIQOIN_NODE")
        .env_remove("QUBIQOIN_MINER_ADDRESS");
    c
}

/// Runs the miner to completion with the given arguments and no input.
pub fn run_miner(args: &[&str]) -> std::process::Output {
    miner_command()
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("run qubiqoin-miner")
}

/// A running miner started with `--json`: its events arrive on a channel.
pub struct Miner {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Receiver<Value>,
    /// Every event received so far.
    pub seen: Vec<Value>,
    stderr: Arc<Mutex<String>>,
}

impl Miner {
    /// Starts `qubiqoin-miner --json --stdin-control` with `args` added.
    pub fn start(args: &[&str]) -> Self {
        let mut child = miner_command()
            .args(["--json", "--stdin-control"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start qubiqoin-miner");
        let stdout = child.stdout.take().unwrap();
        let (tx, events) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                // With --json, standard output carries JSON lines only.
                let v: Value = serde_json::from_str(&line)
                    .unwrap_or_else(|_| json!({"event": "NOT_JSON", "line": line}));
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let mut err = child.stderr.take().unwrap();
        let sink = stderr.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            *sink.lock().unwrap() = text;
        });
        Self {
            stdin: child.stdin.take(),
            child,
            events,
            seen: Vec::new(),
            stderr,
        }
    }

    /// Waits for the next event that satisfies `want`, up to `timeout`.
    #[track_caller]
    pub fn wait_for(
        &mut self,
        what: &str,
        timeout: Duration,
        want: impl Fn(&Value) -> bool,
    ) -> Value {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(v) => {
                    self.seen.push(v.clone());
                    if want(&v) {
                        return v;
                    }
                }
                Err(_) => panic!(
                    "no {what} within {timeout:?}; events so far:\n{}\nstderr:\n{}",
                    self.seen
                        .iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join("\n"),
                    self.stderr.lock().unwrap()
                ),
            }
        }
    }

    /// Waits for the state `state`.
    #[track_caller]
    pub fn wait_state(&mut self, state: &str, timeout: Duration) -> Value {
        self.wait_for(&format!("state {state}"), timeout, |v| {
            v["event"] == "state" && v["state"] == state
        })
    }

    /// Collects events for `time`.
    pub fn collect(&mut self, time: Duration) -> Vec<Value> {
        let until = Instant::now() + time;
        let mut got = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if let Ok(v) = self.events.recv_timeout(left) {
                self.seen.push(v.clone());
                got.push(v);
            }
        }
        got
    }

    /// Writes one line to the miner's standard input.
    pub fn send(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("standard input is open");
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Waits for the process to end, up to `timeout`. Returns its status and
    /// how long it took.
    #[track_caller]
    pub fn wait_exit(&mut self, timeout: Duration) -> (ExitStatus, Duration) {
        let began = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                // Drain what the miner wrote before it ended.
                std::thread::sleep(Duration::from_millis(100));
                while let Ok(v) = self.events.try_recv() {
                    self.seen.push(v);
                }
                return (status, began.elapsed());
            }
            if began.elapsed() > timeout {
                let _ = self.child.kill();
                panic!(
                    "the miner did not end within {timeout:?}; events:\n{}",
                    self.seen
                        .iter()
                        .map(Value::to_string)
                        .collect::<Vec<_>>()
                        .join("\n")
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Sends `stop` and requires the miner to end with status 0 within
    /// `within`. Returns how long it took.
    #[track_caller]
    pub fn stop(&mut self, within: Duration) -> Duration {
        self.send("stop");
        let (status, took) = self.wait_exit(within);
        assert_eq!(status.code(), Some(0), "exit status after stop");
        took
    }

    /// Events of one kind received so far.
    pub fn events_named(&self, name: &str) -> Vec<&Value> {
        self.seen.iter().filter(|v| v["event"] == name).collect()
    }

    pub fn stderr(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }
}

impl Drop for Miner {
    fn drop(&mut self) {
        // A test that failed must not leave a miner running.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The devices `--list-devices --json` reports as usable for `backend`.
pub fn usable_devices(backend: &str) -> Vec<Value> {
    let out = run_miner(&["--list-devices", "--json"]);
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).expect("device list is JSON");
    v["gpus"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d["backend"] == backend && d["usable"] == true)
        .collect()
}
