//! Shared helpers of the node tests: development-network nodes on the
//! loopback address, a deterministic base chain, signed transaction
//! fixtures (made once: one signature pair takes about two seconds), and a
//! small HTTP client.

#![allow(dead_code)]

use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::names::registration_commit_hash;
use qubiqoin_core::testutil::{MemChain, SpendInput, TestWallet, build_signed_tx, wallet};
use qubiqoin_core::tx::{NameOp, TxOut};
use qubiqoin_core::{Block, Hash32, Network, OutPoint, Transaction};
use qubiqoin_p2p::Timing;
use qubiqoind::chain::Outcome;
use qubiqoind::node::Clock;
use qubiqoind::service::{NodeConfig, Running};
use rayon::prelude::*;
use serde_json::Value;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Blocks of the base chain every test starts from.
pub const BASE_HEIGHT: u64 = 40;
/// The fee of an ordinary fixture transaction (one input: about 37,250 bytes).
pub const FEE: u64 = 50_000;

/// The node clock of the tests: the wall clock, but never earlier than 30
/// days after the development network's genesis time, so blocks one target
/// spacing apart are never "too early" however soon after genesis the
/// tests run.
pub fn clock() -> Clock {
    let floor = Network::Devnet.params().genesis_time + 30 * 86_400;
    Arc::new(move || qubiqoin_core::now().max(floor))
}

/// The protocol's rules with shorter waits (as the network crate's own
/// tests use).
pub fn p2p_timing() -> Timing {
    Timing {
        tick: Duration::from_millis(100),
        prefix_timeout: Duration::from_secs(2),
        handshake_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(3),
        hello_timeout: Duration::from_secs(5),
        idle_timeout: Duration::from_secs(60),
        ping_interval: Duration::from_secs(5),
        ping_timeout: Duration::from_secs(5),
        request_timeout: Duration::from_secs(5),
        backoff_base: Duration::from_millis(500),
        backoff_cap: Duration::from_secs(4),
        addr_interval: Duration::from_secs(10),
        save_interval: Duration::from_secs(600),
        dht_refresh_interval: Duration::from_secs(10),
        lookup_timeout: Duration::from_secs(10),
        discovery_cooldown: Duration::from_millis(500),
        seed_retry: Duration::from_secs(1),
        seed_grace: Duration::from_millis(300),
        feeler_interval: Duration::from_secs(1),
        ban_duration: Duration::from_secs(120),
    }
}

/// A development-network node on loopback ports chosen by the system, with
/// no seeds, private peers allowed and nothing written to disk.
pub fn config() -> NodeConfig {
    let mut c = NodeConfig::new(Network::Devnet);
    c.listen = Some("127.0.0.1:0".parse().unwrap());
    c.rpc = "127.0.0.1:0".parse().unwrap();
    c.no_seeds = true;
    c.allow_private_peers = true;
    c.p2p_timing = Some(p2p_timing());
    c.options.clock = clock();
    c.options.housekeeping = Duration::from_millis(300);
    c.options.stem_embargo = Duration::from_millis(600);
    c.options.header_retry = Duration::from_millis(500);
    // Smaller than the default of 2,000, so that a proof of a long branch
    // takes several rounds of questions.
    c.options.header_batch = 500;
    c
}

/// A running node and, when the test made one for it, its data directory
/// (removed when the test ends).
pub struct TestNode {
    running: Running,
    _dir: Option<tempfile::TempDir>,
}

impl std::ops::Deref for TestNode {
    type Target = Running;
    fn deref(&self) -> &Running {
        &self.running
    }
}

impl TestNode {
    pub async fn stop(self) {
        self.running.stop().await;
    }
}

/// Whether the nodes of this run keep their chain in memory instead of in
/// the chain database (`QUBIQOIN_TEST_BACKEND=memory`).
pub fn memory_backend() -> bool {
    std::env::var("QUBIQOIN_TEST_BACKEND").as_deref() == Ok("memory")
}

/// Starts a node. Unless the configuration names a data directory (or the
/// run uses the in-memory backend), the node gets a temporary one, so its
/// chain is in a real `qubiqoin-store` database.
pub async fn start(mut c: NodeConfig) -> TestNode {
    let mut dir = None;
    if c.data_dir.is_none() && !memory_backend() {
        let d = tempfile::tempdir().expect("a temporary directory");
        c.data_dir = Some(d.path().to_path_buf());
        dir = Some(d);
    }
    TestNode {
        running: qubiqoind::service::start(c).await.expect("the node starts"),
        _dir: dir,
    }
}

pub async fn node() -> TestNode {
    start(config()).await
}

/// A node holding the base chain.
pub async fn node_with_base() -> TestNode {
    let r = node().await;
    load_base(&r).await;
    r
}

pub fn p2p(r: &Running) -> String {
    r.p2p_addr.expect("the node listens").to_string()
}

/// Makes `a` dial `b`.
pub fn connect(a: &Running, b: &Running) {
    assert!(a.node.net.add_manual_peer(&p2p(b)), "peer added");
}

pub fn tip(r: &Running) -> (u64, Hash32) {
    let t = r.node.chain.tip();
    (t.height(), t.hash)
}

pub fn digest(r: &Running) -> Hash32 {
    r.node.chain.state_digest().expect("state digest")
}

/// Polls `ok` until it holds, or fails the test after `secs`.
pub async fn wait_for(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(
            started.elapsed() < Duration::from_secs(secs),
            "timed out after {secs} s waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// True when `ok` holds for the whole of `span`.
pub async fn holds_for(span: Duration, mut ok: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < span {
        if !ok() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

/// Waits until every node has the same tip and state digest as the first.
pub async fn wait_same(what: &str, nodes: &[&Running]) {
    let first = nodes[0];
    wait_for(what, 90, || {
        let want = (tip(first), digest(first));
        nodes.iter().all(|n| (tip(n), digest(n)) == want)
    })
    .await;
}

pub fn peers(r: &Running) -> usize {
    r.node.net.ready_peers().len()
}

/// The listening ports of the nodes `r` is connected to (every test node
/// listens on the loopback address, so the port names the node).
pub fn peer_ports(r: &Running) -> std::collections::BTreeSet<u16> {
    r.node
        .net
        .detailed_peers(std::net::Ipv4Addr::LOCALHOST.into())
        .expect("a loopback requester")
        .into_iter()
        .filter(|p| p.ready)
        .map(|p| {
            if p.inbound {
                p.listen_port
            } else {
                p.address.port()
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

pub struct Fix {
    /// Blocks 1 to [`BASE_HEIGHT`], all mined by wallet 0, no transactions.
    pub blocks: Vec<Block>,
    /// Wallet 0's reward outputs, oldest first: paid at heights 5, 10, ...
    pub rewards: Vec<(OutPoint, u64)>,
    /// Reward 0 -> 5,000,000 qubit to wallet 1, change to wallet 0.
    pub pay: Transaction,
    /// The same input to wallet 2 with twice the fee: a valid replacement.
    pub pay_rbf: Transaction,
    /// The same input with a lower fee rate than `pay`.
    pub pay_lower_rate: Transaction,
    /// The same input with a higher rate but too small an absolute bump.
    pub pay_small_bump: Transaction,
    /// Spends the change of `pay`.
    pub child: Transaction,
    /// Reward 1 with a payment output below the dust threshold.
    pub dust: Transaction,
    /// Reward 1 with a fee below the minimum relay fee.
    pub low_fee: Transaction,
    /// Reward 1, valid in everything but one signature byte.
    pub bad_sig: Transaction,
    /// Reward 3: the pre-commitment of the name `alice` for wallet 0.
    pub commit: Transaction,
    /// The commitment output and reward 4: registers `alice`, target wallet 1.
    pub register: Transaction,
    /// Nine transactions from reward 2, each spending the one before.
    pub chain: Vec<Transaction>,
    /// Reward 5 to wallet 2: a payment with nothing to do with the others.
    pub spare: Transaction,
    /// Reward 6: a second pre-commitment of `alice`, for wallet 1.
    pub commit2: Transaction,
    /// The second commitment output and reward 7: registers `alice` for
    /// wallet 1 with a higher fee than `register`.
    pub register2: Transaction,
}

pub const NAME: &[u8] = b"alice";
pub const NAME_SALT: [u8; 32] = [0x5a; 32];
pub const NAME_SALT2: [u8; 32] = [0x6b; 32];
pub const NAME_VALUE: u64 = 1_000_000;
pub const PAY_VALUE: u64 = 5_000_000;

pub fn w(i: u32) -> &'static TestWallet {
    wallet(i)
}

pub fn address(i: u32) -> String {
    qubiqoin_core::address::Address::new(Network::Devnet, w(i).commitment()).encode()
}

fn pay_out(value: u64, to: u32) -> TxOut {
    TxOut::Pay {
        value,
        commitment: w(to).commitment(),
    }
}

/// What a fixture transaction spends and creates, before signing.
struct Plan {
    inputs: Vec<(OutPoint, TxOut)>,
    outputs: Vec<TxOut>,
}

impl Plan {
    fn txid(&self) -> Hash32 {
        let ins: Vec<OutPoint> = self.inputs.iter().map(|i| i.0).collect();
        qubiqoin_core::testutil::unsigned_tx(&ins, self.outputs.clone()).txid()
    }
    fn sign(&self, domain: &Hash32) -> Transaction {
        let policy = w(0).policy();
        let inputs: Vec<SpendInput<'_>> = self
            .inputs
            .iter()
            .map(|(o, spent)| SpendInput::simple(*o, spent.clone(), &policy, &[w(0)]))
            .collect();
        build_signed_tx(domain, &inputs, self.outputs.clone())
    }
}

pub fn fix() -> &'static Fix {
    static FIX: OnceLock<Fix> = OnceLock::new();
    FIX.get_or_init(build_fix)
}

fn build_fix() -> Fix {
    let params = Network::Devnet.params();
    let domain = params.domain();
    let me = w(0).commitment();
    let _ = (w(1), w(2));
    let mut chain = MemChain::new(Network::Devnet);
    let mut blocks = Vec::new();
    for _ in 0..BASE_HEIGHT {
        blocks.push(chain.extend(me, vec![]));
    }
    let mut outs: Vec<(OutPoint, Utxo)> = chain.outputs_of(&me);
    outs.sort_by_key(|(_, u)| u.height);
    let rewards: Vec<(OutPoint, u64)> = outs.iter().map(|(o, u)| (*o, u.output.value())).collect();
    assert!(rewards.len() >= 8, "eight reward outputs in the base chain");
    let reward = |i: usize| -> (OutPoint, TxOut) { (rewards[i].0, pay_out(rewards[i].1, 0)) };
    let v = |i: usize| rewards[i].1;

    let pay = Plan {
        inputs: vec![reward(0)],
        outputs: vec![pay_out(PAY_VALUE, 1), pay_out(v(0) - PAY_VALUE - FEE, 0)],
    };
    let pay_rbf = Plan {
        inputs: vec![reward(0)],
        outputs: vec![
            pay_out(PAY_VALUE, 2),
            pay_out(v(0) - PAY_VALUE - 2 * FEE, 0),
        ],
    };
    let pay_lower_rate = Plan {
        inputs: vec![reward(0)],
        outputs: vec![
            pay_out(PAY_VALUE + 1, 2),
            pay_out(v(0) - PAY_VALUE - 1 - 45_000, 0),
        ],
    };
    let pay_small_bump = Plan {
        inputs: vec![reward(0)],
        outputs: vec![
            pay_out(PAY_VALUE + 2, 2),
            pay_out(v(0) - PAY_VALUE - 2 - 60_000, 0),
        ],
    };
    let pay_change = v(0) - PAY_VALUE - FEE;
    let child = Plan {
        inputs: vec![(
            OutPoint {
                txid: pay.txid(),
                index: 1,
            },
            pay_out(pay_change, 0),
        )],
        outputs: vec![pay_out(pay_change - FEE, 0)],
    };
    let dust = Plan {
        inputs: vec![reward(1)],
        outputs: vec![pay_out(100_000, 1), pay_out(v(1) - 100_000 - FEE, 0)],
    };
    let low_fee = Plan {
        inputs: vec![reward(1)],
        outputs: vec![pay_out(PAY_VALUE, 1), pay_out(v(1) - PAY_VALUE - 20_000, 0)],
    };
    let bad_sig = Plan {
        inputs: vec![reward(1)],
        outputs: vec![
            pay_out(PAY_VALUE + 7, 1),
            pay_out(v(1) - PAY_VALUE - 7 - FEE, 0),
        ],
    };
    let commit_out = TxOut::NameCommit {
        value: NAME_VALUE,
        commitment: me,
        commit_hash: registration_commit_hash(NAME, &NAME_SALT, &me, &w(1).commitment(), &me),
    };
    let commit = Plan {
        inputs: vec![reward(3)],
        outputs: vec![commit_out.clone(), pay_out(v(3) - NAME_VALUE - FEE, 0)],
    };
    let name_fee = qubiqoin_core::names::name_fee_for_len(NAME.len());
    let register = Plan {
        inputs: vec![
            (
                OutPoint {
                    txid: commit.txid(),
                    index: 0,
                },
                commit_out,
            ),
            reward(4),
        ],
        outputs: vec![
            TxOut::Name {
                value: NAME_VALUE,
                commitment: me,
                op: NameOp::Register { salt: NAME_SALT },
                name: NAME.to_vec(),
                target: w(1).commitment(),
            },
            pay_out(v(4) - name_fee - 2 * FEE, 0),
        ],
    };
    let mut chain_plans: Vec<Plan> = Vec::new();
    let mut prev = reward(2);
    for _ in 0..9 {
        let value = prev.1.value() - FEE;
        let p = Plan {
            inputs: vec![prev.clone()],
            outputs: vec![pay_out(value, 0)],
        };
        prev = (
            OutPoint {
                txid: p.txid(),
                index: 0,
            },
            pay_out(value, 0),
        );
        chain_plans.push(p);
    }
    let spare = Plan {
        inputs: vec![reward(5)],
        outputs: vec![pay_out(PAY_VALUE, 2), pay_out(v(5) - PAY_VALUE - FEE, 0)],
    };

    let commit2_out = TxOut::NameCommit {
        value: NAME_VALUE,
        commitment: me,
        commit_hash: registration_commit_hash(
            NAME,
            &NAME_SALT2,
            &w(1).commitment(),
            &w(2).commitment(),
            &me,
        ),
    };
    let commit2 = Plan {
        inputs: vec![reward(6)],
        outputs: vec![commit2_out.clone(), pay_out(v(6) - NAME_VALUE - FEE, 0)],
    };
    let register2 = Plan {
        inputs: vec![
            (
                OutPoint {
                    txid: commit2.txid(),
                    index: 0,
                },
                commit2_out,
            ),
            reward(7),
        ],
        outputs: vec![
            TxOut::Name {
                value: NAME_VALUE,
                commitment: w(1).commitment(),
                op: NameOp::Register { salt: NAME_SALT2 },
                name: NAME.to_vec(),
                target: w(2).commitment(),
            },
            pay_out(v(7) - name_fee - 4 * FEE, 0),
        ],
    };

    let mut plans: Vec<&Plan> = vec![
        &pay,
        &pay_rbf,
        &pay_lower_rate,
        &pay_small_bump,
        &child,
        &dust,
        &low_fee,
        &bad_sig,
        &commit,
        &register,
        &spare,
        &commit2,
        &register2,
    ];
    plans.extend(chain_plans.iter());
    let mut signed: Vec<Transaction> = plans.par_iter().map(|p| p.sign(&domain)).collect();
    let chain_txs = signed.split_off(13);
    let mut it = signed.into_iter();
    let mut next = || it.next().expect("a signed fixture");
    let (pay, pay_rbf, pay_lower_rate, pay_small_bump, child, dust, low_fee) =
        (next(), next(), next(), next(), next(), next(), next());
    let mut bad_sig = next();
    // One bit of the first ML-DSA signature: everything else stays valid.
    bad_sig.witnesses[0].auths[0].ml_sig[100] ^= 1;
    let (commit, register, spare, commit2, register2) = (next(), next(), next(), next(), next());
    Fix {
        blocks,
        rewards,
        pay,
        pay_rbf,
        pay_lower_rate,
        pay_small_bump,
        child,
        dust,
        low_fee,
        bad_sig,
        commit,
        register,
        chain: chain_txs,
        spare,
        commit2,
        register2,
    }
}

/// Feeds the base chain to a node.
pub async fn load_base(r: &Running) {
    for b in &fix().blocks {
        let out = r
            .node
            .submit_block(b.clone())
            .await
            .expect("a base block is valid");
        assert!(matches!(out, Outcome::Connected { .. }), "{out:?}");
    }
    assert_eq!(tip(r).0, BASE_HEIGHT);
}

/// Mines `n` blocks on a node with the development miner, paying wallet
/// `to`.
pub async fn mine(r: &Running, to: u32, n: u64) -> Vec<Block> {
    qubiqoind::mining::devminer::mine_blocks(&r.node, w(to).commitment(), n)
        .await
        .expect("mining")
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.text()))
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// One HTTP/1.1 request on a connection of its own.
pub async fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    headers: &[(&str, &str)],
) -> Resp {
    let mut s = TcpStream::connect(addr).await.expect("connect to the API");
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req.push_str(&format!("Host: {addr}\r\n"));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            b.len()
        ));
    }
    req.push_str("\r\n");
    if let Some(b) = body {
        req.push_str(b);
    }
    // A server that refuses a request by its length may close before it has
    // read all of it: the answer is what counts.
    let _ = s.write_all(req.as_bytes()).await;
    let mut raw = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(60), s.read_to_end(&mut raw))
        .await
        .expect("the API answers");
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no header end in {:?}", String::from_utf8_lossy(&raw)));
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|c| c.parse().ok())
        .expect("a status line");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let mut body = raw[split + 4..].to_vec();
    let chunked = headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("transfer-encoding") && v.eq_ignore_ascii_case("chunked")
    });
    if chunked {
        let mut out = Vec::new();
        let mut rest = &body[..];
        while let Some(end) = rest.windows(2).position(|w| w == b"\r\n") {
            let len = usize::from_str_radix(String::from_utf8_lossy(&rest[..end]).trim(), 16)
                .expect("a chunk length");
            if len == 0 {
                break;
            }
            out.extend_from_slice(&rest[end + 2..end + 2 + len]);
            rest = &rest[end + 2 + len + 2..];
        }
        body = out;
    }
    Resp {
        status,
        headers,
        body,
    }
}

pub async fn get(r: &Running, path: &str) -> Resp {
    http(r.api_addr, "GET", path, None, &[]).await
}

pub async fn get_json(r: &Running, path: &str) -> Value {
    let resp = get(r, path).await;
    assert_eq!(resp.status, 200, "GET {path}: {}", resp.text());
    resp.json()
}

pub async fn post(r: &Running, path: &str, body: &Value) -> Resp {
    http(r.api_addr, "POST", path, Some(&body.to_string()), &[]).await
}

/// A JSON-RPC 2.0 call; the whole answer as text.
pub async fn rpc_text(r: &Running, method: &str, params: Value) -> String {
    let req = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = post(r, "/rpc", &req).await;
    assert_eq!(resp.status, 200, "rpc {method}: {}", resp.text());
    resp.text()
}

/// A JSON-RPC 2.0 call; the `result`, or a panic with the error.
pub async fn rpc(r: &Running, method: &str, params: Value) -> Value {
    let text = rpc_text(r, method, params).await;
    let v: Value = serde_json::from_str(&text).expect("JSON");
    assert!(v.get("error").is_none(), "rpc {method} failed: {text}");
    v["result"].clone()
}

/// A JSON-RPC 2.0 call that must fail; the `error` object.
pub async fn rpc_err(r: &Running, method: &str, params: Value) -> Value {
    let text = rpc_text(r, method, params).await;
    let v: Value = serde_json::from_str(&text).expect("JSON");
    assert!(v.get("result").is_none(), "rpc {method} succeeded: {text}");
    v["error"].clone()
}

pub fn hex32(h: &Hash32) -> String {
    hex::encode(h)
}

pub fn tx_hex(tx: &Transaction) -> String {
    hex::encode(tx.to_bytes())
}
