//! "Start it and check that it answers": the checks a new program passes
//! before it replaces the running one, and after.
//!
//! * [`ProcessProber`] runs the staged program twice before anything is
//!   replaced: `--version` must print the signed version, and a start on the
//!   same network in a new scratch folder, on loopback, without seeds, must
//!   print `qubiqoind ready` within [`PROBE_READY_TIMEOUT`]. The node's own
//!   data is not touched.
//! * [`wait_ready`] asks a node's API until the process this process
//!   restarted proves that it runs the expected version: after the
//!   restart, before the update counts (audit finding QBQ-A2-2). An answer
//!   that only names the version proves nothing, since any local process
//!   can give it. What counts is a [`Restart`] armed by the restarter:
//!   - the restarted process answers `GET /v1/node/restart-proof?challenge=`
//!     (local callers only) with its version, its process id and, if it was
//!     started with a one-time token ([`RESTART_TOKEN_ENV`]), the proof
//!     `SHA3-256("QBQ-RESTART-PROOF-1" || token || challenge)` for a fresh
//!     random challenge;
//!   - the process id must be the one the restarter started (the child it
//!     spawned, or the main process systemd reports for the unit);
//!   - on Linux every socket listening on the API port must belong to that
//!     process (`/proc/net/tcp*` and `/proc/<pid>/fd`);
//!   - without a token (the root updater under systemd, which has no
//!     secret channel to the unit) that last check is required; where it
//!     cannot be made, nothing confirms.

use qubiqoin_update::Version;
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The environment variable a restarted node finds its one-time token in:
/// 64 lower-case hexadecimal digits.
pub const RESTART_TOKEN_ENV: &str = "QUBIQOIN_RESTART_TOKEN";
/// The local-only route of the proof.
pub const RESTART_PROOF_PATH: &str = "/v1/node/restart-proof";
/// Domain separation of the proof.
pub const RESTART_PROOF_DOMAIN: &[u8] = b"QBQ-RESTART-PROOF-1";

/// `SHA3-256(RESTART_PROOF_DOMAIN || token || challenge)`.
pub fn restart_proof(token: &[u8; 32], challenge: &[u8; 32]) -> [u8; 32] {
    let mut input = RESTART_PROOF_DOMAIN.to_vec();
    input.extend_from_slice(token);
    input.extend_from_slice(challenge);
    qubiqoin_update::digest::sha3_256(&input)
}

fn hex32(text: &str) -> Option<[u8; 32]> {
    let lower = text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    lower
        .then(|| hex::decode(text).ok()?.try_into().ok())
        .flatten()
}

/// The one-time token this process was started with, if any. Read once.
pub fn own_restart_token() -> Option<[u8; 32]> {
    static TOKEN: std::sync::OnceLock<Option<[u8; 32]>> = std::sync::OnceLock::new();
    *TOKEN.get_or_init(|| {
        std::env::var(RESTART_TOKEN_ENV)
            .ok()
            .and_then(|t| hex32(t.trim()))
    })
}

/// The answer of [`RESTART_PROOF_PATH`] for `challenge`.
pub fn restart_proof_answer(challenge: &[u8; 32], token: Option<[u8; 32]>) -> serde_json::Value {
    serde_json::json!({
        "version": crate::node::USER_AGENT,
        "pid": std::process::id(),
        "proof": token.map(|t| hex::encode(restart_proof(&t, challenge))),
    })
}

/// What the restarted process must prove: the version, the process id the
/// restarter knows, and, when it gave one, knowledge of the one-time token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restart {
    pub version: Version,
    pub pid: u32,
    pub token: Option<[u8; 32]>,
}

thread_local! {
    /// The restart this thread waits for, set by [`Restart::arm`]. The
    /// restarter arms it and waits in the same thread.
    static ARMED: std::cell::RefCell<Option<(u64, Restart)>> = const { std::cell::RefCell::new(None) };
}
static ARM_COUNTER: AtomicU64 = AtomicU64::new(1);

/// While this lives, [`answers_with`] and [`wait_ready`] in this thread
/// confirm only the armed restart.
#[derive(Debug)]
pub struct Armed {
    id: u64,
    /// Not `Send`: it belongs to the thread that armed it.
    _thread: std::marker::PhantomData<*const ()>,
}

impl Drop for Armed {
    fn drop(&mut self) {
        ARMED.with(|armed| {
            let mut armed = armed.borrow_mut();
            if armed.as_ref().is_some_and(|(id, _)| *id == self.id) {
                *armed = None;
            }
        });
    }
}

/// A fresh one-time token from the operating system's random source.
pub fn new_restart_token() -> [u8; 32] {
    rand::random()
}

impl Restart {
    /// Makes this the restart that [`answers_with`] confirms, until the
    /// guard is dropped.
    pub fn arm(self) -> Armed {
        let id = ARM_COUNTER.fetch_add(1, Ordering::Relaxed);
        ARMED.with(|armed| *armed.borrow_mut() = Some((id, self)));
        Armed {
            id,
            _thread: std::marker::PhantomData,
        }
    }

    /// One look: whether the process at `api` proves that it is this
    /// restart, and if not, why.
    pub fn confirmed_by(&self, api: SocketAddr) -> Result<(), String> {
        let challenge: [u8; 32] = rand::random();
        let body = local_get(
            api,
            &format!("{RESTART_PROOF_PATH}?challenge={}", hex::encode(challenge)),
            Duration::from_secs(3),
        )?;
        let v: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| format!("not a proof: {e}"))?;
        if v["version"].as_str() != Some(&format!("qubiqoind/{}", self.version)) {
            return Err(format!("the answer names {}", v["version"]));
        }
        if v["pid"].as_u64() != Some(u64::from(self.pid)) {
            return Err(format!(
                "the answer names process {}, the restarted one is {}",
                v["pid"], self.pid
            ));
        }
        if let Some(token) = &self.token {
            let want = hex::encode(restart_proof(token, &challenge));
            if v["proof"].as_str() != Some(want.as_str()) {
                return Err("the answer does not prove the one-time token".into());
            }
        }
        match listeners_belong_to(api.port(), self.pid) {
            Some(true) => Ok(()),
            Some(false) => Err(format!(
                "a socket listening on port {} belongs to another process than {}",
                api.port(),
                self.pid
            )),
            None if self.token.is_some() => Ok(()),
            None => Err(
                "this system cannot tell which process listens on the API port, and \
                         no token was given"
                    .into(),
            ),
        }
    }
}

/// Whether every TCP socket listening on `port` belongs to process `pid`.
/// `None` where that cannot be found out (outside Linux, or `/proc` is not
/// readable).
pub fn listeners_belong_to(port: u16, pid: u32) -> Option<bool> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mut inodes = Vec::new();
    let mut read_any = false;
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = std::fs::read_to_string(table) {
            read_any = true;
            inodes.extend(listening_inodes(&text, port));
        }
    }
    if !read_any {
        return None;
    }
    let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    let owned: std::collections::HashSet<u64> = fds
        .flatten()
        .filter_map(|e| std::fs::read_link(e.path()).ok())
        .filter_map(|l| socket_inode(&l.to_string_lossy()))
        .collect();
    Some(!inodes.is_empty() && inodes.iter().all(|i| owned.contains(i)))
}

/// The inodes of the sockets in the LISTEN state (`0A`) on `port`, from the
/// text of `/proc/net/tcp` or `/proc/net/tcp6`.
pub fn listening_inodes(table: &str, port: u16) -> Vec<u64> {
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            let local_port = f.get(1)?.rsplit_once(':')?.1;
            let listening = *f.get(3)? == "0A";
            (listening && u16::from_str_radix(local_port, 16).ok()? == port)
                .then(|| f.get(9)?.parse::<u64>().ok())
                .flatten()
        })
        .collect()
}

/// The inode of a `socket:[12345]` link.
pub fn socket_inode(link: &str) -> Option<u64> {
    link.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// How long the staged program may take to report ready in its scratch
/// folder.
pub const PROBE_READY_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a restarted node may take until its API answers with the new
/// version, before the update is undone.
pub const READY_AFTER_RESTART: Duration = Duration::from_secs(180);

/// Runs a staged program as a check. Tests use a fake.
pub trait Prober: Send + Sync {
    fn probe(&self, program: &Path, version: &Version, network: &str) -> Result<(), String>;
}

/// The real check, in a scratch folder below `scratch_base`.
pub struct ProcessProber {
    pub scratch_base: PathBuf,
}

/// Waits for `child` to end, at most `limit`; kills it after that.
fn wait_or_kill(
    child: &mut std::process::Child,
    limit: Duration,
) -> Option<std::process::ExitStatus> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// `program --version`, its first line, within 30 seconds.
pub fn version_line(program: &Path) -> Result<String, String> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", program.display()))?;
    let mut out = String::new();
    let mut stdout = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.by_ref().take(4096).read_to_string(&mut s);
        s
    });
    let status = wait_or_kill(&mut child, Duration::from_secs(30));
    if let Ok(s) = reader.join() {
        out = s;
    }
    match status {
        Some(s) if s.success() => Ok(out.lines().next().unwrap_or("").trim().to_string()),
        Some(s) => Err(format!("{} --version ended with {s}", program.display())),
        None => Err(format!("{} --version did not end", program.display())),
    }
}

impl Prober for ProcessProber {
    fn probe(&self, program: &Path, version: &Version, network: &str) -> Result<(), String> {
        let line = version_line(program)?;
        if line != format!("qubiqoind {version}") {
            return Err(format!(
                "the new program says {line:?}, the signed release is {version}"
            ));
        }
        std::fs::create_dir_all(&self.scratch_base).map_err(|e| e.to_string())?;
        let scratch = self
            .scratch_base
            .join(format!("probe-{:016x}", rand::random::<u64>()));
        std::fs::create_dir(&scratch).map_err(|e| format!("no scratch folder: {e}"))?;
        let result = self.probe_in(program, network, &scratch);
        let _ = std::fs::remove_dir_all(&scratch);
        result
    }
}

impl ProcessProber {
    fn probe_in(&self, program: &Path, network: &str, scratch: &Path) -> Result<(), String> {
        let mut child = Command::new(program)
            .args(["--network", network, "--data-dir"])
            .arg(scratch)
            .args([
                "--no-seeds",
                "--listen",
                "127.0.0.1:0",
                "--rpc",
                "127.0.0.1:0",
                "--auto-update",
                "off",
                "--log-level",
                "error",
                "--stdin-control",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", program.display()))?;
        let stdout = child.stdout.take().expect("piped");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.starts_with("qubiqoind ready") {
                    let _ = tx.send(());
                }
            }
        });
        let ready = rx.recv_timeout(PROBE_READY_TIMEOUT).is_ok();
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"stop\n");
        }
        let ended = wait_or_kill(&mut child, Duration::from_secs(20));
        match (ready, ended) {
            (true, Some(s)) if s.success() => Ok(()),
            (true, _) => Err("the new program did not stop cleanly after its check".into()),
            (false, _) => Err(format!(
                "the new program did not report ready within {} s in a scratch folder",
                PROBE_READY_TIMEOUT.as_secs()
            )),
        }
    }
}

/// One `GET <path>` over plain HTTP to a node's API on this computer. The
/// body, at most 64 KiB.
pub fn local_get(addr: SocketAddr, path: &str, timeout: Duration) -> Result<String, String> {
    let mut addr = addr;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr {
            SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    // One write: a request in pieces could be cut off by a server that
    // answers after its first read.
    let request = format!(
        "GET {path} HTTP/1.0\r\nHost: {addr}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream
        .take(64 * 1024)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no HTTP answer")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return Err(head.lines().next().unwrap_or("").to_string());
    }
    Ok(body.to_string())
}

/// The restart armed in this thread, if any.
pub fn armed() -> Option<Restart> {
    ARMED.with(|a| a.borrow().as_ref().map(|(_, r)| r.clone()))
}

/// Whether the process at `api` proves that it is the restart armed in this
/// thread ([`Restart::arm`]) and runs `version`. Without an armed restart
/// for that version nothing confirms: an answer alone could come from any
/// local process.
pub fn answers_with(api: SocketAddr, version: &Version) -> bool {
    armed()
        .filter(|r| r.version == *version)
        .is_some_and(|r| r.confirmed_by(api).is_ok())
}

/// Asks until the armed restart is confirmed ([`answers_with`]) or `limit`
/// has passed.
pub fn wait_ready(api: SocketAddr, version: &Version, limit: Duration) -> bool {
    let started = Instant::now();
    loop {
        if answers_with(api, version) {
            return true;
        }
        if started.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve(answer: &'static str) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(4) {
                let Ok(mut s) = stream else { continue };
                // The whole request is read before the answer, so that
                // closing does not reset the connection on Windows.
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = s.write_all(answer.as_bytes());
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
        });
        addr
    }

    /// A server that answers each request with what `answer` makes of its
    /// request line.
    fn serve_with(answer: impl Fn(&str) -> String + Send + 'static) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(16) {
                let Ok(mut s) = stream else { continue };
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let body = answer(text.lines().next().unwrap_or(""));
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
        });
        addr
    }

    /// A process that knows `token` (or none) and says it is `pid`, running
    /// `version`.
    fn prover(version: &'static str, pid: u32, token: Option<[u8; 32]>) -> SocketAddr {
        serve_with(move |line| {
            let challenge = line
                .split("challenge=")
                .nth(1)
                .and_then(|rest| hex32(&rest[..rest.len().min(64)]));
            serde_json::json!({
                "version": format!("qubiqoind/{version}"),
                "pid": pid,
                "proof": match (token, challenge) {
                    (Some(t), Some(c)) => Some(hex::encode(restart_proof(&t, &c))),
                    _ => None,
                },
            })
            .to_string()
        })
    }

    /// QBQ-A2-2: only the restarted process confirms: the armed version,
    /// the process id the restarter knows, the one-time token, and on
    /// Linux the owner of the listening socket.
    #[test]
    fn only_the_armed_restart_is_confirmed() {
        let v = Version::parse("9.0.0").unwrap();
        let me = std::process::id();
        let token = new_restart_token();
        let genuine = prover("9.0.0", me, Some(token));
        // Nothing armed: nothing confirms, not even a perfect answer.
        assert!(!answers_with(genuine, &v));
        let impostor = serve(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"network\":\"devnet\",\"version\":\"qubiqoind/9.0.0\"}",
        );
        {
            let _armed = Restart {
                version: v.clone(),
                pid: me,
                token: Some(token),
            }
            .arm();
            assert!(answers_with(genuine, &v));
            assert!(
                !answers_with(impostor, &v),
                "an answer alone proves nothing"
            );
            assert!(
                !answers_with(prover("9.0.0", me, Some([7; 32])), &v),
                "another token"
            );
            assert!(!answers_with(prover("9.0.0", me, None), &v), "no proof");
            assert!(
                !answers_with(prover("9.0.0", me + 1, Some(token)), &v),
                "another process"
            );
            assert!(
                !answers_with(prover("0.1.0", me, Some(token)), &v),
                "another version"
            );
            assert!(!answers_with(genuine, &Version::parse("9.0.1").unwrap()));
            // Another thread has nothing armed.
            assert!(
                !std::thread::spawn(move || answers_with(
                    genuine,
                    &Version::parse("9.0.0").unwrap()
                ))
                .join()
                .unwrap()
            );
        }
        assert!(!answers_with(genuine, &v), "disarmed when the guard ends");
        // Without a token (the root updater under systemd) only the owner of
        // the listening socket confirms, which Linux can tell and Windows
        // cannot.
        let _armed = Restart {
            version: v.clone(),
            pid: me,
            token: None,
        }
        .arm();
        let plain = prover("9.0.0", me, None);
        assert_eq!(answers_with(plain, &v), cfg!(target_os = "linux"));
        let other = Restart {
            version: v.clone(),
            pid: me + 1,
            token: None,
        };
        assert!(other.confirmed_by(prover("9.0.0", me + 1, None)).is_err());
    }

    #[test]
    fn the_proof_and_the_tables_of_linux_are_read_exactly() {
        let token = [0x11; 32];
        let challenge = [0x22; 32];
        let mut input = b"QBQ-RESTART-PROOF-1".to_vec();
        input.extend_from_slice(&[0x11; 32]);
        input.extend_from_slice(&[0x22; 32]);
        assert_eq!(
            restart_proof(&token, &challenge),
            qubiqoin_update::digest::sha3_256(&input)
        );
        let answer = restart_proof_answer(&challenge, Some(token));
        assert_eq!(answer["pid"].as_u64(), Some(u64::from(std::process::id())));
        assert_eq!(answer["version"], crate::node::USER_AGENT);
        assert_eq!(
            answer["proof"].as_str().unwrap(),
            hex::encode(restart_proof(&token, &challenge))
        );
        assert!(restart_proof_answer(&challenge, None)["proof"].is_null());
        assert_eq!(hex32(&"ab".repeat(32)), Some([0xab; 32]));
        for bad in [
            "",
            "ab",
            &"AB".repeat(32),
            &"ab".repeat(33),
            &"zz".repeat(32),
        ] {
            assert_eq!(hex32(bad), None, "{bad}");
        }
        // Port 40334 = 0x9D8E. Listening (0A) on 127.0.0.1 and on [::]; a
        // connection (01) on that port and a listener on another port do
        // not count.
        let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
           0: 0100007F:9D8E 00000000:0000 0A 00000000:00000000 00:00000000 00000000   998        0 41001 1 0000000000000000 100 0 0 10 0\n\
           1: 0100007F:9D8E 0100007F:C350 01 00000000:00000000 00:00000000 00000000   998        0 41002 1 0000000000000000 20 4 30 10 -1\n\
           2: 00000000:9D8D 00000000:0000 0A 00000000:00000000 00:00000000 00000000   998        0 41003 1 0000000000000000 100 0 0 10 0\n";
        assert_eq!(listening_inodes(tcp, 40334), [41001]);
        let tcp6 = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
           0: 00000000000000000000000000000000:9D8E 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 52001 1 0000000000000000 100 0 0 10 0\n";
        assert_eq!(listening_inodes(tcp6, 40334), [52001]);
        assert_eq!(listening_inodes("header only\n", 40334), Vec::<u64>::new());
        assert_eq!(socket_inode("socket:[41001]"), Some(41001));
        assert_eq!(socket_inode("pipe:[41001]"), None);
        assert_eq!(socket_inode("/dev/null"), None);
    }

    #[test]
    fn a_node_counts_as_ready_only_with_the_expected_version() {
        let v = Version::parse("9.0.0").unwrap();
        let failing = serve("HTTP/1.1 503 Service Unavailable\r\n\r\n{}");
        let _armed = Restart {
            version: v.clone(),
            pid: std::process::id(),
            token: Some([1; 32]),
        }
        .arm();
        assert!(!answers_with(failing, &v));
        // Nothing listens: not ready, and the wait ends at its limit.
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let started = Instant::now();
        assert!(!wait_ready(closed, &v, Duration::from_millis(10)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
