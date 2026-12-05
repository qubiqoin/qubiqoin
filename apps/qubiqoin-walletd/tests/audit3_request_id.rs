//! Audit of 2026-12-05 (second delta), QBQ-A3-1: a request id and a client
//! that hangs up.
//!
//! The real daemon against a real `qubiqoind` and the real miner on a
//! loopback devnet (release binaries, see `support::devnet`), with a proxy
//! between the daemon and its node that delays every request, so that
//! planning a payment takes a few seconds as it does against a slow or
//! remote node.
//!
//! An exchange sends `sendtoaddress` with a request id, its HTTP client
//! gives up before the answer and closes the connection, and the exchange
//! asks again with the same id: what the request id exists for. The
//! customer must be paid once.
//!
//! Run with `--release`: a daemon built with debug assertions does not
//! start (QBQ-A3-7).

mod support;

use qubiqoin_core::emission::COIN;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::transfer::base64_encode;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use support::devnet::{Miner, Node, work_dir};
use support::{
    Customer, PASSWORD, Rpc, confirm, start_walletd, test_wallet, wait_synced, walletd_args,
};

fn p(logical: u16) -> u16 {
    support::devnet::port(43460, logical)
}

/// Forwards every HTTP request to the node after `delay_ms`.
struct SlowProxy {
    delay_ms: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn forward(mut client: TcpStream, upstream: u16, delay: u64) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(30)));
    let mut req = Vec::new();
    let mut buf = [0u8; 16384];
    let head_end = loop {
        match client.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => req.extend_from_slice(&buf[..n]),
        }
        if let Some(p) = find(&req, b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&req[..head_end]).into_owned();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("").to_string();
    let mut len = 0usize;
    let mut ctype = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
            if k.eq_ignore_ascii_case("content-type") {
                ctype = v.trim().to_string();
            }
        }
    }
    while req.len() < head_end + len {
        match client.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => req.extend_from_slice(&buf[..n]),
        }
    }
    std::thread::sleep(Duration::from_millis(delay));
    let Ok(mut node) = TcpStream::connect(("127.0.0.1", upstream)) else {
        return;
    };
    let mut out = format!(
        "{first}\r\nHost: 127.0.0.1:{upstream}\r\nConnection: close\r\nContent-Length: {len}\r\n"
    );
    if !ctype.is_empty() {
        out.push_str(&format!("Content-Type: {ctype}\r\n"));
    }
    out.push_str("\r\n");
    if node.write_all(out.as_bytes()).is_err()
        || node.write_all(&req[head_end..head_end + len]).is_err()
    {
        return;
    }
    let mut resp = Vec::new();
    if node.read_to_end(&mut resp).is_ok() {
        let _ = client.write_all(&resp);
    }
}

impl SlowProxy {
    fn start(port: u16, upstream: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("proxy port");
        listener.set_nonblocking(true).unwrap();
        let delay_ms = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (d, s) = (delay_ms.clone(), stop.clone());
        std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((c, _)) => {
                        let _ = c.set_nonblocking(false);
                        let delay = d.load(Ordering::SeqCst);
                        std::thread::spawn(move || forward(c, upstream, delay));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(3)),
                }
            }
        });
        Self { delay_ms, stop }
    }
    fn set_delay(&self, ms: u64) {
        self.delay_ms.store(ms, Ordering::SeqCst);
    }
}

impl Drop for SlowProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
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

#[test]
fn a_retry_after_a_hang_up_does_not_pay_twice() {
    let work = work_dir("walletd-audit3-request-id");
    let mut node = Node::start(&work, "node", p(43460), p(43461), &[]);
    let proxy = SlowProxy::start(p(43462), p(43461));
    let proxy_url = format!("http://127.0.0.1:{}", p(43462));

    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(0xA3, 3);
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);

    let mut customer = Customer::new(0xA4, &node);
    let mut miner = Miner::start_pair(
        &work,
        "miner",
        &node.url(),
        &customer.mining[0],
        &customer.mining[1],
        3,
    );
    miner.mine_to(&node, 8);
    customer.earn(&mut miner, &node, 5 * COIN);

    let datadir = work.join("d");
    let args = walletd_args(
        &datadir,
        &wallet_file,
        &proxy_url,
        p(43465),
        &["--keypool", "6", "--lookahead", "0"],
    );
    let mut daemon = start_walletd(&work, "walletd", &args, p(43465));
    let rpc = Rpc::with_cookie(p(43465), &datadir);
    rpc.must("walletpassphrase", json!([PASSWORD, 36000]));
    wait_synced(&rpc, &node);
    let addresses: Vec<String> = (0..4)
        .map(|i| rpc.must("getnewaddress", json!([format!("c{i}")])).str())
        .collect();
    let outs: Vec<(&str, u64)> = addresses.iter().map(|a| (a.as_str(), COIN)).collect();
    customer.deposit(&mut miner, &node, &outs);
    wait_synced(&rpc, &node);
    assert_eq!(rpc.balance(), 4 * COIN, "the deposits arrived");

    let to = customer.new_address().encode();
    let params = json!([to, "0.30000000", "", "", false, "a3-withdrawal-1"]);

    // Every request of the daemon to its node now takes a second.
    proxy.set_delay(1_000);

    // The exchange's first attempt: its client gives up after 600 ms and
    // closes the connection.
    let cookie = std::fs::read_to_string(datadir.join(".cookie")).unwrap();
    let body =
        json!({"jsonrpc": "1.0", "id": 1, "method": "sendtoaddress", "params": params}).to_string();
    let mut first = TcpStream::connect(("127.0.0.1", p(43465))).unwrap();
    write!(
        first,
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Basic {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        p(43465),
        base64_encode(cookie.as_bytes()),
        body.len()
    )
    .unwrap();
    first.flush().unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let _ = first.shutdown(std::net::Shutdown::Both);
    drop(first);
    std::thread::sleep(Duration::from_millis(200));

    // The retry with the same request id, as the documentation asks.
    let started = Instant::now();
    let second = loop {
        let r = rpc.call("sendtoaddress", params.clone());
        if r.ok() || r.code() != -4 || started.elapsed() > Duration::from_secs(300) {
            break r;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(second.ok(), "the retry: {}", second.text);
    proxy.set_delay(0);

    // Whatever the first attempt still does, it does within this time.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut seen = sends_to(&rpc, &to);
    while Instant::now() < deadline && seen.len() < 2 {
        std::thread::sleep(Duration::from_millis(500));
        seen = sends_to(&rpc, &to);
    }
    for txid in &seen {
        confirm(&mut miner, &node, txid);
    }
    wait_synced(&rpc, &node);
    customer.sync();
    let paid = customer
        .received_at(&qubiqoin_core::address::Address::decode_for(support::NET, &to).unwrap());
    let _ = daemon.stop();
    miner.stop();
    node.stop();
    let detail: Vec<Value> = seen.iter().map(|t| json!(t)).collect();
    assert_eq!(
        (seen.len(), paid),
        (1, 30_000_000),
        "one request id, {} transactions {detail:?}; the customer received {paid} qubit for a \
         payment of 30000000",
        seen.len()
    );
}
