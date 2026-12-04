//! Requirement 10: The binary: it refuses mainnet, refuses private peers outside the
//! development network, and stops cleanly on a line `stop` on its standard
//! input.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_qubiqoind"))
}

/// Runs the binary to its end (it must end by itself) and returns
/// (exit code, stdout, stderr).
fn run_to_end(args: &[&str]) -> (i32, String, String) {
    let mut child = bin()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    let started = Instant::now();
    loop {
        match child.try_wait().expect("wait") {
            Some(status) => {
                let mut out = String::new();
                let mut err = String::new();
                child
                    .stdout
                    .take()
                    .unwrap()
                    .read_to_string(&mut out)
                    .unwrap();
                child
                    .stderr
                    .take()
                    .unwrap()
                    .read_to_string(&mut err)
                    .unwrap();
                return (status.code().unwrap_or(-1), out, err);
            }
            None if started.elapsed() > Duration::from_secs(30) => {
                let _ = child.kill();
                panic!("the binary kept running with {args:?}");
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[test]
fn the_binary_refuses_mainnet() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap();
    for args in [
        vec!["--network", "mainnet", "--data-dir", d, "--no-seeds"],
        // Mainnet is the default network: still refused.
        vec!["--data-dir", d, "--no-seeds"],
    ] {
        let (code, out, err) = run_to_end(&args);
        assert_ne!(code, 0, "{args:?}");
        assert!(
            err.contains("has not been launched") && err.contains("refuses"),
            "a clear message: {err}"
        );
        assert!(!out.contains("ready"), "{out}");
    }
    // Nothing was created: no chain, no identity, no lock.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_binary_refuses_private_peers_outside_devnet() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path().to_str().unwrap();
    let (code, out, err) = run_to_end(&[
        "--network",
        "testnet",
        "--allow-private-peers",
        "--data-dir",
        d,
        "--no-seeds",
        "--listen",
        "127.0.0.1:0",
        "--rpc",
        "127.0.0.1:0",
    ]);
    assert_ne!(code, 0);
    assert!(err.contains("--allow-private-peers"), "{err}");
    assert!(err.contains("devnet"), "{err}");
    assert!(!out.contains("ready"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn stop_on_stdin_shuts_the_node_down_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = bin()
        .args([
            "--network",
            "devnet",
            "--data-dir",
            dir.path().to_str().unwrap(),
            "--no-seeds",
            "--allow-private-peers",
            "--listen",
            "127.0.0.1:0",
            "--rpc",
            "127.0.0.1:0",
            "--stdin-control",
            "--log-level",
            "warn",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();

    // The node says when it is ready.
    let ready = lines.next().expect("a line").expect("readable");
    assert!(
        ready.starts_with("qubiqoind ready api=127.0.0.1:"),
        "{ready}"
    );
    assert!(ready.contains(" p2p=127.0.0.1:"), "{ready}");

    // Other lines are not commands.
    stdin.write_all(b"status\nSTOP\n\n").unwrap();
    stdin.flush().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(child.try_wait().unwrap().is_none(), "still running");

    stdin.write_all(b"stop\n").unwrap();
    stdin.flush().unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if started.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            panic!("the node did not stop on `stop`");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0), "a clean stop exits with 0");
    let rest: Vec<String> = lines.map_while(Result::ok).collect();
    assert!(rest.iter().any(|l| l == "qubiqoind stopped"), "{rest:?}");
    // The peer book and the node identity were written, the lock is free.
    assert!(dir.path().join("peers.dat").exists());
    assert!(dir.path().join("node-identity.key").exists());
    assert!(dir.path().join("chain.redb").exists());
}

#[test]
fn the_binary_describes_its_flags() {
    let (code, out, _) = run_to_end(&["--help"]);
    assert_eq!(code, 0);
    for flag in [
        "--network",
        "--data-dir",
        "--listen",
        "--rpc",
        "--peer",
        "--no-seeds",
        "--mode",
        "--prune-keep",
        "--relay",
        "--portmap",
        "--reach",
        "--allow-private-peers",
        "--log-level",
        "--stdin-control",
    ] {
        assert!(out.contains(flag), "{flag} is missing from --help");
    }
}
