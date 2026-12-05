// qubiqoin-healthcheck: asks the node in this container for one API path over
// loopback and says whether it answered 200.
//
// It exists because the runtime image has no curl, wget or Python, and a
// container health check has to run something. It is built with plain
// `rustc` (standard library only, no crates) in the builder stage of
// deploy/docker/Dockerfile.
//
//   qubiqoin-healthcheck                      exit 0 when GET /v1/info is 200
//   qubiqoin-healthcheck --print /v1/supply   also write the body to stdout
//   qubiqoin-healthcheck --port 42334         use this port
//
// What it can do is deliberately small: a GET to 127.0.0.1, nothing else.
// It cannot send a POST, cannot reach another host and reads no file except
// /proc/1/cmdline (to learn the node's API port).
//
// The port, first match wins:
//   1. --port N
//   2. the environment variable QUBIQOIN_HEALTH_PORT
//   3. `--rpc <addr>:<port>` on the node's command line (process 1)
//   4. `--network <name>` on the node's command line, else QUBIQOIN_NETWORK:
//      mainnet 40334, testnet 41334, devnet 42334
//   5. 40334
//
// Exit status: 0 healthy, 1 not healthy (what Docker's HEALTHCHECK expects),
// 2 for a command line that cannot be used.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

const MAX_BODY: usize = 64 << 20;

fn network_port(name: &str) -> Option<u16> {
    match name {
        "mainnet" => Some(40334),
        "testnet" => Some(41334),
        "devnet" => Some(42334),
        _ => None,
    }
}

/// The value of `--flag value` or `--flag=value` in a command line.
fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let with_eq = format!("{flag}=");
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == flag {
            return it.next().cloned();
        }
        if let Some(v) = a.strip_prefix(&with_eq) {
            return Some(v.to_string());
        }
    }
    None
}

/// The API port the node (process 1) was started with, as far as its
/// command line says.
fn port_from_node_cmdline() -> Option<u16> {
    let raw = std::fs::read("/proc/1/cmdline").ok()?;
    let args: Vec<String> = raw
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    if let Some(rpc) = flag_value(&args, "--rpc") {
        if let Some((_, port)) = rpc.rsplit_once(':') {
            if let Ok(p) = port.parse::<u16>() {
                return Some(p);
            }
        }
    }
    flag_value(&args, "--network").and_then(|n| network_port(&n))
}

fn default_port() -> u16 {
    if let Some(p) = std::env::var("QUBIQOIN_HEALTH_PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
    {
        return p;
    }
    if let Some(p) = port_from_node_cmdline() {
        return p;
    }
    std::env::var("QUBIQOIN_NETWORK")
        .ok()
        .and_then(|n| network_port(n.trim()))
        .unwrap_or(40334)
}

fn usage() -> ExitCode {
    eprintln!("usage: qubiqoin-healthcheck [--port N] [--print] [/v1/path]");
    ExitCode::from(2)
}

fn fetch(port: u16, path: &str) -> Result<(u16, Vec<u8>), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("connect {addr}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok();
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    // HTTP/1.0: the answer is never chunked and ends when the node closes.
    let req = format!(
        "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nUser-Agent: qubiqoin-healthcheck\r\n\r\n"
    );
    s.write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut all = Vec::new();
    s.take(MAX_BODY as u64 + 65536)
        .read_to_end(&mut all)
        .map_err(|e| format!("read: {e}"))?;
    let head_end = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("the answer is not HTTP")?;
    let head = String::from_utf8_lossy(&all[..head_end]).into_owned();
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or("the answer has no status line")?;
    Ok((status, all[head_end + 4..].to_vec()))
}

fn main() -> ExitCode {
    let mut port: Option<u16> = None;
    let mut print = false;
    let mut path = String::from("/v1/info");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--print" => print = true,
            "--port" => match args.next().and_then(|v| v.parse::<u16>().ok()) {
                Some(p) => port = Some(p),
                None => return usage(),
            },
            p if p.starts_with('/') => path = p.to_string(),
            _ => return usage(),
        }
    }
    // A path is sent as it is: refuse anything that could end the request
    // line early.
    if path.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return usage();
    }
    let port = port.unwrap_or_else(default_port);
    match fetch(port, &path) {
        Ok((status, body)) => {
            if print {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(&body);
                if !body.ends_with(b"\n") {
                    let _ = out.write_all(b"\n");
                }
            }
            if status == 200 {
                ExitCode::SUCCESS
            } else {
                eprintln!("qubiqoin-healthcheck: 127.0.0.1:{port}{path} answered {status}");
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("qubiqoin-healthcheck: {e}");
            ExitCode::from(1)
        }
    }
}
