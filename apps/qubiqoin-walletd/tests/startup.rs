//! The daemon starts and stops in the build profile of the test itself
//! (`docs/audit/2026-12-05-pre-launch-delta-2.md`, QBQ-A3-7): a build with
//! debug assertions used to stop at start, because the blocking HTTP
//! client of the node source was made on a thread of the asynchronous
//! runtime. Needs no node: the daemon is pointed at a loopback port where
//! nothing listens, and answers anyway. Logical ports 43490 and 43491, each
//! a free port of its own (`devnet::port`).

mod support;

use qubiqoin_crypto::kdf::Argon2Params;
use serde_json::json;
use std::time::{Duration, Instant};
use support::devnet::{port_is_open, work_dir};
use support::{PASSWORD, Rpc, start_walletd, test_wallet, walletd_args};

fn p(logical: u16) -> u16 {
    support::devnet::port(43490, logical)
}

#[test]
fn the_daemon_starts_answers_and_stops_in_this_build_profile() {
    let work = work_dir("walletd-startup");
    let wallet_file = work.join("hot.qbq");
    let mut wallet = test_wallet(0xF1, 3);
    wallet
        .save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(wallet);
    let datadir = work.join("d");
    let nowhere = format!("http://127.0.0.1:{}", p(43491));
    let args = walletd_args(&datadir, &wallet_file, &nowhere, p(43490), &[]);
    let mut daemon = start_walletd(&work, "walletd", &args, p(43490));
    let rpc = Rpc::with_cookie(p(43490), &datadir);
    let info = rpc.call("getwalletinfo", json!([]));
    let help = rpc.call("help", json!(["getrequest"]));
    let unknown = rpc.call("getrequest", json!(["nothing-yet"]));
    let started = Instant::now();
    let exit = daemon.stop();
    let log = daemon.log_text();
    assert!(info.ok(), "getwalletinfo: {}", info.text);
    assert!(
        help.ok() && help.str().starts_with("getrequest"),
        "{}",
        help.text
    );
    assert_eq!(unknown.code(), -5, "{}", unknown.text);
    assert_eq!(exit, Some(0), "the daemon stops in order:\n{log}");
    assert!(started.elapsed() < Duration::from_secs(30));
    assert!(!log.contains("panicked"), "{log}");
    assert!(!port_is_open(p(43490)));
}
