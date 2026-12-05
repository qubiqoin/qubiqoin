// Derived from Genoryn Krypton (kryptond/src/rpc.rs: router, origin and
// host rules, WebSocket); see NOTICE.

//! The node's HTTP interface: REST (`/v1/...`), JSON-RPC (`POST /rpc`) and
//! the WebSocket event stream (`/v1/ws`), as specified in
//! `docs/spec/api.md`.
//!
//! Every endpoint is read-only except transaction submission, mining work
//! submission and name-market publishing, and each of those is fully
//! validated. Nothing here can stop the node, change its rules or make it
//! ban a peer, and no response contains a peer's address.
//!
//! A node behind a public reverse proxy is started with `--public-api`:
//! see [`PUBLIC_MODE_DISABLED`] for what that turns off. The flag opens
//! nothing and binds nothing; it only takes away.

use crate::node::Node;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

/// Largest request body: a transaction of the maximum size in hex, inside a
/// small JSON object.
pub const MAX_BODY_BYTES: usize = 2 * qubiqoin_core::params::MAX_TX_BYTES + 4096;
/// Largest body of the endpoints that take a few fields.
const SMALL_BODY_BYTES: usize = 16 * 1024;

/// An error answer: HTTP status plus
/// `{"error": {"code": "...", "message": "..."}}`.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// Further members of the `error` object (what a client needs to act
    /// on the error, such as the hash a height has now).
    pub extra: Vec<(&'static str, Value)>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            extra: Vec::new(),
        }
    }
    /// Adds a member to the `error` object.
    pub fn with(mut self, key: &'static str, value: Value) -> Self {
        self.extra.push((key, value));
        self
    }
    /// The route exists and is turned off on this node (`--public-api`).
    pub fn disabled_in_public_mode() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "disabled_in_public_mode",
            "this node serves the public API only; this route is turned off",
        )
    }
    pub fn bad(m: impl ToString) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", m.to_string())
    }
    pub fn not_found(m: impl ToString) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", m.to_string())
    }
    /// The endpoint needs indexes or blocks this node does not keep.
    pub fn not_in_this_mode() -> Self {
        Self::new(
            StatusCode::NOT_IMPLEMENTED,
            "not_available_in_this_mode",
            "this node does not keep the data this endpoint needs; ask an archive node",
        )
    }
    /// An internal failure: the details go to the node's log, never to the
    /// client (they can name files or storage state).
    pub fn internal(e: impl std::fmt::Display) -> Self {
        tracing::warn!("internal error: {e}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal error; try again later",
        )
    }
    pub fn body(&self) -> Value {
        let mut error = serde_json::Map::new();
        error.insert("code".into(), json!(self.code));
        error.insert("message".into(), json!(self.message));
        for (k, v) in &self.extra {
            error.insert((*k).into(), v.clone());
        }
        json!({"error": error})
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body())).into_response()
    }
}

pub type R<T> = Result<T, ApiError>;

/// Host names and web origins the operator allowed besides this computer's
/// own.
#[derive(Clone, Debug, Default)]
pub struct ApiAccess {
    /// Names the API also answers to when a reverse proxy on this computer
    /// passes no `X-Real-IP` (`--api-host`).
    pub hosts: Vec<String>,
    /// Web origins whose pages may send POST requests (`--api-origin`),
    /// such as `https://example.org`. None by default: no website is
    /// special.
    pub origins: Vec<String>,
}

fn strip_port(h: &str) -> &str {
    match h.rsplit_once(':') {
        Some((x, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => x,
        _ => h,
    }
}

/// `127.0.0.1`, `localhost`, `[::1]` or a name given with `--api-host`, with or without a
/// port.
fn loopback_host(access: &ApiAccess, h: &str) -> bool {
    let host = strip_port(h);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
        || access.hosts.iter().any(|x| x.eq_ignore_ascii_case(host))
}

fn loopback_origin(access: &ApiAccess, o: &[u8]) -> bool {
    std::str::from_utf8(o)
        .ok()
        .and_then(|o| o.strip_prefix("http://"))
        .is_some_and(|h| loopback_host(access, h))
}

/// Origins whose pages may send writes: pages served by this computer, and
/// the origins the operator named.
fn origin_ok(access: &ApiAccess, o: &[u8]) -> bool {
    let Ok(o) = std::str::from_utf8(o) else {
        return false;
    };
    if access.origins.iter().any(|x| x == o) {
        return true;
    }
    let Some(rest) = o.strip_prefix("http://") else {
        return false;
    };
    matches!(strip_port(rest), "127.0.0.1" | "localhost" | "[::1]")
}

/// Browsers send simple POSTs (plain text, forms) to any site without asking it first, and
/// such a request always carries the sending page's `Origin`. Writes are taken from
/// programs (which send no `Origin`), from pages served by this computer and from origins
/// the operator allowed; another website cannot make its visitors submit anything here.
async fn same_site_posts(
    State(access): State<Arc<ApiAccess>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if req.method() == axum::http::Method::POST
        && let Some(o) = req.headers().get(header::ORIGIN)
        && !origin_ok(&access, o.as_bytes())
    {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "requests from other websites are refused",
        )
        .into_response();
    }
    next.run(req).await
}

/// What `--public-api` turns off, for every caller: handing out mining work
/// and taking solutions, this computer's own status page, and the
/// connect-back check. (The list of peers is reduced to counts by its own
/// handler, and JSON-RPC's `getpeerinfo` is refused by its own.)
pub const PUBLIC_MODE_DISABLED: &[&str] = &[
    "/v1/mining/template",
    "/v1/mining/submit",
    "/v1/node/self",
    "/v1/reach",
];

async fn public_mode(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if node.options.public_api {
        let path = req.uri().path().trim_end_matches('/');
        if PUBLIC_MODE_DISABLED.contains(&path) {
            return ApiError::disabled_in_public_mode().into_response();
        }
    }
    next.run(req).await
}

/// A request that reaches the API directly on this computer (not through a proxy, which
/// names the client in `X-Real-IP`) comes from this computer's own software. Pages of
/// other websites in this computer's browser may not read it (the mempool, the event
/// stream), and a name that only points here (DNS rebinding) does not count as this
/// computer: such requests carry a foreign `Origin` or `Host` and are refused.
async fn local_only_for_local(
    State(access): State<Arc<ApiAccess>>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let direct = peer.ip().to_canonical().is_loopback() && !req.headers().contains_key("x-real-ip");
    if direct {
        let host_ok = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_none_or(|h| loopback_host(&access, h));
        let origin_ok = req
            .headers()
            .get(header::ORIGIN)
            .is_none_or(|o| loopback_origin(&access, o.as_bytes()));
        if !host_ok || !origin_ok {
            return ApiError::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "this node answers only programs and pages of this computer",
            )
            .into_response();
        }
    }
    next.run(req).await
}

/// `GET /v1/node/self`, for this computer's own software only: whether the
/// node listens, what the router did with its port, the peer book in
/// numbers and the storage mode. No address appears in it.
async fn node_self(
    State(node): State<Arc<Node>>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    if !node.guard.is_local(peer, &h) {
        return ApiError::not_found("not found").into_response();
    }
    let st = node.net.status();
    let mode = node.chain.mode();
    Json(json!({
        "listening": st.listening,
        "listen_port": node.net.local_addr().map(|a| a.port()),
        "state": format!("{:?}", st.state),
        "partition_suspected_since": st.partition_since,
        "outbound": st.outbound,
        "inbound": st.inbound,
        "advertised_endpoints": st.advertised_endpoints,
        "portmap": node.portmap.status(),
        "peer_book": {
            "tried": st.book_tried,
            "new": st.book_new,
            "fixed": st.book_fixed,
            "saves": st.counters.book_saves,
        },
        "dht_nodes": st.dht_nodes,
        "local_bans": st.bans,
        "mode": mode.as_str(),
        "prune_keep": match mode {
            crate::chain::StoreMode::Pruned { keep } => Some(keep),
            _ => None,
        },
        "user_agent": crate::node::USER_AGENT,
        "uptime": node.started.elapsed().as_secs(),
    }))
    .into_response()
}

/// `GET /v1/node/restart-proof?challenge=<64 hex>`, for this computer's own
/// software only: the version, the process id and, if this process was
/// started with a one-time token, the proof that it knows it. The process
/// that restarted this node confirms the update with it
/// (`selfupdate::probe`, QBQ-A2-2). It stays on in public mode: the root
/// updater of a public node needs it, and requests through the proxy are
/// not local.
async fn restart_proof(
    State(node): State<Arc<Node>>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>,
    h: HeaderMap,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
) -> Response {
    if !node.guard.is_local(peer, &h) {
        return ApiError::not_found("not found").into_response();
    }
    let challenge = query.as_deref().and_then(|q| {
        let text = q.strip_prefix("challenge=")?;
        let lower = text.len() == 64
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        lower
            .then(|| hex::decode(text).ok()?.try_into().ok())
            .flatten()
    });
    let Some(challenge) = challenge else {
        return ApiError::new(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "challenge must be 64 lower-case hexadecimal digits",
        )
        .into_response();
    };
    Json(crate::selfupdate::probe::restart_proof_answer(
        &challenge,
        crate::selfupdate::probe::own_restart_token(),
    ))
    .into_response()
}

/// `GET /v1/ws`: `block`, `tx`, `share`, `reorg` and `peers` events.
async fn ws(
    State(n): State<Arc<Node>>,
    client: Option<axum::extract::Extension<crate::guard::ClientKey>>,
    up: WebSocketUpgrade,
) -> Response {
    let mine = match client {
        Some(c) => match n.guard.ws_slot(c.ip) {
            Some(s) => Some(s),
            None => {
                return ApiError::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "too many subscriptions from your address",
                )
                .into_response();
            }
        },
        None => None,
    };
    let Ok(permit) = n.guard.ws.clone().try_acquire_owned() else {
        return ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "too many subscribers",
        )
        .into_response();
    };
    // Subscribers only receive; anything they send is tiny.
    up.max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |s| async move {
            ws_loop(n, s).await;
            drop(permit);
            drop(mine);
        })
}

async fn ws_loop(n: Arc<Node>, mut s: WebSocket) {
    // A subscriber that stops reading is dropped instead of holding a task forever.
    const SEND: Duration = Duration::from_secs(10);
    let mut rx = n.events.subscribe();
    let mut stop = n.stop_signal();
    let mut hello = crate::rest::info_value(&n);
    if let Some(o) = hello.as_object_mut() {
        o.insert("type".into(), json!("info"));
    }
    let first = WsMessage::Text(hello.to_string().into());
    if !matches!(tokio::time::timeout(SEND, s.send(first)).await, Ok(Ok(()))) {
        return;
    }
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(e) => {
                    let m = WsMessage::Text(e.into());
                    if !matches!(tokio::time::timeout(SEND, s.send(m)).await, Ok(Ok(()))) {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            m = s.recv() => if !matches!(m, Some(Ok(_))) { break },
            // The node stops: the subscription ends with it.
            _ = stop.changed() => break,
        }
    }
}

/// Gives every error answer the documented shape. Rejections made by the
/// framework itself (a path or query that does not parse, a body that is
/// not JSON or too large, a method that is not allowed, a timeout) arrive
/// as plain text; they leave as `{"error": {"code", "message"}}`.
async fn uniform_errors(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let resp = next.run(req).await;
    let status = resp.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return resp;
    }
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if is_json {
        return resp;
    }
    let (parts, body) = resp.into_parts();
    let text = match axum::body::to_bytes(body, 4096).await {
        Ok(b) => String::from_utf8_lossy(&b).trim().to_string(),
        Err(_) => String::new(),
    };
    let code = match status {
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed",
        StatusCode::REQUEST_TIMEOUT => "timeout",
        StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
        StatusCode::TOO_MANY_REQUESTS => "rate_limited",
        s if s.is_server_error() => "internal",
        _ => "bad_request",
    };
    let message = if text.is_empty() || status.is_server_error() {
        status
            .canonical_reason()
            .unwrap_or("request failed")
            .to_string()
    } else {
        text
    };
    let mut out = ApiError::new(status, code, message).into_response();
    for name in [header::ALLOW, header::RETRY_AFTER, header::CACHE_CONTROL] {
        if let Some(v) = parts.headers.get(&name) {
            out.headers_mut().insert(name, v.clone());
        }
    }
    out
}

/// The swap board's place in the API. The board (`/v1/swap/*`: offers,
/// inbox, trade, market, history, watch) is specified with the swap module
/// and is not part of this node yet; until it is mounted here every route
/// under it answers 501.
async fn swap_not_mounted() -> ApiError {
    ApiError::new(
        StatusCode::NOT_IMPLEMENTED,
        "not_available_in_this_mode",
        "the swap board is not part of this node yet",
    )
}

pub fn router(node: Arc<Node>, access: ApiAccess) -> Router {
    use crate::rest::*;
    let access = Arc::new(access);
    let small = DefaultBodyLimit::max(SMALL_BODY_BYTES);
    Router::new()
        // Chain
        .route("/v1/info", get(info))
        .route("/v1/supply", get(supply))
        .route("/v1/header/{id}", get(header_one))
        .route("/v1/headers", get(headers_raw))
        .route("/v1/block/{id}", get(block_one))
        .route("/v1/rawblock/{id}", get(raw_block))
        .route("/v1/blocks", get(blocks_list))
        .route("/v1/tx/{txid}", get(tx_one))
        .route("/v1/rawtx/{txid}", get(raw_tx))
        .route("/v1/txproof/{txid}", get(tx_proof))
        .route("/v1/tx", post(submit_tx))
        .route("/v1/utxo/{txid}/{index}", get(utxo_one))
        .route("/v1/mempool", get(mempool))
        .route("/v1/fee", get(fee))
        .route("/v1/filter/{id}", get(filter_one))
        .route("/v1/filters", get(filters))
        .route("/v1/mmrproof", get(mmr_proof))
        .route("/v1/flyclient", get(flyclient))
        // Addresses
        .route("/v1/address/{address}", get(address_one))
        .route("/v1/address/{address}/utxos", get(address_utxos))
        .route("/v1/address/{address}/txs", get(address_txs))
        .route("/v1/validate/{address}", get(validate_address))
        .route("/v1/richlist", get(richlist))
        .route("/v1/distribution", get(distribution))
        // Q-ID names
        .route("/v1/name/{name}", get(name_one))
        .route("/v1/name/{name}/history", get(name_history))
        .route("/v1/names", get(names_list))
        .route(
            "/v1/names/market",
            get(market_list).post(market_post).layer(small),
        )
        .route("/v1/names/sales", get(name_sales))
        // Mining
        .route("/v1/mining/template", post(mining_template).layer(small))
        .route("/v1/mining/submit", post(mining_submit).layer(small))
        .route("/v1/miner/{address}", get(miner_one))
        .route("/v1/shares", get(shares))
        // Network
        .route("/v1/peers", get(peers))
        .route("/v1/netmap", get(crate::netmap::netmap))
        .route("/v1/stats", get(stats))
        .route("/v1/health", get(crate::health::health))
        .route("/v1/ws", get(ws))
        .route("/v1/node/self", get(node_self))
        .route(
            crate::selfupdate::probe::RESTART_PROOF_PATH,
            get(restart_proof),
        )
        .route("/v1/reach", get(crate::reach::reach))
        // Swap board: the mount point (see `swap_not_mounted`).
        .route("/v1/swap", get(swap_not_mounted).post(swap_not_mounted))
        .route(
            "/v1/swap/{*rest}",
            get(swap_not_mounted).post(swap_not_mounted),
        )
        .route("/rpc", post(crate::rpc::json_rpc))
        .fallback(|| async { ApiError::not_found("no such endpoint") })
        .with_state(node.clone())
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(
            MAX_BODY_BYTES,
        ))
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .layer(axum::middleware::from_fn_with_state(
            node.clone(),
            public_mode,
        ))
        .layer(axum::middleware::from_fn_with_state(
            node.guard.clone(),
            crate::guard::limit,
        ))
        .layer(axum::middleware::from_fn_with_state(
            access.clone(),
            same_site_posts,
        ))
        .layer(axum::middleware::from_fn_with_state(
            access,
            local_only_for_local,
        ))
        .layer(axum::middleware::from_fn(uniform_errors))
        // Every answer says whether and how long it may be cached.
        .layer(axum::middleware::from_fn(crate::cache::headers))
        // Other sites may read public data, but never drive writes from a visitor's browser.
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([axum::http::Method::GET]),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_counts_as_local() {
        let none = ApiAccess::default();
        for ok in [
            "127.0.0.1",
            "127.0.0.1:42334",
            "localhost",
            "localhost:8080",
            "[::1]",
            "[::1]:42334",
        ] {
            assert!(loopback_host(&none, ok), "{ok}");
        }
        for no in ["evil.example", "127.0.0.1.evil.example", "qubiqoin.com", ""] {
            assert!(!loopback_host(&none, no), "{no}");
        }
        let named = ApiAccess {
            hosts: vec!["node.example.org".into()],
            origins: vec![],
        };
        assert!(loopback_host(&named, "node.example.org"));
        assert!(loopback_host(&named, "NODE.example.org:443"));
        assert!(loopback_origin(&none, b"http://127.0.0.1:47951"));
        assert!(!loopback_origin(&none, b"https://qubiqoin.com"));
        assert!(!loopback_origin(&none, b"http://evil.example"));
    }

    #[test]
    fn no_website_may_post_unless_the_operator_named_it() {
        let none = ApiAccess::default();
        for ok in [
            "http://127.0.0.1",
            "http://127.0.0.1:5173",
            "http://localhost:3000",
            "http://[::1]:8080",
        ] {
            assert!(origin_ok(&none, ok.as_bytes()), "{ok}");
        }
        for no in [
            "https://qubiqoin.com",
            "https://evil.example",
            "http://evil.example",
            "http://127.0.0.1.evil.example",
            "null",
            "",
        ] {
            assert!(!origin_ok(&none, no.as_bytes()), "{no}");
        }
        let named = ApiAccess {
            hosts: vec![],
            origins: vec!["https://explorer.example.org".into()],
        };
        assert!(origin_ok(&named, b"https://explorer.example.org"));
        assert!(!origin_ok(
            &named,
            b"https://explorer.example.org.evil.example"
        ));
    }

    #[test]
    fn errors_have_a_code_and_a_message() {
        let e = ApiError::not_in_this_mode();
        assert_eq!(e.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(e.body()["error"]["code"], "not_available_in_this_mode");
        assert!(e.body()["error"]["message"].is_string());
    }
}
