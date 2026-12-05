//! Pre-launch delta audit 2026-12-05 (docs/audit/2026-12-05-pre-launch-delta.md),
//! finding QBQ-A2-2: the check after the restart of an updated node.
//!
//! `qubiqoind self-update` (root, `qubiqoin-update.service`) replaces the
//! programs, restarts `qubiqoind.service` and then asks
//! `GET /v1/info` on 127.0.0.1:<API port> until the answer names the new
//! version (`selfupdate::probe::wait_ready`, 180 s). Whatever answers on
//! that port decides: a process of any local account that binds the port
//! while the node restarts can confirm a node that does not run, or keep
//! the new version from ever being confirmed, which rolls it back and
//! records it as failed for good on this host (`failed-version`).

use qubiqoin_update::Version;
use qubiqoind::selfupdate::probe::{answers_with, wait_ready};
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener};
use std::time::Duration;

/// A process that is not the node: it answers every request with the
/// version it was told.
fn impostor(version: &str) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = format!("{{\"version\":\"qubiqoind/{version}\",\"network\":\"mainnet\"}}");
    std::thread::spawn(move || {
        for stream in listener.incoming().take(8) {
            let Ok(mut s) = stream else { continue };
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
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

/// Before the resolution this test showed what the check rested on: an
/// answer on the port. After it (QBQ-A2-2, resolution): an impostor can
/// still make the wait run out, which only counts as one failed attempt
/// (retried after an hour; `selfupdate::Failures`), but it cannot confirm,
/// even while a restart of exactly that version is armed; the restarted
/// process, which knows the one-time token and has the id the restarter
/// started, does.
#[test]
fn only_the_restarted_process_satisfies_the_readiness_check() {
    use qubiqoind::selfupdate::probe::{Restart, new_restart_token, restart_proof};
    let new = Version::parse("9.9.9").unwrap();
    assert!(!wait_ready(impostor("0.1.0"), &new, Duration::from_secs(2)));
    let token = new_restart_token();
    let _armed = Restart {
        version: new.clone(),
        pid: std::process::id(),
        token: Some(token),
    }
    .arm();
    assert!(!answers_with(impostor("9.9.9"), &new));
    // The restarted process: it echoes the proof for the challenge.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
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
            let hex_challenge = text
                .split("challenge=")
                .nth(1)
                .unwrap_or("")
                .get(..64)
                .unwrap_or("");
            let challenge: [u8; 32] = hex::decode(hex_challenge).unwrap().try_into().unwrap();
            let body = format!(
                "{{\"version\":\"qubiqoind/9.9.9\",\"pid\":{},\"proof\":\"{}\"}}",
                std::process::id(),
                hex::encode(restart_proof(&token, &challenge))
            );
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = s.shutdown(std::net::Shutdown::Write);
        }
    });
    assert!(answers_with(addr, &new));
}

/// The property the update path should have: only the restarted service
/// itself (for example its systemd main process, or a token only root and
/// the service can read) can confirm that the new version runs.
#[test]
fn a_process_other_than_the_restarted_node_cannot_confirm_an_update() {
    let new = Version::parse("9.9.9").unwrap();
    assert!(
        !answers_with(impostor("9.9.9"), &new),
        "an unrelated local process confirmed the update"
    );
}
