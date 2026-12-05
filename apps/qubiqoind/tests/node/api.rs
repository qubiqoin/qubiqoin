//! Requirement 9: The API contract: every route and every RPC method of
//! `docs/spec/api.md` is called against a running development-network node
//! that holds a small chain with payments, payouts and a registered name,
//! and the documented fields are checked. The same run writes the real
//! request and response pairs to `docs/integration/rpc-examples.md` when
//! `QUBIQOIN_WRITE_RPC_EXAMPLES=1`.
//!
//! Also: no response of any endpoint contains a peer's address; the
//! Host/Origin rules; bounded bodies; the rate limiter; the event stream.

use crate::common::*;
use qubiqoind::chain::StoreMode;
use qubiqoind::node::TxOrigin;
use qubiqoind::service::Running;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---------------------------------------------------------------------------
// A small schema check
// ---------------------------------------------------------------------------

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn type_ok(v: &Value, ty: &str) -> bool {
    if let Some(inner) = ty.strip_suffix('?') {
        return v.is_null() || type_ok(v, inner);
    }
    match ty {
        "string" => v.is_string(),
        "uint" => v.is_u64(),
        "int" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "bool" => v.is_boolean(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        "null" => v.is_null(),
        // A u128 as a decimal string.
        "decimal" => v
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())),
        "hash" => v.as_str().is_some_and(|s| is_hex(s, 64)),
        "hex" => v
            .as_str()
            .is_some_and(|s| s.len() % 2 == 0 && is_hex(s, s.len())),
        "address" => v.as_str().is_some_and(|s| s.starts_with("dqbq1")),
        "outpoint" => v.as_str().is_some_and(|s| {
            s.split_once(':')
                .is_some_and(|(t, i)| is_hex(t, 64) && i.parse::<u32>().is_ok())
        }),
        other => panic!("unknown type {other}"),
    }
}

/// Every listed field exists with the listed type.
#[track_caller]
fn fields(what: &str, v: &Value, spec: &[(&str, &str)]) {
    assert!(v.is_object(), "{what}: not an object: {v}");
    for (name, ty) in spec {
        let f = v
            .get(name)
            .unwrap_or_else(|| panic!("{what}: field `{name}` is missing in {v}"));
        assert!(type_ok(f, ty), "{what}: field `{name}` is not {ty}: {f}");
    }
}

// ---------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------

struct Rec {
    section: &'static str,
    request: String,
    body: Option<String>,
    status: u16,
    response: String,
    binary: Option<usize>,
}

#[derive(Default)]
struct Log {
    recs: Vec<Rec>,
    /// Route patterns called.
    routes: BTreeSet<String>,
    /// RPC methods called.
    methods: BTreeSet<String>,
    /// Every response body, for the address scan.
    bodies: Vec<(String, String)>,
}

impl Log {
    async fn get(&mut self, r: &Running, route: &str, path: &str) -> Value {
        let resp = get(r, path).await;
        assert_eq!(resp.status, 200, "GET {path}: {}", resp.text());
        self.routes.insert(format!("GET {route}"));
        self.bodies.push((format!("GET {path}"), resp.text()));
        self.recs.push(Rec {
            section: "REST",
            request: format!("GET {path}"),
            body: None,
            status: resp.status,
            response: resp.text(),
            binary: None,
        });
        resp.json()
    }

    async fn get_binary(&mut self, r: &Running, route: &str, path: &str) -> Vec<u8> {
        let resp = get(r, path).await;
        assert_eq!(resp.status, 200, "GET {path}");
        assert_eq!(
            resp.header("content-type"),
            Some("application/octet-stream")
        );
        self.routes.insert(format!("GET {route}"));
        self.bodies.push((format!("GET {path}"), resp.text()));
        self.recs.push(Rec {
            section: "REST",
            request: format!("GET {path}"),
            body: None,
            status: resp.status,
            response: String::new(),
            binary: Some(resp.body.len()),
        });
        resp.body
    }

    async fn post(&mut self, r: &Running, route: &str, body: &Value, want: u16) -> Value {
        let resp = post(r, route, body).await;
        assert_eq!(resp.status, want, "POST {route}: {}", resp.text());
        self.routes.insert(format!("POST {route}"));
        self.bodies.push((format!("POST {route}"), resp.text()));
        self.recs.push(Rec {
            section: "REST",
            request: format!("POST {route}"),
            body: Some(body.to_string()),
            status: resp.status,
            response: resp.text(),
            binary: None,
        });
        resp.json()
    }

    /// A JSON-RPC 2.0 call: (the whole answer as text, its `result`).
    async fn rpc(&mut self, r: &Running, method: &str, params: Value) -> (String, Value) {
        let req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let resp = post(r, "/rpc", &req).await;
        assert_eq!(resp.status, 200, "rpc {method}: {}", resp.text());
        let text = resp.text();
        let v: Value = serde_json::from_str(&text).expect("JSON");
        assert!(v.get("error").is_none(), "rpc {method} failed: {text}");
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], 1);
        self.methods.insert(method.to_string());
        self.bodies.push((format!("rpc {method}"), text.clone()));
        self.recs.push(Rec {
            section: "JSON-RPC",
            request: "POST /rpc".into(),
            body: Some(req.to_string()),
            status: resp.status,
            response: text.clone(),
            binary: None,
        });
        (text, v["result"].clone())
    }
}

// ---------------------------------------------------------------------------
// Printing JSON text as it is, shortened where it is long
// ---------------------------------------------------------------------------

/// Re-indents JSON text without touching a single token (numbers keep every
/// digit the node wrote), shortens hex strings over 96 characters and
/// arrays over three entries, and says so in place.
fn pretty(json: &str) -> String {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
        out: String,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn indent(&mut self, depth: usize) {
            self.out.push('\n');
            for _ in 0..depth {
                self.out.push_str("  ");
            }
        }
        fn string(&mut self) -> String {
            let start = self.i;
            self.i += 1;
            while self.i < self.s.len() {
                match self.s[self.i] {
                    b'\\' => self.i += 2,
                    b'"' => {
                        self.i += 1;
                        break;
                    }
                    _ => self.i += 1,
                }
            }
            String::from_utf8_lossy(&self.s[start..self.i]).into_owned()
        }
        /// Parses one value; writes it when `emit`.
        fn value(&mut self, depth: usize, emit: bool) {
            self.ws();
            let mark = self.out.len();
            match self.s.get(self.i) {
                Some(b'{') => {
                    self.i += 1;
                    self.out.push('{');
                    let mut first = true;
                    loop {
                        self.ws();
                        if self.s.get(self.i) == Some(&b'}') {
                            self.i += 1;
                            break;
                        }
                        if self.s.get(self.i) == Some(&b',') {
                            self.i += 1;
                            continue;
                        }
                        if !first {
                            self.out.push(',');
                        }
                        first = false;
                        self.indent(depth + 1);
                        let key = self.string();
                        self.out.push_str(&key);
                        self.ws();
                        self.i += 1; // the colon
                        self.out.push_str(": ");
                        self.value(depth + 1, true);
                    }
                    if !first {
                        self.indent(depth);
                    }
                    self.out.push('}');
                }
                Some(b'[') => {
                    self.i += 1;
                    self.out.push('[');
                    let mut n = 0usize;
                    loop {
                        self.ws();
                        if self.s.get(self.i) == Some(&b']') {
                            self.i += 1;
                            break;
                        }
                        if self.s.get(self.i) == Some(&b',') {
                            self.i += 1;
                            continue;
                        }
                        let keep = n < 3;
                        if keep {
                            if n > 0 {
                                self.out.push(',');
                            }
                            self.indent(depth + 1);
                        }
                        self.value(depth + 1, keep);
                        n += 1;
                    }
                    if n > 3 {
                        self.out.push(',');
                        self.indent(depth + 1);
                        self.out
                            .push_str(&format!("\"... {n} entries in all ...\""));
                    }
                    if n > 0 {
                        self.indent(depth);
                    }
                    self.out.push(']');
                }
                Some(b'"') => {
                    let s = self.string();
                    let inner = &s[1..s.len() - 1];
                    if inner.len() > 96 && inner.bytes().all(|b| b.is_ascii_hexdigit()) {
                        self.out.push_str(&format!(
                            "\"{}... ({} hex characters in all)\"",
                            &inner[..64],
                            inner.len()
                        ));
                    } else {
                        self.out.push_str(&s);
                    }
                }
                Some(_) => {
                    let start = self.i;
                    while self.i < self.s.len()
                        && !matches!(self.s[self.i], b',' | b'}' | b']')
                        && !self.s[self.i].is_ascii_whitespace()
                    {
                        self.i += 1;
                    }
                    self.out
                        .push_str(&String::from_utf8_lossy(&self.s[start..self.i]));
                }
                None => {}
            }
            if !emit {
                self.out.truncate(mark);
            }
        }
    }
    let mut p = P {
        s: json.as_bytes(),
        i: 0,
        out: String::new(),
    };
    p.value(0, true);
    p.out
}

fn write_examples(log: &Log) {
    let mut md = String::new();
    md.push_str("# Node API examples\n\n");
    md.push_str(
        "This file is generated. Every request below was sent to a running `qubiqoind` \
         development-network node (devnet, loopback, `--mode archive`) by the test \
         `api::the_api_contract` of `apps/qubiqoind`, and every response is what that node \
         returned. Nothing here was typed by hand. To regenerate:\n\n",
    );
    md.push_str("```\n$env:QUBIQOIN_WRITE_RPC_EXAMPLES = \"1\"\ncargo test --release -p qubiqoind --test node -- api::the_api_contract\n```\n\n");
    md.push_str(
        "The node held a chain of 44 blocks: 40 empty blocks mined to one address (payouts \
         every 4 blocks, mature after 2), a payment, the pre-commitment and the registration \
         of the name `alice`, and two unconfirmed transactions in the mempool. A second node \
         was connected to it.\n\n",
    );
    md.push_str(
        "Responses are re-indented without changing any token: numbers appear digit for \
         digit as the node wrote them (amounts in JSON-RPC have exactly eight fractional \
         digits). Two things are shortened for reading, and marked where it happens: hex \
         strings longer than 96 characters, and arrays longer than three entries. Development \
         network addresses start with `dqbq1`. Timestamps of this run are far from the wall \
         clock because the test clock is.\n\n",
    );
    md.push_str(
        "REST amounts are integers in qubit; JSON-RPC amounts are decimal QBQ. The contract \
         is `docs/spec/api.md`.\n",
    );
    let mut section = "";
    for r in &log.recs {
        if r.section != section {
            section = r.section;
            md.push_str(&format!("\n## {section}\n"));
        }
        let title = match (&r.body, r.section) {
            (Some(b), "JSON-RPC") => {
                let v: Value = serde_json::from_str(b).unwrap();
                format!("{} {}", v["method"].as_str().unwrap(), v["params"])
            }
            _ => r.request.clone(),
        };
        md.push_str(&format!("\n### `{title}`\n\n"));
        md.push_str(&format!("Request: `{}`\n\n", r.request));
        if let Some(b) = &r.body {
            md.push_str(&format!("```json\n{}\n```\n\n", pretty(b)));
        }
        md.push_str(&format!("Response: `{}`\n\n", r.status));
        match r.binary {
            Some(n) => md.push_str(&format!(
                "```\n({n} bytes, application/octet-stream)\n```\n"
            )),
            None => md.push_str(&format!("```json\n{}\n```\n", pretty(&r.response))),
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("docs")
        .join("integration")
        .join("rpc-examples.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, md).unwrap();
    eprintln!("wrote {}", path.display());
}

// ---------------------------------------------------------------------------
// Address scan
// ---------------------------------------------------------------------------

/// Whether `text` contains something written like an IPv4 address: four
/// groups of one to three digits separated by dots.
fn has_ipv4_literal(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.')) {
            i += 1;
            continue;
        }
        let start = i;
        let mut groups = 0;
        let mut j = i;
        loop {
            let g = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j == g || j - g > 3 {
                break;
            }
            groups += 1;
            if groups == 4 {
                break;
            }
            if j < b.len() && b[j] == b'.' {
                j += 1;
            } else {
                break;
            }
        }
        let ends = j >= b.len() || !(b[j].is_ascii_digit() || b[j] == b'.');
        if groups == 4 && ends {
            return Some(text[start..j].to_string());
        }
        i = j.max(i + 1);
    }
    None
}

#[test]
fn the_address_scanner_finds_addresses_and_nothing_else() {
    assert_eq!(
        has_ipv4_literal("x 127.0.0.1:42333 y").as_deref(),
        Some("127.0.0.1")
    );
    assert_eq!(
        has_ipv4_literal("\"203.0.113.7\"").as_deref(),
        Some("203.0.113.7")
    );
    for clean in [
        "qubiqoind/0.1.0",
        "\"value\":0.05000000",
        "1.2.3",
        "12.5",
        "hashrate 3.3333333333",
        "1.2.3.4.5",
        "1234.1.1.1",
    ] {
        assert_eq!(has_ipv4_literal(clean), None, "{clean}");
    }
}

/// The addresses of a node's peers, as the operator's local view has them.
fn peer_addresses(r: &Running) -> Vec<std::net::SocketAddr> {
    r.node
        .net
        .detailed_peers(IpAddr::from([127, 0, 0, 1]))
        .expect("the local view")
        .into_iter()
        .map(|p| p.address)
        .collect()
}

// ---------------------------------------------------------------------------
// The contract
// ---------------------------------------------------------------------------

/// Checks that every amount written after `"key":` in `text` has exactly
/// eight fractional digits, and that there is at least one.
#[track_caller]
fn amounts(text: &str, key: &str) {
    let pat = format!("\"{key}\":");
    let mut found = 0;
    let mut rest = text;
    while let Some(i) = rest.find(&pat) {
        rest = &rest[i + pat.len()..];
        if rest.starts_with("null") {
            continue;
        }
        let num: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let (int, frac) = num
            .split_once('.')
            .unwrap_or_else(|| panic!("`{key}` is not a decimal amount: {num:?}"));
        assert!(!int.is_empty() && frac.len() == 8, "`{key}`: {num:?}");
        found += 1;
    }
    assert!(found > 0, "no `{key}` amount in {text}");
}

async fn build_chain(n: &Running) {
    let f = fix();
    // A payment.
    n.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(n, 0, 1).await;
    // The pre-commitment of a name, two blocks deep.
    n.node
        .accept_tx(f.commit.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(n, 0, 2).await;
    // The registration.
    n.node
        .accept_tx(f.register.clone(), TxOrigin::Local)
        .await
        .unwrap();
    mine(n, 0, 1).await;
    // Two transactions that stay in the mempool.
    n.node
        .accept_tx(f.child.clone(), TxOrigin::Local)
        .await
        .unwrap();
    n.node
        .accept_tx(f.spare.clone(), TxOrigin::Local)
        .await
        .unwrap();
    assert_eq!(tip(n).0, BASE_HEIGHT + 4);
}

const REST_ROUTES: &[&str] = &[
    "GET /v1/info",
    "GET /v1/supply",
    "GET /v1/header/{id}",
    "GET /v1/headers",
    "GET /v1/block/{id}",
    "GET /v1/rawblock/{id}",
    "GET /v1/blocks",
    "GET /v1/tx/{txid}",
    "GET /v1/rawtx/{txid}",
    "GET /v1/txproof/{txid}",
    "POST /v1/tx",
    "GET /v1/utxo/{txid}/{index}",
    "GET /v1/mempool",
    "GET /v1/fee",
    "GET /v1/filter/{id}",
    "GET /v1/filters",
    "GET /v1/mmrproof",
    "GET /v1/flyclient",
    "GET /v1/address/{address}",
    "GET /v1/address/{address}/utxos",
    "GET /v1/address/{address}/txs",
    "GET /v1/validate/{address}",
    "GET /v1/richlist",
    "GET /v1/distribution",
    "GET /v1/name/{name}",
    "GET /v1/name/{name}/history",
    "GET /v1/names",
    "GET /v1/names/market",
    "POST /v1/names/market",
    "GET /v1/names/sales",
    "POST /v1/mining/template",
    "POST /v1/mining/submit",
    "GET /v1/miner/{address}",
    "GET /v1/shares",
    "GET /v1/peers",
    "GET /v1/netmap",
    "GET /v1/stats",
    "GET /v1/health",
    "GET /v1/node/self",
];

const RPC_METHODS: &[&str] = &[
    "getblockchaininfo",
    "getblockcount",
    "getbestblockhash",
    "getblockhash",
    "getblock",
    "getblockheader",
    "getrawtransaction",
    "sendrawtransaction",
    "gettxout",
    "getmempoolinfo",
    "getrawmempool",
    "estimatesmartfee",
    "validateaddress",
    "getnetworkinfo",
    "getpeerinfo",
    "getconnectioncount",
    "getmininginfo",
    "getnetworkhashps",
    "uptime",
    "help",
    "name_resolve",
    "name_info",
    "name_history",
    "name_list",
];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_api_contract() {
    let f = fix();
    let mut cfg = config();
    cfg.mode = StoreMode::Archive;
    let n = start(cfg).await;
    load_base(&n).await;
    build_chain(&n).await;
    // A second node, connected, so the peer views are not empty.
    let p = node().await;
    connect(&p, &n);
    wait_same("the second node to sync", &[&n, &p]).await;
    wait_for("the peers to see each other", 30, || peers(&n) >= 1).await;

    let mut log = Log::default();
    let height = BASE_HEIGHT + 4;
    let tip_hash = hex32(&tip(&n).1);
    let pay_id = hex32(&f.pay.txid());
    let reg_id = hex32(&f.register.txid());
    let child_id = hex32(&f.child.txid());
    let a0 = address(0);
    let a1 = address(1);

    // ---- Chain -----------------------------------------------------------
    let v = log.get(&n, "/v1/info", "/v1/info").await;
    fields(
        "info",
        &v,
        &[
            ("network", "string"),
            ("chain_id", "string"),
            ("version", "string"),
            ("capabilities", "array"),
            ("mode", "string"),
            ("prune_keep", "null"),
            ("spender_index", "bool"),
            ("public_api", "bool"),
            ("height", "uint"),
            ("tip", "hash"),
            ("genesis", "hash"),
            ("median_time", "uint"),
            ("difficulty", "decimal"),
            ("hashrate", "number"),
            ("block_time_avg", "number"),
            ("block_time_window", "uint"),
            ("peers", "uint"),
            ("mempool", "object"),
            ("pool", "uint"),
            ("issued", "uint"),
            ("subsidy", "uint"),
            ("qid_open_height", "uint"),
            ("synced", "bool"),
            ("best_peer_height", "uint"),
        ],
    );
    fields(
        "info.mempool",
        &v["mempool"],
        &[("count", "uint"), ("bytes", "uint")],
    );
    assert_eq!(v["network"], "devnet");
    assert_eq!(v["chain_id"], "qubiqoin-devnet-1");
    assert_eq!(v["height"], height);
    assert_eq!(v["tip"], tip_hash);
    assert_eq!(v["mempool"]["count"], 2);
    assert_eq!(v["peers"], 1);
    assert_eq!(v["capabilities"], json!(["full", "archive", "mining"]));
    assert_eq!(v["subsidy"], 500_000_000);
    assert_eq!(v["qid_open_height"], 5);
    // The mode is discoverable: only an archive node knows who spent what.
    assert_eq!(v["mode"], "archive");
    assert_eq!(v["spender_index"], true);
    assert_eq!(v["public_api"], false);
    // The interval from the genesis timestamp to block 1 is not a block
    // time: 44 blocks have 43 intervals, all of the target spacing.
    assert_eq!(v["block_time_avg"], 60.0);
    assert_eq!(v["block_time_window"], height - 1);

    let v = log.get(&n, "/v1/supply", "/v1/supply").await;
    fields(
        "supply",
        &v,
        &[
            ("height", "uint"),
            ("issued", "uint"),
            ("pool", "uint"),
            ("unpaid_credits", "uint"),
            ("utxo_total", "uint"),
            ("immature_rewards", "uint"),
            ("max_supply", "uint"),
            ("subsidy", "uint"),
            ("next_halving_height", "uint"),
        ],
    );
    let u = |k: &str| v[k].as_u64().unwrap();
    assert_eq!(u("issued"), height * 500_000_000);
    assert_eq!(
        u("issued"),
        u("pool") + u("unpaid_credits") + u("utxo_total"),
        "the supply invariant"
    );
    assert_eq!(u("max_supply"), 2_100_000_000_000_000);
    assert_eq!(u("next_halving_height"), 2_100_001);
    assert!(u("immature_rewards") <= u("utxo_total"));

    let header_fields: &[(&str, &str)] = &[
        ("version", "uint"),
        ("height", "uint"),
        ("prev", "hash"),
        ("mmr_root", "hash"),
        ("tx_root", "hash"),
        ("witness_root", "hash"),
        ("share_root", "hash"),
        ("filter_hash", "hash"),
        ("payout_digest", "hash"),
        ("miner", "hash"),
        ("timestamp", "uint"),
        ("difficulty", "decimal"),
        // A decimal string: a nonce has 64 bits (the number rule).
        ("nonce", "decimal"),
        ("hash", "hash"),
        ("work", "decimal"),
    ];
    let v = log
        .get(&n, "/v1/header/{id}", &format!("/v1/header/{height}"))
        .await;
    fields("header by height", &v, header_fields);
    assert_eq!(v["hash"], tip_hash);
    assert_eq!(
        v["nonce"],
        n.node.chain.tip().header.nonce.to_string(),
        "digit for digit"
    );
    let by_hash = log
        .get(&n, "/v1/header/{id}", &format!("/v1/header/{tip_hash}"))
        .await;
    assert_eq!(by_hash, v, "by hash and by height agree");

    let v = log
        .get(&n, "/v1/headers", "/v1/headers?from=40&count=3")
        .await;
    fields(
        "headers",
        &v,
        &[
            ("from", "uint"),
            ("count", "uint"),
            ("first_hash", "hash"),
            ("headers", "array"),
        ],
    );
    assert_eq!(v["count"], 3);
    assert_eq!(
        v["first_hash"],
        hex32(&n.node.chain.main_hash(40).unwrap().unwrap())
    );
    for h in v["headers"].as_array().unwrap() {
        assert_eq!(h.as_str().unwrap().len(), 600, "a raw 300-byte header");
    }

    // The block with the payment.
    let pay_height = BASE_HEIGHT + 1;
    let v = log
        .get(&n, "/v1/block/{id}", &format!("/v1/block/{pay_height}"))
        .await;
    fields("block", &v, header_fields);
    fields(
        "block",
        &v,
        &[
            ("size", "uint"),
            ("confirmations", "uint"),
            ("in_main_chain", "bool"),
            ("miner_address", "address"),
            ("shares", "uint"),
            ("share_miners", "uint"),
            ("txs", "array"),
            ("payouts", "array"),
            ("fees", "uint"),
            ("subsidy", "uint"),
            ("pool_after", "uint"),
        ],
    );
    assert_eq!(v["confirmations"], 4);
    assert_eq!(v["in_main_chain"], true);
    assert_eq!(v["miner_address"], a0);
    assert_eq!(v["fees"], FEE);
    assert_eq!(v["subsidy"], 500_000_000);
    let txs = v["txs"].as_array().unwrap();
    assert_eq!(txs.len(), 1);
    fields(
        "block.txs[0]",
        &txs[0],
        &[
            ("txid", "hash"),
            ("fee", "uint"),
            ("size", "uint"),
            ("inputs", "uint"),
            ("outputs", "uint"),
        ],
    );
    assert_eq!(txs[0]["txid"], pay_id);
    assert_eq!(txs[0]["fee"], FEE);
    assert_eq!(txs[0]["inputs"], 1);
    assert_eq!(txs[0]["outputs"], 2);
    // A block that pays out: height 40 paid the miner of the base chain.
    let v = log.get(&n, "/v1/block/{id}", "/v1/block/40").await;
    let payouts = v["payouts"].as_array().unwrap();
    assert_eq!(payouts.len(), 1);
    fields(
        "block.payouts[0]",
        &payouts[0],
        &[
            ("index", "uint"),
            ("address", "address"),
            ("value", "uint"),
            ("outpoint", "outpoint"),
        ],
    );
    assert_eq!(payouts[0]["address"], a0);
    assert_eq!(payouts[0]["value"], f.rewards[7].1);
    assert_eq!(
        payouts[0]["outpoint"],
        format!("{}:{}", hex32(&f.rewards[7].0.txid), f.rewards[7].0.index)
    );

    let raw = log
        .get_binary(
            &n,
            "/v1/rawblock/{id}",
            &format!("/v1/rawblock/{pay_height}"),
        )
        .await;
    let block = qubiqoin_core::Block::from_bytes(&raw).expect("the raw block decodes");
    assert_eq!(block.txs[0].txid(), f.pay.txid());

    let v = log.get(&n, "/v1/blocks", "/v1/blocks?limit=3").await;
    fields("blocks", &v, &[("blocks", "array"), ("next", "uint")]);
    let list = v["blocks"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["height"], height, "newest first");
    fields(
        "blocks[0]",
        &list[0],
        &[
            ("height", "uint"),
            ("hash", "hash"),
            ("time", "uint"),
            ("difficulty", "decimal"),
            ("miner", "address"),
            ("txs", "uint"),
            ("shares", "uint"),
            ("size", "uint"),
            ("fees", "uint"),
            ("subsidy", "uint"),
        ],
    );
    // The next page starts where this one ended.
    let next = v["next"].as_u64().unwrap();
    assert_eq!(next, height - 2);
    let page2 = get_json(&n, &format!("/v1/blocks?before={next}&limit=2")).await;
    assert_eq!(page2["blocks"][0]["height"], height - 3);

    // A confirmed transaction.
    let v = log
        .get(&n, "/v1/tx/{txid}", &format!("/v1/tx/{pay_id}"))
        .await;
    let tx_fields: &[(&str, &str)] = &[
        ("txid", "hash"),
        ("wtxid", "hash"),
        ("size", "uint"),
        ("fee", "uint"),
        ("status", "string"),
        ("in_main_chain", "bool"),
        ("height", "uint?"),
        ("block", "hash?"),
        ("time", "uint?"),
        ("confirmations", "uint"),
        ("spender_index", "bool"),
        ("inputs", "array"),
        ("outputs", "array"),
    ];
    fields("tx", &v, tx_fields);
    assert_eq!(v["status"], "confirmed");
    assert_eq!(v["height"], pay_height);
    assert_eq!(v["confirmations"], 4);
    assert_eq!(v["fee"], FEE);
    assert_eq!(v["wtxid"], hex32(&f.pay.wtxid()));
    let input = &v["inputs"][0];
    fields(
        "tx.inputs[0]",
        input,
        &[
            ("txid", "hash"),
            ("index", "uint"),
            ("value", "uint"),
            ("address", "address"),
            ("kind", "string"),
            ("branch", "uint"),
            ("signers", "uint"),
        ],
    );
    assert_eq!(input["value"], f.rewards[0].1);
    assert_eq!(input["address"], a0);
    assert_eq!(input["kind"], "pay");
    assert_eq!(input["signers"], 1);
    let out0 = &v["outputs"][0];
    fields(
        "tx.outputs[0]",
        out0,
        &[
            ("index", "uint"),
            ("kind", "string"),
            ("value", "uint"),
            ("address", "address"),
            ("spent", "bool"),
            ("spent_by", "hash?"),
            ("name", "string?"),
            ("op", "string?"),
            ("target", "address?"),
            ("salt", "hash?"),
            ("commit_hash", "hash?"),
            ("data", "hex?"),
        ],
    );
    assert_eq!(v["in_main_chain"], true);
    assert_eq!(v["time"], block_time_of(&n, pay_height));
    assert_eq!(out0["value"], PAY_VALUE);
    assert_eq!(out0["address"], a1);
    assert_eq!(out0["spent"], false);
    assert!(out0["spent_by"].is_null());
    // The change is spent by a transaction in the mempool: not spent on the
    // chain yet, and the pending spender is named.
    assert_eq!(v["outputs"][1]["spent"], false);
    assert_eq!(v["outputs"][1]["spent_by"], child_id);
    // The pre-commitment: its output carries the commitment, and it was
    // spent by the registration (this node keeps the spender index).
    let commit_id = hex32(&f.commit.txid());
    let c = get_json(&n, &format!("/v1/tx/{commit_id}")).await;
    assert_eq!(c["outputs"][0]["kind"], "name_commit");
    assert!(type_ok(&c["outputs"][0]["commit_hash"], "hash"));
    assert_eq!(c["outputs"][0]["spent"], true);
    assert_eq!(c["outputs"][0]["spent_by"], reg_id);
    // The registration: a NAME output.
    let v = log
        .get(&n, "/v1/tx/{txid}", &format!("/v1/tx/{reg_id}"))
        .await;
    fields("tx", &v, tx_fields);
    assert_eq!(v["inputs"][0]["kind"], "name_commit");
    assert_eq!(v["outputs"][0]["kind"], "name");
    assert_eq!(v["outputs"][0]["name"], "alice");
    assert_eq!(v["outputs"][0]["op"], "register");
    assert_eq!(v["outputs"][0]["target"], a1);
    assert_eq!(v["outputs"][0]["salt"], hex32(&NAME_SALT));
    assert_eq!(v["fee"], 100_000_000 + 2 * FEE);
    // A transaction in the mempool.
    let v = log
        .get(&n, "/v1/tx/{txid}", &format!("/v1/tx/{child_id}"))
        .await;
    fields("tx", &v, tx_fields);
    assert_eq!(v["status"], "mempool");
    assert!(v["height"].is_null() && v["block"].is_null());
    assert_eq!(v["confirmations"], 0);
    assert_eq!(v["in_main_chain"], false);
    assert!(v["time"].is_null());
    assert_eq!(v["outputs"][0]["spent"], false);

    // The proof that a transaction is in its block, as the light client
    // verifies it (the test `public::` checks it with the light client).
    let v = log
        .get(&n, "/v1/txproof/{txid}", &format!("/v1/txproof/{pay_id}"))
        .await;
    fields(
        "txproof",
        &v,
        &[
            ("txid", "hash"),
            ("height", "uint"),
            ("block", "hash"),
            ("index", "uint"),
            ("tx", "hex"),
            ("proof", "object"),
            ("witness", "object"),
            ("tx_root", "hash"),
            ("witness_root", "hash"),
            ("confirmations", "uint"),
        ],
    );
    fields(
        "txproof.proof",
        &v["proof"],
        &[
            ("leaf_count", "uint"),
            ("index", "uint"),
            ("siblings", "array"),
        ],
    );
    assert_eq!(v["height"], pay_height);
    assert_eq!(v["tx"], tx_hex(&f.pay));
    assert_eq!(
        get(&n, &format!("/v1/txproof/{child_id}")).await.status,
        404,
        "a transaction in the mempool has no proof"
    );

    let v = log
        .get(&n, "/v1/rawtx/{txid}", &format!("/v1/rawtx/{pay_id}"))
        .await;
    fields("rawtx", &v, &[("txid", "hash"), ("hex", "hex")]);
    assert_eq!(v["hex"], tx_hex(&f.pay));

    // Submitting: a transaction that is already confirmed is refused with
    // the rule; one that is new is accepted.
    let v = log
        .post(&n, "/v1/tx", &json!({"hex": tx_hex(&f.pay)}), 400)
        .await;
    fields(
        "error",
        &v["error"],
        &[("code", "string"), ("message", "string")],
    );
    assert_eq!(v["error"]["code"], "already_confirmed");
    let v = log
        .post(&n, "/v1/tx", &json!({"hex": tx_hex(&f.chain[0])}), 200)
        .await;
    fields("tx accepted", &v, &[("txid", "hash")]);
    assert_eq!(v["txid"], hex32(&f.chain[0].txid()));

    // An unspent output: the payment to wallet 1.
    let v = log
        .get(
            &n,
            "/v1/utxo/{txid}/{index}",
            &format!("/v1/utxo/{pay_id}/0"),
        )
        .await;
    fields(
        "utxo",
        &v,
        &[
            ("txid", "hash"),
            ("index", "uint"),
            ("kind", "string"),
            ("value", "uint"),
            ("address", "address"),
            ("height", "uint"),
            ("confirmations", "uint"),
            ("reward", "bool"),
            ("spendable_height", "uint"),
            ("salt", "null"),
            ("commit_hash", "null"),
        ],
    );
    assert_eq!(v["value"], PAY_VALUE);
    assert_eq!(v["reward"], false);
    // A name output in full: the salt its registration revealed.
    let name_out = get_json(&n, &format!("/v1/utxo/{reg_id}/0")).await;
    assert_eq!(name_out["kind"], "name");
    assert_eq!(name_out["name"], "alice");
    assert_eq!(name_out["op"], "register");
    assert_eq!(name_out["target"], a1);
    assert_eq!(name_out["salt"], hex32(&NAME_SALT));
    assert!(name_out["commit_hash"].is_null());
    // A spent one is gone.
    let gone = get(
        &n,
        &format!(
            "/v1/utxo/{}/{}",
            hex32(&f.rewards[0].0.txid),
            f.rewards[0].0.index
        ),
    )
    .await;
    assert_eq!(gone.status, 404);
    assert_eq!(gone.json()["error"]["code"], "not_found");

    let v = log.get(&n, "/v1/mempool", "/v1/mempool").await;
    fields(
        "mempool",
        &v,
        &[("count", "uint"), ("bytes", "uint"), ("txs", "array")],
    );
    assert_eq!(v["count"], 3);
    let txs = v["txs"].as_array().unwrap();
    fields(
        "mempool.txs[0]",
        &txs[0],
        &[("txid", "hash"), ("fee", "uint"), ("size", "uint")],
    );
    let rates: Vec<u64> = txs
        .iter()
        .map(|t| t["fee_per_kb"].as_u64().unwrap())
        .collect();
    assert!(
        rates.windows(2).all(|w| w[0] >= w[1]),
        "by fee rate: {rates:?}"
    );

    let v = log.get(&n, "/v1/fee", "/v1/fee").await;
    fields(
        "fee",
        &v,
        &[
            ("min_relay", "uint"),
            ("estimates", "object"),
            ("dust_threshold", "uint"),
        ],
    );
    fields(
        "fee.estimates",
        &v["estimates"],
        &[("next", "uint"), ("six", "uint"), ("day", "uint")],
    );
    assert_eq!(v["min_relay"], 1_000);
    assert_eq!(v["estimates"]["next"], 1_000);

    let v = log
        .get(&n, "/v1/filter/{id}", &format!("/v1/filter/{pay_height}"))
        .await;
    fields(
        "filter",
        &v,
        &[
            ("height", "uint"),
            ("hash", "hash"),
            ("filter", "hex"),
            ("filter_hash", "hash"),
        ],
    );
    assert_eq!(v["filter_hash"], hex32(&block.header.filter_hash));
    // The filter matches the address that was paid.
    let filter = hex::decode(v["filter"].as_str().unwrap()).unwrap();
    assert!(
        qubiqoin_core::filter::filter_matches(
            &filter,
            &block.header.prev,
            block.header.height,
            &w(1).commitment()
        )
        .unwrap()
    );
    let v = log
        .get(&n, "/v1/filters", "/v1/filters?from=41&count=2")
        .await;
    fields(
        "filters",
        &v,
        &[("from", "uint"), ("count", "uint"), ("filters", "array")],
    );
    assert_eq!(v["filters"].as_array().unwrap().len(), 2);

    let v = log
        .get(
            &n,
            "/v1/mmrproof",
            &format!("/v1/mmrproof?height=7&tip={height}"),
        )
        .await;
    fields(
        "mmrproof",
        &v,
        &[
            ("height", "uint"),
            ("tip", "uint"),
            ("root", "hash"),
            ("leaf", "hex"),
            ("block", "hash"),
            ("tip_hash", "hash"),
            ("proof", "object"),
        ],
    );
    assert_eq!(v["tip_hash"], tip_hash);
    // The proof verifies against the root the tip header commits to.
    let proof: qubiqoin_core::mmr::MmrProof = serde_json::from_value(v["proof"].clone()).unwrap();
    let leaf_header = n.node.chain.header_at(7).unwrap().unwrap();
    let leaf = qubiqoin_core::mmr::MmrNode::leaf(&leaf_header.hash(), leaf_header.difficulty);
    assert_eq!(v["root"], hex32(&n.node.chain.tip().header.mmr_root));
    assert!(qubiqoin_core::mmr::verify(
        &n.node.chain.tip().header.mmr_root,
        &leaf,
        &proof
    ));
    let v = log
        .get(&n, "/v1/flyclient", "/v1/flyclient?heights=3,20")
        .await;
    fields(
        "flyclient",
        &v,
        &[
            ("tip", "object"),
            ("tip_hash", "hash"),
            ("recent", "array"),
            ("samples", "array"),
        ],
    );
    assert_eq!(v["samples"].as_array().unwrap().len(), 2);
    assert!(type_ok(&v["tip"]["nonce"], "decimal"));
    assert!(type_ok(&v["recent"][0]["nonce"], "decimal"));
    assert!(type_ok(&v["samples"][0]["header"]["nonce"], "decimal"));
    fields(
        "flyclient.samples[0]",
        &v["samples"][0],
        &[("header", "object"), ("proof", "object")],
    );

    // ---- Addresses (archive) ---------------------------------------------
    let v = log
        .get(&n, "/v1/address/{address}", &format!("/v1/address/{a0}"))
        .await;
    fields(
        "address",
        &v,
        &[
            ("address", "address"),
            ("commitment", "hash"),
            ("balance", "object"),
            ("utxo_count", "uint"),
            ("tx_count", "uint"),
            ("first_seen_height", "uint"),
            ("mining", "object"),
            ("names", "uint"),
        ],
    );
    fields(
        "address.balance",
        &v["balance"],
        &[
            ("confirmed", "uint"),
            ("immature", "uint"),
            ("unconfirmed", "int"),
        ],
    );
    fields(
        "address.mining",
        &v["mining"],
        &[
            ("unpaid", "uint"),
            ("since", "uint"),
            ("next_payout_height", "uint"),
        ],
    );
    assert_eq!(v["commitment"], hex32(&w(0).commitment()));
    assert_eq!(v["first_seen_height"], 5, "the first payout");
    assert_eq!(v["names"], 1);
    // Wallet 1 received a payment and never mined.
    let v1 = log
        .get(&n, "/v1/address/{address}", &format!("/v1/address/{a1}"))
        .await;
    assert_eq!(v1["balance"]["confirmed"], PAY_VALUE);
    assert_eq!(v1["tx_count"], 1);
    assert!(v1["mining"].is_null());

    let v = log
        .get(
            &n,
            "/v1/address/{address}/utxos",
            &format!("/v1/address/{a0}/utxos?limit=2"),
        )
        .await;
    fields(
        "address utxos",
        &v,
        &[("utxos", "array"), ("next", "string")],
    );
    assert_eq!(v["utxos"].as_array().unwrap().len(), 2);
    fields(
        "address utxos[0]",
        &v["utxos"][0],
        &[
            ("txid", "hash"),
            ("index", "uint"),
            ("value", "uint"),
            ("height", "uint"),
        ],
    );
    // The cursor leads to the next page, and the last page has none.
    let more = get_json(
        &n,
        &format!(
            "/v1/address/{a0}/utxos?limit=200&cursor={}",
            v["next"].as_str().unwrap()
        ),
    )
    .await;
    assert!(more["next"].is_null());
    assert_ne!(more["utxos"][0], v["utxos"][0]);

    let v = log
        .get(
            &n,
            "/v1/address/{address}/txs",
            &format!("/v1/address/{a0}/txs?limit=3"),
        )
        .await;
    fields("address txs", &v, &[("txs", "array"), ("next", "string")]);
    let txs = v["txs"].as_array().unwrap();
    fields(
        "address txs[0]",
        &txs[0],
        &[
            ("height", "uint"),
            ("block", "hash"),
            ("time", "uint"),
            ("txid", "hash"),
            ("received", "uint"),
            ("sent", "uint"),
            ("kind", "string"),
            ("confirmations", "uint"),
        ],
    );
    assert_eq!(txs[0]["height"], height, "newest first");
    assert_eq!(txs[0]["txid"], reg_id);
    assert_eq!(txs[0]["block"], tip_hash);
    assert_eq!(txs[0]["time"], block_time_of(&n, height));

    let v = log
        .get(&n, "/v1/validate/{address}", &format!("/v1/validate/{a0}"))
        .await;
    fields(
        "validate",
        &v,
        &[
            ("valid", "bool"),
            ("network", "string"),
            ("commitment", "hash"),
        ],
    );
    assert_eq!(v["valid"], true);
    let v = get_json(&n, "/v1/validate/notanaddress").await;
    assert_eq!(v["valid"], false);

    let v = log.get(&n, "/v1/richlist", "/v1/richlist?limit=2").await;
    fields("richlist", &v, &[("entries", "array")]);
    let e = v["entries"].as_array().unwrap();
    fields(
        "richlist[0]",
        &e[0],
        &[
            ("rank", "uint"),
            ("address", "address"),
            ("balance", "uint"),
            ("share_ppm", "uint"),
        ],
    );
    assert_eq!(e[0]["rank"], 1);
    assert_eq!(e[0]["address"], a0);
    assert!(e[0]["balance"].as_u64() >= e[1]["balance"].as_u64());

    let v = log.get(&n, "/v1/distribution", "/v1/distribution").await;
    fields(
        "distribution",
        &v,
        &[
            ("bands", "array"),
            ("pool", "uint"),
            ("unpaid_credits", "uint"),
            ("immature_rewards", "uint"),
        ],
    );
    let bands = v["bands"].as_array().unwrap();
    fields(
        "distribution.bands[0]",
        &bands[0],
        &[
            ("min", "uint"),
            ("max", "uint"),
            ("addresses", "uint"),
            ("total", "uint"),
        ],
    );
    let holders: u64 = bands.iter().map(|b| b["addresses"].as_u64().unwrap()).sum();
    assert_eq!(holders, 2, "wallet 0 and wallet 1");
    let total: u64 = bands.iter().map(|b| b["total"].as_u64().unwrap()).sum();
    assert_eq!(
        total,
        u("utxo_total"),
        "the bands add up to the unspent total"
    );

    // ---- Names -------------------------------------------------------------
    let v = log.get(&n, "/v1/name/{name}", "/v1/name/alice").await;
    fields(
        "name",
        &v,
        &[
            ("name", "string"),
            ("state", "string"),
            ("registrable", "bool"),
            ("owner", "address"),
            ("target", "address"),
            ("outpoint", "outpoint"),
            ("registered", "uint"),
            ("expiry", "uint"),
            ("grace_end", "uint"),
            ("updated_height", "uint"),
            ("fee_to_register", "uint"),
        ],
    );
    assert_eq!(v["state"], "active");
    assert_eq!(v["registrable"], false);
    assert_eq!(v["updated_height"], height, "written by the registration");
    assert_eq!(v["grace_end"], height + 60 + 20);
    assert_eq!(v["owner"], a0);
    assert_eq!(v["target"], a1);
    assert_eq!(v["outpoint"], format!("{reg_id}:0"));
    assert_eq!(v["registered"], height);
    assert_eq!(v["expiry"], height + 60);
    assert_eq!(v["fee_to_register"], 100_000_000);
    assert_eq!(
        get_json(&n, "/v1/name/alice.q").await,
        v,
        "with and without .q"
    );
    let free = log.get(&n, "/v1/name/{name}", "/v1/name/bob").await;
    assert_eq!(free["state"], "available");
    assert_eq!(free["registrable"], true);
    assert!(free["owner"].is_null() && free["outpoint"].is_null());
    assert!(free["updated_height"].is_null() && free["grace_end"].is_null());
    assert_eq!(free["fee_to_register"], 5_000_000_000u64, "three letters");
    assert_eq!(get(&n, "/v1/name/Not-A-Name").await.status, 400);

    let v = log
        .get(&n, "/v1/name/{name}/history", "/v1/name/alice/history")
        .await;
    fields(
        "name history",
        &v,
        &[("name", "string"), ("history", "array"), ("next", "null")],
    );
    let hist = v["history"].as_array().unwrap();
    assert_eq!(hist.len(), 1);
    fields(
        "name history[0]",
        &hist[0],
        &[
            ("height", "uint"),
            ("txid", "hash"),
            ("op", "string"),
            ("owner", "address"),
            ("target", "address"),
        ],
    );
    assert_eq!(hist[0]["op"], "register");

    let v = log
        .get(&n, "/v1/names", &format!("/v1/names?owner={a0}"))
        .await;
    fields("names", &v, &[("names", "array"), ("next", "null")]);
    assert_eq!(v["names"][0]["name"], "alice");
    assert_eq!(
        get_json(&n, &format!("/v1/names?owner={a1}")).await["names"],
        json!([])
    );

    // The name market: a listing is validated against the chain.
    let expires = qubiqoin_core::now() + 3600;
    let listing = json!({
        "name": "alice",
        "kind": "ask",
        "price": 150_000_000u64,
        "expires": expires,
        "payload": "00ff",
        "outpoint": format!("{reg_id}:0"),
    });
    let v = log.post(&n, "/v1/names/market", &listing, 200).await;
    fields("market post", &v, &[("id", "hash"), ("accepted", "bool")]);
    let v = log.get(&n, "/v1/names/market", "/v1/names/market").await;
    fields("market", &v, &[("listings", "array")]);
    let l = &v["listings"][0];
    fields(
        "market.listings[0]",
        l,
        &[
            ("name", "string"),
            ("kind", "string"),
            ("price", "uint"),
            ("expires", "uint"),
            ("psqt", "hex"),
        ],
    );
    assert_eq!(l["name"], "alice");
    assert_eq!(l["kind"], "ask");
    assert_eq!(l["price"], 150_000_000u64);
    assert_eq!(l["psqt"], "00ff");
    assert_eq!(l["verified"], false, "signatures are not validated yet");
    // It is relayed to the other node.
    wait_for("the listing to reach the second node", 30, || {
        p.node.market.len() == 1
    })
    .await;
    // Not the record's outpoint, or a name that is not active: refused.
    let mut wrong = listing.clone();
    wrong["outpoint"] = json!(format!("{pay_id}:0"));
    let r = post(&n, "/v1/names/market", &wrong).await;
    assert_eq!(r.status, 400, "{}", r.text());
    assert_eq!(r.json()["error"]["code"], "refused");
    let mut wrong = listing.clone();
    wrong["name"] = json!("nobody");
    wrong["kind"] = json!("bid");
    wrong.as_object_mut().unwrap().remove("outpoint");
    assert_eq!(post(&n, "/v1/names/market", &wrong).await.status, 400);
    let mut wrong = listing.clone();
    wrong["command"] = json!("stop");
    assert_ne!(post(&n, "/v1/names/market", &wrong).await.status, 200);

    let v = log.get(&n, "/v1/names/sales", "/v1/names/sales").await;
    fields("sales", &v, &[("sales", "array"), ("next", "null")]);

    // ---- Mining ------------------------------------------------------------
    let v = log
        .post(&n, "/v1/mining/template", &json!({"address": a1}), 200)
        .await;
    fields(
        "template",
        &v,
        &[
            ("job_id", "uint"),
            ("header", "hex"),
            ("height", "uint"),
            ("difficulty", "decimal"),
            ("share_difficulty", "decimal"),
            ("epoch", "uint"),
            ("seed", "hash"),
            ("prev", "hash"),
            ("txs", "uint"),
            ("age_ms", "uint"),
            ("max_age_ms", "uint"),
        ],
    );
    assert_eq!(v["prev"], tip_hash);
    assert_eq!(v["max_age_ms"], 10_000);
    let job = v["job_id"].clone();
    // A solution that meets nothing: the reason comes back.
    let header = qubiqoin_core::BlockHeader::from_bytes(
        &hex::decode(v["header"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let pow = n.node.chain.pow();
    let ph = header.pow_hash();
    let sd = qubiqoin_core::reward::share_difficulty(header.difficulty);
    let mut dud = 0u64;
    let mut share = 0u64;
    let mut nonce = 0u64;
    while dud == 0 || share == 0 {
        nonce += 1;
        let h = pow.pow_hash(header.height, &ph, nonce);
        let is_block = qubiqoin_pow::meets_difficulty(&h, header.difficulty);
        let is_share = qubiqoin_pow::meets_difficulty(&h, sd);
        if !is_share && dud == 0 {
            dud = nonce;
        }
        if is_share && !is_block && share == 0 {
            share = nonce;
        }
    }
    let v = log
        .post(
            &n,
            "/v1/mining/submit",
            &json!({"job_id": job, "nonce": dud}),
            200,
        )
        .await;
    fields(
        "submit rejected",
        &v,
        &[("accepted", "bool"), ("reason", "string")],
    );
    assert_eq!(v["accepted"], false);
    let v = log
        .post(
            &n,
            "/v1/mining/submit",
            // A nonce may be sent as a decimal string (the number rule) or
            // as a number.
            &json!({"job_id": job, "nonce": share.to_string()}),
            200,
        )
        .await;
    fields(
        "submit accepted",
        &v,
        &[("accepted", "bool"), ("kind", "string"), ("hash", "hash")],
    );
    assert_eq!(v["kind"], "share");

    let v = log
        .get(&n, "/v1/miner/{address}", &format!("/v1/miner/{a0}"))
        .await;
    fields(
        "miner",
        &v,
        &[
            ("unpaid", "uint"),
            ("since", "uint"),
            ("next_payout_height", "uint"),
            ("recent_shares", "uint"),
            ("recent_blocks", "uint"),
            ("estimated_share_ppm", "uint"),
        ],
    );
    assert_eq!(v["recent_blocks"], height, "it mined every block");
    assert_eq!(v["estimated_share_ppm"], 1_000_000);
    assert_eq!(v["next_payout_height"], v["since"].as_u64().unwrap() + 4);
    let never = get_json(&n, &format!("/v1/miner/{a1}")).await;
    assert_eq!(never["unpaid"], 0);
    assert!(never["since"].is_null());

    let v = log.get(&n, "/v1/shares", "/v1/shares").await;
    fields("shares", &v, &[("pending", "uint"), ("recent", "array")]);
    assert_eq!(v["pending"], 1);

    // ---- Network -----------------------------------------------------------
    let v = log.get(&n, "/v1/peers", "/v1/peers").await;
    fields(
        "peers",
        &v,
        &[
            ("count", "uint"),
            ("inbound", "uint"),
            ("outbound", "uint"),
            ("peers", "array"),
        ],
    );
    assert_eq!(
        (&v["count"], &v["inbound"], &v["outbound"]),
        (&json!(1), &json!(1), &json!(0))
    );
    let peer = &v["peers"][0];
    fields(
        "peers[0]",
        peer,
        &[
            ("id", "string"),
            ("direction", "string"),
            ("height", "uint"),
            ("user_agent", "string"),
            ("capabilities", "array"),
            ("connected_for", "uint"),
            ("latency_ms", "uint?"),
        ],
    );
    assert_eq!(peer["direction"], "inbound");
    assert!(
        peer["user_agent"]
            .as_str()
            .unwrap()
            .starts_with("qubiqoind/")
    );
    let mut peer_keys: Vec<&str> = peer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    peer_keys.sort();
    assert_eq!(
        peer_keys,
        [
            "capabilities",
            "connected_for",
            "direction",
            "height",
            "id",
            "latency_ms",
            "user_agent"
        ],
        "nothing else is published about a peer"
    );

    let v = log.get(&n, "/v1/netmap", "/v1/netmap").await;
    fields(
        "netmap",
        &v,
        &[
            ("at", "uint"),
            ("every_secs", "uint"),
            ("network", "string"),
            ("nodes", "array"),
            ("nodes_total", "uint"),
            ("observer", "string"),
            ("geography", "string"),
            ("geography_attribution", "null"),
        ],
    );
    assert_eq!(v["geography"], "none", "no table of countries was given");
    let node = &v["nodes"][0];
    fields(
        "netmap.nodes[0]",
        node,
        &[
            ("id", "string"),
            ("kind", "string"),
            ("version", "string?"),
            ("country", "string?"),
            ("lat", "number?"),
            ("lon", "number?"),
            ("state", "string"),
            ("last_seen", "uint"),
        ],
    );
    assert!(["connected", "stale", "offline"].contains(&node["state"].as_str().unwrap()));
    assert!(
        ["full", "light", "archive", "seed", "relay", "unknown"]
            .contains(&node["kind"].as_str().unwrap())
    );

    let point: &[(&str, &str)] = &[
        ("height", "uint"),
        ("time", "uint"),
        ("difficulty", "decimal"),
        ("hashrate", "number"),
        ("block_time", "number"),
        ("issued", "uint"),
        ("pool", "uint"),
        ("shares", "uint"),
        ("miners", "uint"),
        ("txs", "uint"),
        ("fees", "uint"),
    ];
    for range in ["1h", "24h", "7d", "30d", "all"] {
        let v = log
            .get(&n, "/v1/stats", &format!("/v1/stats?range={range}"))
            .await;
        fields("stats", &v, &[("range", "string"), ("points", "array")]);
        let pts = v["points"].as_array().unwrap();
        assert!(!pts.is_empty(), "range {range}");
        fields("stats.points[0]", &pts[0], point);
        assert_eq!(pts.last().unwrap()["height"], height);
    }
    assert_eq!(get(&n, "/v1/stats?range=1y").await.status, 400);

    let v = log.get(&n, "/v1/health", "/v1/health").await;
    fields(
        "health",
        &v,
        &[
            ("hashrate", "number"),
            ("hashrate_change_24h_ppm", "int?"),
            ("block_time_avg", "number"),
            ("block_time_window", "uint"),
            ("top1_share_ppm", "uint"),
            ("top3_share_ppm", "uint"),
            ("reorgs_24h", "object"),
            ("nodes_observed", "uint"),
            ("versions", "object"),
            ("seeds", "object"),
            ("status", "string"),
            ("reasons", "array"),
            ("thresholds", "object"),
        ],
    );
    // Seeds are counts and a state: the configuration is never echoed.
    fields(
        "health.seeds",
        &v["seeds"],
        &[
            ("configured", "uint"),
            ("state", "string"),
            ("resolutions", "uint"),
            ("answers", "uint"),
        ],
    );
    assert_eq!(v["seeds"]["configured"], 0);
    assert_eq!(v["seeds"]["state"], "none");
    assert_eq!(v["seeds"].as_object().unwrap().len(), 4);
    fields(
        "health.reorgs_24h",
        &v["reorgs_24h"],
        &[("count", "uint"), ("max_depth", "uint")],
    );
    assert!(
        v.get("score").is_none() && v.get("percent").is_none(),
        "no score"
    );
    // One address mined everything: that is a warning, and it says why.
    assert_eq!(v["top1_share_ppm"], 1_000_000);
    assert_eq!(v["status"], "warning");
    // Exactly that reason: the block time is the target's, and the wait
    // before the first block is not held against the chain.
    assert_eq!(
        v["reasons"],
        json!([
            "one payout address was credited with 1000000 ppm of the work of the last 720 blocks"
        ])
    );
    assert_eq!(v["block_time_window"], height - 1);
    assert_eq!(v["thresholds"]["top1_share_warning_ppm"], 500_000);
    assert_eq!(v["block_time_avg"], 60.0);

    let v = log.get(&n, "/v1/node/self", "/v1/node/self").await;
    fields(
        "node/self",
        &v,
        &[
            ("listening", "bool"),
            ("listen_port", "uint"),
            ("portmap", "null"),
            ("peer_book", "object"),
            ("mode", "string"),
        ],
    );
    assert_eq!(v["mode"], "archive");
    assert_eq!(v["listening"], true);
    fields(
        "node/self.peer_book",
        &v["peer_book"],
        &[("tried", "uint"), ("new", "uint"), ("fixed", "uint")],
    );

    // ---- JSON-RPC ----------------------------------------------------------
    let (_, v) = log.rpc(&n, "getblockchaininfo", json!([])).await;
    fields(
        "getblockchaininfo",
        &v,
        &[
            ("chain", "string"),
            ("blocks", "uint"),
            ("headers", "uint"),
            ("bestblockhash", "hash"),
            ("difficulty", "decimal"),
            ("mediantime", "uint"),
            ("verificationprogress", "number"),
            ("initialblockdownload", "bool"),
            ("chainwork", "hash"),
            ("pruned", "bool"),
        ],
    );
    assert_eq!(v["blocks"], height);
    assert_eq!(v["bestblockhash"], tip_hash);
    assert_eq!(v["chain"], "devnet");
    assert_eq!(v["initialblockdownload"], false);
    assert_eq!(v["pruned"], false);

    let (_, v) = log.rpc(&n, "getblockcount", json!([])).await;
    assert_eq!(v, json!(height));
    let (_, v) = log.rpc(&n, "getbestblockhash", json!([])).await;
    assert_eq!(v, json!(tip_hash));
    let (_, v) = log.rpc(&n, "getblockhash", json!([pay_height])).await;
    let pay_block = v.as_str().unwrap().to_string();
    assert!(is_hex(&pay_block, 64));

    let (_, v) = log.rpc(&n, "getblock", json!([pay_block, 0])).await;
    assert_eq!(
        v,
        json!(hex::encode(&raw)),
        "verbosity 0 is the block as hex"
    );
    let block_fields: &[(&str, &str)] = &[
        ("hash", "hash"),
        ("confirmations", "int"),
        ("size", "uint"),
        ("height", "uint"),
        ("version", "uint"),
        ("merkleroot", "hash"),
        ("tx", "array"),
        ("time", "uint"),
        ("mediantime", "uint"),
        ("nonce", "decimal"),
        ("difficulty", "decimal"),
        ("chainwork", "hash"),
        ("nTx", "uint"),
        ("previousblockhash", "hash"),
        ("nextblockhash", "hash"),
    ];
    let (_, v) = log.rpc(&n, "getblock", json!([pay_block])).await;
    fields("getblock 1", &v, block_fields);
    assert_eq!(v["tx"], json!([pay_id]), "verbosity 1 lists the txids");
    assert_eq!(v["confirmations"], 4);
    let (text, v) = log.rpc(&n, "getblock", json!([pay_block, 2])).await;
    fields("getblock 2", &v, block_fields);
    let vout_fields: &[(&str, &str)] = &[
        ("value", "number"),
        ("n", "uint"),
        ("scriptPubKey", "object"),
    ];
    fields(
        "getblock 2 tx",
        &v["tx"][0],
        &[("txid", "hash"), ("vin", "array"), ("vout", "array")],
    );
    fields("getblock 2 vout", &v["tx"][0]["vout"][0], vout_fields);
    amounts(&text, "value");
    assert!(
        text.contains("\"value\":0.05000000"),
        "5,000,000 qubit: {text}"
    );
    // The block that paid out lists the reward outputs: there is no
    // coinbase transaction.
    let (_, h40) = log.rpc(&n, "getblockhash", json!([40])).await;
    let (text, v) = log.rpc(&n, "getblock", json!([h40, 1])).await;
    assert_eq!(v["tx"], json!([]));
    fields(
        "getblock payouts[0]",
        &v["payouts"][0],
        &[
            ("txid", "hash"),
            ("vout", "uint"),
            ("address", "address"),
            ("value", "number"),
        ],
    );
    amounts(&text, "value");

    let (_, v) = log.rpc(&n, "getblockheader", json!([pay_block])).await;
    fields(
        "getblockheader",
        &v,
        &[
            ("hash", "hash"),
            ("confirmations", "int"),
            ("height", "uint"),
            ("version", "uint"),
            ("merkleroot", "hash"),
            ("time", "uint"),
            ("mediantime", "uint"),
            ("nonce", "decimal"),
            ("difficulty", "decimal"),
            ("chainwork", "hash"),
            ("previousblockhash", "hash"),
            ("nextblockhash", "hash"),
        ],
    );
    let (_, v) = log
        .rpc(&n, "getblockheader", json!([pay_block, false]))
        .await;
    assert_eq!(v.as_str().unwrap().len(), 600);

    let (_, v) = log.rpc(&n, "getrawtransaction", json!([pay_id])).await;
    assert_eq!(v, json!(tx_hex(&f.pay)));
    let (text, v) = log
        .rpc(&n, "getrawtransaction", json!([pay_id, true]))
        .await;
    fields(
        "getrawtransaction",
        &v,
        &[
            ("txid", "hash"),
            ("hash", "hash"),
            ("size", "uint"),
            ("vin", "array"),
            ("vout", "array"),
            ("blockhash", "hash"),
            ("confirmations", "uint"),
            ("time", "uint"),
            ("blocktime", "uint"),
        ],
    );
    fields(
        "vin[0]",
        &v["vin"][0],
        &[("txid", "hash"), ("vout", "uint")],
    );
    fields("vout[0]", &v["vout"][0], vout_fields);
    fields(
        "scriptPubKey",
        &v["vout"][0]["scriptPubKey"],
        &[("type", "string"), ("address", "address"), ("hex", "hash")],
    );
    assert_eq!(v["hash"], hex32(&f.pay.wtxid()));
    assert_eq!(v["vout"][0]["scriptPubKey"]["type"], "policy");
    assert_eq!(v["vout"][0]["scriptPubKey"]["address"], a1);
    assert_eq!(
        v["vout"][0]["scriptPubKey"]["hex"],
        hex32(&w(1).commitment())
    );
    assert_eq!(v["blockhash"], pay_block);
    amounts(&text, "value");
    amounts(&text, "fee");
    assert!(text.contains("\"fee\":0.00050000"), "{text}");
    // The registration: a `name` output; its commitment was a `name_commit`.
    let (_, v) = log.rpc(&n, "getrawtransaction", json!([reg_id, 1])).await;
    assert_eq!(v["vout"][0]["scriptPubKey"]["type"], "name");
    let (_, v) = rpc_pair(&n, "getrawtransaction", json!([hex32(&f.commit.txid()), 1])).await;
    assert_eq!(v["vout"][0]["scriptPubKey"]["type"], "name_commit");

    let (_, v) = log
        .rpc(&n, "sendrawtransaction", json!([tx_hex(&f.chain[1])]))
        .await;
    assert_eq!(v, json!(hex32(&f.chain[1].txid())));
    // In the mempool already: the txid again, as Bitcoin Core does.
    assert_eq!(
        rpc(&n, "sendrawtransaction", json!([tx_hex(&f.chain[1])])).await,
        json!(hex32(&f.chain[1].txid()))
    );

    let (text, v) = log.rpc(&n, "gettxout", json!([pay_id, 0])).await;
    fields(
        "gettxout",
        &v,
        &[
            ("bestblock", "hash"),
            ("confirmations", "uint"),
            ("value", "number"),
            ("scriptPubKey", "object"),
            ("coinbase", "bool"),
        ],
    );
    amounts(&text, "value");
    assert_eq!(v["confirmations"], 4);
    assert_eq!(v["coinbase"], false);
    // Spent by a mempool transaction: gone with the mempool, there without.
    assert!(rpc(&n, "gettxout", json!([pay_id, 1])).await.is_null());
    assert!(
        rpc(&n, "gettxout", json!([pay_id, 1, false]))
            .await
            .is_object()
    );
    // A reward output says so.
    let r7 = &f.rewards[7];
    let (_, v) = log
        .rpc(&n, "gettxout", json!([hex32(&r7.0.txid), r7.0.index]))
        .await;
    assert_eq!(v["coinbase"], true);

    let (text, v) = log.rpc(&n, "getmempoolinfo", json!([])).await;
    fields(
        "getmempoolinfo",
        &v,
        &[
            ("loaded", "bool"),
            ("size", "uint"),
            ("bytes", "uint"),
            ("usage", "uint"),
            ("total_fee", "number"),
            ("maxmempool", "uint"),
            ("mempoolminfee", "number"),
            ("minrelaytxfee", "number"),
        ],
    );
    assert_eq!(v["size"], 4);
    amounts(&text, "total_fee");
    assert!(text.contains("\"minrelaytxfee\":0.00001000"), "{text}");
    let (_, v) = log.rpc(&n, "getrawmempool", json!([])).await;
    assert_eq!(v.as_array().unwrap().len(), 4);
    assert!(
        v.as_array()
            .unwrap()
            .iter()
            .all(|x| is_hex(x.as_str().unwrap(), 64))
    );
    let (text, v) = log.rpc(&n, "getrawmempool", json!([true])).await;
    fields(
        "getrawmempool verbose",
        &v[&child_id],
        &[
            ("vsize", "uint"),
            ("time", "uint"),
            ("fees", "object"),
            ("depends", "array"),
        ],
    );
    amounts(&text, "base");

    let (text, v) = log.rpc(&n, "estimatesmartfee", json!([6])).await;
    fields(
        "estimatesmartfee",
        &v,
        &[("feerate", "number"), ("blocks", "uint")],
    );
    assert!(text.contains("\"feerate\":0.00001000"), "{text}");
    assert_eq!(v["blocks"], 6);

    let (_, v) = log.rpc(&n, "validateaddress", json!([a0])).await;
    fields(
        "validateaddress",
        &v,
        &[
            ("isvalid", "bool"),
            ("address", "address"),
            ("scriptPubKey", "hash"),
        ],
    );
    assert_eq!(v["isvalid"], true);
    assert_eq!(v["scriptPubKey"], hex32(&w(0).commitment()));
    assert_eq!(
        rpc(&n, "validateaddress", json!(["x"])).await["isvalid"],
        false
    );

    let (text, v) = log.rpc(&n, "getnetworkinfo", json!([])).await;
    fields(
        "getnetworkinfo",
        &v,
        &[
            ("version", "uint"),
            ("subversion", "string"),
            ("protocolversion", "uint"),
            ("localservices", "string"),
            ("connections", "uint"),
            ("relayfee", "number"),
            ("localaddresses", "array"),
        ],
    );
    assert_eq!(v["connections"], 1);
    assert_eq!(v["localaddresses"], json!([]));
    amounts(&text, "relayfee");
    let (_, v) = log.rpc(&n, "getpeerinfo", json!([])).await;
    fields(
        "getpeerinfo[0]",
        &v[0],
        &[
            ("id", "string"),
            ("inbound", "bool"),
            ("subver", "string"),
            ("startingheight", "uint"),
            ("conntime", "uint"),
        ],
    );
    assert!(v[0].get("addr").is_none() && v[0].get("addrlocal").is_none());
    let (_, v) = log.rpc(&n, "getconnectioncount", json!([])).await;
    assert_eq!(v, json!(1));

    let (text, v) = log.rpc(&n, "getmininginfo", json!([])).await;
    fields(
        "getmininginfo",
        &v,
        &[
            ("blocks", "uint"),
            ("difficulty", "decimal"),
            ("sharedifficulty", "decimal"),
            ("networkhashps", "number"),
            ("pooledtx", "uint"),
            ("chain", "string"),
        ],
    );
    amounts(&text, "rewardpool");
    let (_, v) = log.rpc(&n, "getnetworkhashps", json!([])).await;
    assert!(v.as_f64().unwrap() > 0.0);
    let (_, v) = log.rpc(&n, "getnetworkhashps", json!([20])).await;
    assert!(v.is_number());
    let (_, v) = log.rpc(&n, "uptime", json!([])).await;
    assert!(v.is_u64());

    let (_, v) = log.rpc(&n, "help", json!([])).await;
    let help = v.as_str().unwrap();
    for m in RPC_METHODS {
        assert!(help.lines().any(|l| l == *m), "help lists {m}");
    }
    let (_, v) = log.rpc(&n, "help", json!(["getblock"])).await;
    assert!(v.as_str().unwrap().starts_with("getblock \"blockhash\""));

    let (_, v) = log.rpc(&n, "name_resolve", json!(["alice"])).await;
    assert_eq!(v, json!(a1), "the target address");
    let (text, v) = log.rpc(&n, "name_info", json!(["alice.q"])).await;
    fields(
        "name_info",
        &v,
        &[
            ("name", "string"),
            ("state", "string"),
            ("owner", "address"),
            ("target", "address"),
            ("registrable", "bool"),
            ("outpoint", "outpoint"),
            ("registered", "uint"),
            ("expiry", "uint"),
            ("grace_end", "uint"),
            ("updated_height", "uint"),
            ("fee_to_register", "number"),
        ],
    );
    assert!(text.contains("\"fee_to_register\":1.00000000"), "{text}");
    let (_, v) = log.rpc(&n, "name_history", json!(["alice"])).await;
    assert_eq!(v[0]["op"], "register");
    let (_, v) = log.rpc(&n, "name_list", json!([])).await;
    assert_eq!(v[0]["name"], "alice");
    let (_, v) = log.rpc(&n, "name_list", json!([a0])).await;
    assert_eq!(v.as_array().unwrap().len(), 1);

    // ---- Every documented route and method was called ----------------------
    let called: Vec<&str> = log.routes.iter().map(String::as_str).collect();
    for r in REST_ROUTES {
        assert!(called.contains(r), "route {r} was not exercised");
    }
    assert_eq!(called.len(), REST_ROUTES.len());
    for m in RPC_METHODS {
        assert!(log.methods.contains(*m), "method {m} was not exercised");
    }
    assert_eq!(log.methods.len(), RPC_METHODS.len());
    assert_eq!(qubiqoind::rpc::METHODS.len(), RPC_METHODS.len());

    // ---- No response of any endpoint contains a peer's address -------------
    let addrs = peer_addresses(&n);
    assert_eq!(addrs.len(), 1, "one connected peer");
    // The WebSocket greeting and the unpublished routes count too.
    let mut ws = WsClient::connect(&n).await;
    log.bodies
        .push(("ws first message".into(), ws.next_text().await));
    for extra in ["/v1/reach", "/v1/swap/offers", "/v1/nothing"] {
        log.bodies
            .push((format!("GET {extra}"), get(&n, extra).await.text()));
    }
    assert!(log.bodies.len() > 80);
    for (what, body) in &log.bodies {
        for a in &addrs {
            let ip = a.ip().to_string();
            assert!(!body.contains(&ip), "{what} contains the peer's IP address");
            assert!(
                !body.contains(&a.to_string()),
                "{what} contains the peer's endpoint"
            );
        }
        for v6 in ["::1", "::ffff:", "[::", "localhost"] {
            assert!(!body.contains(v6), "{what} contains {v6}");
        }
        if !what.contains("rawblock") {
            assert_eq!(
                has_ipv4_literal(body),
                None,
                "{what} contains an IPv4 literal"
            );
        }
    }

    // ---- The number rule holds for every answer ----------------------------
    let mut checked = 0;
    for (what, body) in &log.bodies {
        if let Ok(v) = serde_json::from_str::<Value>(body) {
            check_number_rule(what, &v);
            checked += 1;
        }
    }
    assert!(checked > 80, "{checked} JSON answers");

    if std::env::var("QUBIQOIN_WRITE_RPC_EXAMPLES").as_deref() == Ok("1") {
        write_examples(&log);
    }
    n.stop().await;
    p.stop().await;
}

/// The timestamp of the main-chain block at `height`.
fn block_time_of(r: &Running, height: u64) -> u64 {
    r.node.chain.header_at(height).unwrap().unwrap().timestamp
}

/// No JSON number a node writes is beyond what a double holds exactly: the
/// number rule of `docs/spec/api.md` section 1, checked on every recorded
/// answer of every route and method.
fn check_number_rule(what: &str, v: &Value) {
    const MAX_SAFE: u64 = (1 << 53) - 1;
    match v {
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                assert!(u <= MAX_SAFE, "{what}: the integer {u} is above 2^53 - 1");
            } else if let Some(i) = n.as_i64() {
                assert!(
                    i.unsigned_abs() <= MAX_SAFE,
                    "{what}: the integer {i} is below -(2^53 - 1)"
                );
            }
        }
        Value::Array(a) => a.iter().for_each(|x| check_number_rule(what, x)),
        Value::Object(o) => {
            for (k, x) in o {
                // The fields the rule names are strings wherever they occur.
                if matches!(
                    k.as_str(),
                    "nonce" | "difficulty" | "work" | "share_difficulty" | "sharedifficulty"
                ) {
                    assert!(
                        type_ok(x, "decimal"),
                        "{what}: `{k}` is not a decimal string: {x}"
                    );
                }
                check_number_rule(what, x);
            }
        }
        _ => {}
    }
}

/// A call that is not recorded.
async fn rpc_pair(r: &Running, method: &str, params: Value) -> (String, Value) {
    let text = rpc_text(r, method, params).await;
    let v: Value = serde_json::from_str(&text).unwrap();
    (text, v["result"].clone())
}

/// Archive endpoints answer 501 `not_available_in_this_mode` on a node
/// without the archive indexes; the others work in every mode.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn archive_endpoints_need_an_archive_node() {
    let n = node_with_base().await;
    let a0 = address(0);
    for path in [
        format!("/v1/address/{a0}"),
        format!("/v1/address/{a0}/utxos"),
        format!("/v1/address/{a0}/txs"),
        "/v1/richlist".to_string(),
        "/v1/distribution".to_string(),
        "/v1/name/alice/history".to_string(),
        "/v1/names".to_string(),
        "/v1/names/sales".to_string(),
    ] {
        let r = get(&n, &path).await;
        assert_eq!(r.status, 501, "{path}: {}", r.text());
        assert_eq!(
            r.json()["error"]["code"],
            "not_available_in_this_mode",
            "{path}"
        );
    }
    // These work in every mode.
    assert_eq!(
        get_json(&n, &format!("/v1/validate/{a0}")).await["valid"],
        true
    );
    assert_eq!(get_json(&n, "/v1/name/alice").await["state"], "available");
    assert_eq!(
        get_json(&n, &format!("/v1/miner/{a0}")).await["recent_blocks"],
        BASE_HEIGHT
    );
    // The same through JSON-RPC, with a Bitcoin Core code.
    let e = rpc_err(&n, "name_history", json!(["alice"])).await;
    assert_eq!(e["code"], -1);
    assert!(e["message"].as_str().unwrap().contains("archive"));
    assert_eq!(
        get_json(&n, "/v1/info").await["capabilities"],
        json!(["full", "mining"])
    );
    // The swap board is not mounted yet.
    let r = get(&n, "/v1/swap/offers").await;
    assert_eq!(r.status, 501);
    n.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn json_rpc_errors_follow_bitcoin_core() {
    let f = fix();
    let n = node_with_base().await;
    // JSON-RPC 2.0: HTTP 200 with an error object.
    let e = rpc_err(&n, "nosuchmethod", json!([])).await;
    assert_eq!(e["code"], -32601);
    assert_eq!(e["message"], "Method not found");
    // Wrong type, wrong length, not found.
    assert_eq!(rpc_err(&n, "getblockhash", json!(["x"])).await["code"], -3);
    assert_eq!(
        rpc_err(&n, "getblockhash", json!([999_999])).await["code"],
        -8
    );
    assert_eq!(rpc_err(&n, "getblock", json!(["abcd"])).await["code"], -8);
    assert_eq!(
        rpc_err(&n, "getblock", json!(["00".repeat(32)])).await["code"],
        -5
    );
    assert_eq!(
        rpc_err(&n, "getrawtransaction", json!(["11".repeat(32)])).await["code"],
        -5
    );
    assert_eq!(
        rpc_err(&n, "name_resolve", json!(["alice"])).await["code"],
        -5
    );
    assert_eq!(
        rpc_err(&n, "estimatesmartfee", json!([0])).await["code"],
        -8
    );
    // Transactions: decode, missing inputs, rejected by policy, in a block.
    assert_eq!(
        rpc_err(&n, "sendrawtransaction", json!(["zz"])).await["code"],
        -22
    );
    assert_eq!(
        rpc_err(&n, "sendrawtransaction", json!(["00ff"])).await["code"],
        -22
    );
    assert_eq!(
        rpc_err(&n, "sendrawtransaction", json!([tx_hex(&f.child)])).await["code"],
        -25,
        "missing inputs"
    );
    let e = rpc_err(&n, "sendrawtransaction", json!([tx_hex(&f.low_fee)])).await;
    assert_eq!(e["code"], -26);
    assert!(e["message"].as_str().unwrap().contains("fee_too_low"));
    let e = rpc_err(&n, "sendrawtransaction", json!([tx_hex(&f.bad_sig)])).await;
    assert_eq!(e["code"], -26);
    assert!(e["message"].as_str().unwrap().contains("invalid_signature"));
    rpc(&n, "sendrawtransaction", json!([tx_hex(&f.pay)])).await;
    mine(&n, 0, 1).await;
    assert_eq!(
        rpc_err(&n, "sendrawtransaction", json!([tx_hex(&f.pay)])).await["code"],
        -27,
        "already in a block"
    );

    // The legacy form (no "jsonrpc"): result, error and id always present,
    // and Bitcoin Core's HTTP statuses.
    let r = post(
        &n,
        "/rpc",
        &json!({"id": "a", "method": "getblockcount", "params": []}),
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!(
        r.json(),
        json!({"result": BASE_HEIGHT + 1, "error": null, "id": "a"})
    );
    let r = post(&n, "/rpc", &json!({"id": 7, "method": "nosuchmethod"})).await;
    assert_eq!(r.status, 404);
    assert_eq!(r.json()["error"]["code"], -32601);
    assert!(r.json()["result"].is_null());
    assert_eq!(r.json()["id"], 7);
    let r = post(
        &n,
        "/rpc",
        &json!({"id": 7, "method": "getblockhash", "params": [-1]}),
    )
    .await;
    assert_eq!(r.status, 500);
    // Not JSON at all.
    let r = http(n.api_addr, "POST", "/rpc", Some("{not json"), &[]).await;
    assert_eq!(r.status, 400);
    assert_eq!(r.json()["error"]["code"], -32700);
    // A batch.
    let r = post(
        &n,
        "/rpc",
        &json!([
            {"jsonrpc": "2.0", "id": 1, "method": "getblockcount"},
            {"jsonrpc": "2.0", "id": 2, "method": "nosuchmethod"},
        ]),
    )
    .await;
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v[0]["result"], BASE_HEIGHT + 1);
    assert_eq!(v[1]["error"]["code"], -32601);
    // Named parameters are not supported, and say so.
    let r = post(
        &n,
        "/rpc",
        &json!({"jsonrpc": "2.0", "id": 1, "method": "getblockhash", "params": {"height": 1}}),
    )
    .await;
    assert_eq!(r.json()["error"]["code"], -32600);
    n.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn host_origin_and_body_rules() {
    let n = node().await;
    let a = n.api_addr;

    // Public data may be read by any site's page (GET only).
    let r = http(
        a,
        "GET",
        "/v1/info",
        None,
        &[
            ("X-Real-IP", "203.0.113.7"),
            ("Origin", "https://example.org"),
        ],
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("access-control-allow-origin"), Some("*"));
    // A preflight for POST from another site is not granted.
    let r = http(
        a,
        "OPTIONS",
        "/v1/tx",
        None,
        &[
            ("X-Real-IP", "203.0.113.7"),
            ("Origin", "https://example.org"),
            ("Access-Control-Request-Method", "POST"),
        ],
    )
    .await;
    assert!(
        !r.header("access-control-allow-methods")
            .unwrap_or("")
            .contains("POST"),
        "POST is never allowed across origins"
    );

    // A direct request to this computer's node with a foreign Host (a name
    // that only points here) or a foreign Origin (another site's page in
    // this computer's browser) is refused.
    let r = http(a, "GET", "/v1/info", None, &[("Host", "evil.example")]).await;
    assert_eq!(r.status, 403);
    assert_eq!(r.json()["error"]["code"], "forbidden");
    let r = http(
        a,
        "GET",
        "/v1/mempool",
        None,
        &[("Origin", "https://evil.example")],
    )
    .await;
    assert_eq!(r.status, 403);
    let r = http(
        a,
        "GET",
        "/v1/info",
        None,
        &[("Origin", "http://127.0.0.1:5173")],
    )
    .await;
    assert_eq!(r.status, 200);
    let r = http(a, "GET", "/v1/info", None, &[("Host", "localhost:1")]).await;
    assert_eq!(r.status, 200);

    // Writes from another website's page are refused, whoever the client.
    let body = json!({"address": address(1)}).to_string();
    for headers in [
        vec![("Origin", "https://evil.example")],
        vec![
            ("Origin", "https://evil.example"),
            ("X-Real-IP", "203.0.113.7"),
        ],
        vec![
            ("Origin", "https://qubiqoin.com"),
            ("X-Real-IP", "203.0.113.7"),
        ],
    ] {
        let r = http(a, "POST", "/v1/mining/template", Some(&body), &headers).await;
        assert_eq!(r.status, 403, "{headers:?}");
    }
    let r = http(a, "POST", "/v1/mining/template", Some(&body), &[]).await;
    assert_eq!(r.status, 200, "a program sends no Origin");

    // /v1/node/self is for this computer only.
    assert_eq!(http(a, "GET", "/v1/node/self", None, &[]).await.status, 200);
    let r = http(
        a,
        "GET",
        "/v1/node/self",
        None,
        &[("X-Real-IP", "203.0.113.7")],
    )
    .await;
    assert_eq!(r.status, 404);
    assert_eq!(r.json()["error"]["code"], "not_found");

    // Bodies are bounded, and every error has the documented shape.
    let big = format!(
        "{{\"job_id\": 1, \"nonce\": 1, \"pad\": \"{}\"}}",
        "x".repeat(20_000)
    );
    let r = http(a, "POST", "/v1/mining/submit", Some(&big), &[]).await;
    assert_eq!(r.status, 413);
    assert_eq!(r.json()["error"]["code"], "payload_too_large");
    // A body announced as larger than any transaction can be is refused on
    // its length alone, before a byte of it is read.
    let too_long = (qubiqoind::api::MAX_BODY_BYTES + 1).to_string();
    let r = http(
        a,
        "POST",
        "/v1/tx",
        None,
        &[
            ("Content-Type", "application/json"),
            ("Content-Length", &too_long),
        ],
    )
    .await;
    assert_eq!(r.status, 413);
    assert_eq!(r.json()["error"]["code"], "payload_too_large");
    for (method, path, body) in [
        ("POST", "/v1/tx", Some("{not json")),
        ("POST", "/v1/tx", Some("{\"hex\": 5}")),
        ("POST", "/v1/tx", Some("{\"hex\": \"zz\"}")),
        ("POST", "/v1/tx", Some("{\"hex\": \"00\"}")),
        (
            "POST",
            "/v1/mining/submit",
            Some("{\"job_id\": -1, \"nonce\": 1}"),
        ),
        ("GET", "/v1/block/notablock", None),
        ("GET", "/v1/block/999999", None),
        ("GET", "/v1/tx/abc", None),
        ("GET", "/v1/utxo/abc/0", None),
        ("GET", "/v1/utxo/abc/notanumber", None),
        ("GET", "/v1/headers?from=x", None),
        ("GET", "/v1/blocks?limit=-1", None),
        ("GET", "/v1/address/x", None),
        ("GET", "/v1/nothing/here", None),
        ("DELETE", "/v1/info", None),
        ("POST", "/v1/info", Some("{}")),
        ("GET", "/rpc", None),
    ] {
        let r = http(a, method, path, body, &[]).await;
        assert!(
            (400..500).contains(&r.status),
            "{method} {path}: {}",
            r.status
        );
        let v = r.json();
        assert!(
            v["error"]["code"].is_string() && v["error"]["message"].is_string(),
            "{method} {path}: {v}"
        );
    }
    // The node is still there.
    assert_eq!(get_json(&n, "/v1/info").await["height"], 0);
    n.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clients_behind_a_proxy_are_rate_limited_and_local_software_is_not() {
    let n = node().await;
    let a = n.api_addr;
    let body = json!({"name": "alice", "kind": "bid", "price": 1, "expires": 1, "payload": ""})
        .to_string();
    // The name market takes five posts in a burst from one client.
    let mut statuses = Vec::new();
    for _ in 0..7 {
        let r = http(
            a,
            "POST",
            "/v1/names/market",
            Some(&body),
            &[("X-Real-IP", "203.0.113.9")],
        )
        .await;
        statuses.push(r.status);
        if r.status == 429 {
            assert_eq!(r.header("retry-after"), Some("10"));
            assert_eq!(r.json()["error"]["code"], "rate_limited");
        }
    }
    assert_eq!(
        &statuses[..5],
        &[400; 5],
        "validated and refused, not limited"
    );
    assert_eq!(&statuses[5..], &[429, 429]);
    // Another client is not affected, and neither is this computer's own
    // software (no proxy header).
    let r = http(
        a,
        "POST",
        "/v1/names/market",
        Some(&body),
        &[("X-Real-IP", "198.51.100.20")],
    )
    .await;
    assert_eq!(r.status, 400);
    for _ in 0..10 {
        let r = http(a, "POST", "/v1/names/market", Some(&body), &[]).await;
        assert_eq!(r.status, 400);
    }
    // JSON-RPC is no way around the transaction budget (ten in a burst).
    let tx = json!({"jsonrpc": "2.0", "id": 1, "method": "sendrawtransaction", "params": ["00"]})
        .to_string();
    let mut limited = 0;
    for _ in 0..12 {
        let r = http(
            a,
            "POST",
            "/rpc",
            Some(&tx),
            &[("X-Real-IP", "203.0.113.50")],
        )
        .await;
        if r.json()["error"]["code"] == -32005 {
            limited += 1;
        }
    }
    assert_eq!(limited, 2);
    n.stop().await;
}

/// A WebSocket client just big enough for the event stream.
struct WsClient {
    s: tokio::net::TcpStream,
}

impl WsClient {
    async fn connect(r: &Running) -> Self {
        let mut s = tokio::net::TcpStream::connect(r.api_addr).await.unwrap();
        let req = format!(
            "GET /v1/ws HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            r.api_addr
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0u8; 1];
            s.read_exact(&mut b).await.unwrap();
            head.push(b[0]);
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        Self { s }
    }

    /// The next text frame (the server's frames are not masked).
    async fn next_text(&mut self) -> String {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let mut h = [0u8; 2];
                self.s.read_exact(&mut h).await.unwrap();
                let mut len = (h[1] & 0x7f) as u64;
                if len == 126 {
                    let mut b = [0u8; 2];
                    self.s.read_exact(&mut b).await.unwrap();
                    len = u16::from_be_bytes(b) as u64;
                } else if len == 127 {
                    let mut b = [0u8; 8];
                    self.s.read_exact(&mut b).await.unwrap();
                    len = u64::from_be_bytes(b);
                }
                let mut payload = vec![0u8; len as usize];
                self.s.read_exact(&mut payload).await.unwrap();
                if h[0] & 0x0f == 1 {
                    return String::from_utf8(payload).unwrap();
                }
            }
        })
        .await
        .expect("an event arrives")
    }

    /// Reads events until one of the given type arrives.
    async fn until(&mut self, ty: &str) -> Value {
        for _ in 0..200 {
            let v: Value = serde_json::from_str(&self.next_text().await).unwrap();
            if v["type"] == ty {
                return v;
            }
        }
        panic!("no `{ty}` event");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_event_stream_carries_blocks_transactions_shares_reorgs_and_peers() {
    let f = fix();
    let n = node_with_base().await;
    let mut ws = WsClient::connect(&n).await;
    let first: Value = serde_json::from_str(&ws.next_text().await).unwrap();
    assert_eq!(first["type"], "info");
    assert_eq!(first["height"], BASE_HEIGHT);

    // peers
    let other = node_with_base().await;
    connect(&other, &n);
    let ev = ws.until("peers").await;
    assert_eq!(ev["count"], 1);

    // tx
    n.node
        .accept_tx(f.pay.clone(), TxOrigin::Local)
        .await
        .unwrap();
    let ev = ws.until("tx").await;
    assert_eq!(ev["txid"], hex32(&f.pay.txid()));
    assert_eq!(ev["fee"], FEE);

    // share
    let share = qubiqoind::mining::devminer::mine_share(&n.node, w(4).commitment())
        .await
        .unwrap();
    let ev = ws.until("share").await;
    assert_eq!(ev["hash"], hex32(&share.hash()));

    // block
    let block = mine(&n, 0, 1).await.remove(0);
    let ev = ws.until("block").await;
    assert_eq!(ev["height"], BASE_HEIGHT + 1);
    assert_eq!(ev["hash"], hex32(&block.hash()));
    assert_eq!(ev["txs"], 1);
    assert_eq!(ev["reorg_depth"], 0);

    // reorg: a longer branch from elsewhere.
    wait_same("the other node to follow", &[&n, &other]).await;
    let c = node_with_base().await;
    for b in mine(&c, 2, 3).await {
        n.node.submit_block(b).await.unwrap();
    }
    let ev = ws.until("reorg").await;
    assert_eq!(ev["depth"], 1);
    assert_eq!(ev["height"], BASE_HEIGHT + 2);
    let ev = ws.until("block").await;
    assert_eq!(ev["reorg_depth"], 1);

    // A subscriber cannot send anything that matters: a command is ignored.
    ws.s.write_all(&[0x81, 0x84, 0, 0, 0, 0, b's', b't', b'o', b'p'])
        .await
        .unwrap();
    assert_eq!(get_json(&n, "/v1/info").await["height"], BASE_HEIGHT + 3);
    for r in [n, other, c] {
        r.stop().await;
    }
}
