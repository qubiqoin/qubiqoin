//! Independent audit of `qubiqoin-walletd`, 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`).
//!
//! The real daemon binary against a real `qubiqoind` and the real miner on
//! a loopback devnet. One story is run once; the tests assert on what it
//! recorded. Logical ports 42720 to 42727, each a free port of its own
//! (`devnet::port`). Needs the release binaries of the node
//! and the miner (`QUBIQOIN_BIN_DIR`).
//!
//! Tests marked `#[ignore = "QBQ-W-n: ..."]` demonstrate a defect: they FAIL
//! on the audited commit and are written to PASS once the defect is fixed.
//! Run them with `-- --ignored`. The other tests confirm a property that was
//! checked and found to hold.
//!
//! Wallets use fixed TEST entropy and an obviously fake password.

#[path = "../../../crates/qubiqoin-client/tests/devnet/mod.rs"]
mod devnet;

use devnet::{Miner, Node, Proc, port_is_open, work_dir};
use qubiqoin_client::NodeSource;
use qubiqoin_client::amount::{format_qbq, parse_qbq};
use qubiqoin_core::Network;
use qubiqoin_core::address::Address;
use qubiqoin_core::emission::COIN;
use qubiqoin_core::tx::{OutPoint, Transaction};
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::ChainSource;
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::send::fee_for;
use qubiqoin_wallet_core::transfer::base64_encode;
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet, WalletOptions};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const NET: Network = Network::Devnet;
/// TEST password of the hot wallet file. Not a secret.
const PASSWORD: &str = "TEST-audit-walletd-password-not-a-secret";
/// TEST entropy of the hot wallet. Publicly known.
const HOT_ENTROPY: [u8; 48] = [0xA7; 48];
const CUSTOMER_ENTROPY: [u8; 48] = [0xA8; 48];

const P2P: u16 = 42720;
const NODE_API: u16 = 42721;
const PROXY: u16 = 42722;
const RPC_1: u16 = 42725;
const RPC_2: u16 = 42726;

// ---------------------------------------------------------------------------
// A proxy between the daemon and its node that can lose answers.
// ---------------------------------------------------------------------------

const PASS: u8 = 0;
/// `POST /v1/tx` reaches the node; the daemon is told 503. `GET /v1/tx/..`
/// is answered 503 without asking the node.
const LOSE_SUBMIT: u8 = 1;
/// `GET /v1/fee` is answered with a relay minimum of 0.01 QBQ per 1000
/// bytes.
const INFLATE_FEE: u8 = 2;
/// The fee rate the proxy claims in `INFLATE_FEE` mode, qubit per 1000 bytes.
const CLAIMED_RATE: u64 = 1_000_000;

struct AuditProxy {
    mode: Arc<AtomicU8>,
    stop: Arc<AtomicBool>,
    submits_forwarded: Arc<AtomicUsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn answer(client: &mut TcpStream, status: &str, body: &str) {
    let _ = client.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
    let _ = client.flush();
}

fn serve(mut client: TcpStream, upstream: u16, mode: u8, submits: &AtomicUsize) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(20)));
    let mut request = Vec::new();
    let mut buf = [0u8; 16384];
    let head_end = loop {
        match client.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
        if let Some(p) = find(&request, b"\r\n\r\n") {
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
    if mode == LOSE_SUBMIT && method == "GET" && path.starts_with("/v1/tx/") {
        answer(
            &mut client,
            "503 Service Unavailable",
            "{\"error\":{\"code\":\"busy\",\"message\":\"try again\"}}",
        );
        return;
    }
    if mode == INFLATE_FEE && method == "GET" && path.starts_with("/v1/fee") {
        let r = CLAIMED_RATE;
        answer(
            &mut client,
            "200 OK",
            &format!(
                "{{\"min_relay\":{r},\"estimates\":{{\"next\":{r},\"six\":{r},\"day\":{r}}},\"dust_threshold\":null}}"
            ),
        );
        return;
    }
    let Ok(mut node) = TcpStream::connect(("127.0.0.1", upstream)) else {
        answer(&mut client, "502 Bad Gateway", "{}");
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
    if mode == LOSE_SUBMIT && method == "POST" && path.starts_with("/v1/tx") {
        // The node has the request and has answered it. The answer is lost.
        if response.starts_with(b"HTTP/1.1 200") {
            submits.fetch_add(1, Ordering::SeqCst);
        }
        answer(
            &mut client,
            "503 Service Unavailable",
            "{\"error\":{\"code\":\"busy\",\"message\":\"try again\"}}",
        );
        return;
    }
    let _ = client.write_all(&response);
    let _ = client.flush();
}

impl AuditProxy {
    fn start(port: u16, upstream: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("proxy port");
        listener.set_nonblocking(true).expect("proxy listener");
        let mode = Arc::new(AtomicU8::new(PASS));
        let stop = Arc::new(AtomicBool::new(false));
        let submits_forwarded = Arc::new(AtomicUsize::new(0));
        let (m, s, c) = (mode.clone(), stop.clone(), submits_forwarded.clone());
        let thread = std::thread::spawn(move || {
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((client, _)) => {
                        let _ = client.set_nonblocking(false);
                        let mode = m.load(Ordering::SeqCst);
                        let c = c.clone();
                        std::thread::spawn(move || serve(client, upstream, mode, &c));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(3)),
                }
            }
        });
        Self {
            mode,
            stop,
            submits_forwarded,
            thread: Some(thread),
        }
    }
    fn set(&self, mode: u8) {
        self.mode.store(mode, Ordering::SeqCst);
    }
}

impl Drop for AuditProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC client
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Reply {
    status: u16,
    text: String,
    json: Value,
}

impl Reply {
    fn result(&self) -> &Value {
        &self.json["result"]
    }
    fn code(&self) -> i64 {
        self.json["error"]["code"].as_i64().unwrap_or(0)
    }
    fn message(&self) -> String {
        self.json["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
    fn ok(&self) -> bool {
        self.status == 200 && self.json["error"].is_null()
    }
    fn str(&self) -> String {
        self.result().as_str().unwrap_or_default().to_string()
    }
}

#[derive(Clone)]
struct Rpc {
    url: String,
    authorization: Option<String>,
}

impl Rpc {
    fn with_cookie(port: u16, datadir: &Path) -> Self {
        let cookie = std::fs::read_to_string(datadir.join(".cookie")).expect("cookie file");
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            authorization: Some(format!("Basic {}", base64_encode(cookie.as_bytes()))),
        }
    }

    fn send(&self, method: reqwest::Method, body: String, headers: &[(&str, &str)]) -> Reply {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(300))
            .no_proxy()
            .build()
            .expect("http client");
        let mut req = http
            .request(method, &self.url)
            .header("content-type", "application/json")
            .body(body);
        if let Some(a) = &self.authorization {
            req = req.header("authorization", a);
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send().expect("the daemon answers");
        let status = resp.status().as_u16();
        let text = resp.text().unwrap_or_default();
        Reply {
            status,
            json: serde_json::from_str(&text).unwrap_or(Value::Null),
            text,
        }
    }

    fn call(&self, method: &str, params: Value) -> Reply {
        self.send(
            reqwest::Method::POST,
            json!({"jsonrpc": "1.0", "id": 1, "method": method, "params": params}).to_string(),
            &[],
        )
    }

    /// The exact qubit of `getbalance`.
    fn balance(&self) -> u64 {
        exact_amount(&self.call("getbalance", json!([])).text, "result").unwrap_or(0)
    }
}

/// `"key":<number>` in the raw text of an answer, read as an exact decimal
/// (a leading minus sign is dropped).
fn exact_amount(text: &str, key: &str) -> Option<u64> {
    let at = text.find(&format!("\"{key}\":"))? + key.len() + 3;
    let rest = text.get(at..)?.trim_start_matches('-');
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    parse_qbq(rest.get(..end)?).ok()
}

fn walletd_args(datadir: &Path, wallet: &Path, node_url: &str, port: u16) -> Vec<String> {
    [
        "--network",
        "devnet",
        "--datadir",
        &datadir.to_string_lossy(),
        "--wallet",
        &wallet.to_string_lossy(),
        "--node",
        node_url,
        "--rpcport",
        &port.to_string(),
        "--poll-interval-ms",
        "300",
        "--keypool",
        "6",
        "--stdin-control",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn start_walletd(work: &Path, name: &str, args: &[String], port: u16) -> Proc {
    let mut proc = Proc::spawn(
        name,
        Path::new(env!("CARGO_BIN_EXE_qubiqoin-walletd")),
        args,
        &work.join(format!("{name}.log")),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while !port_is_open(port) {
        assert!(
            proc.is_running() && Instant::now() < deadline,
            "{name} did not start:\n{}",
            proc.log_text()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    proc
}

fn wait_synced(rpc: &Rpc, node: &Node) {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let (height, tip) = node.tip();
        let info = rpc.call("getwalletinfo", json!([]));
        let block = &info.result()["lastprocessedblock"];
        if block["height"].as_u64() == Some(height)
            && block["hash"].as_str() == Some(hex::encode(tip).as_str())
            && info.result()["scanning"] == json!(false)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the daemon did not reach height {height}: {}",
            info.text
        );
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn test_wallet(entropy: &[u8; 48], gap_limit: u32) -> Wallet {
    Wallet::create(
        NET,
        &RecoveryPhrase::from_entropy(entropy),
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit,
        },
    )
    .expect("test wallet")
}

/// What the story recorded.
#[derive(Debug, Default)]
struct Outcome {
    // ---- The HTTP surface ----
    no_credentials: u16,
    wrong_credentials: u16,
    foreign_host: u16,
    with_origin: u16,
    get_request: u16,
    locked_send_code: i64,
    wrong_passphrase_code: i64,
    /// (what was sent as the amount, the error code).
    bad_amounts: Vec<(String, i64)>,
    foreign_network_address_code: i64,
    garbage_address_code: i64,
    /// Seconds after which the daemon closed a connection that never
    /// finished its request head; `None` if it was still open after 45 s.
    idle_connection_closed_after: Option<f64>,
    /// Whether a request without credentials was answered before its body
    /// had arrived.
    refused_before_body: bool,
    minconf_huge_balance: u64,
    minconf_huge_unspent: usize,
    /// A send two and a half seconds after an unlock for one second.
    relock_code: i64,
    relock_unlocked_until: u64,
    /// Whether a log of a daemon contains the wallet password.
    log_contains_password: bool,

    // ---- Concurrent sends ----
    concurrent_ok: (bool, bool),
    concurrent_txids_differ: bool,
    concurrent_inputs_disjoint: bool,
    concurrent_detail: String,

    // ---- Backup ----
    backup_existing_code: i64,
    backup_existing_untouched: bool,
    backup_neighbour_after: Option<Vec<u8>>,
    backup_neighbour_reply: String,

    // ---- A second instance ----
    cookie_before: String,
    cookie_after: Option<String>,
    second_instance_exit: Option<i32>,

    // ---- A lost answer ----
    lost_send_ok: bool,
    lost_send_code: i64,
    lost_send_message: String,
    lost_node_took_it: usize,
    lost_balance_before: u64,
    lost_balance_after_error: u64,
    lost_coins_all_spendable: bool,
    lost_paid_on_chain: u64,
    lost_retry_ok: bool,
    lost_total_received_after_retry: u64,

    // ---- Restore ----
    original_balance: u64,
    restored_balance: u64,
    deposit_beyond_pool: u64,
    restored_listunspent: usize,
    original_listunspent: usize,

    // ---- Fee ----
    operator_rate: u64,
    light_mode: String,
    light_send_ok: bool,
    light_send_text: String,
    light_fee: u64,
    light_size: u64,

    // ---- A node that restarts ----
    restart_send_ok: bool,
    restart_send_text: String,
    /// The step ran to its end.
    restart_checked: bool,
    restart_in_pool_before: bool,
    restart_in_pool_after: bool,
    /// Confirmations of the daemon's transaction three blocks after the
    /// node came back.
    restart_confirmations: i64,
    restart_known_to_node_at_end: bool,
    restart_unspendable_coins: usize,
}

fn confirm(miner: &mut Miner, node: &Node, txid: &str) {
    let id: [u8; 32] = hex::decode(txid).expect("txid").try_into().expect("txid");
    for _ in 0..10 {
        miner.mine(node, 1);
        if node
            .client()
            .tx(&id)
            .expect("tx")
            .is_some_and(|t| t.status == qubiqoin_client::TxStatus::Confirmed)
        {
            return;
        }
    }
    panic!("transaction {txid} was not confirmed");
}

/// Opens a connection to the daemon, sends `bytes` and reports how long the
/// daemon keeps the connection without answering: `None` if still open and
/// silent after `limit`.
fn silent_connection(port: u16, bytes: &[u8], limit: Duration) -> (Option<f64>, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.write_all(bytes).expect("write");
    let started = Instant::now();
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    let mut got = Vec::new();
    let mut buf = [0u8; 4096];
    while started.elapsed() < limit {
        match s.read(&mut buf) {
            Ok(0) => return (Some(started.elapsed().as_secs_f64()), got),
            Ok(n) => {
                got.extend_from_slice(&buf[..n]);
                return (Some(started.elapsed().as_secs_f64()), got);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return (Some(started.elapsed().as_secs_f64()), got),
        }
    }
    (None, got)
}

fn inputs_of(rpc: &Rpc, txid: &str) -> Vec<OutPoint> {
    let r = rpc.call("gettransaction", json!([txid]));
    let raw = hex::decode(r.result()["hex"].as_str().unwrap_or_default()).unwrap_or_default();
    Transaction::from_bytes(&raw)
        .map(|t| t.inputs)
        .unwrap_or_default()
}

fn run_story() -> Outcome {
    // The real ports (`devnet::port`).
    let [p2p, node_api, proxy_port, rpc_1, rpc_2] =
        [P2P, NODE_API, PROXY, RPC_1, RPC_2].map(|p| devnet::port(P2P, p));
    let mut o = Outcome::default();
    let work: PathBuf = work_dir("audit-walletd");
    let node = Node::start(&work, "node", p2p, node_api, &[]);
    let proxy = AuditProxy::start(proxy_port, node_api);
    let proxy_url = format!("http://127.0.0.1:{proxy_port}");

    // The hot wallet file, as `qubiqoin-wallet-cli new` leaves it.
    let wallet_file = work.join("hot.qbq");
    let mut hot = test_wallet(&HOT_ENTROPY, 3);
    hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
        .expect("wallet file");
    drop(hot);

    // A customer who mines and pays.
    let mut customer = test_wallet(&CUSTOMER_ENTROPY, 3);
    let mining_a = customer.mining_address().expect("address").encode();
    let mining_b = customer.rotate_mining_address().expect("address").encode();
    let customer_address = customer.new_address(None).expect("address").encode();
    let chain = NodeSource::local(NET, &node.url()).expect("source");
    let mut miner = Miner::start_pair(&work, "miner", &node.url(), &mining_a, &mining_b, 3);
    miner.mine_to(&node, 8);
    chain.sync_wallet(&mut customer).expect("customer sync");
    while customer.balance().available < 7 * COIN + COIN / 2 {
        assert!(node.height() < 150, "the customer did not earn enough");
        miner.mine(&node, 1);
        chain.sync_wallet(&mut customer).expect("customer sync");
    }

    // ---- The daemon, in local mode, its node reached through the proxy ----
    let datadir = work.join("d1");
    let args = walletd_args(&datadir, &wallet_file, &proxy_url, rpc_1);
    let mut daemon = start_walletd(&work, "walletd-1", &args, rpc_1);
    let rpc = Rpc::with_cookie(rpc_1, &datadir);
    o.cookie_before = std::fs::read_to_string(datadir.join(".cookie")).unwrap_or_default();

    // A connection that never finishes its request head, watched in the
    // background for 45 seconds.
    let idle = std::thread::spawn(move || {
        silent_connection(
            rpc_1,
            b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n",
            Duration::from_secs(45),
        )
        .0
    });

    // ---- The HTTP surface ----
    let anonymous = Rpc {
        url: rpc.url.clone(),
        authorization: None,
    };
    o.no_credentials = anonymous.call("getbalance", json!([])).status;
    let wrong = Rpc {
        url: rpc.url.clone(),
        authorization: Some(format!("Basic {}", base64_encode(b"__cookie__:00"))),
    };
    o.wrong_credentials = wrong.call("getbalance", json!([])).status;
    let body = json!({"id": 1, "method": "getbalance", "params": []}).to_string();
    o.foreign_host = rpc
        .send(
            reqwest::Method::POST,
            body.clone(),
            &[("host", &format!("attacker.example:{rpc_1}"))],
        )
        .status;
    o.with_origin = rpc
        .send(
            reqwest::Method::POST,
            body.clone(),
            &[("origin", &format!("http://127.0.0.1:{rpc_1}"))],
        )
        .status;
    o.get_request = rpc.send(reqwest::Method::GET, String::new(), &[]).status;
    o.locked_send_code = rpc
        .call("sendtoaddress", json!([customer_address, "0.10000000"]))
        .code();
    o.wrong_passphrase_code = rpc
        .call("walletpassphrase", json!(["TEST-not-the-password", 60]))
        .code();
    // A request without credentials whose body has not arrived: is it
    // refused at once, or does the daemon wait for (and buffer) the body?
    let head = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{rpc_1}\r\nContent-Type: application/json\r\nContent-Length: 8000000\r\n\r\n"
    );
    let mut partial = head.into_bytes();
    partial.extend(std::iter::repeat_n(b' ', 4096));
    let (answered, got) = silent_connection(rpc_1, &partial, Duration::from_secs(5));
    o.refused_before_body = answered.is_some() && got.starts_with(b"HTTP/1.1 4");

    // ---- Unlock, addresses, deposits ----
    let r = rpc.call("walletpassphrase", json!([PASSWORD, 36000]));
    assert!(r.ok(), "unlock: {}", r.text);
    wait_synced(&rpc, &node);
    let mut addresses: Vec<String> = Vec::new();
    for i in 0..30 {
        let r = rpc.call("getnewaddress", json!([format!("customer-{i}")]));
        assert!(r.ok(), "getnewaddress {i}: {}", r.text);
        addresses.push(r.str());
    }
    // Address 27 is handed out long after the first six (the key pool of
    // this test) and after the first twenty (the gap limit of a restore).
    let deposit = |customer: &mut Wallet, miner: &mut Miner, to: &[(&str, u64)]| {
        let rate = chain.fee_estimate().expect("fee").min_relay;
        let outs: Vec<([u8; 32], u64)> = to
            .iter()
            .map(|(a, v)| (Address::decode_for(NET, a).expect("address").commitment, *v))
            .collect();
        let plan = customer.plan_payment(&outs, rate).expect("plan");
        let tx = customer
            .execute(plan, &chain, &SignOptions::default())
            .expect("customer payment");
        confirm(miner, &node, &hex::encode(tx.txid()));
        chain.sync_wallet(customer).expect("customer sync");
    };
    o.deposit_beyond_pool = 2 * COIN + COIN / 2;
    deposit(
        &mut customer,
        &mut miner,
        &[
            (&addresses[0], 2 * COIN),
            (&addresses[1], 2 * COIN),
            (&addresses[27], o.deposit_beyond_pool),
        ],
    );
    wait_synced(&rpc, &node);
    assert_eq!(rpc.balance(), 6 * COIN + COIN / 2, "the deposits arrived");

    // ---- Amounts and addresses that must be refused ----
    for bad in [
        json!("1e-8"),
        json!("-0.1"),
        json!("0.000000001"),
        json!("21000001"),
        json!("0x10"),
        json!(" 1"),
        json!("1,5"),
        json!(""),
        json!(true),
        json!(null),
        json!([1]),
        json!(-1),
        json!(1e-9),
    ] {
        let r = rpc.call("sendtoaddress", json!([customer_address, bad]));
        o.bad_amounts.push((bad.to_string(), r.code()));
    }
    let mainnet = Address::new(
        Network::Mainnet,
        Address::decode_for(NET, &customer_address)
            .unwrap()
            .commitment,
    )
    .encode();
    o.foreign_network_address_code = rpc
        .call("sendtoaddress", json!([mainnet, "0.10000000"]))
        .code();
    let mut garbage = customer_address.clone();
    let last = garbage.pop().unwrap_or('q');
    garbage.push(if last == 'q' { 'p' } else { 'q' });
    o.garbage_address_code = rpc
        .call("sendtoaddress", json!([garbage, "0.10000000"]))
        .code();
    assert_eq!(rpc.balance(), 6 * COIN + COIN / 2, "nothing was sent");
    o.minconf_huge_balance = exact_amount(
        &rpc.call("getbalance", json!(["*", u64::MAX])).text,
        "result",
    )
    .unwrap_or(0);
    o.minconf_huge_unspent = rpc
        .call("listunspent", json!([9_223_372_036_854_775_808u64]))
        .result()
        .as_array()
        .map_or(0, Vec::len);

    // ---- Two sends at the same moment ----
    let (a, b) = (rpc.clone(), rpc.clone());
    let (to_a, to_b) = (customer_address.clone(), customer_address.clone());
    let first = std::thread::spawn(move || a.call("sendtoaddress", json!([to_a, "0.30000000"])));
    let second = std::thread::spawn(move || b.call("sendtoaddress", json!([to_b, "0.30000000"])));
    let (r1, r2) = (first.join().unwrap(), second.join().unwrap());
    o.concurrent_ok = (r1.ok(), r2.ok());
    o.concurrent_txids_differ = r1.str() != r2.str();
    let (in1, in2) = (inputs_of(&rpc, &r1.str()), inputs_of(&rpc, &r2.str()));
    o.concurrent_inputs_disjoint =
        !in1.is_empty() && !in2.is_empty() && !in1.iter().any(|i| in2.contains(i));
    o.concurrent_detail = format!("{} / {}", r1.text, r2.text);
    if r1.ok() {
        confirm(&mut miner, &node, &r1.str());
    }
    if r2.ok() {
        confirm(&mut miner, &node, &r2.str());
    }
    wait_synced(&rpc, &node);

    // ---- The unlock time runs out ----
    let r = rpc.call("walletpassphrase", json!([PASSWORD, 1]));
    assert!(r.ok(), "unlock for a second: {}", r.text);
    std::thread::sleep(Duration::from_millis(2500));
    o.relock_code = rpc
        .call("sendtoaddress", json!([customer_address, "0.10000000"]))
        .code();
    o.relock_unlocked_until = rpc.call("getwalletinfo", json!([])).result()["unlocked_until"]
        .as_u64()
        .unwrap_or(u64::MAX);
    let r = rpc.call("walletpassphrase", json!([PASSWORD, 36000]));
    assert!(r.ok(), "unlock: {}", r.text);

    // ---- backupwallet ----
    let existing = work.join("existing-backup.qbq");
    std::fs::write(&existing, b"keep").unwrap();
    let r = rpc.call("backupwallet", json!([existing.to_string_lossy()]));
    o.backup_existing_code = r.code();
    o.backup_existing_untouched = std::fs::read(&existing).ok().as_deref() == Some(b"keep");
    let neighbour = work.join("report.qbq.tmp");
    std::fs::write(&neighbour, b"somebody else's file").unwrap();
    let r = rpc.call(
        "backupwallet",
        json!([work.join("report.qbq").to_string_lossy()]),
    );
    o.backup_neighbour_reply = r.text.clone();
    o.backup_neighbour_after = std::fs::read(&neighbour).ok();

    // ---- A second daemon started by mistake on the same data directory ----
    let mut second = Proc::spawn(
        "walletd-1-again",
        Path::new(env!("CARGO_BIN_EXE_qubiqoin-walletd")),
        &args,
        &work.join("walletd-1-again.log"),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while second.is_running() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    o.second_instance_exit = second.stop();
    o.cookie_after = std::fs::read_to_string(datadir.join(".cookie")).ok();
    assert!(
        rpc.call("getbalance", json!([])).ok(),
        "the first daemon still answers"
    );

    // ---- A send whose answer from the node is lost ----
    let withdrawal_address = customer.new_address(None).expect("address");
    let withdrawal = withdrawal_address.encode();
    let received = |customer: &Wallet| -> u64 {
        customer
            .state()
            .outputs
            .values()
            .filter(|out| out.output.commitment() == Some(&withdrawal_address.commitment))
            .map(|out| out.output.value())
            .sum()
    };
    o.lost_balance_before = rpc.balance();
    proxy.set(LOSE_SUBMIT);
    let r = rpc.call("sendtoaddress", json!([withdrawal, "0.20000000"]));
    proxy.set(PASS);
    o.lost_send_ok = r.ok();
    o.lost_send_code = r.code();
    o.lost_send_message = r.message();
    o.lost_node_took_it = proxy.submits_forwarded.load(Ordering::SeqCst);
    o.lost_balance_after_error = rpc.balance();
    o.lost_coins_all_spendable = rpc
        .call("listunspent", json!([]))
        .result()
        .as_array()
        .is_some_and(|coins| coins.iter().all(|c| c["spendable"] == json!(true)));
    // Time passes: blocks are mined.
    miner.mine(&node, 2);
    wait_synced(&rpc, &node);
    chain.sync_wallet(&mut customer).expect("customer sync");
    o.lost_paid_on_chain = received(&customer);
    // The exchange was told the withdrawal failed, and tries again.
    let retry = rpc.call("sendtoaddress", json!([withdrawal, "0.20000000"]));
    o.lost_retry_ok = retry.ok();
    if retry.ok() {
        confirm(&mut miner, &node, &retry.str());
    }
    wait_synced(&rpc, &node);
    chain.sync_wallet(&mut customer).expect("customer sync");
    o.lost_total_received_after_retry = received(&customer);

    // ---- Disaster recovery: a wallet file made again from the phrase ----
    // What `qubiqoin-wallet-cli restore` writes: the same phrase, the
    // default gap limit of 20, a scan from the genesis block.
    let restored_file = work.join("restored.qbq");
    let mut restored = test_wallet(&HOT_ENTROPY, 20);
    restored
        .save_as(&restored_file, PASSWORD, Argon2Params::TEST)
        .expect("restored wallet file");
    drop(restored);
    let datadir2 = work.join("d2");
    let args2 = walletd_args(&datadir2, &restored_file, &node.url(), rpc_2);
    let mut daemon2 = start_walletd(&work, "walletd-2", &args2, rpc_2);
    let rpc2 = Rpc::with_cookie(rpc_2, &datadir2);
    let r = rpc2.call("walletpassphrase", json!([PASSWORD, 36000]));
    assert!(r.ok(), "unlock of the restored daemon: {}", r.text);
    wait_synced(&rpc2, &node);
    wait_synced(&rpc, &node);
    // A second unlock tops the pool up again; nothing is scanned again.
    let r = rpc2.call("walletpassphrase", json!([PASSWORD, 36000]));
    assert!(r.ok(), "second unlock of the restored daemon: {}", r.text);
    std::thread::sleep(Duration::from_secs(3));
    wait_synced(&rpc2, &node);
    o.original_balance = rpc.balance();
    o.restored_balance = rpc2.balance();
    let count = |r: &Rpc| {
        r.call("listunspent", json!([]))
            .result()
            .as_array()
            .map_or(0, Vec::len)
    };
    o.original_listunspent = count(&rpc);
    o.restored_listunspent = count(&rpc2);
    assert_eq!(daemon2.stop(), Some(0), "the restored daemon stopped");

    // ---- Light mode: the node is not trusted, and names the fee ----
    assert_eq!(daemon.stop(), Some(0), "the daemon stopped");
    let mut light_args = args.clone();
    light_args.extend(["--mode".to_string(), "light".to_string()]);
    let mut daemon = start_walletd(&work, "walletd-1-light", &light_args, rpc_1);
    let rpc = Rpc::with_cookie(rpc_1, &datadir);
    let r = rpc.call("walletpassphrase", json!([PASSWORD, 36000]));
    assert!(r.ok(), "unlock in light mode: {}", r.text);
    wait_synced(&rpc, &node);
    o.light_mode = rpc.call("getwalletinfo", json!([])).result()["mode"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // The operator pins the fee rate: the relay minimum of the real node.
    o.operator_rate = node.client().fee().expect("fee").min_relay;
    let r = rpc.call("settxfee", json!([format_qbq(o.operator_rate)]));
    assert!(r.ok(), "settxfee: {}", r.text);
    proxy.set(INFLATE_FEE);
    let r = rpc.call("sendtoaddress", json!([customer_address, "1.00000000"]));
    proxy.set(PASS);
    o.light_send_ok = r.ok();
    o.light_send_text = r.text.clone();
    if r.ok() {
        let t = rpc.call("gettransaction", json!([r.str()]));
        o.light_fee = exact_amount(&t.text, "fee").unwrap_or(0);
        o.light_size = t.result()["size"].as_u64().unwrap_or(0);
    }

    // ---- The node restarts while a transaction is unconfirmed ----
    // A node keeps unconfirmed transactions in memory only
    // (mempool-policy.md): after a restart its pool is empty. The
    // transaction is an ordinary send at the operator's rate.
    let r = rpc.call("sendtoaddress", json!([customer_address, "0.20000000"]));
    o.restart_send_ok = r.ok();
    o.restart_send_text = r.text.clone();
    let pending_txid = r.str();
    let mut miner = miner;
    miner.stop();
    let mut node = node;
    let pending_id: Option<[u8; 32]> = hex::decode(&pending_txid)
        .ok()
        .and_then(|v| v.try_into().ok());
    if let (true, Some(id)) = (o.restart_send_ok, pending_id) {
        o.restart_in_pool_before = node.client().tx(&id).ok().flatten().is_some();
        node.stop();
        node = Node::start(&work, "node", p2p, node_api, &[]);
        let step = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // The daemon asks every RESUBMIT_EVERY (5 s); a loaded machine
            // needs a few rounds.
            let deadline = Instant::now() + Duration::from_secs(30);
            let in_pool_after = loop {
                if node.client().tx(&id).ok().flatten().is_some() {
                    break true;
                }
                if Instant::now() >= deadline {
                    break false;
                }
                std::thread::sleep(Duration::from_millis(300));
            };
            let mut miner2 =
                Miner::start_pair(&work, "miner2", &node.url(), &mining_a, &mining_b, 3);
            miner2.mine(&node, 3);
            wait_synced(&rpc, &node);
            std::thread::sleep(Duration::from_secs(2));
            let t = rpc.call("gettransaction", json!([pending_txid]));
            let confirmations = t.result()["confirmations"].as_i64().unwrap_or(-99);
            let known = node.client().tx(&id).ok().flatten().is_some();
            let unspendable = rpc
                .call("listunspent", json!([0]))
                .result()
                .as_array()
                .map_or(0, |coins| {
                    coins
                        .iter()
                        .filter(|c| c["spendable"] == json!(false))
                        .count()
                });
            miner2.stop();
            (in_pool_after, confirmations, known, unspendable)
        }));
        if let Ok((in_pool_after, confirmations, known, unspendable)) = step {
            o.restart_checked = true;
            o.restart_in_pool_after = in_pool_after;
            o.restart_confirmations = confirmations;
            o.restart_known_to_node_at_end = known;
            o.restart_unspendable_coins = unspendable;
        }
    }

    o.idle_connection_closed_after = idle.join().unwrap_or(None);
    assert_eq!(daemon.stop(), Some(0), "the daemon stopped");
    node.stop();
    drop(proxy);
    std::thread::sleep(Duration::from_millis(300));
    for port in [p2p, node_api, proxy_port, rpc_1, rpc_2] {
        assert!(!port_is_open(port), "port {port} is still open");
    }
    o.log_contains_password = [
        "walletd-1.log",
        "walletd-1-again.log",
        "walletd-1-light.log",
        "walletd-2.log",
    ]
    .iter()
    .any(|name| {
        std::fs::read_to_string(work.join(name))
            .unwrap_or_default()
            .contains(PASSWORD)
    });
    println!("AUDIT-STORY: {o:#?}");
    o
}

fn story() -> &'static Outcome {
    static STORY: OnceLock<Outcome> = OnceLock::new();
    STORY.get_or_init(run_story)
}

// ---------------------------------------------------------------------------
// Defects (ignored: they fail on the audited commit).
// ---------------------------------------------------------------------------

/// `Core::finish` (engine.rs): when the node's answer to the submission is
/// anything but a rejection, the daemon asks three times within a second
/// whether a node knows the transaction, and if none says yes it concludes
/// "the transaction was not sent", forgets the transaction and frees its
/// coins. The node had the transaction all along.
#[test]
fn a_send_that_is_reported_as_failed_was_not_sent() {
    let o = story();
    assert!(
        o.lost_send_ok || o.lost_paid_on_chain == 0,
        "sendtoaddress answered error {} \"{}\" and freed the coins (balance {} before, {} after the error, every coin spendable: {}), \
         while the node had taken the transaction ({} submission(s) accepted). Two blocks later the address had received {} qubit. \
         The retry succeeded: {}; the address then had {} qubit for one withdrawal of 20000000.",
        o.lost_send_code,
        o.lost_send_message,
        o.lost_balance_before,
        o.lost_balance_after_error,
        o.lost_coins_all_spendable,
        o.lost_node_took_it,
        o.lost_paid_on_chain,
        o.lost_retry_ok,
        o.lost_total_received_after_retry
    );
}

/// A daemon started over a wallet file made again from the recovery phrase
/// (or over a backup older than the addresses) is given the first
/// max(keypool, cached keys) addresses, scans the chain with those and
/// never looks at the scanned blocks again when later unlocks add keys.
#[test]
fn a_daemon_restored_from_the_recovery_phrase_finds_every_deposit() {
    let o = story();
    assert_eq!(
        o.restored_balance,
        o.original_balance,
        "the daemon over the restored wallet file reports {} qubit in {} coin(s); the original reports {} qubit in {} coin(s). \
         The deposit of {} qubit to the 28th address is missing.",
        o.restored_balance,
        o.restored_listunspent,
        o.original_balance,
        o.original_listunspent,
        o.deposit_beyond_pool
    );
}

/// `Core::fee_rate` (engine.rs) takes `max(settxfee, min_relay)` with
/// `min_relay` as the first node says it, and `NodeSource::fee_estimate`
/// takes the first node's word. In light mode that node is not trusted.
#[test]
fn a_node_cannot_raise_the_fee_above_the_rate_the_operator_set() {
    let o = story();
    assert_eq!(o.light_mode, "remote_light");
    if !o.light_send_ok {
        // A daemon that refuses to pay the node's price has paid nothing.
        println!("the send was refused: {}", o.light_send_text);
        return;
    }
    let at_operator_rate = fee_for(o.light_size as usize, o.operator_rate);
    assert!(
        o.light_fee <= 10 * at_operator_rate,
        "settxfee was {} qubit per 1000 bytes ({} qubit for this transaction of {} bytes); the node claimed a relay minimum of {} and the daemon paid a fee of {} qubit ({} times as much)",
        o.operator_rate,
        at_operator_rate,
        o.light_size,
        CLAIMED_RATE,
        o.light_fee,
        o.light_fee / at_operator_rate.max(1)
    );
}

/// `backupwallet "X"` goes through `file::write_new`, which writes
/// `X.tmp` (truncating it) and renames it.
#[test]
fn backupwallet_leaves_every_existing_file_alone() {
    let o = story();
    assert_eq!(
        o.backup_neighbour_after.as_deref(),
        Some(&b"somebody else's file"[..]),
        "backupwallet answered {} and the neighbouring file is gone or changed",
        o.backup_neighbour_reply
    );
}

/// `Auth::with_cookie` removes the cookie file it finds and `run` removes
/// its own again when it cannot listen: a second start on the same data
/// directory leaves the running daemon without a cookie file.
#[test]
fn a_second_start_does_not_take_the_running_daemons_cookie() {
    let o = story();
    assert_ne!(o.second_instance_exit, Some(0), "the second start failed");
    assert_eq!(
        o.cookie_after.as_deref(),
        Some(o.cookie_before.as_str()),
        "the cookie file of the running daemon is {}",
        if o.cookie_after.is_some() {
            "another one"
        } else {
            "gone"
        }
    );
}

/// The handler takes the whole body (up to 8 MiB) before it looks at the
/// `Origin`, the `Host` or the credentials, and there is no limit on the
/// number of connections.
#[test]
fn a_request_without_credentials_is_refused_before_its_body_is_read() {
    let o = story();
    assert!(
        o.refused_before_body,
        "five seconds after the head of an unauthenticated request with Content-Length 8000000 the daemon had not answered"
    );
}

/// The daemon hands its unconfirmed transactions to the node again only
/// after a reorganisation (`Core::tick`). A transaction that leaves the
/// node's pool for another reason (the node restarts: its pool is not
/// persisted; the 72-hour expiry; eviction) stays "sent" for ever: it is
/// never sent again, there is no method to abandon or bump it, its coins
/// stay reserved and its change stays in `getbalance`.
#[test]
fn a_transaction_the_node_forgot_is_sent_again() {
    let o = story();
    assert!(
        o.restart_send_ok,
        "the send failed: {}",
        o.restart_send_text
    );
    assert!(o.restart_checked, "the restart step did not finish");
    assert!(
        o.restart_in_pool_before,
        "the node had the transaction before it restarted"
    );
    assert!(
        o.restart_confirmations >= 1,
        "the node restarted with the daemon's transaction in its pool. Within thirty seconds the node had it again: {}. \
         Three blocks later the daemon reports {} confirmations, the node knows the transaction: {}, and {} output(s) of the wallet are listed as not spendable.",
        o.restart_in_pool_after,
        o.restart_confirmations,
        o.restart_known_to_node_at_end,
        o.restart_unspendable_coins
    );
}

/// The server sets no time limit on a request: a connection that sends a
/// request line and then nothing is kept open.
#[test]
fn a_connection_that_sends_no_complete_request_is_closed() {
    let o = story();
    assert!(
        o.idle_connection_closed_after.is_some(),
        "a connection without a complete request head was still open after 45 seconds"
    );
}

/// `minconf as i64` (rpc.rs): a count above `i64::MAX` wraps to a negative
/// number and every coin passes.
#[test]
fn an_impossible_minconf_counts_no_coin() {
    let o = story();
    assert_eq!(
        (o.minconf_huge_balance, o.minconf_huge_unspent),
        (0, 0),
        "getbalance \"*\" 18446744073709551615 and listunspent 9223372036854775808"
    );
}

// ---------------------------------------------------------------------------
// Properties checked and found to hold.
// ---------------------------------------------------------------------------

#[test]
fn the_http_surface_refuses_what_it_should() {
    let o = story();
    assert_eq!(o.no_credentials, 401);
    assert_eq!(o.wrong_credentials, 401);
    assert_eq!(o.foreign_host, 403, "a Host that is not this computer");
    assert_eq!(o.with_origin, 403, "a request with an Origin header");
    assert!(
        o.get_request == 405 || o.get_request == 404,
        "GET: {}",
        o.get_request
    );
    assert_eq!(o.locked_send_code, -13);
    assert_eq!(o.wrong_passphrase_code, -14);
}

#[test]
fn the_wallet_locks_itself_and_the_password_is_not_logged() {
    let o = story();
    assert_eq!(o.relock_code, -13, "a send after the unlock time ran out");
    assert_eq!(o.relock_unlocked_until, 0);
    assert!(!o.log_contains_password);
}

#[test]
fn malformed_amounts_and_foreign_addresses_send_nothing() {
    let o = story();
    for (what, code) in &o.bad_amounts {
        assert_eq!(*code, -3, "amount {what}");
    }
    assert_eq!(o.bad_amounts.len(), 13);
    assert_eq!(o.foreign_network_address_code, -5);
    assert_eq!(o.garbage_address_code, -5);
}

#[test]
fn two_sends_at_the_same_moment_spend_different_coins() {
    let o = story();
    assert_eq!(o.concurrent_ok, (true, true), "{}", o.concurrent_detail);
    assert!(o.concurrent_txids_differ, "{}", o.concurrent_detail);
    assert!(o.concurrent_inputs_disjoint, "{}", o.concurrent_detail);
}

#[test]
fn backupwallet_does_not_write_over_an_existing_file() {
    let o = story();
    assert_eq!(o.backup_existing_code, -4);
    assert!(o.backup_existing_untouched);
}
