//! A request id is reserved on disk before a payment is signed and stays
//! bound to one outcome (`docs/audit/2026-12-05-pre-launch-delta-2.md`,
//! QBQ-A3-1): across clients that hang up, two connections with one id at
//! the same moment, and a daemon that is killed at any step of a send and
//! started again.
//!
//! The real daemon binary against a real `qubiqoind` and the real miner on
//! a loopback devnet (release binaries, see `support::devnet`). The daemon
//! is killed at the step under test: it is started with the test pause
//! point of that step armed (`QUBIQOIN_WALLETD_TEST_PAUSE`, honoured on
//! the development network only), the test waits until the daemon says it
//! has stopped there, and ends the process. "During signing" needs no
//! pause point: the process is killed while the request is in progress and
//! its signature is being made. One story is run once; the tests assert on
//! what it recorded. Logical ports 43480 to 43485, each a free port of its
//! own (`devnet::port`).

mod support;

use qubiqoin_core::address::Address;
use qubiqoin_core::emission::COIN;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::transfer::base64_encode;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use support::devnet::{Miner, Node, Proc, port_is_open, work_dir};
use support::{
    Checks, Customer, NET, PASSWORD, Rpc, confirm, test_wallet, wait_synced, wait_until,
    walletd_args,
};

const P2P: u16 = 43480;
const NODE_API: u16 = 43481;
const RPC: u16 = 43485;

/// The real port of one of the logical ports above (`devnet::port`).
fn p(logical: u16) -> u16 {
    support::devnet::port(43480, logical)
}

/// The amount of every withdrawal of the story: 0.1 QBQ.
const AMOUNT: u64 = 10_000_000;

/// Starts the daemon with the environment `env` and waits for its port.
fn start(work: &Path, name: &str, args: &[String], env: &[(&str, &str)]) -> Proc {
    let mut proc = Proc::spawn_env(
        name,
        Path::new(env!("CARGO_BIN_EXE_qubiqoin-walletd")),
        args,
        &work.join(format!("{name}.log")),
        env,
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while !port_is_open(p(RPC)) {
        assert!(
            proc.is_running() && Instant::now() < deadline,
            "{name} did not start:\n{}",
            proc.log_text()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    proc
}

/// Posts a JSON-RPC call and returns the open connection without reading
/// the answer: a client that will hang up, or whose daemon will die.
fn post_and_leave(datadir: &Path, method: &str, params: &Value) -> TcpStream {
    let cookie = std::fs::read_to_string(datadir.join(".cookie")).expect("cookie");
    let body = json!({"jsonrpc": "1.0", "id": 1, "method": method, "params": params}).to_string();
    let mut s = TcpStream::connect(("127.0.0.1", p(RPC))).expect("connect");
    write!(
        s,
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Basic {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        p(RPC),
        base64_encode(cookie.as_bytes()),
        body.len()
    )
    .expect("write");
    s.flush().expect("flush");
    s
}

/// The distinct transactions the daemon lists as sends to `address`.
fn sends_to(rpc: &Rpc, address: &str) -> BTreeSet<String> {
    rpc.call("listtransactions", json!(["*", 1000]))
        .result()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|t| t["category"] == "send" && t["address"] == address)
        .filter_map(|t| t["txid"].as_str().map(str::to_string))
        .collect()
}

fn received(customer: &mut Customer, address: &str) -> u64 {
    customer.sync();
    customer.received_at(&Address::decode_for(NET, address).expect("address"))
}

/// Sends `params` until the answer is not "being worked on" (-4 with that
/// text).
fn send_until_done(rpc: &Rpc, params: &Value) -> support::Reply {
    let started = Instant::now();
    loop {
        let r = rpc.call("sendtoaddress", params.clone());
        if r.ok()
            || !r.message().contains("being worked on")
            || started.elapsed() > Duration::from_secs(300)
        {
            return r;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// One way the daemon is killed during a send.
struct Crash {
    /// The name of the step, also the check group.
    name: &'static str,
    /// The armed pause point; `None`: killed while the signature is made.
    point: Option<&'static str>,
    /// Whether the transaction was recorded before the kill.
    recorded: bool,
}

const CRASHES: [Crash; 6] = [
    Crash {
        name: "after reservation",
        point: Some("reserved"),
        recorded: false,
    },
    Crash {
        name: "during signing",
        point: None,
        recorded: false,
    },
    Crash {
        name: "after signing",
        point: Some("signed"),
        recorded: false,
    },
    Crash {
        name: "between the wallet state and the ledger",
        point: Some("saved-wallet-state"),
        recorded: true,
    },
    Crash {
        name: "after recording, before the broadcast",
        point: Some("committed"),
        recorded: true,
    },
    Crash {
        name: "after the broadcast, before its answer is recorded",
        point: Some("submitted"),
        recorded: true,
    },
];

fn run() -> Checks {
    let c = Checks::default();
    let work = work_dir("walletd-request-ids");
    let mut node = Node::start(&work, "node", p(P2P), p(NODE_API), &[]);

    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(0xE1, 3);
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);

    let mut customer = Customer::new(0xE2, &node);
    let mut miner = Miner::start_pair(
        &work,
        "miner",
        &node.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    miner.mine_to(&node, 8);
    customer.earn(&mut miner, &node, 8 * COIN);

    let datadir = work.join("d");
    let args = walletd_args(
        &datadir,
        &wallet_file,
        &node.url(),
        p(RPC),
        &["--keypool", "6", "--lookahead", "0"],
    );
    let mut daemon = start(&work, "walletd-0", &args, &[]);
    let mut rpc = Rpc::with_cookie(p(RPC), &datadir);
    rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc, &node);
    let addresses: Vec<String> = (0..6)
        .map(|i| rpc.must("getnewaddress", json!([format!("c{i}")])).str())
        .collect();
    let outs: Vec<(&str, u64)> = addresses.iter().map(|a| (a.as_str(), COIN)).collect();
    customer.deposit(&mut miner, &node, &outs);
    wait_synced(&rpc, &node);
    assert_eq!(rpc.balance(), 6 * COIN, "the deposits arrived");

    // ---- Two connections with one id at the same moment, both hang up ----
    let to = customer.new_address().encode();
    let params = json!([to, "0.10000000", "", "", false, "dup-1"]);
    let a = post_and_leave(&datadir, "sendtoaddress", &params);
    let b = post_and_leave(&datadir, "sendtoaddress", &params);
    std::thread::sleep(Duration::from_millis(300));
    drop(a);
    drop(b);
    let mut planned = String::new();
    wait_until("the request is reserved", 60, || {
        let r = rpc.call("getrequest", json!(["dup-1"]));
        planned = r.result()["txid"].as_str().unwrap_or_default().to_string();
        r.ok() && r.result()["state"] == "in_progress" && planned.len() == 64
    });
    c.check(
        "concurrent: while the payment is made, getrequest says in_progress and names its transaction",
        planned.len() == 64,
        &planned,
    );
    let busy = rpc.call("sendtoaddress", params.clone());
    c.check(
        "concurrent: a third send with the id while it is in progress is -4 and starts nothing",
        busy.code() == -4
            && busy.message().contains("being worked on")
            && busy.message().contains(&planned),
        busy.brief(),
    );
    let other = rpc.call(
        "sendtoaddress",
        json!([to, "0.20000000", "", "", false, "dup-1"]),
    );
    c.check(
        "concurrent: the same id with another amount is refused with its own error (-8)",
        other.code() == -8 && other.message().contains("another payment"),
        other.brief(),
    );
    let done = send_until_done(&rpc, &params);
    std::thread::sleep(Duration::from_secs(5));
    let seen = sends_to(&rpc, &to);
    c.check(
        "concurrent: the retry returns the transaction that was reserved, and only one was made",
        done.ok() && done.str() == planned && seen.len() == 1,
        format!("{} / {seen:?}", done.brief()),
    );
    let g = rpc.call("getrequest", json!(["dup-1"]));
    c.check(
        "concurrent: getrequest then says sent with that transaction",
        g.ok()
            && (g.result()["state"] == "sent" || g.result()["state"] == "unknown")
            && g.result()["txid"] == planned.as_str()
            && g.result()["error"].is_null(),
        g.brief(),
    );
    confirm(&mut miner, &node, &planned);
    wait_synced(&rpc, &node);
    c.check(
        "concurrent: the customer was paid exactly once",
        received(&mut customer, &to) == AMOUNT,
        received(&mut customer, &to),
    );
    let g = rpc.call("getrequest", json!(["dup-1"]));
    c.check(
        "concurrent: once in a block getrequest says sent with its confirmations",
        g.result()["state"] == "sent" && g.result()["confirmations"].as_i64() >= Some(1),
        g.brief(),
    );
    let unknown = rpc.call("getrequest", json!(["never-used"]));
    let bad = rpc.call("getrequest", json!(["with space"]));
    c.check(
        "concurrent: getrequest of an id never used is -5, of a malformed id -8",
        unknown.code() == -5 && bad.code() == -8,
        format!("{} / {}", unknown.brief(), bad.brief()),
    );

    // ---- The daemon is killed at each step of a send ----
    for (i, crash) in CRASHES.iter().enumerate() {
        let group = format!("crash {}:", crash.name);
        let _ = daemon.stop();
        let env: Vec<(&str, &str)> = crash
            .point
            .map(|point| ("QUBIQOIN_WALLETD_TEST_PAUSE", point))
            .into_iter()
            .collect();
        daemon = start(&work, &format!("walletd-{}a", i + 1), &args, &env);
        rpc = Rpc::with_cookie(p(RPC), &datadir);
        rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
        wait_synced(&rpc, &node);
        let before = rpc.balance();
        let to = customer.new_address().encode();
        let id = format!("crash-{}", i + 1);
        let params = json!([to, "0.10000000", "", "", false, id]);
        let conn = post_and_leave(&datadir, "sendtoaddress", &params);
        match crash.point {
            Some(point) => {
                let marker = format!("paused at test point {point}");
                wait_until(&format!("the daemon pauses at {point}"), 120, || {
                    daemon.log_text().contains(&marker)
                });
                if point != "saved-wallet-state" {
                    // The engine is free: what it has decided so far.
                    let g = rpc.call("getrequest", json!([id]));
                    let expected = if crash.recorded {
                        "sent|unknown"
                    } else {
                        "in_progress"
                    };
                    c.check(
                        &format!("{group} at the kill the request is {expected}"),
                        g.ok() && expected.split('|').any(|s| g.result()["state"] == s),
                        g.brief(),
                    );
                }
            }
            None => {
                wait_until("the request is in progress", 60, || {
                    rpc.call("getrequest", json!([id])).result()["state"] == "in_progress"
                });
                std::thread::sleep(Duration::from_millis(800));
                let log = daemon.log_text();
                c.check(
                    &format!(
                        "{group} at the kill the request is in_progress and nothing was sent yet"
                    ),
                    rpc.call("getrequest", json!([id])).result()["state"] == "in_progress"
                        && !log.contains(" input(s), "),
                    "",
                );
            }
        }
        daemon.kill();
        drop(conn);

        // Started again, without the pause point; once with the request id
        // required.
        let mut extra = args.clone();
        let required = crash.point == Some("submitted");
        if required {
            extra.push("--require-request-id".into());
        }
        daemon = start(&work, &format!("walletd-{}b", i + 1), &extra, &[]);
        rpc = Rpc::with_cookie(p(RPC), &datadir);
        rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
        wait_synced(&rpc, &node);
        let g = rpc.call("getrequest", json!([id]));
        let retry = rpc.call("sendtoaddress", params.clone());
        if crash.recorded {
            let txid = g.result()["txid"].as_str().unwrap_or_default().to_string();
            c.check(
                &format!("{group} after the restart the request is sent, and the retry returns its transaction"),
                g.ok()
                    && (g.result()["state"] == "sent" || g.result()["state"] == "unknown")
                    && txid.len() == 64
                    && retry.ok()
                    && retry.str() == txid,
                format!("{} / {}", g.brief(), retry.brief()),
            );
            confirm(&mut miner, &node, &txid);
            wait_synced(&rpc, &node);
            std::thread::sleep(Duration::from_millis(500));
            let again = rpc.call("sendtoaddress", params.clone());
            c.check(
                &format!("{group} the customer was paid exactly once"),
                received(&mut customer, &to) == AMOUNT
                    && sends_to(&rpc, &to).len() == 1
                    && again.str() == txid,
                format!(
                    "received {}, sends {:?}",
                    received(&mut customer, &to),
                    sends_to(&rpc, &to)
                ),
            );
        } else {
            c.check(
                &format!("{group} after the restart the request is failed and its coins are free"),
                g.ok()
                    && g.result()["state"] == "failed"
                    && g.result()["txid"].is_null()
                    && g.result()["error"]["message"]
                        .as_str()
                        .is_some_and(|m| m.contains("stopped before"))
                    && rpc.balance() == before,
                format!("{} / balance {} -> {}", g.brief(), before, rpc.balance()),
            );
            c.check(
                &format!("{group} the retry with the id answers that failure and builds nothing"),
                retry.code() == -4
                    && retry.message().contains("stopped before")
                    && rpc.balance() == before
                    && sends_to(&rpc, &to).is_empty(),
                retry.brief(),
            );
            let fresh = json!([to, "0.10000000", "", "", false, format!("{id}-new")]);
            let paid = rpc.call("sendtoaddress", fresh);
            confirm(&mut miner, &node, &paid.str());
            wait_synced(&rpc, &node);
            c.check(
                &format!("{group} under a new id the customer is paid exactly once"),
                paid.ok()
                    && received(&mut customer, &to) == AMOUNT
                    && sends_to(&rpc, &to).len() == 1,
                format!(
                    "{} / received {}",
                    paid.brief(),
                    received(&mut customer, &to)
                ),
            );
        }
        if required {
            let no_id = rpc.call("sendtoaddress", json!([to, "0.10000000"]));
            c.check(
                "require: with --require-request-id a send without an id is refused (-8)",
                no_id.code() == -8 && no_id.message().contains("require-request-id"),
                no_id.brief(),
            );
        }
    }

    // ---- The end ----
    let exit = daemon.stop();
    miner.stop();
    node.stop();
    std::thread::sleep(Duration::from_millis(300));
    c.check(
        "end: the daemon stopped in order and no port is left open",
        exit == Some(0) && ![p(P2P), p(NODE_API), p(RPC)].into_iter().any(port_is_open),
        format!("exit {exit:?}"),
    );
    c
}

fn story() -> &'static Checks {
    static STORY: OnceLock<Checks> = OnceLock::new();
    STORY.get_or_init(run)
}

#[test]
fn two_connections_with_one_id_that_hang_up_make_one_payment() {
    story().assert_group("concurrent:");
}

#[test]
fn killed_after_the_reservation() {
    story().assert_group("crash after reservation:");
}

#[test]
fn killed_during_signing() {
    story().assert_group("crash during signing:");
}

#[test]
fn killed_after_signing() {
    story().assert_group("crash after signing:");
}

#[test]
fn killed_between_the_wallet_state_and_the_ledger() {
    story().assert_group("crash between the wallet state and the ledger:");
}

#[test]
fn killed_after_recording_before_the_broadcast() {
    story().assert_group("crash after recording, before the broadcast:");
}

#[test]
fn killed_after_the_broadcast_before_its_answer_is_recorded() {
    story().assert_group("crash after the broadcast, before its answer is recorded:");
}

#[test]
fn a_send_without_an_id_can_be_refused() {
    story().assert_group("require:");
}

#[test]
fn the_daemon_stops_in_order() {
    story().assert_group("end:");
}
