//! The real `qubiqoin-walletd` binary against a real `qubiqoind` and the
//! real miner on a loopback devnet: every method with valid and invalid
//! parameters, authentication, amounts, locking, mining rewards, Q-ID,
//! partially signed transactions, backup and restore.
//!
//! Three stories run side by side, each on a devnet of its own (a short
//! chain keeps the devnet difficulty low, and with it the time a block
//! takes); the tests assert on what the stories recorded. Logical ports
//! 42660 to 42679, each a free port of its own (`devnet::port`). Needs the
//! release binaries of the node and the miner:
//! `cargo build --release -p qubiqoind -p qubiqoin-miner`.
//!
//! With `QUBIQOIN_WRITE_WALLETD_EXAMPLES=1` the requests the stories sent
//! and the answers they got are written to
//! `docs/integration/walletd-rpc-examples.md`.
//!
//! Wallets use fixed TEST entropy and an obviously fake password. Nothing
//! here prints a phrase or the password.

#[path = "../../../crates/qubiqoin-client/tests/devnet/mod.rs"]
mod devnet;
mod docjson;

use devnet::{Miner, Node, Proc, port_is_open, work_dir};
use qubiqoin_client::NodeSource;
use qubiqoin_client::amount::parse_qbq;
use qubiqoin_core::Network;
use qubiqoin_core::address::Address;
use qubiqoin_core::emission::COIN;
use qubiqoin_crypto::kdf::Argon2Params;
use qubiqoin_wallet_core::descriptor::Descriptor;
use qubiqoin_wallet_core::keys::RecoveryPhrase;
use qubiqoin_wallet_core::transfer::base64_encode;
use qubiqoin_wallet_core::wallet::{SignOptions, Wallet, WalletOptions};
use qubiqoin_wallet_core::{ChainSource, Psqt};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const NET: Network = Network::Devnet;
/// TEST password of the hot wallet file. Not a secret.
const PASSWORD: &str = "TEST-walletd-password-not-a-secret";
const RPC_USER: &str = "exchange";
const RPC_PASS: &str = "TEST-rpc-password-not-a-secret";

/// A port of this file's range (see `devnet::port`).
fn port(p: u16) -> u16 {
    devnet::port(42660, p)
}

fn test_wallet(i: u8) -> Wallet {
    Wallet::create(
        NET,
        &RecoveryPhrase::from_entropy(&[i; 48]),
        "",
        WalletOptions {
            account: 0,
            birthday: 0,
            gap_limit: 3,
        },
    )
    .expect("test wallet")
}

/// One answer of the daemon.
#[derive(Clone, Debug)]
struct Reply {
    status: u16,
    text: String,
    json: Value,
    elapsed: Duration,
    www_authenticate: bool,
}

impl Reply {
    fn result(&self) -> &Value {
        &self.json["result"]
    }
    fn code(&self) -> i64 {
        self.json["error"]["code"].as_i64().unwrap_or(0)
    }
    fn ok(&self) -> bool {
        self.status == 200 && self.json["error"].is_null()
    }
    fn str(&self) -> String {
        self.result().as_str().unwrap_or_default().to_string()
    }
    fn brief(&self) -> String {
        self.text.chars().take(500).collect()
    }
}

/// One request and its answer, for the generated examples.
#[derive(Clone, Debug)]
struct Example {
    section: &'static str,
    method: String,
    params: Value,
    reply: Reply,
}

static EXAMPLES: Mutex<Vec<Example>> = Mutex::new(Vec::new());

/// The order of the sections in the generated file.
const SECTIONS: &[&str] = &[
    "Before the first unlock",
    "Unlocking",
    "Addresses",
    "An empty wallet",
    "Deposits",
    "Balances",
    "Fees",
    "Sending",
    "Locking",
    "Partially signed transactions",
    "Hot and cold",
    "Mining rewards",
    "Q-ID",
    "Backup",
    "Help",
    "Stopping",
];

struct Rpc {
    url: String,
    authorization: Option<String>,
    http: reqwest::blocking::Client,
}

fn http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .no_proxy()
        .build()
        .expect("http client")
}

impl Rpc {
    fn new(port: u16, user: &str, password: &str) -> Self {
        Self {
            url: format!("http://127.0.0.1:{port}/"),
            authorization: Some(format!(
                "Basic {}",
                base64_encode(format!("{user}:{password}").as_bytes())
            )),
            http: http_client(),
        }
    }

    /// The client of cookie authentication: reads `.cookie` in `datadir`.
    fn with_cookie(port: u16, datadir: &Path) -> Self {
        let cookie = std::fs::read_to_string(datadir.join(".cookie")).expect("cookie file");
        let (user, password) = cookie.split_once(':').expect("cookie format");
        Self::new(port, user, password)
    }

    fn post(&self, body: String, headers: &[(&str, &str)]) -> Reply {
        let mut req = self
            .http
            .post(&self.url)
            .header("content-type", "application/json")
            .body(body);
        if let Some(a) = &self.authorization {
            req = req.header("authorization", a);
        }
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let started = Instant::now();
        let resp = req.send().expect("the daemon answers");
        let status = resp.status().as_u16();
        let www_authenticate = resp.headers().contains_key("www-authenticate");
        let text = resp.text().unwrap_or_default();
        Reply {
            status,
            json: serde_json::from_str(&text).unwrap_or(Value::Null),
            text,
            elapsed: started.elapsed(),
            www_authenticate,
        }
    }

    fn call(&self, method: &str, params: Value) -> Reply {
        self.post(
            json!({"jsonrpc": "1.0", "id": 1, "method": method, "params": params}).to_string(),
            &[],
        )
    }

    /// A call that is also kept as an example for the documentation.
    fn show(&self, section: &'static str, method: &str, params: Value) -> Reply {
        let reply = self.call(method, params.clone());
        keep(section, method, params, &reply);
        reply
    }
}

fn keep(section: &'static str, method: &str, params: Value, reply: &Reply) {
    EXAMPLES.lock().unwrap().push(Example {
        section,
        method: method.to_string(),
        params,
        reply: reply.clone(),
    });
}

/// An amount of an answer in qubit. The daemon writes eight digits; the
/// test reads them back through a float and rounds, which is exact for the
/// small amounts used here.
fn qubit(v: &Value) -> i64 {
    (v.as_f64().expect("an amount") * 1e8).round() as i64
}

/// `"key":<number>` in the raw text of an answer, read as an exact decimal.
fn exact_amount(text: &str, key: &str) -> Option<u64> {
    let at = text.find(&format!("\"{key}\":"))? + key.len() + 3;
    let rest = text.get(at..)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    parse_qbq(rest.get(..end)?).ok()
}

fn has_fields(v: &Value, fields: &[&str]) -> bool {
    fields.iter().all(|f| v.get(f).is_some())
}

fn walletd_args(datadir: &Path, wallet: &Path, node_api: u16, port: u16) -> Vec<String> {
    [
        "--network",
        "devnet",
        "--datadir",
        &datadir.to_string_lossy(),
        "--wallet",
        &wallet.to_string_lossy(),
        "--node",
        &format!("http://127.0.0.1:{node_api}"),
        "--rpcport",
        &port.to_string(),
        "--poll-interval-ms",
        "300",
        "--keypool",
        "6",
        // The stories below count the key pool; the look-ahead beyond the
        // last paid address has its own story (`restore`).
        "--lookahead",
        "0",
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

/// Waits until the daemon has scanned up to the node's tip.
fn wait_synced(rpc: &Rpc, node: &Node) {
    let deadline = Instant::now() + Duration::from_secs(180);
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

#[derive(Debug, Default)]
struct Story {
    checks: BTreeMap<&'static str, Vec<(String, bool, String)>>,
    send_seconds: Vec<(usize, f64)>,
    slowest_read_during_send: f64,
    seconds: f64,
    blocks: u64,
}

impl Story {
    fn check(&mut self, group: &'static str, what: &str, ok: bool, detail: impl ToString) {
        self.checks
            .entry(group)
            .or_default()
            .push((what.to_string(), ok, detail.to_string()));
    }
}

/// One devnet with a customer who mines, and a daemon over a hot wallet.
struct Env {
    work: PathBuf,
    node: Node,
    node_api: u16,
    miner: Miner,
    customer: Wallet,
    customer_address: String,
    chain: NodeSource,
    wallet_file: PathBuf,
    datadir: PathBuf,
    daemon: Proc,
    rpc: Rpc,
    rpc_port: u16,
    started: Instant,
}

impl Env {
    /// Starts a node, mines the customer some coins, writes a hot wallet
    /// file and starts the daemon over it. The daemon is locked and has no
    /// key list yet.
    fn start(tag: &str, p2p: u16, node_api: u16, rpc_port: u16, seed: u8, funds: u64) -> Self {
        let started = Instant::now();
        let work = work_dir(&format!("walletd-{tag}"));
        let node = Node::start(&work, "node", p2p, node_api, &[]);
        let wallet_file = work.join("hot.qbq");
        let mut hot = test_wallet(seed);
        hot.save_as(&wallet_file, PASSWORD, Argon2Params::TEST)
            .expect("wallet file");
        drop(hot);
        let mut customer = test_wallet(seed + 1);
        let mining_a = customer.mining_address().expect("address").encode();
        let mining_b = customer.rotate_mining_address().expect("address").encode();
        let customer_address = customer.new_address(None).expect("address").encode();
        let chain = NodeSource::local(NET, &node.url()).expect("source");
        let mut miner = Miner::start_pair(&work, "miner", &node.url(), &mining_a, &mining_b, 3);
        // Payouts every 4 blocks, mature after 2; how much one pays depends
        // on the shares found, so mine until the customer has enough.
        miner.mine_to(&node, 8);
        chain.sync_wallet(&mut customer).expect("customer sync");
        while customer.balance().available < funds {
            assert!(
                node.height() < 60,
                "the customer did not earn {funds} qubit"
            );
            miner.mine(&node, 1);
            chain.sync_wallet(&mut customer).expect("customer sync");
        }
        let datadir = work.join("walletd-data");
        let args = walletd_args(&datadir, &wallet_file, node_api, rpc_port);
        let daemon = start_walletd(&work, "walletd", &args, rpc_port);
        let rpc = Rpc::with_cookie(rpc_port, &datadir);
        Self {
            work,
            node,
            node_api,
            miner,
            customer,
            customer_address,
            chain,
            wallet_file,
            datadir,
            daemon,
            rpc,
            rpc_port,
            started,
        }
    }

    fn unlock(&self) {
        let r = self.rpc.call("walletpassphrase", json!([PASSWORD, 36000]));
        assert!(r.ok(), "unlock: {}", r.text);
        wait_synced(&self.rpc, &self.node);
    }

    fn address(&self, label: &str) -> String {
        self.rpc.call("getnewaddress", json!([label])).str()
    }

    /// Mines one block (with a fresh template) and lets the daemon and the
    /// customer catch up.
    fn block(&mut self) {
        self.miner.mine(&self.node, 1);
        wait_synced(&self.rpc, &self.node);
    }

    /// Mines until the node reports `txid` as confirmed.
    fn confirm(&mut self, txid: &str) {
        let id: [u8; 32] = hex::decode(txid).expect("txid").try_into().expect("txid");
        for _ in 0..8 {
            self.block();
            if self
                .node
                .client()
                .tx(&id)
                .expect("tx")
                .is_some_and(|t| t.status == qubiqoin_client::TxStatus::Confirmed)
            {
                self.chain
                    .sync_wallet(&mut self.customer)
                    .expect("customer sync");
                return;
            }
        }
        panic!("transaction {txid} was not confirmed");
    }

    /// The customer pays the given addresses in one transaction, which is
    /// then mined.
    fn deposit(&mut self, to: &[(&str, u64)]) -> String {
        let rate = self.chain.fee_estimate().expect("fee").min_relay;
        let outs: Vec<([u8; 32], u64)> = to
            .iter()
            .map(|(a, v)| (Address::decode_for(NET, a).expect("address").commitment, *v))
            .collect();
        let plan = self.customer.plan_payment(&outs, rate).expect("plan");
        let tx = self
            .customer
            .execute(plan, &self.chain, &SignOptions::default())
            .expect("customer payment");
        let txid = hex::encode(tx.txid());
        self.confirm(&txid);
        txid
    }

    fn balance(&self) -> u64 {
        exact_amount(&self.rpc.call("getbalance", json!([])).text, "result").unwrap_or(0)
    }

    /// Stops everything and records that nothing is left.
    fn finish(mut self, s: &mut Story, extra_ports: &[u16]) {
        s.blocks = self.node.height();
        let daemon = if self.daemon.is_running() {
            self.daemon.stop()
        } else {
            Some(0)
        };
        let miner = self.miner.stop();
        let node = self.node.stop();
        std::thread::sleep(Duration::from_millis(300));
        let mut ports = vec![self.node.p2p_port, self.node_api, self.rpc_port];
        ports.extend_from_slice(extra_ports);
        s.check(
            "processes",
            "every process stopped with exit code 0 and no port is left open",
            daemon == Some(0)
                && miner == Some(0)
                && node == Some(0)
                && !ports.into_iter().any(port_is_open),
            format!("daemon {daemon:?}, miner {miner:?}, node {node:?}"),
        );
        s.seconds = self.started.elapsed().as_secs_f64();
    }
}

// ---------------------------------------------------------------------------
// Story A: the surface, deposits, balances, amounts, sending, locking.
// ---------------------------------------------------------------------------

fn run_a() -> Story {
    let mut s = Story::default();
    let mut e = Env::start(
        "a",
        port(42660),
        port(42661),
        port(42665),
        21,
        3 * COIN + COIN / 2,
    );
    let customer_address = e.customer_address.clone();

    // ---- Authentication and the HTTP surface ----
    let cookie_path = e.datadir.join(".cookie");
    s.check(
        "auth",
        "the cookie file is readable by its owner only",
        qubiqoin_client::private_file::is_private(&cookie_path),
        "",
    );
    let anonymous = Rpc {
        url: e.rpc.url.clone(),
        authorization: None,
        http: http_client(),
    };
    let r = anonymous.call("getbalance", json!([]));
    s.check(
        "auth",
        "no credentials: 401 with WWW-Authenticate, after a pause",
        r.status == 401 && r.www_authenticate && r.elapsed >= Duration::from_millis(240),
        format!("{} in {:?}", r.status, r.elapsed),
    );
    let r = Rpc::new(e.rpc_port, "__cookie__", "0000").call("getbalance", json!([]));
    s.check(
        "auth",
        "wrong cookie: 401 with an empty body",
        r.status == 401 && r.text.is_empty(),
        r.status,
    );
    let r = Rpc::new(e.rpc_port, RPC_USER, RPC_PASS).call("getbalance", json!([]));
    s.check(
        "auth",
        "a user and password are not accepted in cookie mode",
        r.status == 401,
        r.status,
    );
    let r = e.rpc.call("getbalance", json!([]));
    s.check(
        "auth",
        "the cookie is accepted, without a pause",
        r.ok() && r.elapsed < Duration::from_millis(200),
        format!("{} in {:?}", r.status, r.elapsed),
    );
    let body = json!({"id": 1, "method": "getbalance", "params": []}).to_string();
    let r = e
        .rpc
        .post(body.clone(), &[("origin", "https://evil.example")]);
    s.check(
        "auth",
        "a request with an Origin header: 403",
        r.status == 403,
        r.status,
    );
    let r = e.rpc.post(body.clone(), &[("host", "evil.example")]);
    s.check(
        "auth",
        "a Host that is not this computer: 403",
        r.status == 403,
        r.status,
    );
    let plain = e
        .rpc
        .http
        .post(&e.rpc.url)
        .header("authorization", e.rpc.authorization.clone().unwrap())
        .body(body)
        .send()
        .expect("answer");
    s.check(
        "auth",
        "no CORS header in an answer",
        plain.status() == 200
            && !plain
                .headers()
                .keys()
                .any(|k| k.as_str().starts_with("access-control")),
        "",
    );
    let get = http_client()
        .get(&e.rpc.url)
        .send()
        .expect("answer")
        .status()
        .as_u16();
    // Credentials are looked at before anything else; with them, GET is
    // still not a method of this interface.
    let get_with_cookie = http_client()
        .get(&e.rpc.url)
        .header("authorization", e.rpc.authorization.clone().unwrap())
        .send()
        .expect("answer")
        .status()
        .as_u16();
    s.check(
        "auth",
        "GET is not a way in",
        get == 401 && (get_with_cookie == 405 || get_with_cookie == 404),
        format!("{get} / {get_with_cookie}"),
    );
    // The daemon answers 413 and closes the connection; a client that is
    // still writing its 9 MiB may see the closed connection instead.
    let big = http_client()
        .post(&e.rpc.url)
        .header("authorization", e.rpc.authorization.clone().unwrap())
        .body("x".repeat(9 * 1024 * 1024))
        .send()
        .map(|r| r.status().as_u16());
    s.check(
        "auth",
        "a body above the limit is refused (413, or the connection is closed)",
        matches!(big, Ok(413) | Err(_)),
        format!("{big:?}"),
    );
    let r = e.rpc.post("not json".into(), &[]);
    s.check(
        "auth",
        "a body that is not JSON: 400, code -32700",
        r.status == 400 && r.code() == -32700,
        r.brief(),
    );
    let r = e.rpc.call("nosuchmethod", json!([]));
    s.check(
        "auth",
        "an unknown method: 404, code -32601",
        r.status == 404 && r.code() == -32601,
        r.brief(),
    );
    let r = e.rpc.post(
        json!({"id": 5, "method": "getbalance", "params": {"minconf": 1}}).to_string(),
        &[],
    );
    s.check(
        "auth",
        "named parameters: code -32602",
        r.code() == -32602,
        r.brief(),
    );
    let r = e.rpc.post(
        json!([
            {"id": "a", "method": "getbalance", "params": []},
            {"id": "b", "method": "nosuchmethod", "params": []}
        ])
        .to_string(),
        &[],
    );
    s.check(
        "auth",
        "a batch is answered in order",
        r.status == 200
            && r.json[0]["id"] == "a"
            && r.json[0]["error"].is_null()
            && r.json[1]["id"] == "b"
            && r.json[1]["error"]["code"] == -32601,
        r.brief(),
    );

    // ---- Locked from the start, and no keys in the process ----
    let info = e
        .rpc
        .show("Before the first unlock", "getwalletinfo", json!([]));
    s.check(
        "locked",
        "getwalletinfo before the first unlock",
        info.ok()
            && info.result()["unlocked_until"] == 0
            && info.result()["initialized"] == false
            && info.result()["keypoolsize"] == 0,
        info.brief(),
    );
    let r = e
        .rpc
        .show("Before the first unlock", "getnewaddress", json!([]));
    s.check(
        "locked",
        "getnewaddress without a key list: -12",
        r.code() == -12,
        r.brief(),
    );
    let r = e.rpc.show(
        "Before the first unlock",
        "sendtoaddress",
        json!([customer_address, 0.1]),
    );
    s.check(
        "locked",
        "sendtoaddress while locked: -13, HTTP 500",
        r.code() == -13 && r.status == 500,
        r.brief(),
    );
    let r = e.rpc.call("walletprocesspsqt", json!(["AAAA"]));
    s.check(
        "locked",
        "a malformed PSQT: -22",
        r.code() == -22,
        r.brief(),
    );
    let r = e
        .rpc
        .call("walletpassphrase", json!(["TEST-wrong-password", 60]));
    s.check(
        "locked",
        "a wrong passphrase: -14",
        r.code() == -14,
        r.brief(),
    );
    let r = e.rpc.call("walletpassphrase", json!(["", 60]));
    s.check(
        "locked",
        "an empty passphrase: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("walletpassphrase", json!([PASSWORD, -1]));
    s.check(
        "locked",
        "a negative timeout: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("walletpassphrase", json!([PASSWORD]));
    s.check("locked", "a missing timeout: -3", r.code() == -3, r.brief());
    let r = e.rpc.call("walletpassphrase", json!([PASSWORD, 3600]));
    // The example shows a placeholder where the passphrase was.
    keep(
        "Unlocking",
        "walletpassphrase",
        json!(["<the wallet passphrase>", 3600]),
        &r,
    );
    s.check(
        "locked",
        "the right passphrase unlocks",
        r.ok() && r.result().is_null(),
        r.brief(),
    );
    let info = e.rpc.show("Unlocking", "getwalletinfo", json!([]));
    let now = qubiqoin_core::now();
    s.check(
        "locked",
        "getwalletinfo after the unlock: fields and values",
        has_fields(
            info.result(),
            &[
                "walletname",
                "walletversion",
                "txcount",
                "keypoolsize",
                "keypoolsize_hd_internal",
                "unlocked_until",
                "paytxfee",
                "scanning",
                "private_keys_enabled",
                "lastprocessedblock",
                "mode",
                "nodes",
            ],
        ) && info.result()["unlocked_until"]
            .as_u64()
            .is_some_and(|t| t > now && t <= now + 3700)
            && info.result()["keypoolsize"] == 6
            && info.result()["initialized"] == true
            && info.result()["mode"] == "local_full_node"
            && info.result()["walletname"] == "hot.qbq",
        info.brief(),
    );
    wait_synced(&e.rpc, &e.node);

    // ---- Addresses ----
    let a1 = e.rpc.show("Addresses", "getnewaddress", json!(["user-1"]));
    let (addr1, addr2, addr3) = (
        a1.str(),
        e.address("user-2"),
        e.rpc.call("getnewaddress", json!([])).str(),
    );
    s.check(
        "addresses",
        "getnewaddress gives distinct devnet addresses",
        [&addr1, &addr2, &addr3]
            .iter()
            .all(|a| Address::decode_for(NET, a).is_ok())
            && addr1 != addr2
            && addr2 != addr3,
        addr1.clone(),
    );
    let r = e.rpc.call("getnewaddress", json!([5]));
    s.check(
        "addresses",
        "a label that is not a string: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.show("Addresses", "getaddressinfo", json!([addr1]));
    s.check(
        "addresses",
        "getaddressinfo of an own address",
        has_fields(
            r.result(),
            &[
                "address",
                "scriptPubKey",
                "ismine",
                "iswatchonly",
                "solvable",
                "ischange",
                "label",
                "labels",
                "hdkeypath",
            ],
        ) && r.result()["ismine"] == true
            && r.result()["iswatchonly"] == false
            && r.result()["label"] == "user-1"
            && r.result()["ischange"] == false,
        r.brief(),
    );
    let r = e.rpc.call("getaddressinfo", json!([customer_address]));
    s.check(
        "addresses",
        "getaddressinfo of a foreign address",
        r.result()["ismine"] == false && r.result()["label"] == "",
        r.brief(),
    );
    let r = e
        .rpc
        .show("Addresses", "getaddressinfo", json!(["not-an-address"]));
    s.check(
        "addresses",
        "an invalid address: -5",
        r.code() == -5,
        r.brief(),
    );
    let testnet = Address::new(Network::Testnet, [7; 32]).encode();
    let r = e.rpc.call("getaddressinfo", json!([testnet]));
    s.check(
        "addresses",
        "an address of another network: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e.rpc.call("getaddressinfo", json!([]));
    s.check(
        "addresses",
        "a missing address: -3",
        r.code() == -3,
        r.brief(),
    );

    // ---- Deposits ----
    let empty = e.rpc.show("An empty wallet", "getbalance", json!([]));
    s.check(
        "amounts",
        "an empty balance is written 0.00000000",
        empty.text == r#"{"result":0.00000000,"error":null,"id":1}"#,
        empty.brief(),
    );
    let deposit1 = e.deposit(&[(&addr1, COIN)]);
    let after_first = e.rpc.call("listsinceblock", json!([]));
    let cursor = after_first.result()["lastblock"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let deposit2 = e.deposit(&[(&addr2, COIN + 1), (&addr3, COIN)]);

    let all = e.rpc.show("Deposits", "listsinceblock", json!([]));
    let txs = all.result()["transactions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let find = |txid: &str, address: &str| -> Value {
        txs.iter()
            .find(|t| t["txid"] == txid && t["address"] == address)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let d1 = find(&deposit1, &addr1);
    s.check(
        "deposits",
        "listsinceblock lists a deposit with every documented field",
        has_fields(
            &d1,
            &[
                "address",
                "category",
                "amount",
                "label",
                "vout",
                "confirmations",
                "blockhash",
                "blockheight",
                "blocktime",
                "txid",
                "time",
                "timereceived",
            ],
        ) && d1["category"] == "receive"
            && qubit(&d1["amount"]) == COIN as i64
            && d1["label"] == "user-1"
            && d1["confirmations"].as_i64().is_some_and(|c| c >= 2),
        d1.to_string(),
    );
    let (d2, d3) = (find(&deposit2, &addr2), find(&deposit2, &addr3));
    s.check(
        "deposits",
        "one transaction to two addresses is two entries with their own vout",
        !d2.is_null()
            && !d3.is_null()
            && qubit(&d2["amount"]) == COIN as i64 + 1
            && qubit(&d3["amount"]) == COIN as i64
            && d2["vout"] != d3["vout"]
            && d2["txid"] == d3["txid"],
        format!("{d2} {d3}"),
    );
    s.check(
        "amounts",
        "an amount of 1.00000001 arrives exactly",
        all.text.contains("\"amount\":1.00000001"),
        "",
    );
    let (height, tip) = e.node.tip();
    s.check(
        "deposits",
        "lastblock is the tip for one confirmation, and removed is empty",
        all.result()["lastblock"] == hex::encode(tip)
            && all.result()["removed"]
                .as_array()
                .is_some_and(Vec::is_empty),
        all.result()["lastblock"].to_string(),
    );
    let since = e.rpc.show("Deposits", "listsinceblock", json!([cursor, 1]));
    let since_txs = since.result()["transactions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    s.check(
        "deposits",
        "listsinceblock <lastblock> lists only what came after",
        since_txs.len() == 2 && since_txs.iter().all(|t| t["txid"] == deposit2.as_str()),
        since.brief(),
    );
    let none = e.rpc.call("listsinceblock", json!([hex::encode(tip)]));
    s.check(
        "deposits",
        "nothing after the tip",
        none.result()["transactions"]
            .as_array()
            .is_some_and(Vec::is_empty),
        none.brief(),
    );
    let deep = e.rpc.call("listsinceblock", json!([Value::Null, 3]));
    let expected = e
        .node
        .client()
        .header_at(height - 2)
        .expect("header")
        .map(|h| hex::encode(h.hash));
    s.check(
        "deposits",
        "target_confirmations 3: lastblock is two below the tip",
        deep.result()["lastblock"].as_str().map(str::to_string) == expected,
        deep.result()["lastblock"].to_string(),
    );
    let r = e.rpc.call("listsinceblock", json!(["00"]));
    s.check(
        "deposits",
        "a block hash of the wrong length: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e
        .rpc
        .show("Deposits", "listsinceblock", json!(["11".repeat(32)]));
    s.check(
        "deposits",
        "an unknown block: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e.rpc.call("listsinceblock", json!([Value::Null, 0]));
    s.check(
        "deposits",
        "target_confirmations 0: -8",
        r.code() == -8,
        r.brief(),
    );

    let list = e
        .rpc
        .show("Deposits", "listtransactions", json!(["*", 10, 0]));
    let entries = list.result().as_array().cloned().unwrap_or_default();
    s.check(
        "deposits",
        "listtransactions: three receive entries, oldest first",
        entries.len() == 3
            && entries[0]["txid"] == deposit1.as_str()
            && entries.iter().all(|x| x["category"] == "receive"),
        list.brief(),
    );
    let r = e.rpc.call("listtransactions", json!(["user-2"]));
    s.check(
        "deposits",
        "listtransactions by label",
        r.result()
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["address"] == addr2.as_str()),
        r.brief(),
    );
    let r = e.rpc.call("listtransactions", json!(["*", 1, 2]));
    s.check(
        "deposits",
        "listtransactions count and skip",
        r.result()
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["txid"] == deposit1.as_str()),
        r.brief(),
    );
    let r = e.rpc.call("listtransactions", json!(["*", "ten"]));
    s.check(
        "deposits",
        "a count that is not a number: -3",
        r.code() == -3,
        r.brief(),
    );

    let got = e.rpc.show("Deposits", "gettransaction", json!([deposit2]));
    s.check(
        "deposits",
        "gettransaction of a deposit",
        has_fields(
            got.result(),
            &[
                "amount",
                "confirmations",
                "blockhash",
                "blockheight",
                "blocktime",
                "txid",
                "time",
                "timereceived",
                "details",
                "hex",
            ],
        ) && qubit(&got.result()["amount"]) == 2 * COIN as i64 + 1
            && got.result()["details"]
                .as_array()
                .is_some_and(|d| d.len() == 2)
            && got.result().get("fee").is_none(),
        got.brief(),
    );
    let r = e
        .rpc
        .show("Deposits", "gettransaction", json!(["22".repeat(32)]));
    s.check(
        "deposits",
        "an unknown transaction: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e.rpc.call("gettransaction", json!(["abc"]));
    s.check(
        "deposits",
        "a txid of the wrong length: -8",
        r.code() == -8,
        r.brief(),
    );

    // ---- Balances ----
    let total = 3 * COIN + 1;
    let bal = e.rpc.show("Balances", "getbalance", json!([]));
    s.check(
        "balances",
        "getbalance is the sum of the deposits, exactly",
        exact_amount(&bal.text, "result") == Some(total),
        bal.brief(),
    );
    let r = e.rpc.call("getbalance", json!(["*", 1]));
    s.check(
        "balances",
        "getbalance * 1",
        exact_amount(&r.text, "result") == Some(total),
        r.brief(),
    );
    let r = e.rpc.call("getbalance", json!(["*", 100000]));
    s.check(
        "balances",
        "getbalance with a minconf nothing has: 0",
        exact_amount(&r.text, "result") == Some(0),
        r.brief(),
    );
    let r = e.rpc.call("getbalance", json!(["account"]));
    s.check(
        "balances",
        "a dummy that is not *: -32",
        r.code() == -32,
        r.brief(),
    );
    let r = e.rpc.call("getbalance", json!(["*", -1]));
    s.check(
        "balances",
        "a negative minconf: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.show("Balances", "getbalances", json!([]));
    s.check(
        "balances",
        "getbalances: trusted, untrusted_pending, immature",
        has_fields(
            &r.result()["mine"],
            &["trusted", "untrusted_pending", "immature"],
        ) && qubit(&r.result()["mine"]["trusted"]) == total as i64
            && qubit(&r.result()["mine"]["untrusted_pending"]) == 0
            && qubit(&r.result()["mine"]["immature"]) == 0,
        r.brief(),
    );
    let r = e.rpc.show("Balances", "listunspent", json!([]));
    let coins = r.result().as_array().cloned().unwrap_or_default();
    s.check(
        "balances",
        "listunspent: three coins with every documented field",
        coins.len() == 3
            && coins.iter().all(|c| {
                has_fields(
                    c,
                    &[
                        "txid",
                        "vout",
                        "address",
                        "label",
                        "scriptPubKey",
                        "amount",
                        "confirmations",
                        "spendable",
                        "solvable",
                        "safe",
                    ],
                ) && c["spendable"] == true
            })
            && coins.iter().map(|c| qubit(&c["amount"])).sum::<i64>() == total as i64,
        r.brief(),
    );
    let r = e.rpc.call("listunspent", json!([0, 9999999, [addr1]]));
    s.check(
        "balances",
        "listunspent for one address",
        r.result()
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["address"] == addr1.as_str()),
        r.brief(),
    );
    let r = e.rpc.call("listunspent", json!([100000]));
    s.check(
        "balances",
        "listunspent with a minconf nothing has",
        r.result().as_array().is_some_and(Vec::is_empty),
        r.brief(),
    );
    let r = e.rpc.call("listunspent", json!([1, 9999999, ["nope"]]));
    s.check(
        "balances",
        "listunspent with an invalid address: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e
        .rpc
        .call("listunspent", json!([1, 9999999, [addr1, addr1]]));
    s.check(
        "balances",
        "listunspent with a duplicated address: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("listunspent", json!([1, 9999999, "x"]));
    s.check(
        "balances",
        "addresses that are not an array: -3",
        r.code() == -3,
        r.brief(),
    );

    // ---- Amounts that are refused before anything is planned ----
    for (label, amount) in [
        ("an exponent (1e-8)", json!(1e-8)),
        ("an exponent as a string", json!("1e-8")),
        ("nine fractional digits", json!("0.123456789")),
        ("a negative amount", json!(-1)),
        ("more than the supply", json!(21000001)),
        ("a boolean", json!(true)),
        ("an empty string", json!("")),
    ] {
        let r = e
            .rpc
            .call("sendtoaddress", json!([customer_address, amount]));
        s.check(
            "amounts",
            &format!("sendtoaddress refuses {label}: -3"),
            r.code() == -3,
            r.brief(),
        );
    }
    let r = e.rpc.post(
        format!(
            r#"{{"id":1,"method":"sendtoaddress","params":["{customer_address}",0.0000000001]}}"#
        ),
        &[],
    );
    s.check(
        "amounts",
        "ten fractional digits as a number: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.call("sendtoaddress", json!([customer_address, 0]));
    s.check(
        "amounts",
        "an amount of zero: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e
        .rpc
        .call("sendtoaddress", json!([customer_address, "0.00000001"]));
    s.check(
        "amounts",
        "one qubit is read exactly (and is then dust for the network): -8",
        r.code() == -8 && r.text.contains("dust") && r.text.contains("1 qubit"),
        r.brief(),
    );
    let r = e.rpc.show(
        "Sending",
        "sendtoaddress",
        json!([customer_address, "20000000"]),
    );
    s.check(
        "sending",
        "more than the wallet has, as a string: -6",
        r.code() == -6 && r.status == 500,
        r.brief(),
    );
    let r = e.rpc.call("listunspent", json!([]));
    s.check(
        "sending",
        "a failed send leaves no coin reserved",
        r.result()
            .as_array()
            .is_some_and(|a| a.len() == 3 && a.iter().all(|c| c["spendable"] == true)),
        r.brief(),
    );
    let r = e.rpc.call("sendtoaddress", json!(["not-an-address", 1]));
    s.check(
        "sending",
        "an invalid address: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e.rpc.call("sendtoaddress", json!([testnet, 1]));
    s.check(
        "sending",
        "an address of another network: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e
        .rpc
        .show("Sending", "sendtoaddress", json!(["no-such-name.q", 1]));
    s.check(
        "sending",
        "a name that is not registered: -5",
        r.code() == -5,
        r.brief(),
    );

    // ---- settxfee ----
    let r = e.rpc.show("Fees", "settxfee", json!([0.00002]));
    s.check(
        "fees",
        "settxfee returns true",
        r.result() == &json!(true),
        r.brief(),
    );
    let r = e.rpc.call("getwalletinfo", json!([]));
    s.check(
        "fees",
        "paytxfee shows the rate",
        qubit(&r.result()["paytxfee"]) == 2_000,
        r.brief(),
    );
    let r = e.rpc.show("Fees", "settxfee", json!(["0.00000001"]));
    s.check(
        "fees",
        "a rate below the relay minimum: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("settxfee", json!(["abc"]));
    s.check(
        "fees",
        "a rate that is not an amount: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.call("settxfee", json!([2]));
    s.check(
        "fees",
        "a rate above the maximum fee: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("settxfee", json!([0]));
    s.check(
        "fees",
        "settxfee 0 goes back to the estimate",
        r.result() == &json!(true),
        r.brief(),
    );

    // ---- Sending ----
    let before = e.balance();
    // A withdrawal, with reads answered while it signs.
    let slowest = std::sync::Arc::new(Mutex::new(0f64));
    let reading = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let reader = {
        let (slowest, reading) = (slowest.clone(), reading.clone());
        let (datadir, port) = (e.datadir.clone(), e.rpc_port);
        std::thread::spawn(move || {
            let rpc = Rpc::with_cookie(port, &datadir);
            while reading.load(std::sync::atomic::Ordering::SeqCst) {
                let r = rpc.call("getbalance", json!([]));
                let mut worst = slowest.lock().unwrap();
                *worst = worst.max(r.elapsed.as_secs_f64());
                drop(worst);
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    };
    let sent = e.rpc.show(
        "Sending",
        "sendtoaddress",
        json!([customer_address, 0.5, "withdrawal 1", "customer 22"]),
    );
    reading.store(false, std::sync::atomic::Ordering::SeqCst);
    let _ = reader.join();
    s.slowest_read_during_send = *slowest.lock().unwrap();
    let txid1 = sent.str();
    s.check(
        "sending",
        "sendtoaddress returns a transaction id",
        sent.ok() && txid1.len() == 64,
        sent.brief(),
    );
    s.check(
        "sending",
        "a balance query is answered while a send is being signed",
        s.slowest_read_during_send < sent.elapsed.as_secs_f64() / 2.0,
        format!(
            "slowest read {:.3} s during a send of {:.2} s",
            s.slowest_read_during_send,
            sent.elapsed.as_secs_f64()
        ),
    );
    let got = e.rpc.show("Sending", "gettransaction", json!([txid1]));
    let fee1 = -qubit(&got.result()["fee"]);
    s.send_seconds.push((
        got.result()["inputs"].as_u64().unwrap_or(0) as usize,
        sent.elapsed.as_secs_f64(),
    ));
    s.check(
        "sending",
        "gettransaction of an unconfirmed send",
        qubit(&got.result()["amount"]) == -(COIN as i64) / 2
            && fee1 > 0
            && got.result()["confirmations"] == 0
            && got.result()["comment"] == "withdrawal 1"
            && got.result()["to"] == "customer 22"
            && got.result()["details"][0]["category"] == "send"
            && got.result()["details"][0]["address"] == customer_address.as_str(),
        got.brief(),
    );
    s.check(
        "sending",
        "the balance fell by the amount and the fee at once",
        e.balance() as i64 == before as i64 - COIN as i64 / 2 - fee1,
        format!("{} -> {}", before, e.balance()),
    );
    let r = e.rpc.call("listunspent", json!([0]));
    s.check(
        "sending",
        "the unconfirmed change is listed with minconf 0",
        r.result().as_array().is_some_and(|a| {
            a.iter()
                .any(|c| c["confirmations"] == 0 && c["txid"] == txid1.as_str())
        }),
        r.brief(),
    );

    // sendmany, and the fee taken from the amount: each from another coin,
    // so all three can wait for the same block.
    let before = e.balance();
    let second = e.customer.new_address(None).expect("address").encode();
    let many = e.rpc.show(
        "Sending",
        "sendmany",
        json!(["", {customer_address.clone(): 0.25, second.clone(): 0.35}, 1, "batch 7"]),
    );
    let txid2 = many.str();
    let got = e.rpc.call("gettransaction", json!([txid2]));
    let fee2 = -qubit(&got.result()["fee"]);
    s.send_seconds.push((
        got.result()["inputs"].as_u64().unwrap_or(0) as usize,
        many.elapsed.as_secs_f64(),
    ));
    s.check(
        "sending",
        "sendmany pays two addresses in one transaction",
        many.ok()
            && got.result()["details"]
                .as_array()
                .is_some_and(|d| d.len() == 2)
            && qubit(&got.result()["amount"]) == -60_000_000
            && got.result()["comment"] == "batch 7"
            && e.balance() as i64 == before as i64 - 60_000_000 - fee2,
        got.brief(),
    );
    let r = e
        .rpc
        .call("sendmany", json!(["x", {customer_address.clone(): 0.1}]));
    s.check(
        "sending",
        "sendmany with a dummy that is not empty: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.post(
        format!(
            r#"{{"id":1,"method":"sendmany","params":["",{{"{customer_address}":0.1,"{customer_address}":0.2}}]}}"#
        ),
        &[],
    );
    s.check(
        "sending",
        "sendmany with a duplicated address: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("sendmany", json!(["", [1, 2]]));
    s.check(
        "sending",
        "sendmany with amounts that are not an object: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.call("sendmany", json!(["", {}]));
    s.check(
        "sending",
        "sendmany without a destination: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call(
        "sendmany",
        json!(["", {customer_address.clone(): 0.1}, 1, "", [second]]),
    );
    s.check(
        "sending",
        "subtractfeefrom with an address that is not paid: -8",
        r.code() == -8,
        r.brief(),
    );

    let before = e.balance();
    let sub = e.rpc.show(
        "Sending",
        "sendtoaddress",
        json!([customer_address, 0.3, "", "", true]),
    );
    let txid3 = sub.str();
    let got = e.rpc.call("gettransaction", json!([txid3]));
    let fee3 = -qubit(&got.result()["fee"]);
    s.check(
        "sending",
        "subtractfeefromamount: amount and fee together are what was asked",
        sub.ok()
            && fee3 > 0
            && -qubit(&got.result()["amount"]) + fee3 == 30_000_000
            && e.balance() as i64 == before as i64 - 30_000_000,
        got.brief(),
    );
    e.confirm(&txid3);
    let confirmed = [&txid1, &txid2, &txid3].iter().all(|t| {
        let got = e.rpc.call("gettransaction", json!([t]));
        got.result()["confirmations"]
            .as_i64()
            .is_some_and(|c| c >= 1)
            && got.result().get("blockhash").is_some()
    });
    s.check("sending", "the three sends are confirmed", confirmed, "");
    let list = e.rpc.call("listtransactions", json!(["*", 100]));
    let sends = list
        .result()
        .as_array()
        .map_or(0, |a| a.iter().filter(|x| x["category"] == "send").count());
    s.check(
        "sending",
        "listtransactions shows four send entries (change is not listed)",
        sends == 4,
        sends,
    );

    // ---- Locking ----
    let r = e.rpc.show("Locking", "walletlock", json!([]));
    s.check(
        "locking",
        "walletlock returns null",
        r.ok() && r.result().is_null(),
        r.brief(),
    );
    let r = e.rpc.call("getwalletinfo", json!([]));
    s.check(
        "locking",
        "unlocked_until is 0 after walletlock",
        r.result()["unlocked_until"] == 0,
        "",
    );
    let r = e
        .rpc
        .show("Locking", "sendtoaddress", json!([customer_address, 0.1]));
    s.check(
        "locking",
        "a locked wallet refuses to send: -13",
        r.code() == -13,
        r.brief(),
    );
    let r = e
        .rpc
        .call("sendmany", json!(["", {customer_address.clone(): 0.1}]));
    s.check(
        "locking",
        "a locked wallet refuses sendmany: -13",
        r.code() == -13,
        r.brief(),
    );
    let r = e.rpc.call("name_register", json!(["lockedname"]));
    s.check(
        "locking",
        "a locked wallet refuses name_register: -13",
        r.code() == -13,
        r.brief(),
    );
    let r = e.rpc.call("keypoolrefill", json!([]));
    s.check(
        "locking",
        "a locked wallet refuses keypoolrefill: -13",
        r.code() == -13,
        r.brief(),
    );
    let r = e.rpc.call("getnewaddress", json!([]));
    s.check(
        "locking",
        "a locked wallet still hands out addresses",
        r.ok(),
        r.brief(),
    );
    let r = e.rpc.call("getbalance", json!([]));
    s.check(
        "locking",
        "a locked wallet still answers getbalance",
        r.ok(),
        r.brief(),
    );
    // While locked the pool is not refilled: it lasts for exactly as many
    // addresses as getwalletinfo says, and then the daemon says so.
    let left = e.rpc.call("getwalletinfo", json!([])).result()["keypoolsize"]
        .as_u64()
        .unwrap_or(0);
    let codes: Vec<i64> = (0..=left)
        .map(|_| e.rpc.call("getnewaddress", json!([])).code())
        .collect();
    s.check(
        "locking",
        "while locked the key pool runs out after keypoolsize addresses: -12",
        left >= 1
            && codes.last() == Some(&-12)
            && codes.iter().take(left as usize).all(|c| *c == 0),
        format!("{left} left, codes {codes:?}"),
    );
    let r = e.rpc.call("walletpassphrase", json!([PASSWORD, 1]));
    s.check("locking", "unlock for one second", r.ok(), r.brief());
    let pool = e.rpc.call("getwalletinfo", json!([])).result()["keypoolsize"].as_u64();
    s.check(
        "locking",
        "an unlock fills the key pool again",
        pool == Some(6),
        format!("{pool:?}"),
    );
    std::thread::sleep(Duration::from_millis(1800));
    let r = e.rpc.call("sendtoaddress", json!([customer_address, 0.1]));
    s.check(
        "locking",
        "the wallet locks itself when the time is over: -13",
        r.code() == -13,
        r.brief(),
    );
    let r = e.rpc.call("walletpassphrase", json!([PASSWORD, 3600]));
    s.check("locking", "unlock again", r.ok(), r.brief());
    let r = e.rpc.call("keypoolrefill", json!([12]));
    let info = e.rpc.call("getwalletinfo", json!([]));
    s.check(
        "locking",
        "keypoolrefill 12 makes the pool twelve addresses large",
        r.ok() && info.result()["keypoolsize"] == 12,
        info.result()["keypoolsize"].to_string(),
    );
    let log = e.daemon.log_text();
    s.check(
        "locking",
        "the daemon's log does not contain the passphrase",
        !log.contains(PASSWORD),
        "",
    );
    e.finish(&mut s, &[]);
    s
}

// ---------------------------------------------------------------------------
// Story B: partially signed transactions, mining rewards, backup, restore,
// the configuration file, the bind address.
// ---------------------------------------------------------------------------

fn run_b() -> Story {
    let mut s = Story::default();
    let mut e = Env::start(
        "b",
        port(42662),
        port(42663),
        port(42666),
        23,
        2 * COIN + COIN / 2,
    );
    e.unlock();
    let customer_address = e.customer_address.clone();
    let (addr1, addr2) = (e.address("psqt"), e.address("spare"));
    e.deposit(&[(&addr1, COIN), (&addr2, COIN)]);

    // ---- Partially signed transactions ----
    let before = e.balance();
    let funded = e.rpc.show(
        "Partially signed transactions",
        "walletcreatefundedpsqt",
        json!([[], [{customer_address.clone(): 0.2}]]),
    );
    let unsigned = funded.result()["psqt"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "psqt",
        "walletcreatefundedpsqt: psqt, fee, changepos",
        funded.ok()
            && !unsigned.is_empty()
            && qubit(&funded.result()["fee"]) > 0
            && funded.result()["changepos"] == 1,
        funded.brief(),
    );
    let decoded = e.rpc.show(
        "Partially signed transactions",
        "decodepsqt",
        json!([unsigned]),
    );
    s.check(
        "psqt",
        "decodepsqt of an unsigned transaction",
        has_fields(
            decoded.result(),
            &[
                "txid",
                "network",
                "inputs",
                "outputs",
                "total_in",
                "total_out",
                "fee",
                "size",
                "complete",
            ],
        ) && decoded.result()["complete"] == false
            && decoded.result()["network"] == "devnet"
            && decoded.result()["outputs"][0]["address"] == customer_address.as_str()
            && qubit(&decoded.result()["outputs"][0]["amount"]) == 20_000_000
            && decoded.result()["inputs"][0]["signers"]
                .as_array()
                .is_some_and(Vec::is_empty),
        decoded.brief(),
    );
    let r = e.rpc.call("finalizepsqt", json!([unsigned]));
    s.check(
        "psqt",
        "finalizepsqt of an unsigned transaction: complete false",
        r.ok() && r.result()["complete"] == false && r.result().get("hex").is_none(),
        "",
    );
    let processed = e.rpc.show(
        "Partially signed transactions",
        "walletprocesspsqt",
        json!([unsigned]),
    );
    let signed = processed.result()["psqt"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "psqt",
        "walletprocesspsqt signs: complete true",
        processed.ok() && processed.result()["complete"] == true && signed.len() > unsigned.len(),
        "",
    );
    let r = e.rpc.call("walletprocesspsqt", json!([unsigned, false]));
    s.check(
        "psqt",
        "walletprocesspsqt with sign false changes nothing",
        r.ok() && r.result()["complete"] == false,
        "",
    );
    let r = e
        .rpc
        .call("walletprocesspsqt", json!([unsigned, true, "NONE"]));
    s.check(
        "psqt",
        "a signature hash type other than ALL: -8",
        r.code() == -8,
        r.brief(),
    );
    let combined = e.rpc.show(
        "Partially signed transactions",
        "combinepsqt",
        json!([[unsigned, signed]]),
    );
    let r = e.rpc.call("decodepsqt", json!([combined.str()]));
    s.check(
        "psqt",
        "combinepsqt keeps the signatures",
        combined.ok()
            && r.result()["complete"] == true
            && r.result()["inputs"][0]["signers"][0]["state"] == "complete",
        r.brief(),
    );
    let r = e.rpc.call("combinepsqt", json!([[]]));
    s.check(
        "psqt",
        "combinepsqt of nothing: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("combinepsqt", json!(["x"]));
    s.check(
        "psqt",
        "combinepsqt of something that is not an array: -3",
        r.code() == -3,
        r.brief(),
    );
    let r = e.rpc.show(
        "Partially signed transactions",
        "decodepsqt",
        json!(["not a psqt"]),
    );
    s.check(
        "psqt",
        "decodepsqt of garbage: -22",
        r.code() == -22,
        r.brief(),
    );
    let fin = e.rpc.show(
        "Partially signed transactions",
        "finalizepsqt",
        json!([signed]),
    );
    s.check(
        "psqt",
        "finalizepsqt: the transaction as hex, complete true",
        fin.ok()
            && fin.result()["complete"] == true
            && fin.result()["hex"]
                .as_str()
                .is_some_and(|h| h.len() > 70_000),
        "",
    );
    let r = e.rpc.call("finalizepsqt", json!([signed, false]));
    s.check(
        "psqt",
        "finalizepsqt without extract: a finalized PSQT",
        r.ok() && r.result()["complete"] == true && r.result().get("psqt").is_some(),
        "",
    );
    let sent = e.rpc.show(
        "Partially signed transactions",
        "finalizepsqt",
        json!([signed, true, true]),
    );
    let txid = sent.result()["txid"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "psqt",
        "finalizepsqt with broadcast: sent and recorded",
        sent.ok() && txid.len() == 64 && e.balance() < before - 20_000_000,
        sent.brief(),
    );
    let r = e.rpc.call(
        "walletcreatefundedpsqt",
        json!([[], [{customer_address.clone(): 0.2}], 5]),
    );
    s.check("psqt", "a lock time: -8", r.code() == -8, r.brief());
    let r = e.rpc.call(
        "walletcreatefundedpsqt",
        json!([[], [{customer_address.clone(): 0.2}], 0, {"replaceable": true}]),
    );
    s.check(
        "psqt",
        "an option the daemon does not know: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("walletcreatefundedpsqt", json!([[], []]));
    s.check("psqt", "no output: -8", r.code() == -8, r.brief());
    let r = e.rpc.call(
        "walletcreatefundedpsqt",
        json!([[{"txid": "33".repeat(32), "vout": 0}], [{customer_address.clone(): 0.2}]]),
    );
    s.check(
        "psqt",
        "an input that is not a coin of the wallet: -8",
        r.code() == -8,
        r.brief(),
    );
    let locked = e.rpc.call(
        "walletcreatefundedpsqt",
        json!([[], [{customer_address.clone(): 0.2}], 0, {"lockUnspents": true, "feeRate": 0.00003}]),
    );
    let r = e.rpc.call("listunspent", json!([]));
    let held = r
        .result()
        .as_array()
        .map_or(0, |a| a.iter().filter(|c| c["spendable"] == false).count());
    let freed = e.rpc.call("lockunspent", json!([true]));
    let r = e.rpc.call("listunspent", json!([]));
    s.check(
        "psqt",
        "lockUnspents keeps the coins until lockunspent true frees them",
        locked.ok()
            && held == 1
            && freed.result() == &json!(true)
            && r.result()
                .as_array()
                .is_some_and(|a| !a.is_empty() && a.iter().all(|c| c["spendable"] == true)),
        format!("{held} held"),
    );

    // ---- Hot and cold: a 2-of-3 multisignature outside the daemon ----
    // Three wallets (three people, three machines) hold one key each; the
    // daemon knows only the address.
    let mut cold: Vec<Wallet> = (40..43).map(test_wallet).collect();
    let mut keys: Vec<[u8; 32]> = cold
        .iter_mut()
        .map(|w| w.new_contract_key().expect("key").key_id)
        .collect();
    keys.sort();
    let descriptor = Descriptor::Multi { k: 2, keys }.encode(NET);
    let mut cold_commitment = [0u8; 32];
    for w in cold.iter_mut() {
        cold_commitment = w
            .import_descriptor(&descriptor, "cold storage", None)
            .expect("descriptor");
        w.confirm_descriptor_backup(&cold_commitment)
            .expect("backup");
    }
    let cold_address = Address::new(NET, cold_commitment).encode();
    let before = e.balance();
    let swept = e.rpc.show(
        "Hot and cold",
        "sendtoaddress",
        json!([cold_address, 0.4, "to cold storage"]),
    );
    e.confirm(&swept.str());
    for w in cold.iter_mut() {
        e.chain.sync_wallet(w).expect("cold wallet sync");
    }
    let held: u64 = cold[0]
        .contract_outputs(&cold_commitment)
        .iter()
        .map(|o| o.output.value())
        .sum();
    let fee = -qubit(&e.rpc.call("gettransaction", json!([swept.str()])).result()["fee"]);
    s.check(
        "cold",
        "the daemon pays a multisignature address like any other, and the key holders see the coins",
        swept.ok() && held == 40_000_000 && e.balance() as i64 == before as i64 - 40_000_000 - fee,
        format!("held {held}"),
    );
    // Back to the hot wallet: one key holder builds the spend, two others
    // sign copies of it, the copies are merged, the transaction is checked
    // and broadcast.
    let refill = e.address("from-cold");
    let outpoint = cold[0].contract_outputs(&cold_commitment)[0].outpoint;
    let rate = e.chain.fee_estimate().expect("fee").min_relay;
    let plan = cold[0]
        .plan_contract_spend(
            &outpoint,
            0,
            Address::decode_for(NET, &refill)
                .expect("address")
                .commitment,
            rate,
        )
        .expect("plan");
    let text = plan.psqt.to_base64();
    let mut copy_a = Psqt::from_base64(&text).expect("psqt");
    let mut copy_b = Psqt::from_base64(&text).expect("psqt");
    cold[1]
        .sign_psqt(&mut copy_a, &SignOptions::default())
        .expect("first signature");
    cold[2]
        .sign_psqt(&mut copy_b, &SignOptions::default())
        .expect("second signature");
    let merged = e.rpc.show(
        "Hot and cold",
        "combinepsqt",
        json!([[copy_a.to_base64(), copy_b.to_base64()]]),
    );
    let decoded = e
        .rpc
        .show("Hot and cold", "decodepsqt", json!([merged.str()]));
    s.check(
        "cold",
        "the daemon combines and decodes the key holders' PSQT: two of three signatures, complete",
        decoded.result()["complete"] == true
            && decoded.result()["inputs"][0]["required"] == 2
            && decoded.result()["inputs"][0]["keys"] == 3
            && decoded.result()["inputs"][0]["signers"]
                .as_array()
                .is_some_and(|x| x.len() == 2 && x.iter().all(|y| y["state"] == "complete"))
            && decoded.result()["outputs"][0]["address"] == refill.as_str(),
        decoded.brief(),
    );
    let r = e.rpc.call("walletprocesspsqt", json!([text]));
    s.check(
        "cold",
        "the daemon holds no key of the cold policy: it adds no signature",
        r.ok() && r.result()["complete"] == false,
        r.brief(),
    );
    // The daemon runs the consensus check and hands the transaction to the
    // node; it does not have to hold a key for that.
    let sent = e.rpc.show(
        "Hot and cold",
        "finalizepsqt",
        json!([merged.str(), true, true]),
    );
    let refill_txid = sent.result()["txid"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "cold",
        "finalizepsqt with broadcast sends the fully signed cold spend",
        sent.ok() && refill_txid.len() == 64,
        sent.brief(),
    );
    let pending = e.balance();
    s.check(
        "cold",
        "an unconfirmed payment funded by others is not in the balance",
        pending == before - 40_000_000 - fee as u64,
        format!("{pending}"),
    );
    let before = pending;
    e.confirm(&refill_txid);
    let got = e
        .rpc
        .show("Hot and cold", "gettransaction", json!([refill_txid]));
    let arrived = qubit(&got.result()["amount"]);
    s.check(
        "cold",
        "the refill arrives in the hot wallet as an ordinary deposit",
        got.result()["details"][0]["category"] == "receive"
            && got.result()["details"][0]["address"] == refill.as_str()
            && got.result()["details"][0]["label"] == "from-cold"
            && arrived > 39_000_000
            && arrived < 40_000_000
            && e.balance() as i64 == before as i64 + arrived,
        got.brief(),
    );

    // ---- Mining rewards ----
    let mining_address = e.address("mining");
    let mut hot_miner = Miner::start(&e.work, "miner-hot", &e.node.url(), &mining_address, 3);
    // A payout comes every few blocks. One is immature for the two blocks
    // after it; the miner may find a block more than asked for, so the
    // test mines until it sees a payout while it is immature.
    let mut reward = Value::Null;
    for _ in 0..30 {
        hot_miner.mine(&e.node, 1);
        wait_synced(&e.rpc, &e.node);
        let r = e.rpc.call("listtransactions", json!(["mining", 50]));
        if let Some(x) = r.result().as_array().and_then(|a| {
            a.iter()
                .find(|x| x["generated"] == true && x["category"] == "immature")
                .cloned()
        }) {
            reward = x;
            keep(
                "Mining rewards",
                "listtransactions",
                json!(["mining", 50]),
                &r,
            );
            break;
        }
    }
    hot_miner.stop();
    let reward_txid = reward["txid"].as_str().unwrap_or_default().to_string();
    let reward_height = reward["blockheight"].as_u64().unwrap_or(0);
    let payouts = e
        .node
        .client()
        .block_at(reward_height)
        .expect("block")
        .map(|b| b.payouts)
        .unwrap_or_default();
    let on_chain = payouts
        .iter()
        .find(|p| p.address.encode() == mining_address);
    s.check(
        "mining",
        "a reward first appears as immature, with the payout outpoint as its id",
        reward["category"] == "immature"
            && reward["address"] == mining_address.as_str()
            && reward["label"] == "mining"
            && on_chain.is_some_and(|p| {
                hex::encode(p.outpoint.txid) == reward_txid
                    && u64::from(p.outpoint.index) == reward["vout"].as_u64().unwrap_or(99)
                    && p.value as i64 == qubit(&reward["amount"])
            }),
        reward.to_string(),
    );
    let r = e.rpc.call("getbalances", json!([]));
    s.check(
        "mining",
        "an immature reward is in immature, not in trusted",
        qubit(&r.result()["mine"]["immature"]) >= qubit(&reward["amount"]),
        r.brief(),
    );
    let trusted_before = qubit(&r.result()["mine"]["trusted"]);
    let got = e
        .rpc
        .show("Mining rewards", "gettransaction", json!([reward_txid]));
    s.check(
        "mining",
        "gettransaction of a reward: generated, no hex",
        got.result()["generated"] == true
            && got.result().get("hex").is_none()
            && got.result()["details"][0]["category"] == "immature",
        got.brief(),
    );
    let since = e.rpc.call("listsinceblock", json!([]));
    s.check(
        "mining",
        "listsinceblock lists the reward too",
        since.result()["transactions"].as_array().is_some_and(|a| {
            a.iter()
                .any(|x| x["txid"] == reward_txid.as_str() && x["generated"] == true)
        }),
        "",
    );
    // The customer mines on; the reward matures.
    e.confirm(&txid);
    e.block();
    e.block();
    let got = e.rpc.call("gettransaction", json!([reward_txid]));
    let r = e.rpc.call("getbalances", json!([]));
    s.check(
        "mining",
        "after the maturity the reward is generate and spendable",
        got.result()["details"][0]["category"] == "generate"
            && qubit(&r.result()["mine"]["trusted"]) >= trusted_before + qubit(&reward["amount"]),
        got.brief(),
    );
    let r = e.rpc.call("listunspent", json!([]));
    s.check(
        "mining",
        "a matured reward is a coin in listunspent, marked generated",
        r.result().as_array().is_some_and(|a| {
            a.iter()
                .any(|c| c["txid"] == reward_txid.as_str() && c["generated"] == true)
        }),
        "",
    );

    // ---- Backup, stop, restore ----
    let backup = e.work.join("hot-backup.qbq");
    let r = e
        .rpc
        .show("Backup", "backupwallet", json!([backup.to_string_lossy()]));
    s.check(
        "backup",
        "backupwallet writes a file that opens with the wallet's passphrase",
        r.ok() && r.result().is_null() && Wallet::open(&backup, PASSWORD, None).is_ok(),
        r.brief(),
    );
    let r = e
        .rpc
        .call("backupwallet", json!([backup.to_string_lossy()]));
    s.check(
        "backup",
        "backupwallet never overwrites: -4",
        r.code() == -4,
        r.brief(),
    );
    let r = e.rpc.call("backupwallet", json!([""]));
    s.check(
        "backup",
        "an empty destination: -8",
        r.code() == -8,
        r.brief(),
    );
    let final_balance = e.balance();
    let key = |x: &Value| {
        format!(
            "{}:{}:{}:{}",
            x["txid"].as_str().unwrap_or(""),
            x["vout"],
            x["category"].as_str().unwrap_or(""),
            x["amount"]
        )
    };
    let history = |rpc: &Rpc| -> Vec<String> {
        let mut list: Vec<String> = rpc
            .call("listtransactions", json!(["*", 1000]))
            .result()
            .as_array()
            .map(|a| a.iter().map(key).collect())
            .unwrap_or_default();
        list.sort();
        list
    };
    let final_list = history(&e.rpc);
    let cookie_path = e.datadir.join(".cookie");
    let stop_code = e.daemon.stop();
    std::thread::sleep(Duration::from_millis(300));
    s.check(
        "backup",
        "the daemon stops in order: exit 0, cookie removed, port closed",
        stop_code == Some(0) && !cookie_path.exists() && !port_is_open(e.rpc_port),
        format!("{stop_code:?}"),
    );
    s.check(
        "backup",
        "the data directory holds the documented files",
        [
            "wallet-state.qbq",
            "state.key",
            "ledger.json",
            "headers.dat",
        ]
        .iter()
        .all(|f| e.datadir.join(f).is_file()),
        "",
    );
    // The same daemon again: its state is there, nothing is scanned twice.
    let args = walletd_args(&e.datadir, &e.wallet_file, e.node_api, e.rpc_port);
    let mut again = start_walletd(&e.work, "walletd-again", &args, e.rpc_port);
    let rpc_again = Rpc::with_cookie(e.rpc_port, &e.datadir);
    wait_synced(&rpc_again, &e.node);
    s.check(
        "backup",
        "after a restart the daemon is locked and knows its history without a passphrase",
        rpc_again.call("getwalletinfo", json!([])).result()["unlocked_until"] == 0
            && exact_amount(&rpc_again.call("getbalance", json!([])).text, "result")
                == Some(final_balance)
            && history(&rpc_again) == final_list
            && rpc_again
                .call("sendtoaddress", json!([customer_address, 0.1]))
                .code()
                == -13,
        "",
    );
    let code = again.stop();
    s.check(
        "backup",
        "the restarted daemon stops in order",
        code == Some(0),
        format!("{code:?}"),
    );

    // A new daemon with nothing but the backup of the wallet file.
    let restored_dir = e.work.join("walletd-restored");
    let (rpc_restored, rpc_conf, rpc_public) = (port(42667), port(42668), port(42669));
    let args = walletd_args(&restored_dir, &backup, e.node_api, rpc_restored);
    let mut restored = start_walletd(&e.work, "walletd-restored", &args, rpc_restored);
    let rpc2 = Rpc::with_cookie(rpc_restored, &restored_dir);
    let r = rpc2.call("walletpassphrase", json!([PASSWORD, 600]));
    wait_synced(&rpc2, &e.node);
    let restored_balance = exact_amount(&rpc2.call("getbalance", json!([])).text, "result");
    let restored_list = history(&rpc2);
    s.check(
        "backup",
        "a daemon started from the backup alone finds the same balance and history",
        r.ok() && restored_balance == Some(final_balance) && restored_list == final_list,
        format!(
            "balance {restored_balance:?} vs {final_balance}, {} vs {} entries",
            restored_list.len(),
            final_list.len()
        ),
    );
    let r = rpc2.show("Stopping", "stop", json!([]));
    let deadline = Instant::now() + Duration::from_secs(30);
    while restored.is_running() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    s.check(
        "backup",
        "the stop method stops the daemon",
        r.ok() && !restored.is_running(),
        r.brief(),
    );

    // ---- rpcuser and rpcpassword from the configuration file ----
    let conf_dir = e.work.join("walletd-conf");
    std::fs::create_dir_all(&conf_dir).expect("directory");
    std::fs::write(
        conf_dir.join("walletd.conf"),
        format!(
            "# TEST configuration\nnetwork=devnet\nwallet={}\nnode=http://127.0.0.1:{}\nrpcport={rpc_conf}\nrpcuser={RPC_USER}\nrpcpassword={RPC_PASS}\npollinterval=300\nkeypool=3\n",
            e.wallet_file.display(),
            e.node_api
        ),
    )
    .expect("configuration file");
    let mut with_conf = start_walletd(
        &e.work,
        "walletd-conf",
        &[
            "--datadir".to_string(),
            conf_dir.to_string_lossy().into_owned(),
            "--stdin-control".to_string(),
        ],
        rpc_conf,
    );
    let good = Rpc::new(rpc_conf, RPC_USER, RPC_PASS).call("getwalletinfo", json!([]));
    let bad = Rpc::new(rpc_conf, RPC_USER, "TEST-wrong").call("getwalletinfo", json!([]));
    let other_user = Rpc::new(rpc_conf, "admin", RPC_PASS).call("getwalletinfo", json!([]));
    s.check(
        "auth",
        "rpcuser and rpcpassword from walletd.conf: accepted, wrong ones refused, no cookie file",
        good.ok()
            && bad.status == 401
            && other_user.status == 401
            && !conf_dir.join(".cookie").exists(),
        format!("{} {} {}", good.status, bad.status, other_user.status),
    );
    let code = with_conf.stop();
    s.check(
        "auth",
        "the daemon with a configuration file stops in order, and its log holds no password",
        code == Some(0) && !with_conf.log_text().contains(RPC_PASS),
        format!("{code:?}"),
    );

    // ---- Refusing to serve the world ----
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_qubiqoin-walletd"))
        .args([
            "--network",
            "devnet",
            "--datadir",
            &e.work.join("walletd-public").to_string_lossy(),
            "--wallet",
            &e.wallet_file.to_string_lossy(),
            "--rpcbind",
            "0.0.0.0",
            "--rpcport",
            &rpc_public.to_string(),
        ])
        .output()
        .expect("run");
    let stderr = String::from_utf8_lossy(&out.stderr);
    s.check(
        "auth",
        "a bind address that is not this computer is refused without the explicit flag",
        out.status.code() == Some(2)
            && stderr.contains("--i-understand-the-risk-bind")
            && !port_is_open(rpc_public),
        stderr.trim().to_string(),
    );
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_qubiqoin-walletd"))
        .args([
            "--network",
            "devnet",
            "--datadir",
            &e.work.join("walletd-nowallet").to_string_lossy(),
            "--wallet",
            &e.work.join("missing.qbq").to_string_lossy(),
        ])
        .output()
        .expect("run");
    s.check(
        "auth",
        "a missing wallet file is an error at start",
        out.status.code() == Some(1),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    );
    e.finish(&mut s, &[rpc_restored, rpc_conf, rpc_public]);
    s
}

// ---------------------------------------------------------------------------
// Story C: Q-ID names and help.
// ---------------------------------------------------------------------------

fn run_c() -> Story {
    let mut s = Story::default();
    let mut e = Env::start(
        "c",
        port(42670),
        port(42671),
        port(42672),
        25,
        4 * COIN + COIN / 2,
    );
    e.unlock();
    let customer_address = e.customer_address.clone();
    let (addr1, addr2) = (e.address("names-1"), e.address("names-2"));
    e.deposit(&[(&addr1, 2 * COIN), (&addr2, 2 * COIN)]);

    let r = e.rpc.call("name_register", json!(["Bad Name"]));
    s.check("names", "an invalid name: -8", r.code() == -8, r.brief());
    let r = e.rpc.call("name_update", json!(["notmine", addr1]));
    s.check(
        "names",
        "updating a name the wallet does not own: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("name_list", json!([]));
    s.check(
        "names",
        "name_list of a wallet without names is empty",
        r.result().as_array().is_some_and(Vec::is_empty),
        r.brief(),
    );
    let started = e.rpc.show("Q-ID", "name_register", json!(["exchange-hot"]));
    s.check(
        "names",
        "name_register broadcasts the pre-commitment and reports progress",
        started.ok()
            && started.result()["name"] == "exchange-hot.q"
            && started.result()["stage"] == "commit_broadcast"
            && started.result()["commit_txid"]
                .as_str()
                .is_some_and(|t| t.len() == 64),
        started.brief(),
    );
    let again = e.rpc.call("name_register", json!(["exchange-hot.q"]));
    s.check(
        "names",
        "a second name_register of the same name reports the first",
        again.ok() && again.result()["commit_txid"] == started.result()["commit_txid"],
        again.brief(),
    );
    let mut stages: Vec<String> = Vec::new();
    for _ in 0..30 {
        e.block();
        // The registration is signed in the background once it is due.
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let p = e.rpc.call("name_pending", json!([]));
            let stage = p.result()[0]["stage"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if stages.last() != Some(&stage) {
                if stage == "waiting_for_maturity" || stage == "registered" {
                    keep("Q-ID", "name_pending", json!([]), &p);
                }
                stages.push(stage.clone());
            }
            let due = p.result()[0]["blocks_left"] == 0 && stage == "waiting_for_maturity";
            if !due || Instant::now() > deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if stages.last().map(String::as_str) == Some("registered") {
            break;
        }
    }
    s.check(
        "names",
        "the registration follows by itself when the pre-commitment has matured",
        stages.last().map(String::as_str) == Some("registered")
            && stages.iter().any(|x| x == "waiting_for_maturity")
            && stages.iter().any(|x| x == "register_broadcast"),
        stages.join(" -> "),
    );
    let names = e.rpc.show("Q-ID", "name_list", json!([]));
    let name = names.result()[0].clone();
    s.check(
        "names",
        "name_list shows the name with every documented field",
        has_fields(
            &name,
            &[
                "name",
                "address",
                "target",
                "amount",
                "txid",
                "vout",
                "registered",
                "expiry",
                "state",
            ],
        ) && name["name"] == "exchange-hot.q"
            && name["state"] == "active"
            && name["address"] == name["target"],
        names.brief(),
    );
    let on_node = e.node.client().name(b"exchange-hot").expect("name");
    s.check(
        "names",
        "the node has the name as active, owned by the wallet",
        on_node.state == qubiqoin_client::NameStatus::Active
            && on_node.owner.map(|a| a.encode()) == name["address"].as_str().map(str::to_string),
        format!("{on_node:?}"),
    );
    let updated = e
        .rpc
        .show("Q-ID", "name_update", json!(["exchange-hot", addr1]));
    s.check(
        "names",
        "name_update returns a txid",
        updated.ok() && updated.str().len() == 64,
        updated.brief(),
    );
    e.confirm(&updated.str());
    let names = e.rpc.call("name_list", json!([]));
    s.check(
        "names",
        "after name_update the name resolves to the new address",
        names.result()[0]["target"] == addr1.as_str(),
        names.brief(),
    );
    let r = e
        .rpc
        .show("Q-ID", "getaddressinfo", json!(["exchange-hot.q"]));
    s.check(
        "names",
        "getaddressinfo resolves a name and says so",
        r.result()["address"] == addr1.as_str() && r.result()["name"] == "exchange-hot.q",
        r.brief(),
    );
    let before = e.balance();
    let to_name = e
        .rpc
        .show("Q-ID", "sendtoaddress", json!(["exchange-hot.q", 0.15]));
    let name_txid = to_name.result()["txid"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    s.check(
        "names",
        "a payment to a name returns the address it resolved to",
        to_name.ok()
            && to_name.result()["address"] == addr1.as_str()
            && to_name.result()["name"] == "exchange-hot.q"
            && name_txid.len() == 64,
        to_name.brief(),
    );
    e.confirm(&name_txid);
    let got = e.rpc.call("gettransaction", json!([name_txid]));
    s.check(
        "names",
        "the payment to the name went to that address (here: back to the wallet)",
        got.result()["details"].as_array().is_some_and(|d| {
            d.iter()
                .any(|x| x["category"] == "receive" && x["address"] == addr1.as_str())
        }) && e.balance() as i64 == before as i64 + qubit(&got.result()["fee"]),
        got.brief(),
    );
    let renewed = e.rpc.show("Q-ID", "name_renew", json!(["exchange-hot"]));
    s.check(
        "names",
        "name_renew returns a txid",
        renewed.ok() && renewed.str().len() == 64,
        renewed.brief(),
    );
    e.confirm(&renewed.str());
    let names = e.rpc.call("name_list", json!([]));
    s.check(
        "names",
        "after name_renew the expiry is one period later",
        names.result()[0]["expiry"].as_u64()
            == name["expiry"].as_u64().map(|x| x + NET.params().qid_period),
        names.brief(),
    );
    let moved = e.rpc.show(
        "Q-ID",
        "name_transfer",
        json!(["exchange-hot", customer_address]),
    );
    s.check(
        "names",
        "name_transfer returns a txid",
        moved.ok() && moved.str().len() == 64,
        moved.brief(),
    );
    e.confirm(&moved.str());
    let names = e.rpc.call("name_list", json!([]));
    s.check(
        "names",
        "after name_transfer the name belongs to the other wallet",
        names.result().as_array().is_some_and(Vec::is_empty)
            && e.customer.names().iter().any(|n| n.name == "exchange-hot"),
        names.brief(),
    );
    let r = e.rpc.call("name_transfer", json!(["exchange-hot", "nope"]));
    s.check(
        "names",
        "name_transfer to an invalid address: -5",
        r.code() == -5,
        r.brief(),
    );
    let r = e.rpc.call("name_renew", json!(["exchange-hot"]));
    s.check(
        "names",
        "renewing a name that was given away: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("name_register", json!(["exchange-hot"]));
    s.check(
        "names",
        "registering a name that is registered: -8",
        r.code() == -8,
        r.brief(),
    );
    let r = e.rpc.call("sendtoaddress", json!(["exchange-hot.q", 0.11]));
    s.check(
        "names",
        "a payment to the name now goes to the new owner's address",
        r.ok() && r.result()["address"] == customer_address.as_str(),
        r.brief(),
    );

    // ---- help ----
    let h = e.rpc.show("Help", "help", json!(["getbalance"]));
    let all_help = e.rpc.call("help", json!([]));
    s.check(
        "help",
        "help lists the methods and describes one",
        h.str().starts_with("getbalance")
            && [
                "getnewaddress",
                "getaddressinfo",
                "getbalance",
                "getbalances",
                "listunspent",
                "listtransactions",
                "listsinceblock",
                "gettransaction",
                "sendtoaddress",
                "sendmany",
                "settxfee",
                "walletpassphrase",
                "walletlock",
                "backupwallet",
                "getwalletinfo",
                "walletcreatefundedpsqt",
                "walletprocesspsqt",
                "finalizepsqt",
                "combinepsqt",
                "decodepsqt",
                "name_register",
                "name_update",
                "name_transfer",
                "name_renew",
                "name_list",
                "help",
            ]
            .iter()
            .all(|m| all_help.str().contains(m)),
        "",
    );
    let r = e.rpc.call("help", json!(["nosuch"]));
    s.check(
        "help",
        "help for an unknown command: -1",
        r.code() == -1,
        r.brief(),
    );
    let r = e.rpc.call("help", json!(["a", "b"]));
    s.check("help", "too many parameters: -8", r.code() == -8, r.brief());
    e.finish(&mut s, &[]);
    s
}

// ---------------------------------------------------------------------------

fn write_examples() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("integration")
        .join("walletd-rpc-examples.md");
    let mut out = String::new();
    out.push_str("# Wallet daemon examples\n\n");
    out.push_str(
        "This file is generated. Every request below was sent to a running `qubiqoin-walletd` on the development network (loopback, cookie authentication) by the test `daemon` of `apps/qubiqoin-walletd`, with a real `qubiqoind` and the real miner behind it, and every response is what the daemon returned. Nothing here was typed by hand. To regenerate:\n\n```\ncargo build --release -p qubiqoind -p qubiqoin-miner\n$env:QUBIQOIN_WRITE_WALLETD_EXAMPLES = \"1\"\ncargo test --release -p qubiqoin-walletd --test daemon\n```\n\n",
    );
    out.push_str(
        "Requests are shown as the JSON-RPC body that was posted to `http://127.0.0.1:<rpcport>/` with HTTP Basic authentication. The wallet passphrase is replaced by a placeholder and the cookie is never shown. Responses are re-indented without changing a token: amounts are decimal QBQ with exactly eight fractional digits, as the daemon wrote them. Two things are shortened, and marked where it happens: strings longer than 96 characters (transactions, PSQTs) and arrays longer than three entries. Development network addresses start with `dqbq1`. The examples come from three separate development chains (one per group of methods), so heights and balances do not carry over from one section to another. The contract is `docs/spec/api.md` section 4; the guide is `docs/integration/walletd.md`.\n",
    );
    let examples = EXAMPLES.lock().unwrap();
    for section in SECTIONS {
        let mut first = true;
        for e in examples.iter().filter(|e| e.section == *section) {
            if first {
                out.push_str(&format!("\n## {section}\n"));
                first = false;
            }
            let request =
                json!({"jsonrpc": "1.0", "id": 1, "method": e.method, "params": e.params});
            out.push_str(&format!(
                "\n### `{}`\n\nRequest:\n\n```json\n{}\n```\n\n",
                e.method,
                docjson::pretty(&request.to_string())
            ));
            out.push_str(&format!(
                "Response: `{}`\n\n```json\n{}\n```\n",
                e.reply.status,
                docjson::pretty(&e.reply.text)
            ));
        }
    }
    assert!(
        !out.contains(PASSWORD),
        "the passphrase is not in the examples"
    );
    let out = hide_local_paths(&out);
    std::fs::write(&path, out).expect("examples file");
    path
}

/// Replaces every path below this machine's temporary directory by
/// `/path/to/<file name>`: a published example must not carry the name of
/// the account that ran the test.
fn hide_local_paths(text: &str) -> String {
    // The form the path has inside a JSON string (backslashes doubled).
    let temp = serde_json::to_string(&std::env::temp_dir().to_string_lossy())
        .expect("a string is always valid JSON");
    let temp = temp.trim_matches('"').trim_end_matches(['/', '\\']);
    assert!(!temp.is_empty(), "the temporary directory has a name");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(temp) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        // The path ends where its JSON string ends.
        let end = tail.find('"').unwrap_or(tail.len());
        let file = tail[..end].rsplit(['/', '\\']).next().unwrap_or("");
        out.push_str("/path/to/");
        out.push_str(file);
        rest = &tail[end..];
    }
    out.push_str(rest);
    assert!(!out.contains(temp), "no local path is left in the examples");
    out
}

type Slot = OnceLock<Result<Story, String>>;

fn story(slot: &'static Slot, run: fn() -> Story) -> &'static Story {
    let s = slot.get_or_init(|| {
        std::panic::catch_unwind(run).map_err(|e| {
            e.downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "the story panicked".into())
        })
    });
    match s {
        Ok(s) => s,
        Err(e) => panic!("the walletd story failed: {e}"),
    }
}

fn story_a() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_a)
}

fn story_b() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_b)
}

fn story_c() -> &'static Story {
    static S: Slot = OnceLock::new();
    story(&S, run_c)
}

/// Asserts every check of one group of one story and prints them.
fn group(s: &Story, name: &str) {
    let checks = s
        .checks
        .get(name)
        .unwrap_or_else(|| panic!("no checks were recorded for {name}"));
    let mut failed = Vec::new();
    for (what, ok, detail) in checks {
        println!("[{}] {name}: {what}", if *ok { "PASS" } else { "FAIL" });
        if !ok {
            failed.push(format!("{what}: {detail}"));
        }
    }
    assert!(failed.is_empty(), "{name}:\n{}", failed.join("\n"));
}

#[test]
fn authentication_and_the_http_surface() {
    group(story_a(), "auth");
}

#[test]
fn the_wallet_is_locked_from_the_start() {
    group(story_a(), "locked");
}

#[test]
fn addresses() {
    group(story_a(), "addresses");
}

#[test]
fn deposits_appear_in_the_lists() {
    group(story_a(), "deposits");
}

#[test]
fn balances_and_coins() {
    group(story_a(), "balances");
}

#[test]
fn amounts_are_exact_decimals() {
    group(story_a(), "amounts");
}

#[test]
fn fees() {
    group(story_a(), "fees");
}

#[test]
fn sending() {
    let s = story_a();
    group(s, "sending");
    for (inputs, seconds) in &s.send_seconds {
        println!("a send with {inputs} input(s) took {seconds:.2} s");
    }
    println!(
        "slowest balance query during a send: {:.3} s",
        s.slowest_read_during_send
    );
}

#[test]
fn locking_and_the_key_pool() {
    group(story_a(), "locking");
}

#[test]
fn partially_signed_transactions() {
    group(story_b(), "psqt");
}

#[test]
fn hot_and_cold_with_a_two_of_three_multisignature() {
    group(story_b(), "cold");
}

#[test]
fn mining_rewards_appear_as_immature_then_generate() {
    group(story_b(), "mining");
}

#[test]
fn backup_restart_and_restore() {
    group(story_b(), "backup");
}

#[test]
fn credentials_from_the_configuration_file_and_the_bind_address() {
    group(story_b(), "auth");
}

#[test]
fn qid_names() {
    group(story_c(), "names");
}

#[test]
fn help_describes_every_method() {
    group(story_c(), "help");
}

#[test]
fn every_process_stops() {
    for (name, s) in [("a", story_a()), ("b", story_b()), ("c", story_c())] {
        group(s, "processes");
        println!(
            "story {name}: {:.0} s, a chain of {} blocks",
            s.seconds, s.blocks
        );
    }
    if std::env::var_os("QUBIQOIN_WRITE_WALLETD_EXAMPLES").is_some() {
        println!("examples written to {}", write_examples().display());
    }
}
