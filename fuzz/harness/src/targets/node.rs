//! `qubiqoind`: JSON-RPC and REST request parsing, through the real router
//! of the node, in this process. No listener is opened: requests are handed
//! to the router as values.
//!
//! The node behind the router is a devnet node with an in-memory chain that
//! holds the genesis block and a few mined blocks, without peers.

use super::common::text;
use super::core_block::FIXTURE_BLOCKS;
use crate::alloc;
use crate::prop;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode};
use qubiqoin_core::Network;
use qubiqoin_core::types::Block;
use qubiqoin_p2p::{Config, NetworkIdentity};
use qubiqoind::api::{ApiAccess, MAX_BODY_BYTES, router};
use qubiqoind::chain::Chain;
use qubiqoind::memstore::MemStore;
use qubiqoind::node::{Node, NodeHandler, NodeOptions};
use serde_json::Value;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use tokio::runtime::Runtime;
use tower::ServiceExt;

struct Fixture {
    rt: Runtime,
    node: Arc<Node>,
    router: axum::Router,
    tip_height: u64,
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let (node, router, tip_height) = rt.block_on(async {
            let params = Network::Devnet.params();
            let chain: Chain = Arc::new(MemStore::new(
                params.clone(),
                qubiqoind::chain::StoreMode::Archive,
            ));
            let mut cfg = Config::new(NetworkIdentity {
                magic: params.magic,
                chain_id: params.chain_id.to_string(),
                genesis_hash: chain.genesis_hash(),
                default_port: params.p2p_port,
                dns_seeds: Vec::new(),
                fallback_addrs: Vec::new(),
                allow_private_addresses: true,
            });
            // No listener, no seeds, no peers: the network layer is idle.
            cfg.listen = None;
            let (handler, slot) = NodeHandler::new(chain.clone());
            let net = qubiqoin_p2p::start(cfg, handler)
                .await
                .expect("network layer without a listener");
            let node = Node::new(chain, net, NodeOptions::default());
            let _ = slot.set(Arc::downgrade(&node));
            // The same blocks as the chain fixture of `chain_submit`.
            let mut blocks: Vec<Block> = Vec::new();
            let mut replay = qubiqoin_core::testutil::MemChain::new(Network::Devnet);
            for _ in 0..FIXTURE_BLOCKS {
                let b = replay.extend(super::core_block::fixture_miner(), vec![]);
                blocks.push(b);
            }
            for b in blocks {
                node.submit_block(b).await.expect("fixture block");
            }
            let tip_height = node.chain.tip().height();
            let router = router(node.clone(), ApiAccess::default());
            (node, router, tip_height)
        });
        Fixture {
            rt,
            node,
            router,
            tip_height,
        }
    })
}

struct Answer {
    status: StatusCode,
    body: Vec<u8>,
    json: bool,
}

/// One request through the router, as a program on this computer sends it.
fn call(method: Method, path_and_query: &str, body: Vec<u8>, json_body: bool) -> Option<Answer> {
    let fx = fixture();
    let mut builder = Request::builder()
        .method(method)
        .uri(path_and_query)
        .header("host", "127.0.0.1:42334");
    if json_body {
        builder = builder.header("content-type", "application/json");
    }
    // A URI the HTTP layer itself refuses never reaches the node.
    let mut req = builder.body(Body::from(body)).ok()?;
    let peer: SocketAddr = "127.0.0.1:50000".parse().expect("address");
    req.extensions_mut().insert(ConnectInfo(peer));
    let router = fx.router.clone();
    let before = fx.node.chain.tip().hash;
    let answer = fx.rt.block_on(async move {
        let resp = router.oneshot(req).await.expect("the router is infallible");
        let status = resp.status();
        let json = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("application/json"));
        let body = axum::body::to_bytes(resp.into_body(), 64 << 20)
            .await
            .expect("response body");
        Answer {
            status,
            body: body.to_vec(),
            json,
        }
    });
    // A program on this computer is not rate-limited; if it were, the
    // inputs after the first few hundred would exercise nothing.
    prop!(
        answer.status != StatusCode::TOO_MANY_REQUESTS,
        "the fuzz client was rate-limited: the target does not reach the handlers"
    );
    prop!(
        fx.node.chain.tip().hash == before || path_and_query.contains("mining/submit"),
        "a request changed the chain tip"
    );
    prop!(
        fx.node.chain.tip().height() >= fx.tip_height,
        "the chain went back"
    );
    Some(answer)
}

fn check_error_shape(a: &Answer, what: &str) {
    if a.status.is_client_error() || a.status.is_server_error() {
        prop!(a.json, "{what}: an error answer ({}) is not JSON", a.status);
    }
    prop!(
        a.status != StatusCode::INTERNAL_SERVER_ERROR || what.starts_with("rpc"),
        "{what}: the node answered 500: {}",
        String::from_utf8_lossy(a.body.get(..a.body.len().min(300)).unwrap_or(&[]))
    );
}

/// The fixture answers a known request as a node must: the targets reach
/// the handlers.
fn self_check() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let fx = fixture();
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"getblockcount","params":[]}"#.to_vec();
        let a = call(Method::POST, "/rpc", body, true).expect("request");
        let v: Value = serde_json::from_slice(&a.body).expect("JSON");
        assert_eq!(
            v["result"], fx.tip_height,
            "getblockcount on the fixture: {v}"
        );
        let a = call(Method::GET, "/v1/header/1", Vec::new(), false).expect("request");
        assert!(
            a.status.is_success(),
            "GET /v1/header/1 on the fixture: {}",
            a.status
        );
    });
}

/// JSON-RPC: the body is the input.
pub fn node_rpc(data: &[u8]) {
    self_check();
    if data.len() > MAX_BODY_BYTES {
        return;
    }
    let (answer, used) = alloc::measured(|| call(Method::POST, "/rpc", data.to_vec(), true));
    let Some(a) = answer else { return };
    // Parsing and answering a request costs a bounded multiple of its
    // size: no request makes the node allocate without bound.
    alloc::check(
        "POST /rpc",
        data.len(),
        used,
        alloc::Bound::new(256, 8 * 1024 * 1024),
    );
    prop!(a.json, "a JSON-RPC answer is not JSON");
    let parsed_request: Result<Value, _> = serde_json::from_slice(data);
    let reply: Value = match serde_json::from_slice(&a.body) {
        Ok(v) => v,
        Err(e) => panic!(
            "PROPERTY VIOLATED: the JSON-RPC answer is not valid JSON ({e}): {}",
            String::from_utf8_lossy(a.body.get(..a.body.len().min(300)).unwrap_or(&[]))
        ),
    };
    match parsed_request {
        Err(_) => {
            prop!(
                a.status == StatusCode::BAD_REQUEST,
                "a body that is not JSON was answered {}",
                a.status
            );
            prop!(reply["error"]["code"] == -32700, "parse error code");
        }
        Ok(Value::Array(batch)) => {
            if batch.is_empty() || batch.len() > 50 {
                prop!(
                    a.status == StatusCode::BAD_REQUEST || reply.is_object(),
                    "an empty or oversized batch"
                );
            } else if let Some(replies) = reply.as_array() {
                prop!(
                    replies.len() == batch.len(),
                    "a batch of {} requests got {} answers",
                    batch.len(),
                    replies.len()
                );
                for (req, rep) in batch.iter().zip(replies) {
                    check_rpc_reply(req, rep);
                }
            } else {
                prop!(
                    reply["error"].is_object(),
                    "a batch was answered with neither a list nor an error"
                );
            }
        }
        Ok(req @ Value::Object(_)) => check_rpc_reply(&req, &reply),
        Ok(_) => {
            prop!(
                a.status == StatusCode::BAD_REQUEST && reply["error"]["code"] == -32600,
                "a request that is not an object"
            );
        }
    }
}

fn check_rpc_reply(req: &Value, rep: &Value) {
    prop!(rep.is_object(), "a JSON-RPC answer that is not an object");
    let has_result = rep.get("result").is_some_and(|r| !r.is_null());
    let has_error = rep.get("error").is_some_and(|e| !e.is_null());
    prop!(
        !(has_result && has_error),
        "an answer with both a result and an error"
    );
    if has_error {
        prop!(
            rep["error"]["code"].is_i64() && rep["error"]["message"].is_string(),
            "an error without code and message"
        );
        // -32603 is "internal error": no request may cause one.
        prop!(
            rep["error"]["code"] != -32603,
            "the node reported an internal error: {}",
            rep["error"]["message"]
        );
    }
    // The id comes back as it was sent (strings, numbers, null).
    if let Some(id) = req.get("id")
        && (id.is_string() || id.is_u64() || id.is_i64() || id.is_null())
    {
        prop!(
            rep.get("id") == Some(id),
            "the id of a request came back changed: {id} -> {:?}",
            rep.get("id")
        );
    }
    if req.get("method").and_then(Value::as_str).is_none() {
        prop!(
            has_error,
            "a request without a method was answered with a result"
        );
    }
}

const GET_PATHS: &[&str] = &[
    "/v1/info",
    "/v1/supply",
    "/v1/header/",
    "/v1/headers?",
    "/v1/block/",
    "/v1/rawblock/",
    "/v1/blocks?",
    "/v1/tx/",
    "/v1/rawtx/",
    "/v1/utxo/",
    "/v1/mempool",
    "/v1/fee",
    "/v1/filter/",
    "/v1/filters?",
    "/v1/mmrproof?",
    "/v1/flyclient?",
    "/v1/address/",
    "/v1/validate/",
    "/v1/richlist?",
    "/v1/distribution",
    "/v1/name/",
    "/v1/names?",
    "/v1/names/market?",
    "/v1/names/sales?",
    "/v1/miner/",
    "/v1/shares",
    "/v1/peers",
    "/v1/netmap",
    "/v1/stats?",
    "/v1/health",
    "/v1/node/self",
    "/v1/reach?",
    "/v1/swap/",
    "/",
];

const POST_PATHS: &[&str] = &[
    "/v1/tx",
    "/v1/names/market",
    "/v1/mining/template",
    "/v1/mining/submit",
    "/v1/swap",
];

/// REST: the first byte chooses the endpoint; for a GET the rest of the
/// input is the rest of the path and the query, for a POST it is the body.
pub fn node_rest(data: &[u8]) {
    self_check();
    let which = usize::from(data.first().copied().unwrap_or(0));
    let rest = data.get(1..).unwrap_or(&[]);
    if which % 8 == 7 {
        // A write.
        let path = POST_PATHS
            .get((which / 8) % POST_PATHS.len())
            .copied()
            .unwrap_or("/v1/tx");
        let Some(a) = call(Method::POST, path, rest.to_vec(), true) else {
            return;
        };
        check_error_shape(&a, path);
        if a.status.is_success() && a.json {
            prop!(
                serde_json::from_slice::<Value>(&a.body).is_ok(),
                "{path}: a success answer is not valid JSON"
            );
        }
        if path == "/v1/tx" {
            // A transaction made of fuzz input is never accepted: its
            // inputs do not exist.
            prop!(!a.status.is_success(), "POST /v1/tx accepted a transaction");
        }
        return;
    }
    let base = GET_PATHS
        .get(which / 8 % GET_PATHS.len())
        .copied()
        .unwrap_or("/v1/info");
    // The tail as text; a tail the URI syntax refuses is not a request.
    let tail: String = text(rest)
        .chars()
        .filter(|c| !c.is_control() && *c != ' ')
        .take(512)
        .collect();
    let uri = format!("{base}{tail}");
    let (answer, used) = alloc::measured(|| call(Method::GET, &uri, Vec::new(), false));
    let Some(a) = answer else { return };
    alloc::check(
        "GET /v1",
        uri.len(),
        used,
        alloc::Bound::new(1024, 8 * 1024 * 1024),
    );
    check_error_shape(&a, &uri);
    if a.json {
        match serde_json::from_slice::<Value>(&a.body) {
            Ok(v) => {
                if !a.status.is_success() {
                    prop!(
                        v["error"]["code"].is_string() && v["error"]["message"].is_string(),
                        "{uri}: an error answer without code and message: {v}"
                    );
                }
            }
            Err(e) => panic!("PROPERTY VIOLATED: {uri}: the answer is not valid JSON: {e}"),
        }
    }
    // Two ways to name the same block give the same answer.
    if base == "/v1/header/"
        && a.status.is_success()
        && let Ok(v) = serde_json::from_slice::<Value>(&a.body)
        && let Some(hash) = v["hash"].as_str()
    {
        let by_hash = call(
            Method::GET,
            &format!("/v1/header/{hash}"),
            Vec::new(),
            false,
        );
        prop!(
            by_hash.is_some_and(|b| b.status.is_success() && b.body == a.body),
            "{uri}: the header by height and the header by its hash differ"
        );
    }
}
