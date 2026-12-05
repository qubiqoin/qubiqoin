//! What the stories `resilience`, `restore` and `reorg` share: a JSON-RPC
//! client for the daemon, a way to start it, a customer who mines and
//! pays, a record of named checks, and a proxy between the daemon and its
//! node that can lose, swallow or refuse a submission.
//!
//! Wallets use fixed TEST entropy and an obviously fake password. Nothing
//! here prints either.

#![allow(dead_code)]

#[path = "../../../../crates/qubiqoin-client/tests/devnet/mod.rs"]
pub mod devnet;

use devnet::{Miner, Node, Proc, port_is_open};
use qubiqoin_client::NodeSource;
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_core::Network;
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::{OutPoint, Transaction};
use qubiqoin_wallet_core::ChainSource;
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::transfer::base64_encode;
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet, WalletOptions};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NET: Network = Network::Devnet;
/// TEST password of every wallet file of these stories. Not a secret.
pub const PASSWORD: &str = "TEST-walletd-story-password-not-a-secret";

/// A wallet for TEST entropy `[seed; 48]`, scanning from the first block.
pub fn test_wallet(seed: u8, gap_limit: u32) -> Wallet {
    Wallet::create(
        NET,
        &RecoveryPhrase::from_entropy(&[seed; 48]),
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit,
        },
    )
    .expect("test wallet")
}

// ---------------------------------------------------------------------------
// Named checks
// ---------------------------------------------------------------------------

/// What a story found, by name. The tests assert on single entries.
#[derive(Debug, Default)]
pub struct Checks {
    list: Mutex<Vec<(String, bool, String)>>,
}

impl Checks {
    pub fn check(&self, name: &str, ok: bool, detail: impl ToString) {
        let detail = detail.to_string();
        println!(
            "[{}] {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        );
        self.list
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((name.to_string(), ok, detail));
    }

    /// Panics unless every check whose name starts with `prefix` passed
    /// (and there is at least one).
    pub fn assert_group(&self, prefix: &str) {
        // The list is copied out first: a failed assertion must not leave
        // the lock poisoned for the other tests of the story.
        let group: Vec<(String, bool, String)> = self
            .list
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(n, _, _)| n.starts_with(prefix))
            .cloned()
            .collect();
        assert!(!group.is_empty(), "no check is named {prefix}...");
        let failed: Vec<String> = group
            .iter()
            .filter(|(_, ok, _)| !ok)
            .map(|(n, _, d)| format!("{n}: {d}"))
            .collect();
        assert!(failed.is_empty(), "failed:\n{}", failed.join("\n"));
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC client
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub text: String,
    pub json: Value,
}

impl Reply {
    pub fn result(&self) -> &Value {
        &self.json["result"]
    }
    pub fn code(&self) -> i64 {
        self.json["error"]["code"].as_i64().unwrap_or(0)
    }
    pub fn message(&self) -> String {
        self.json["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
    pub fn ok(&self) -> bool {
        self.status == 200 && self.json["error"].is_null()
    }
    pub fn str(&self) -> String {
        self.result().as_str().unwrap_or_default().to_string()
    }
    /// A short form for a check's detail.
    pub fn brief(&self) -> String {
        self.text.chars().take(400).collect()
    }
}

#[derive(Clone)]
pub struct Rpc {
    pub url: String,
    pub authorization: Option<String>,
}

impl Rpc {
    pub fn with_cookie(port: u16, datadir: &Path) -> Self {
        let cookie = std::fs::read_to_string(datadir.join(".cookie")).expect("cookie file");
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            authorization: Some(format!("Basic {}", base64_encode(cookie.as_bytes()))),
        }
    }

    pub fn call(&self, method: &str, params: Value) -> Reply {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(600))
            .no_proxy()
            .build()
            .expect("http client");
        let mut req = http
            .post(&self.url)
            .header("content-type", "application/json")
            .body(
                json!({"jsonrpc": "1.0", "id": 1, "method": method, "params": params}).to_string(),
            );
        if let Some(a) = &self.authorization {
            req = req.header("authorization", a);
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

    /// A call that must succeed.
    pub fn must(&self, method: &str, params: Value) -> Reply {
        let r = self.call(method, params);
        assert!(r.ok(), "{method}: {}", r.text);
        r
    }

    /// `getbalance` in qubit, read from the digits of the answer.
    pub fn balance(&self) -> u64 {
        exact_amount(&self.call("getbalance", json!([])).text, "result").unwrap_or(0)
    }

    pub fn info(&self) -> Value {
        self.must("getwalletinfo", json!([])).result().clone()
    }

    /// The inputs of a transaction the wallet knows.
    pub fn inputs_of(&self, txid: &str) -> Vec<OutPoint> {
        let r = self.call("gettransaction", json!([txid]));
        let raw = hex::decode(r.result()["hex"].as_str().unwrap_or_default()).unwrap_or_default();
        Transaction::from_bytes(&raw)
            .map(|t| t.inputs)
            .unwrap_or_default()
    }
}

/// `"key":<number>` in the raw text of an answer, as an exact number of
/// qubit (a leading minus sign is dropped).
pub fn exact_amount(text: &str, key: &str) -> Option<u64> {
    let at = text.find(&format!("\"{key}\":"))? + key.len() + 3;
    let rest = text.get(at..)?.trim_start_matches('-');
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    parse_qbq(rest.get(..end)?).ok()
}

/// A JSON number that is an amount in QBQ, as qubit.
pub fn qubit(v: &Value) -> i64 {
    (v.as_f64().unwrap_or(f64::NAN) * 1e8).round() as i64
}

// ---------------------------------------------------------------------------
// The daemon
// ---------------------------------------------------------------------------

pub fn walletd_args(
    datadir: &Path,
    wallet: &Path,
    node_url: &str,
    port: u16,
    extra: &[&str],
) -> Vec<String> {
    let mut args: Vec<String> = [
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
        "--stdin-control",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.extend(extra.iter().map(|s| s.to_string()));
    args
}

pub fn start_walletd(work: &Path, name: &str, args: &[String], port: u16) -> Proc {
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

/// Waits until the daemon has scanned up to the node's tip and is not
/// scanning (for the first time or again) any more.
pub fn wait_synced(rpc: &Rpc, node: &Node) {
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let (height, tip) = node.tip();
        let info = rpc.call("getwalletinfo", json!([]));
        let block = &info.result()["lastprocessedblock"];
        if block["height"].as_u64() == Some(height)
            && block["hash"].as_str() == Some(hex::encode(tip).as_str())
            && info.result()["scanning"] == json!(false)
            && info.result()["first_scan"]["active"] == json!(false)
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

/// Waits until `f` is true; panics with `what` after `seconds`.
pub fn wait_until(what: &str, seconds: u64, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !f() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Mines until the node reports `txid` as confirmed.
pub fn confirm(miner: &mut Miner, node: &Node, txid: &str) {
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

// ---------------------------------------------------------------------------
// The customer
// ---------------------------------------------------------------------------

/// Someone who mines, pays the exchange and is paid by it: a wallet driven
/// through the library against the node directly.
pub struct Customer {
    pub wallet: Wallet,
    pub chain: NodeSource,
    pub mining: [String; 2],
}

impl Customer {
    pub fn new(seed: u8, node: &Node) -> Self {
        let mut wallet = test_wallet(seed, 3);
        let a = wallet.mining_address().expect("address").encode();
        let b = wallet.rotate_mining_address().expect("address").encode();
        Self {
            wallet,
            chain: NodeSource::local(NET, &node.url()).expect("source"),
            mining: [a, b],
        }
    }

    pub fn sync(&mut self) {
        self.chain
            .sync_wallet(&mut self.wallet)
            .expect("customer sync");
    }

    /// Mines until the customer can spend `funds` qubit.
    pub fn earn(&mut self, miner: &mut Miner, node: &Node, funds: u64) {
        self.sync();
        while self.wallet.balance().available < funds {
            assert!(
                node.height() < 200,
                "the customer did not earn {funds} qubit"
            );
            miner.mine(node, 1);
            self.sync();
        }
    }

    pub fn new_address(&mut self) -> Address {
        self.wallet.new_address(None).expect("address")
    }

    /// Pays the given addresses in one transaction and returns its id. Not
    /// mined yet.
    pub fn pay(&mut self, to: &[(&str, u64)]) -> String {
        let rate = self.chain.fee_estimate().expect("fee").min_relay;
        let outs: Vec<([u8; 32], u64)> = to
            .iter()
            .map(|(a, v)| (Address::decode_for(NET, a).expect("address").commitment, *v))
            .collect();
        let plan = self.wallet.plan_payment(&outs, rate).expect("plan");
        let tx = self
            .wallet
            .execute(plan, &self.chain, &SignOptions::default())
            .expect("customer payment");
        hex::encode(tx.txid())
    }

    /// Pays and mines until the payment is in a block.
    pub fn deposit(&mut self, miner: &mut Miner, node: &Node, to: &[(&str, u64)]) -> String {
        let txid = self.pay(to);
        confirm(miner, node, &txid);
        self.sync();
        txid
    }

    /// What the customer's wallet received at `address`, in qubit.
    pub fn received_at(&self, address: &Address) -> u64 {
        self.wallet
            .state()
            .outputs
            .values()
            .filter(|out| out.output.commitment() == Some(&address.commitment))
            .map(|out| out.output.value())
            .sum()
    }
}

// ---------------------------------------------------------------------------
// A proxy between the daemon and its node
// ---------------------------------------------------------------------------

pub const PASS: u8 = 0;
/// `POST /v1/tx` reaches the node; the daemon is told 503. `GET /v1/tx/..`
/// is answered 503 without asking the node: the answer is lost and nobody
/// can be asked.
pub const LOSE_SUBMIT: u8 = 1;
/// `POST /v1/tx` does **not** reach the node; the daemon is told 503.
/// `GET /v1/tx/..` reaches the node, which does not know the transaction.
pub const SWALLOW_SUBMIT: u8 = 2;
/// `POST /v1/tx` does not reach the node; the daemon is told 400 with the
/// rule `fee_too_low`: an explicit refusal.
pub const REJECT_SUBMIT: u8 = 3;
/// `GET /v1/fee` is answered with rates of 0.01 QBQ per 1000 bytes.
pub const INFLATE_FEE: u8 = 4;
/// The rate the proxy claims in `INFLATE_FEE` mode, qubit per 1000 bytes.
pub const CLAIMED_RATE: u64 = 1_000_000;

pub struct FaultProxy {
    mode: Arc<AtomicU8>,
    stop: Arc<AtomicBool>,
    /// Submissions the node accepted.
    pub submits_forwarded: Arc<AtomicUsize>,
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

const BUSY: &str = "{\"error\":{\"code\":\"busy\",\"message\":\"try again\"}}";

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
    let is_submit = method == "POST" && path.starts_with("/v1/tx");
    let is_lookup = method == "GET" && path.starts_with("/v1/tx/");
    match mode {
        LOSE_SUBMIT if is_lookup => return answer(&mut client, "503 Service Unavailable", BUSY),
        SWALLOW_SUBMIT if is_submit => {
            return answer(&mut client, "503 Service Unavailable", BUSY);
        }
        REJECT_SUBMIT if is_submit => {
            return answer(
                &mut client,
                "400 Bad Request",
                "{\"error\":{\"code\":\"fee_too_low\",\"message\":\"TEST refusal by the proxy\"}}",
            );
        }
        INFLATE_FEE if method == "GET" && path.starts_with("/v1/fee") => {
            let r = CLAIMED_RATE;
            return answer(
                &mut client,
                "200 OK",
                &format!(
                    "{{\"min_relay\":{r},\"estimates\":{{\"next\":{r},\"six\":{r},\"day\":{r}}},\"dust_threshold\":null}}"
                ),
            );
        }
        _ => {}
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
    if is_submit && response.starts_with(b"HTTP/1.1 200") {
        submits.fetch_add(1, Ordering::SeqCst);
    }
    if mode == LOSE_SUBMIT && is_submit {
        // The node has the request and has answered it. The answer is lost.
        return answer(&mut client, "503 Service Unavailable", BUSY);
    }
    let _ = client.write_all(&response);
    let _ = client.flush();
}

impl FaultProxy {
    pub fn start(port: u16, upstream: u16) -> Self {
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

    pub fn set(&self, mode: u8) {
        self.mode.store(mode, Ordering::SeqCst);
    }

    pub fn accepted(&self) -> usize {
        self.submits_forwarded.load(Ordering::SeqCst)
    }
}

impl Drop for FaultProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
