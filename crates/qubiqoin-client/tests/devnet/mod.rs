//! A devnet of real processes for tests: `qubiqoind` nodes and the real
//! `qubiqoin-miner`, on loopback only, started and stopped by the test.
//!
//! This file is shared by the tests of `qubiqoin-client`, `qubiqoin-walletd`
//! and `qubiqoin-wallet-cli` (they include it by path). It needs the release
//! binaries:
//!
//! ```text
//! cargo build --release -p qubiqoind -p qubiqoin-miner
//! ```
//!
//! Every process is started with `--stdin-control` and stopped with the
//! documented line `stop`; a process that does not stop is killed, and a
//! process is also stopped when its handle is dropped (a failed test leaves
//! nothing running). Nodes run `--network devnet --no-seeds
//! --allow-private-peers` and listen on `127.0.0.1` only.

#![allow(dead_code)]

use qubiqoin_client::NodeClient;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The directory with the release binaries: `QUBIQOIN_BIN_DIR`, else
/// `target/release` of this workspace.
pub fn bin_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("QUBIQOIN_BIN_DIR") {
        return PathBuf::from(dir);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("release")
}

/// The path of a release binary; panics with the build command if it is
/// missing.
pub fn binary(name: &str) -> PathBuf {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let path = bin_dir().join(file);
    assert!(
        path.is_file(),
        "{} is missing: run `cargo build --release -p qubiqoind -p qubiqoin-miner` first",
        path.display()
    );
    path
}

/// A fresh, empty working directory for a test, outside the source tree.
pub fn work_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("qubiqoin-test")
        .join(format!("{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("work directory");
    dir
}

/// A child process that is stopped with the line `stop`.
pub struct Proc {
    pub name: String,
    child: Child,
    pub log: PathBuf,
}

impl Proc {
    pub fn spawn(name: &str, exe: &Path, args: &[String], log: &Path) -> Self {
        Self::spawn_env(name, exe, args, log, &[])
    }

    pub fn spawn_env(
        name: &str,
        exe: &Path,
        args: &[String],
        log: &Path,
        env: &[(&str, &str)],
    ) -> Self {
        let out = std::fs::File::create(log).expect("log file");
        let err = out.try_clone().expect("log file");
        let mut cmd = Command::new(exe);
        cmd.args(args).stdin(Stdio::piped()).stdout(out).stderr(err);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {name}: {e}"));
        Self {
            name: name.to_string(),
            child,
            log: log.to_path_buf(),
        }
    }

    /// Writes one line to the standard input of the process.
    pub fn line(&mut self, text: &str) {
        if let Some(stdin) = self.child.stdin.as_mut() {
            let _ = stdin.write_all(format!("{text}\n").as_bytes());
            let _ = stdin.flush();
        }
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Asks the process to stop and waits. Returns its exit code, or `None`
    /// if it had to be killed.
    pub fn stop(&mut self) -> Option<i32> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return status.code();
        }
        self.line("stop");
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        None
    }

    /// Ends the process at once (a crash, for tests that need one).
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if self.is_running() {
            self.stop();
        }
    }
}

/// One `qubiqoind` on loopback.
pub struct Node {
    pub proc: Proc,
    pub p2p_port: u16,
    pub api_port: u16,
    pub data_dir: PathBuf,
}

impl Node {
    /// Starts a devnet node that listens on `127.0.0.1:{p2p_port}` and
    /// serves its API on `127.0.0.1:{api_port}`, connected to the nodes at
    /// `peers` (P2P ports). `mode` is `full` or `archive`.
    pub fn start(work: &Path, name: &str, p2p_port: u16, api_port: u16, peers: &[u16]) -> Self {
        Self::start_mode(work, name, p2p_port, api_port, peers, "full")
    }

    /// If a port of the node is taken after all (by a program outside the
    /// tests), it is replaced ([`replace_port`]) and the node started again,
    /// a few times; [`Node::p2p_port`] and [`Node::api_port`] are the ports
    /// it got.
    pub fn start_mode(
        work: &Path,
        name: &str,
        mut p2p_port: u16,
        mut api_port: u16,
        peers: &[u16],
        mode: &str,
    ) -> Self {
        let mut attempt = 1;
        loop {
            match Self::try_start(work, name, p2p_port, api_port, peers, mode) {
                Ok(node) => return node,
                Err(taken) if attempt < 5 => {
                    attempt += 1;
                    let fresh = replace_port(taken).unwrap_or_else(|| {
                        panic!("{name}: port {taken} is taken and fixed by QUBIQOIN_TEST_PORT_BASE")
                    });
                    if p2p_port == taken {
                        p2p_port = fresh;
                    }
                    if api_port == taken {
                        api_port = fresh;
                    }
                }
                Err(taken) => panic!("{name}: port {taken} was taken in every attempt"),
            }
        }
    }

    /// Starts the node once; `Err(port)` if it could not listen on that
    /// port because something else holds it.
    fn try_start(
        work: &Path,
        name: &str,
        p2p_port: u16,
        api_port: u16,
        peers: &[u16],
        mode: &str,
    ) -> Result<Self, u16> {
        let data_dir = work.join(name);
        std::fs::create_dir_all(&data_dir).expect("data directory");
        let mut args: Vec<String> = [
            "--network",
            "devnet",
            "--data-dir",
            &data_dir.to_string_lossy(),
            "--listen",
            &format!("127.0.0.1:{p2p_port}"),
            "--rpc",
            &format!("127.0.0.1:{api_port}"),
            "--no-seeds",
            "--allow-private-peers",
            "--stdin-control",
            "--mode",
            mode,
            "--log-level",
            "warn",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for p in peers {
            args.push("--peer".into());
            args.push(format!("127.0.0.1:{p}"));
        }
        let proc = Proc::spawn(
            name,
            &binary("qubiqoind"),
            &args,
            &work.join(format!("{name}.log")),
        );
        let mut node = Self {
            proc,
            p2p_port,
            api_port,
            data_dir,
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if node.client().info().is_ok() {
                return Ok(node);
            }
            if !node.proc.is_running() {
                let log = node.proc.log_text();
                let in_use = [
                    "Address already in use",
                    "address already in use",
                    "os error 10048",
                ]
                .iter()
                .any(|m| log.contains(m));
                for p in [p2p_port, api_port] {
                    if in_use && log.contains(&format!("127.0.0.1:{p}:")) {
                        return Err(p);
                    }
                }
            }
            assert!(
                node.proc.is_running() && Instant::now() < deadline,
                "{name} did not answer on its API:\n{}",
                node.proc.log_text()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.api_port)
    }

    pub fn client(&self) -> NodeClient {
        NodeClient::new(&self.url()).expect("node URL")
    }

    pub fn height(&self) -> u64 {
        self.client().info().map(|i| i.height).unwrap_or(0)
    }

    pub fn tip(&self) -> (u64, [u8; 32]) {
        let i = self.client().info().expect("node info");
        (i.height, i.tip)
    }

    /// Waits until the node's height is at least `height`.
    pub fn wait_height(&self, height: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.height() >= height {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    pub fn stop(&mut self) -> Option<i32> {
        self.proc.stop()
    }
}

/// Waits until every node reports the same tip.
pub fn wait_agree(nodes: &[&Node], timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let tips: Vec<_> = nodes.iter().map(|n| n.client().info().ok()).collect();
        if tips.iter().all(Option::is_some) {
            let first = tips
                .first()
                .and_then(|t| t.as_ref())
                .map(|t| (t.height, t.tip));
            if tips
                .iter()
                .all(|t| t.as_ref().map(|t| (t.height, t.tip)) == first)
            {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// The real miner, pointed at one node. It starts paused: blocks are made
/// only inside [`Miner::mine_to`], so a test decides when the chain grows.
///
/// A miner may be given two payout addresses. It then runs two miner
/// processes and uses them in turn, one per call of `mine_to`. The reason:
/// the node reuses a template for the same tip and payout address for ten
/// seconds even when the mempool changed, so a miner that already has a
/// template for the tip would mine a block without a transaction that was
/// just sent. The other process has no template for this tip and gets a
/// fresh one, with the transaction in it.
pub struct Miner {
    procs: Vec<Proc>,
    next: usize,
}

impl Miner {
    pub fn start(work: &Path, name: &str, node_url: &str, address: &str, threads: usize) -> Self {
        Self::start_many(work, name, node_url, &[address], threads)
    }

    /// Two processes that pay `a` and `b`, used in turn.
    pub fn start_pair(
        work: &Path,
        name: &str,
        node_url: &str,
        a: &str,
        b: &str,
        threads: usize,
    ) -> Self {
        Self::start_many(work, name, node_url, &[a, b], threads)
    }

    fn start_many(
        work: &Path,
        name: &str,
        node_url: &str,
        addresses: &[&str],
        threads: usize,
    ) -> Self {
        let mut procs = Vec::new();
        for (i, address) in addresses.iter().enumerate() {
            let args: Vec<String> = [
                "--node",
                node_url,
                "--address",
                address,
                "--backend",
                "cpu",
                "--threads",
                &threads.to_string(),
                "--json",
                "--stdin-control",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let name = format!("{name}-{i}");
            let mut proc = Proc::spawn(
                &name,
                &binary("qubiqoin-miner"),
                &args,
                &work.join(format!("{name}.log")),
            );
            proc.line("pause");
            procs.push(proc);
        }
        Self { procs, next: 0 }
    }

    /// Mines until `node` is at least at `height`, then pauses. Returns the
    /// height reached (the miner may find one more block than asked for).
    pub fn mine_to(&mut self, node: &Node, height: u64) -> u64 {
        if node.height() < height {
            let i = self.next % self.procs.len();
            self.next += 1;
            self.procs[i].line("resume");
            let reached = node.wait_height(height, Duration::from_secs(900));
            self.procs[i].line("pause");
            assert!(
                reached,
                "the miner did not reach height {height}:\n{}",
                self.procs[i].log_text()
            );
            // Let a block that was being submitted land.
            std::thread::sleep(Duration::from_millis(400));
        }
        node.height()
    }

    /// Mines `blocks` more blocks on `node`.
    pub fn mine(&mut self, node: &Node, blocks: u64) -> u64 {
        let target = node.height() + blocks;
        self.mine_to(node, target)
    }

    /// Stops every process. Returns the exit code of the first that did not
    /// end with 0, or `Some(0)`.
    pub fn stop(&mut self) -> Option<i32> {
        let mut code = Some(0);
        for p in &mut self.procs {
            let c = p.stop();
            if c != Some(0) && code == Some(0) {
                code = c;
            }
        }
        code
    }
}

/// What a [`TamperProxy`] changes in the answers it passes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tamper {
    /// Pass everything on unchanged.
    Nothing,
    /// One hexadecimal digit of one header in `GET /v1/headers`.
    Header,
    /// One hexadecimal digit of one filter in `GET /v1/filters`.
    Filter,
    /// One byte of the body of `GET /v1/rawblock/..`.
    Block,
    /// One digit of one payout value in `GET /v1/block/..`.
    Payouts,
}

/// A small HTTP proxy in front of a node that alters one byte of chosen
/// answers. Only for tests: one request per connection, loopback only.
pub struct TamperProxy {
    pub port: u16,
    mode: Arc<Mutex<Tamper>>,
    stop: Arc<AtomicBool>,
    tampered: Arc<AtomicUsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// Replaces the hexadecimal digit at `at` by another one.
fn flip_hex(body: &mut [u8], at: usize) -> bool {
    match body.get_mut(at) {
        Some(b) if b.is_ascii_hexdigit() => {
            *b = if *b == b'0' { b'1' } else { b'0' };
            true
        }
        _ => false,
    }
}

/// Applies `mode` to the body of the answer to `path`. Returns whether a
/// byte was changed.
fn tamper(mode: Tamper, path: &str, body: &mut [u8]) -> bool {
    match mode {
        Tamper::Nothing => false,
        Tamper::Header if path.starts_with("/v1/headers") => {
            // The `prev` field of the last header served: bytes 12..44 of
            // its 300, so hexadecimal digits 24..88.
            let Some(list) = find(body, b"\"headers\":[\"", 0) else {
                return false;
            };
            let mut start = list + 12;
            while let Some(next) = find(body, b"\",\"", start) {
                if body.get(next + 3..next + 3 + 600).is_none() {
                    break;
                }
                start = next + 3;
            }
            flip_hex(body, start + 30)
        }
        Tamper::Filter if path.starts_with("/v1/filters") => {
            match find(body, b"\"filter\":\"", 0) {
                Some(at) => flip_hex(body, at + 10),
                None => false,
            }
        }
        Tamper::Block if path.starts_with("/v1/rawblock/") => match body.last_mut() {
            Some(b) => {
                *b ^= 0x01;
                true
            }
            None => false,
        },
        Tamper::Payouts if path.starts_with("/v1/block/") => {
            let Some(list) = find(body, b"\"payouts\":[{", 0) else {
                return false;
            };
            let Some(value) = find(body, b"\"value\":", list) else {
                return false;
            };
            match body.get_mut(value + 8) {
                Some(d) if d.is_ascii_digit() => {
                    *d = if *d == b'9' { b'8' } else { *d + 1 };
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn serve(mut client: TcpStream, upstream: u16, mode: Tamper, tampered: &AtomicUsize) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    // The request: head, then a body of `Content-Length` bytes.
    let mut request = Vec::new();
    let mut buf = [0u8; 8192];
    let head_end = loop {
        match client.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
        if let Some(p) = find(&request, b"\r\n\r\n", 0) {
            break p + 4;
        }
        if request.len() > 64 * 1024 {
            return;
        }
    };
    let head = String::from_utf8_lossy(&request[..head_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    let mut content_type = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
            if k.eq_ignore_ascii_case("content-type") {
                content_type = v.trim().to_string();
            }
        }
    }
    while request.len() < head_end + content_length {
        match client.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    let body = &request[head_end..head_end + content_length];
    // The same request to the node, one per connection.
    let Ok(mut node) = TcpStream::connect(("127.0.0.1", upstream)) else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    let mut out = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{upstream}\r\nConnection: close\r\nContent-Length: {content_length}\r\n"
    );
    if !content_type.is_empty() {
        out.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    out.push_str("\r\n");
    if node.write_all(out.as_bytes()).is_err() || node.write_all(body).is_err() {
        return;
    }
    let mut response = Vec::new();
    if node.read_to_end(&mut response).is_err() {
        return;
    }
    let Some(split) = find(&response, b"\r\n\r\n", 0) else {
        return;
    };
    let (head, body) = response.split_at_mut(split + 4);
    if tamper(mode, &path, body) {
        tampered.fetch_add(1, Ordering::SeqCst);
    }
    let _ = client.write_all(head);
    let _ = client.write_all(body);
    let _ = client.flush();
}

impl TamperProxy {
    /// A proxy on `127.0.0.1:{port}` in front of the node API at
    /// `127.0.0.1:{upstream}`.
    pub fn start(port: u16, upstream: u16, mode: Tamper) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("proxy port");
        listener.set_nonblocking(true).expect("proxy listener");
        let mode = Arc::new(Mutex::new(mode));
        let stop = Arc::new(AtomicBool::new(false));
        let tampered = Arc::new(AtomicUsize::new(0));
        let (m, s, t) = (mode.clone(), stop.clone(), tampered.clone());
        let thread = std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((client, _)) => {
                        let _ = client.set_nonblocking(false);
                        let mode = *m.lock().unwrap();
                        let t = t.clone();
                        std::thread::spawn(move || serve(client, upstream, mode, &t));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self {
            port,
            mode,
            stop,
            tampered,
            thread: Some(thread),
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn set(&self, mode: Tamper) {
        *self.mode.lock().unwrap() = mode;
    }

    /// How many answers were altered so far.
    pub fn tampered(&self) -> usize {
        self.tampered.load(Ordering::SeqCst)
    }
}

impl Drop for TamperProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Where [`port`] looks for free ports: below the ephemeral ranges of Linux
/// (from 32768) and Windows (from 49152), so that no outgoing connection of
/// this or another test can take a port between the moment it is handed
/// out and the moment a node binds it, also when that is minutes later.
const PORT_RANGE: std::ops::Range<u16> = 20_000..32_768;

/// The ports this process handed out: which real port stands for the
/// logical port `p` of the range starting at `first`, and every real port
/// handed out so far (none is handed out twice).
#[derive(Default)]
struct PortBook {
    by_name: std::collections::HashMap<(u16, u16), u16>,
    used: std::collections::HashSet<u16>,
    next: u16,
}

fn port_book() -> std::sync::MutexGuard<'static, PortBook> {
    static BOOK: std::sync::OnceLock<Mutex<PortBook>> = std::sync::OnceLock::new();
    BOOK.get_or_init(|| {
        // Processes that run at the same time start at different places.
        let span = PORT_RANGE.end - PORT_RANGE.start;
        let offset = (std::process::id().wrapping_mul(7_919) % u32::from(span)) as u16;
        Mutex::new(PortBook {
            next: PORT_RANGE.start + offset,
            ..PortBook::default()
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

fn base_override() -> Option<u16> {
    std::env::var("QUBIQOIN_TEST_PORT_BASE")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
}

/// A loopback port that nothing listens on now and that this process has
/// not handed out before.
fn fresh_port(book: &mut PortBook) -> u16 {
    let span = PORT_RANGE.end - PORT_RANGE.start;
    for _ in 0..span {
        let p = book.next;
        book.next = if p + 1 >= PORT_RANGE.end {
            PORT_RANGE.start
        } else {
            p + 1
        };
        if !book.used.contains(&p) && TcpListener::bind(("127.0.0.1", p)).is_ok() {
            book.used.insert(p);
            return p;
        }
    }
    panic!("no free loopback port between {PORT_RANGE:?}");
}

/// The real loopback port for the logical port `p` of a test file whose
/// ports are numbered from `first`. Every logical port of every test in
/// this process gets its own port, free when it is handed out; asking again
/// gives the same port. Tests in one binary run in parallel, so fixed
/// numbers would collide.
///
/// With `QUBIQOIN_TEST_PORT_BASE` set, the port is that base plus
/// `p - first` instead, as before (one file at a time: the files share the
/// moved range).
pub fn port(first: u16, p: u16) -> u16 {
    if let Some(base) = base_override() {
        return base + (p - first);
    }
    let mut book = port_book();
    if let Some(&real) = book.by_name.get(&(first, p)) {
        return real;
    }
    let real = fresh_port(&mut book);
    book.by_name.insert((first, p), real);
    real
}

/// Replaces a port that turned out to be taken when a process tried to
/// bind it: the logical port it stood for gets a new one, which later calls
/// of [`port`] return. `None` when the port is fixed by
/// `QUBIQOIN_TEST_PORT_BASE`.
pub fn replace_port(taken: u16) -> Option<u16> {
    if base_override().is_some() {
        return None;
    }
    let mut book = port_book();
    let fresh = fresh_port(&mut book);
    for real in book.by_name.values_mut() {
        if *real == taken {
            *real = fresh;
        }
    }
    Some(fresh)
}

/// Whether anything still listens on `127.0.0.1:{port}`.
pub fn port_is_open(port: u16) -> bool {
    TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
}
