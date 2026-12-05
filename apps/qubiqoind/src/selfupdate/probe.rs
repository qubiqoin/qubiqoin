//! "Start it and check that it answers": the checks a new program passes
//! before it replaces the running one, and after.
//!
//! * [`ProcessProber`] runs the staged program twice before anything is
//!   replaced: `--version` must print the signed version, and a start on the
//!   same network in a new scratch folder, on loopback, without seeds, must
//!   print `qubiqoind ready` within [`PROBE_READY_TIMEOUT`]. The node's own
//!   data is not touched.
//! * [`wait_ready`] asks a node's API (`GET /v1/info`) until it answers with
//!   the expected version: after the restart, before the update counts.

use qubiqoin_update::Version;
use std::io::{BufRead as _, Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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

/// Whether the node whose API is at `api` answers `/v1/info` with
/// `qubiqoind/<version>`.
pub fn answers_with(api: SocketAddr, version: &Version) -> bool {
    local_get(api, "/v1/info", Duration::from_secs(3))
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .is_some_and(|v| v["version"].as_str() == Some(&format!("qubiqoind/{version}")))
}

/// Asks until the node answers with `version` or `limit` has passed.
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

    #[test]
    fn a_node_counts_as_ready_only_with_the_expected_version() {
        let v = Version::parse("9.0.0").unwrap();
        let good = serve(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"network\":\"devnet\",\"version\":\"qubiqoind/9.0.0\"}",
        );
        assert!(answers_with(good, &v));
        let old = serve("HTTP/1.1 200 OK\r\n\r\n{\"version\":\"qubiqoind/0.1.0\"}");
        assert!(!answers_with(old, &v));
        let failing = serve("HTTP/1.1 503 Service Unavailable\r\n\r\n{}");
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
