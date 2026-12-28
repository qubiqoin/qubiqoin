// Derived from Genoryn Krypton (apps/krypton-wallet/src/main.rs: `serve`,
// `local_only`, `check`); see NOTICE.

//! The wallet's local server: the page and its API, for the wallet's own
//! window and nothing else.
//!
//! Upstream's model is kept and its gap is closed:
//!
//! * It listens on `127.0.0.1` only, on a port the system picks.
//! * Every request must carry the `Host` of exactly this server. A page
//!   that points its own domain at 127.0.0.1 (DNS rebinding) is refused
//!   before anything else is looked at.
//! * Every request that carries an `Origin` must carry this server's own
//!   (upstream did not check it), and a browser's `Sec-Fetch-Site` must say
//!   the request comes from this page.
//! * Everything under `/api/` needs the session token in a header. The
//!   token is 256 random bits made at start, handed to the window in the
//!   URL fragment (which a browser never sends to a server) and kept by the
//!   page in memory.
//! * There is no CORS header on any answer, so no other origin can read
//!   one.
//! * The Content-Security-Policy allows this origin only: no inline script
//!   or style, no other host, no framing, no form posts, no plugins.
//!
//! Passwords and recovery phrases arrive in JSON bodies only, never in a
//! URL, and no handler hands a body to the log.

use crate::app::{App, Stage, UiCmd};
use crate::settings::{self, DnaMode};
use crate::{amount, assets, miner, qidjobs, spend, update, vault};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use qubiqoin_wallet_core::{ChainSource, RecoveryPhrase, Wallet, password};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// The header the page sends the session token in.
pub const TOKEN_HEADER: &str = "x-qbq-token";
/// What `GET /api/ping` answers: how a second start recognises a running
/// wallet.
pub const PING: &str = "qubiqoin-wallet";
/// Largest request body: a recovery phrase and a password fit many times.
const MAX_BODY: usize = 64 * 1024;

pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

type S = State<Arc<App>>;

fn err(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({"error": message.into()}))).into_response()
}

fn bad(message: impl Into<String>) -> Response {
    err(StatusCode::BAD_REQUEST, message)
}

fn ok(v: Value) -> Response {
    Json(v).into_response()
}

/// Runs `f` off the async runtime (it may read the node or the disk).
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(f).await.map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The wallet could not finish that.",
        )
    })
}

/// Constant time: the comparison does not reveal how many characters matched.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn secure(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    h.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // Never any CORS header: no other origin may read an answer.
    h.remove(header::ACCESS_CONTROL_ALLOW_ORIGIN);
    r
}

/// The rules every request passes before any handler sees it.
async fn guard(State(app): S, req: Request, next: Next) -> Response {
    let origin = app.origin.lock().clone();
    let host = origin.strip_prefix("http://").unwrap_or("");
    let headers = req.headers();
    // Exactly one Host header, and it is this server's own address.
    let mut hosts = headers.get_all(header::HOST).iter();
    let host_ok = !host.is_empty()
        && hosts
            .next()
            .is_some_and(|h| h.as_bytes() == host.as_bytes())
        && hosts.next().is_none();
    if !host_ok {
        return secure(err(StatusCode::FORBIDDEN, "not a request of this wallet"));
    }
    // A browser names the page a request comes from. It must be this page.
    let origin_ok = headers
        .get_all(header::ORIGIN)
        .iter()
        .all(|o| o.as_bytes() == origin.as_bytes());
    let site_ok = headers
        .get("sec-fetch-site")
        .is_none_or(|v| v.as_bytes() == b"same-origin" || v.as_bytes() == b"none");
    // Chrome opens the static pairing document as a cross-site navigation.
    // No cross-site API, iframe, fetch, subresource or query is admitted.
    let pairing_document = req.method() == Method::GET
        && req.uri().path() == "/chrome"
        && req.uri().query().is_none()
        && !headers.contains_key(header::ORIGIN)
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|v| v == "navigate")
        && headers
            .get("sec-fetch-dest")
            .is_some_and(|v| v == "document");
    if !origin_ok || (!site_ok && !pairing_document) {
        return secure(err(
            StatusCode::FORBIDDEN,
            "requests from other pages are refused",
        ));
    }
    if req.method() != Method::GET && req.method() != Method::POST {
        return secure(err(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"));
    }
    let path = req.uri().path();
    if path.starts_with("/api/") && path != "/api/ping" {
        let given = headers
            .get(TOKEN_HEADER)
            .map(|v| v.as_bytes())
            .unwrap_or_default();
        if !same(given, app.token.as_bytes())
            && !app.companion.lock().accept(given, path, req.method())
        {
            return secure(err(StatusCode::UNAUTHORIZED, "missing session token"));
        }
        // The token belongs in the header. A request that also carries it in
        // its address would leave it in places addresses end up in.
        if req.uri().query().is_some_and(|q| {
            q.contains(&app.token) || std::str::from_utf8(given).is_ok_and(|t| q.contains(t))
        }) {
            return secure(bad("the session token must not be part of an address"));
        }
        if req.method() == Method::POST {
            let json = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with("application/json"));
            if !json {
                return secure(err(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "requests carry JSON",
                ));
            }
            // A request the page sends because a person did something.
            // Bitcoin balance polling must never postpone idle lock.
            if same(given, app.token.as_bytes())
                && !matches!(
                    path,
                    "/api/bitcoin/status"
                        | "/api/bitcoin/account-poll"
                        | "/api/market/feed"
                        | "/api/market/fx"
                        | "/api/market/identity"
                        | "/api/market/presence"
                        | "/api/market/funding"
                )
                && (path != "/api/activity" || headers.contains_key("x-qbq-input"))
            {
                app.touch();
            }
        }
    }
    secure(next.run(req).await)
}

/// Development builds only: the page's own files (`ui/`) read from a
/// directory, so they can be edited without building again. A release build
/// serves the embedded files and nothing else.
#[cfg(debug_assertions)]
fn dev_file(path: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("QUBIQOIN_WALLET_DEV_UI_DIR")?;
    let name = path.strip_prefix("ui/")?;
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    std::fs::read(std::path::Path::new(&dir).join(name)).ok()
}

async fn index(State(app): S, uri: axum::http::Uri) -> Response {
    #[cfg(debug_assertions)]
    let dev = dev_file("ui/index.html");
    #[cfg(not(debug_assertions))]
    let dev: Option<Vec<u8>> = None;
    let bytes = dev.as_deref().unwrap_or_else(|| assets::index());
    let content_type = [(header::CONTENT_TYPE, "text/html; charset=utf-8")];
    // Only fixed theme literals reach the HTML. The read-only browser
    // companion has its own preference and never writes desktop settings.
    if uri.path() == "/"
        && let Some(light) = app.settings.lock().light_theme
    {
        let attribute = if light {
            r#"data-wallet-theme="light" data-theme="light""#
        } else {
            r#"data-wallet-theme="dark" data-theme="dark""#
        };
        let page = String::from_utf8_lossy(bytes).replacen(r#"data-theme="dark""#, attribute, 1);
        return (content_type, page).into_response();
    }
    (
        content_type,
        dev.map_or_else(
            || axum::body::Body::from(assets::index()),
            axum::body::Body::from,
        ),
    )
        .into_response()
}

async fn asset(req: Request) -> Response {
    let path = req.uri().path().trim_start_matches('/');
    #[cfg(debug_assertions)]
    if let Some(bytes) = dev_file(path) {
        return ([(header::CONTENT_TYPE, assets::content_type(path))], bytes).into_response();
    }
    match assets::get(path) {
        Some((bytes, ct)) => ([(header::CONTENT_TYPE, ct)], bytes).into_response(),
        None => err(StatusCode::NOT_FOUND, "not found"),
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// Tone, short word and sentence for the network state the DNA reports
/// (`/v1/node/self`, `state`).
fn net_state_text(
    state: &str,
    inbound: u64,
    outbound: u64,
) -> (&'static str, &'static str, String) {
    let n = inbound + outbound;
    match state {
        "Connected" => (
            "ok",
            "Connected",
            format!("Connected: {n} DNA connected ({outbound} outgoing, {inbound} incoming)."),
        ),
        // Fewer outgoing connections than a DNA aims for. In a young network
        // that is the normal case: few DNAs accept connections yet (most run
        // at home, behind a router), so a new DNA often has only the seed
        // node. Nothing is wrong, and nothing is less verified.
        "Degraded" => (
            "info",
            "Connected, looking for more",
            format!(
                "Connected to {n} DNA and looking for more. That is normal while the network is \
                 young: few DNAs accept connections yet, most run at home behind a router. Your \
                 DNA checks every block itself."
            ),
        ),
        "Bootstrapping" => (
            "info",
            "Connecting",
            "Searching for peers: no other DNA found yet.".into(),
        ),
        "Isolated" => (
            "warn",
            "No connection",
            "Every peer was lost. Searching for peers again.".into(),
        ),
        "PartitionSuspected" => (
            "bad",
            "Possibly cut off",
            "Your DNA suspects it is cut off from part of the network: the chain has not advanced for longer than normal. It is looking for new peers.".into(),
        ),
        _ => (
            "info",
            "Connecting",
            "The state of the network connection is not known yet.".into(),
        ),
    }
}

#[cfg(test)]
mod net_state_tests {
    use super::net_state_text;

    /// One outgoing connection, to the seed node, is how a new DNA starts on
    /// a young network: said calmly, as information, not as a warning.
    #[test]
    fn few_connections_are_explained_calmly() {
        let (tone, word, text) = net_state_text("Degraded", 0, 1);
        assert_eq!((tone, word), ("info", "Connected, looking for more"));
        assert!(
            text.starts_with("Connected to 1 DNA and looking for more."),
            "{text}"
        );
        for words in ["normal", "behind a router", "checks every block itself"] {
            assert!(text.contains(words), "{words}: {text}");
        }
        assert_eq!(net_state_text("Connected", 2, 8).0, "ok");
        assert_eq!(net_state_text("PartitionSuspected", 0, 3).0, "bad");
        assert_eq!(net_state_text("", 0, 0).1, "Connecting");
    }
}

fn chain_json(app: &App) -> Value {
    let c = app.chain.lock().clone();
    let (mode, pending) = {
        let s = app.settings.lock();
        (s.dna_mode, s.dna_setup_pending)
    };
    let full = mode == DnaMode::Full;
    let dna = app.dna.view();
    let info = &c.info;
    let node_height = info["height"].as_u64();
    let best = info["best_peer_height"].as_u64().unwrap_or(0);
    // The height shown is the one whose headers this wallet verified itself,
    // in both modes; in Full DNA the node has also validated every block.
    let height = c.verified_height;
    // The wallet's own DNA is still downloading and validating blocks.
    let dna_behind = full && node_height.is_some_and(|h| h < best);
    let (have, want) = if dna_behind {
        (node_height.unwrap_or(0), best)
    } else {
        (c.verified_height.unwrap_or(0), node_height.unwrap_or(0))
    };
    let progress = match c.stage {
        Stage::VerifyingHeaders => (want > 0).then(|| (have as f64 / want as f64).clamp(0.0, 1.0)),
        _ => None,
    };
    let stage_text = match (c.stage, full) {
        (Stage::Off, _) if !app.launched => "The QUBIQOIN Network has not launched yet".to_string(),
        (Stage::Off, _) if pending => "Choose how to connect".to_string(),
        (Stage::Off, _) => "Light DNA has no node to read from".to_string(),
        (Stage::StartingDna, _) => "Starting the DNA".to_string(),
        (Stage::CheckingNetwork, _) => "Checking the network".to_string(),
        (Stage::VerifyingHeaders, _) if dna_behind => {
            format!("Verifying blocks: {have} of {want}")
        }
        (Stage::VerifyingHeaders, _) => format!("Verifying headers: {have} of {want}"),
        (Stage::Ready, _) => "Ready".to_string(),
        (Stage::Failed, true) => "The DNA is not running".to_string(),
        (Stage::Failed, false) => "The node does not answer".to_string(),
    };
    let verification = if full {
        match c.stage {
            Stage::Ready => json!({
                "level": "full",
                "title": "Your DNA has verified every block itself",
                "text": "This wallet reads from its own DNA on this computer. Every block, transaction and signature up to the height shown was checked by that DNA against the consensus rules, and the wallet checked every header again itself. Nobody is trusted.",
            }),
            Stage::VerifyingHeaders => json!({
                "level": "full_syncing",
                "title": "Your DNA is still verifying the chain",
                "text": format!(
                    "{}: {have} of {want}. Balances are as of the block that has been reached.",
                    if dna_behind { "Blocks verified by your DNA" } else { "Headers checked by the wallet" },
                ),
            }),
            _ => json!({
                "level": "none",
                "title": "Not connected",
                "text": "The wallet is not reading from a node now, so nothing new is verified. Balances shown are from the last verified block.",
            }),
        }
    } else if c.reachable {
        json!({
            "level": "light",
            "title": "Light: headers and proofs verified; trusting a node for availability",
            "text": "This wallet checks the proof of work, difficulty and linkage of every header itself, from the genesis block, and checks every filter, block and payout it uses against those headers. It does not validate every transaction of every block: for that it relies on the proof of work. The node can withhold data, but it cannot make the wallet see a payment that is not in the chain.",
        })
    } else {
        json!({
            "level": "none",
            "title": "Not connected",
            "text": "The Light DNA node does not answer. Balances shown are from the last verified block.",
        })
    };
    let connection = if !app.launched {
        json!({"tone": "info", "text": "The network has not launched."})
    } else if full {
        use crate::dna::DnaPhase;
        match dna.phase {
            DnaPhase::Off => json!({"tone": "info", "text": "Your DNA is off."}),
            DnaPhase::Starting => json!({"tone": "info", "text": "Starting your DNA."}),
            DnaPhase::Failed => {
                json!({"tone": "bad", "text": dna.problem.clone().unwrap_or_default()})
            }
            DnaPhase::Restarting => json!({
                "tone": "warn",
                "text": format!(
                    "Your DNA stopped and is started again in {} s (attempt {}).",
                    dna.restart_in_secs.unwrap_or(0),
                    dna.quick_exits + 1
                ),
            }),
            DnaPhase::Running if !c.reachable => json!({
                "tone": "warn",
                "text": format!("Reconnecting to your DNA (attempt {}).", c.failures.max(1)),
            }),
            DnaPhase::Running => {
                let (tone, word, text) = net_state_text(
                    c.node_self["state"].as_str().unwrap_or(""),
                    c.node_self["inbound"].as_u64().unwrap_or(0),
                    c.node_self["outbound"].as_u64().unwrap_or(0),
                );
                json!({"tone": tone, "word": word, "text": text})
            }
        }
    } else if c.reachable {
        json!({"tone": "ok", "text": "Connected to the Light DNA node."})
    } else if c.stage == Stage::Off {
        json!({"tone": "warn", "text": "Light DNA has no node to read from. Add one below."})
    } else {
        json!({
            "tone": "warn",
            "text": format!("Reconnecting to the node (attempt {}).", c.failures.max(1)),
        })
    };
    json!({
        "mode": mode.as_str(),
        "stage": c.stage.word(),
        "stage_text": stage_text,
        "progress": progress,
        "reachable": c.reachable,
        "error": c.error,
        "attempts": c.failures,
        "height": height,
        "node_height": node_height,
        "best_peer_height": best,
        "synced": c.stage == Stage::Ready,
        "peers": info["peers"].as_u64(),
        "difficulty": info["difficulty"].as_str().map(|s| crate::chain::clean_text(s, 60)),
        "hashrate": info["hashrate"].as_f64(),
        "block_time_avg": info["block_time_avg"].as_f64(),
        "block_time_window": info["block_time_window"].as_u64(),
        "mempool_count": info["mempool"]["count"].as_u64(),
        "subsidy": info["subsidy"].as_u64(),
        "issued": info["issued"].as_u64(),
        "pool": info["pool"].as_u64(),
        "qid_open_height": info["qid_open_height"].as_u64(),
        "node_version": info["version"].as_str().map(|s| crate::chain::clean_text(s, 60)),
        "verification": verification,
        "connection": connection,
        "node_label": if full { Value::Null } else { json!(c.node_label) },
        "free_disk": c.free_disk,
        "storage_bytes": c.storage_bytes,
        "low_disk": c.free_disk.is_some_and(|f| f < settings::LOW_DISK_BYTES),
        "dna": {
            "phase": dna.phase,
            "pid": dna.pid,
            "uptime_secs": dna.uptime_secs,
            "problem": dna.problem,
            "listening": c.node_self["listening"].as_bool(),
            "listen_port": c.node_self["listen_port"].as_u64(),
            "inbound": c.node_self["inbound"].as_u64(),
            "outbound": c.node_self["outbound"].as_u64(),
            "store_mode": c.node_self["mode"].as_str(),
            "portmap": c.node_self["portmap"],
            "known_peers": c.node_self["peer_book"]["tried"].as_u64().unwrap_or(0)
                + c.node_self["peer_book"]["new"].as_u64().unwrap_or(0),
            "net_state": c.node_self["state"].as_str(),
        },
    })
}

fn settings_json(app: &App) -> Value {
    let s = app.settings.lock().clone();
    json!({
        "dna_mode": s.dna_mode.as_str(),
        "dna_setup_pending": s.dna_setup_pending,
        "suggested_light_node": (app.network == qubiqoin_core::Network::Mainnet).then_some(settings::MAINNET_LIGHT_NODE),
        "uses_project_node": s.uses_project_node(),
        "seed_peers": app.network.params().seeds,
        "light_nodes": s.light_nodes,
        "first_run_done": s.first_run_done,
        "allow_inbound": s.allow_inbound,
        "upnp": s.upnp,
        "manual_peers": s.manual_peers,
        "mining": {
            "backend": s.mining.backend,
            "max_cpu": s.mining.max_cpu,
            "threads": s.mining.threads,
            "resume": s.mining.resume,
        },
        "auto_update": s.auto_update,
        "sounds": s.sounds,
        "hide_header_balance": s.hide_header_balance,
        "update_check_minutes": s.update_check_minutes,
        "update_check_choices": settings::UPDATE_CHECK_CHOICES,
        "auto_lock_minutes": s.auto_lock_minutes,
        "auto_lock_choices": settings::AUTO_LOCK_CHOICES,
        "auto_lock_options": settings::AUTO_LOCK_CHOICES
            .iter()
            .map(|m| json!({"minutes": m, "label": settings::auto_lock_label(*m)}))
            .collect::<Vec<_>>(),
        "auto_lock_label": settings::auto_lock_label(s.auto_lock_minutes),
        "auto_lock_sentence": settings::auto_lock_sentence(s.auto_lock_minutes),
        "auto_lock_never": s.auto_lock_minutes == settings::AUTO_LOCK_NEVER,
        "measured_sign_secs": s.measured_sign_secs,
        "light_node_example": format!(
            "http://127.0.0.1:{} for a node on this computer, or https://node.example.org",
            app.network.params().api_port
        ),
    })
}

/// The wallets of this network for the page, and the sum of the unlocked
/// ones. A locked wallet carries no amount: its file is encrypted, and the
/// wallet does not keep a copy of its balance anywhere (`balance: null`).
fn wallets_json(app: &App) -> (Vec<Value>, Option<String>, Value) {
    let entries = {
        let v = app.vault.lock();
        (v.registry.wallets.clone(), v.registry.active.clone())
    };
    let (entries, active) = entries;
    let miner_address = app
        .miner
        .is_running()
        .then(|| app.miner.view().address)
        .filter(|a| !a.is_empty());
    let mut sum = [0u64; 4];
    let mut unlocked_count = 0usize;
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            let (balance, height) = app.balance_by_id(&e.id).unzip();
            if let Some(b) = &balance {
                unlocked_count += 1;
                for (i, k) in ["confirmed", "pending", "available", "total"]
                    .iter()
                    .enumerate()
                {
                    sum[i] = sum[i].saturating_add(b[k].as_u64().unwrap_or(0));
                }
            }
            json!({
                "id": e.id,
                "name": e.name,
                "backup_confirmed": e.backup_confirmed,
                "active": Some(&e.id) == active.as_ref(),
                "has_mining_address": e.mining_address.is_some(),
                "unlocked": balance.is_some(),
                "balance": balance,
                "height": height.flatten(),
                "locks_in_secs": app.locks_in_of(&e.id),
                "miner_pays": miner_address.is_some() && e.mining_address == miner_address,
            })
        })
        .collect();
    let totals = json!({
        "wallets": entries.len(),
        "unlocked": unlocked_count,
        "locked": entries.len() - unlocked_count,
        "confirmed": sum[0],
        "pending": sum[1],
        "available": sum[2],
        "total": sum[3],
        "max_unlocked": crate::app::MAX_UNLOCKED,
    });
    (list, active, totals)
}

pub fn state_json(app: &App) -> Value {
    let (wallets, active, totals) = wallets_json(app);
    let mut snapshot = app.snapshot.lock().clone();
    if let Some(w) = &mut snapshot {
        let enabled = app.network == qubiqoin_core::Network::Mainnet
            && !app.opts.fixture
            && w["id"]
                .as_str()
                .is_some_and(|id| app.settings.lock().bitcoin_live.contains(id));
        w["bitcoin_live"] = json!(enabled);
    }
    let chain = chain_json(app);
    let sync_error = app.sync_error.lock().clone();
    // A previous observation of a parent expires when the source goes
    // away. Keep its value in the wallet, never in the next payment.
    if (chain["stage"] != "ready" || sync_error.is_some())
        && let Some(w) = &mut snapshot
    {
        let balance = &mut w["balance"];
        balance["spendable"] = balance["available"].clone();
        balance["eligible_change"] = json!(0);
        if let Some(coins) = w["coins"].as_array_mut() {
            for coin in coins.iter_mut().filter(|c| c["confirmed"] == false) {
                coin["spendable"] = json!(false);
            }
        }
    }
    let unlocked = snapshot.is_some();
    let params = app.network.params();
    let update_state = app.update.lock().clone();
    let automatic = app.settings.lock().auto_update;
    let screen = update::screen(&update_state, automatic);
    let jobs = match (&active, unlocked) {
        (Some(id), _) => qidjobs::views(app, id, snapshot.as_ref()),
        _ => Vec::new(),
    };
    // The plan under review, or the one that is being signed right now.
    let plan = app
        .plan
        .lock()
        .as_ref()
        .map(|p| p.summary.clone())
        .or_else(|| app.signing.summary());
    json!({
        "app": {
            "name": "QBQ Wallet",
            "version": env!("CARGO_PKG_VERSION"),
            "network": app.network.as_str(),
            "network_name": params.name,
            "ticker": "QBQ",
            "launched": app.launched,
            "devnet": app.devnet(),
            "fixture": app.opts.fixture,
            "headless": app.opts.headless,
            "has_public_explorer": app.network == qubiqoin_core::Network::Mainnet && app.launched,
            "explorer_base": "https://qubiqoin.com/explorer/#/",
            "data_dir": crate::settings::shown_path(&app.dir, crate::settings::home_dir().as_deref()),
            "address_prefix": params.address_hrp,
            "signature_profile": "PQ-DUAL-v1",
        },
        "wallets": wallets,
        "wallet_totals": totals,
        "active": active,
        "unlocked": unlocked,
        "wallet": snapshot,
        "chain": chain,
        "miner": app.miner.view(),
        "miner_account": app.miner_account.lock().clone(),
        "signing": app.signing.view(),
        "plan": plan,
        "qid_jobs": jobs,
        "update": {"state": update_state, "screen": screen},
        "settings": settings_json(app),
        "sync_error": sync_error,
        "locks_in_secs": app.locks_in(),
    })
}

async fn state(State(app): S, headers: axum::http::HeaderMap) -> Response {
    let given = headers
        .get(TOKEN_HEADER)
        .map(|h| h.as_bytes())
        .unwrap_or_default();
    let mut data = state_json(&app);
    if !same(given, app.token.as_bytes()) {
        // A wallet switch can revoke the grant during snapshot creation.
        if !app
            .companion
            .lock()
            .accept(given, "/api/state", &Method::GET)
        {
            return err(StatusCode::UNAUTHORIZED, "Session ended.");
        }
        data["app"]["data_dir"] = json!("");
        // Let the browser open a documented project link directly on a
        // user gesture. The companion cannot ask the desktop to launch it.
        for target in [
            "website",
            "news",
            "developers",
            "chrome",
            "docs",
            "security",
            "source",
            "releases",
            "download",
            "explorer",
        ] {
            if let Some(url) = link_for(&app, target, "") {
                data["links"][target] = json!(url);
            }
        }
        data["settings"]["manual_peers"] = json!([]);
        data["settings"]["light_nodes"] = json!([]);
        data["plan"] = Value::Null;
        data["qid_jobs"] = json!([]);
        data["miner_account"] = Value::Null;
        if let Some(wallets) = data["wallets"].as_array_mut() {
            wallets.retain(|wallet| wallet["active"] == true);
        }
        let mut totals = data["wallets"][0]["balance"].clone();
        if !totals.is_object() {
            return err(StatusCode::UNAUTHORIZED, "Unlock the wallet first.");
        }
        totals["wallets"] = json!(1);
        totals["unlocked"] = json!(1);
        totals["locked"] = json!(0);
        totals["max_unlocked"] = json!(1);
        data["wallet_totals"] = totals;
    }
    ok(data)
}

async fn activity() -> Response {
    ok(json!({"ok": true}))
}

async fn quit(State(app): S) -> Response {
    app.quit.notify_one();
    ok(json!({"ok": true}))
}

// ---------------------------------------------------------------------------
// Links and the network choice
// ---------------------------------------------------------------------------

/// The address a link of the page may open in the system browser. The page
/// never passes an address: it names a target of this list, and only a
/// 64-character hexadecimal id, a height or a valid name becomes part of it.
pub fn link_for(app: &App, target: &str, id: &str) -> Option<String> {
    let hex64 = id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit());
    let explorer = app.network == qubiqoin_core::Network::Mainnet && app.launched;
    Some(match target {
        "website" => "https://qubiqoin.com/".into(),
        "news" => "https://qubiqoin.com/news/".into(),
        "developers" => "https://qubiqoin.org/developers/".into(),
        "chrome" => "https://qubiqoin.org/chrome/".into(),
        "echange" => "https://qubiqoin.com/echange/".into(),
        "docs" => "https://qubiqoin.org/docs/".into(),
        "download" => "https://qubiqoin.org/download/".into(),
        "security" => "https://qubiqoin.org/security/".into(),
        "source" => "https://github.com/qubiqoin/qubiqoin".into(),
        "releases" => "https://github.com/qubiqoin/qubiqoin/releases".into(),
        "explorer" if explorer => "https://qubiqoin.com/explorer/".into(),
        "explorer-tx" if explorer && hex64 => format!(
            "https://qubiqoin.com/explorer/#/tx/{}",
            id.to_ascii_lowercase()
        ),
        "explorer-block"
            if explorer
                && !id.is_empty()
                && id.len() <= 12
                && id.bytes().all(|c| c.is_ascii_digit()) =>
        {
            format!("https://qubiqoin.com/explorer/#/block/{id}")
        }
        "explorer-name" if explorer && qubiqoin_core::names::is_valid_name(id.as_bytes()) => {
            format!("https://qubiqoin.com/explorer/#/name/{id}")
        }
        "release" => match &*app.update.lock() {
            update::UpdateState::Available { release_page, .. }
            | update::UpdateState::Ready { release_page, .. }
                if project_link(release_page) =>
            {
                release_page.clone()
            }
            _ => return None,
        },
        _ => return None,
    })
}

/// Links the wallet may hand to the system browser: QUBIQOIN's own sites
/// and its repository, nothing else.
pub fn project_link(url: &str) -> bool {
    let Some(path) = url.strip_prefix("https://") else {
        return false;
    };
    let allowed = ["qubiqoin.com/", "qubiqoin.org/", "github.com/qubiqoin/"]
        .iter()
        .any(|p| path.starts_with(p));
    allowed
        && url
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~:/?#=+".contains(&c))
        // No dot segments or empty segments: `github.com/qubiqoin/../x` is
        // another repository.
        && !path.split(['/', '?', '#']).any(|seg| seg == ".." || seg == ".")
        && !path.contains("//")
}

pub fn open_browser(url: &str) {
    if !project_link(url) {
        return;
    }
    #[cfg(windows)]
    let _ = crate::proc::hidden(
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]),
    )
    .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

#[derive(Deserialize)]
struct OpenReq {
    target: String,
    #[serde(default)]
    id: String,
}

async fn open_link(State(app): S, Json(r): Json<OpenReq>) -> Response {
    let Some(url) = link_for(&app, &r.target, &r.id) else {
        return bad("unknown link");
    };
    // Without a window (tests, scripts) nothing is opened.
    let opened = !app.opts.headless;
    if opened {
        open_browser(&url);
    }
    ok(json!({"ok": true, "url": url, "opened": opened}))
}

#[derive(Deserialize)]
struct NetworkReq {
    network: String,
}

async fn set_network(State(app): S, Json(r): Json<NetworkReq>) -> Response {
    let Some(network) = qubiqoin_core::Network::parse(&r.network) else {
        return bad("unknown network");
    };
    if network == qubiqoin_core::Network::Testnet {
        return bad("The test network has no public seed yet: choose mainnet or devnet.");
    }
    let base = settings::BaseSettings {
        network: network.as_str().into(),
    };
    if let Err(e) = settings::save_base(&app.opts.base_dir, &base) {
        return bad(format!("The choice could not be saved: {e}"));
    }
    app.log
        .line("network_chosen", &[("network", &network.as_str())]);
    if network == app.network {
        return ok(json!({"ok": true, "restart": false}));
    }
    // With a window the wallet starts again on the chosen network by
    // itself; without one (scripts) the caller starts it again.
    let relaunch = !app.opts.headless && crate::relaunch(&app, network);
    if relaunch {
        app.quit.notify_one();
    }
    ok(json!({"ok": true, "restart": true, "relaunched": relaunch}))
}

// ---------------------------------------------------------------------------
// Wallets
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct PasswordReq {
    password: String,
}

async fn password_strength(Json(r): Json<PasswordReq>) -> Response {
    let s = password::strength(&r.password);
    ok(json!({"bits": s.bits, "ok": s.ok, "hint": s.hint}))
}

#[derive(Deserialize)]
struct PhraseReq {
    phrase: String,
}

/// Checks a typed recovery phrase position by position. The answer names
/// the position of a problem, never a word.
async fn phrase_check(Json(r): Json<PhraseReq>) -> Response {
    let words = r.phrase.split_whitespace().count();
    let answer = match RecoveryPhrase::parse(&r.phrase) {
        Ok(_) => json!({"ok": true, "words": words}),
        Err(e) => {
            use qubiqoin_wallet_core::PhraseError as P;
            let position = match e {
                P::NonAscii { position }
                | P::MissingSuffix { position }
                | P::UnknownWord { position }
                | P::BadSuffix { position }
                | P::Position { position } => Some(position),
                _ => None,
            };
            let mut message = e.to_string();
            if let Some(f) = message.get(..1) {
                message = format!("{}{}.", f.to_uppercase(), &message[1..]);
            }
            json!({"ok": false, "words": words, "position": position, "message": message})
        }
    };
    ok(answer)
}

#[derive(Deserialize)]
struct CreateReq {
    name: String,
    password: String,
}

fn tokens_of(app: &App, phrase: &RecoveryPhrase) -> Vec<String> {
    if app.opts.fixture {
        // Screenshot fixture mode: sample words, never the real phrase.
        return vault::fixture_tokens();
    }
    phrase.tokens().iter().map(|t| t.to_string()).collect()
}

fn refuse_unlaunched(app: &App) -> Option<Response> {
    (!app.launched).then(|| {
        bad("The QUBIQOIN Network has not launched yet. There is no chain a wallet could be for.")
    })
}

/// Checked before a wallet is opened, switched to or removed: none of that
/// begins while an update is being installed.
fn not_updating(app: &App) -> Result<(), String> {
    if app.updating.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("The wallet is installing an update and restarts in a moment.".into());
    }
    Ok(())
}

/// A new wallet is unlocked as well: refused before its file is written
/// when as many as allowed are unlocked already.
fn room_for_another(app: &App) -> Result<(), String> {
    not_updating(app)?;
    if app.unlocked_ids().len() >= crate::app::MAX_UNLOCKED {
        return Err(format!(
            "At most {} wallets can be unlocked at the same time. Lock one first.",
            crate::app::MAX_UNLOCKED
        ));
    }
    Ok(())
}

async fn wallet_create(State(app): S, Json(r): Json<CreateReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let strength = password::strength(&r.password);
    if !strength.ok {
        return bad(strength.hint);
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        if a.signing.is_active() {
            return Err("The wallet is signing. Wait for it to finish.".into());
        }
        room_for_another(&a)?;
        // A new wallet has no history: it scans from the current height.
        let birthday = a.chain.lock().info["height"].as_u64().unwrap_or(0);
        let phrase = RecoveryPhrase::generate().map_err(|e| e.to_string())?;
        let (entry, wallet) = a
            .vault
            .lock()
            .add(a.network, &r.name, &phrase, &r.password, birthday, false)
            .map_err(|e| e.to_string())?;
        // The wallet that was open stays unlocked, no longer active.
        a.open_wallet(&entry.id, wallet)?;
        a.log.line("wallet_created", &[("wallet", &entry.id)]);
        Ok(json!({
            "id": entry.id,
            "name": entry.name,
            "tokens": tokens_of(&a, &phrase),
            "fixture": a.opts.fixture,
        }))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct RestoreReq {
    name: String,
    password: String,
    phrase: String,
    #[serde(default)]
    birthday: u64,
}

async fn wallet_restore(State(app): S, Json(r): Json<RestoreReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let strength = password::strength(&r.password);
    if !strength.ok {
        return bad(strength.hint);
    }
    let phrase = match RecoveryPhrase::parse(&r.phrase) {
        Ok(p) => p,
        // The error names a position, never a word.
        Err(e) => return bad(format!("Recovery phrase: {e}.")),
    };
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        if a.signing.is_active() {
            return Err("The wallet is signing. Wait for it to finish.".into());
        }
        room_for_another(&a)?;
        // Whoever restores has the phrase: its backup exists.
        let (entry, wallet) = a
            .vault
            .lock()
            .add(a.network, &r.name, &phrase, &r.password, r.birthday, true)
            .map_err(|e| e.to_string())?;
        a.open_wallet(&entry.id, wallet)?;
        a.log.line("wallet_restored", &[("wallet", &entry.id)]);
        Ok(json!({"id": entry.id, "name": entry.name}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

/// Which words the owner is asked to type back: four positions, chosen
/// here, different every time.
async fn backup_quiz(State(app): S) -> Response {
    let Some(id) = app
        .snapshot
        .lock()
        .as_ref()
        .and_then(|s| s["id"].as_str().map(str::to_string))
    else {
        return err(StatusCode::LOCKED, "Unlock the wallet first.");
    };
    let mut positions: Vec<usize> = Vec::new();
    while positions.len() < 4 {
        let p = 1 + (rand::random::<u32>() as usize) % qubiqoin_wallet_core::keys::PHRASE_WORDS;
        if !positions.contains(&p) {
            positions.push(p);
        }
    }
    positions.sort_unstable();
    *app.quiz.lock() = Some((id, positions.clone()));
    ok(json!({"positions": positions}))
}

#[derive(Deserialize)]
struct Answer {
    position: usize,
    token: String,
}

#[derive(Deserialize)]
struct ConfirmReq {
    answers: Vec<Answer>,
}

async fn confirm_backup(State(app): S, Json(r): Json<ConfirmReq>) -> Response {
    let Some((quiz_id, positions)) = app.quiz.lock().clone() else {
        return bad("Ask for the words to confirm first.");
    };
    let a = app.clone();
    let result = blocking(move || -> Result<Value, (StatusCode, String)> {
        let guard = a.session.try_lock_for(Duration::from_secs(5)).ok_or((
            StatusCode::CONFLICT,
            "The wallet is busy. Try again in a moment.".to_string(),
        ))?;
        let Some(session) = guard.as_ref() else {
            return Err((StatusCode::LOCKED, "Unlock the wallet first.".into()));
        };
        if session.id != quiz_id {
            return Err((
                StatusCode::BAD_REQUEST,
                "These words were asked for another wallet.".into(),
            ));
        }
        let tokens: Vec<String> = if a.opts.fixture {
            vault::fixture_tokens()
        } else {
            session
                .wallet
                .recovery_phrase()
                .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?
                .tokens()
                .iter()
                .map(|t| t.to_string())
                .collect()
        };
        let mut wrong = Vec::new();
        for p in &positions {
            let given = r
                .answers
                .iter()
                .find(|x| x.position == *p)
                .map(|x| x.token.trim().to_ascii_lowercase());
            let expect = tokens.get(p - 1).map(|t| t.to_ascii_lowercase());
            if given.is_none() || given != expect {
                wrong.push(*p);
            }
        }
        if !wrong.is_empty() {
            // Positions only: the answer never repeats a word.
            return Ok(json!({"ok": false, "wrong": wrong}));
        }
        let id = session.id.clone();
        drop(guard);
        {
            let mut v = a.vault.lock();
            if let Some(e) = v.entry_mut(&id) {
                e.backup_confirmed = true;
            }
            let _ = v.save();
        }
        if let Some(s) = a.snapshot.lock().as_mut()
            && let Some(o) = s.as_object_mut()
        {
            o.insert("backup_confirmed".into(), json!(true));
        }
        *a.quiz.lock() = None;
        a.log.line("backup_confirmed", &[("wallet", &id)]);
        Ok(json!({"ok": true}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct UnlockReq {
    id: String,
    password: String,
}

async fn unlock(State(app): S, Json(r): Json<UnlockReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        let Some(path) = a.vault.lock().path_of(&r.id) else {
            return Err("No such wallet.".into());
        };
        if a.signing.is_active() {
            return Err("The wallet is signing. Wait for it to finish.".into());
        }
        not_updating(&a)?;
        if a.is_unlocked(&r.id) {
            // Unlocked already (in another part of the page): it becomes
            // the active one; the copy in memory is the current one.
            a.activate(&r.id)?;
            return Ok(json!({"ok": true}));
        }
        if a.unlocked_ids().len() >= crate::app::MAX_UNLOCKED {
            room_for_another(&a)?;
        }
        match Wallet::open(&path, &r.password, None) {
            Ok(wallet) => {
                // Every other unlocked wallet stays as it is.
                a.open_wallet(&r.id, wallet)?;
                a.log.line("wallet_unlocked", &[("wallet", &r.id)]);
                Ok(json!({"ok": true}))
            }
            Err(e) => {
                // Guessing through this door is slow.
                std::thread::sleep(Duration::from_millis(700));
                a.log.line("unlock_failed", &[("wallet", &r.id)]);
                Err(match e {
                    qubiqoin_wallet_core::WalletError::Unlock => {
                        "Wrong password, or the wallet file is damaged.".into()
                    }
                    other => format!("The wallet could not be opened: {other}."),
                })
            }
        }
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize, Default)]
struct LockReq {
    /// The wallet to lock; the active one when not given.
    #[serde(default)]
    id: Option<String>,
    /// Every unlocked wallet.
    #[serde(default)]
    all: bool,
}

/// Locks the active wallet, one named wallet, or all of them. Locking one
/// never touches another.
async fn lock(State(app): S, Json(r): Json<LockReq>) -> Response {
    let a = app.clone();
    match blocking(move || -> Result<Value, (StatusCode, String)> {
        let signing = a.signing.is_active();
        if r.all {
            let locked = a.lock_all("by hand");
            let left = a.unlocked_ids().len();
            if left > 0 {
                return Err((
                    StatusCode::CONFLICT,
                    format!("{locked} locked; {left} could not be locked now because it is busy (signing or catching up). Try again in a moment."),
                ));
            }
            return Ok(json!({"ok": true, "locked": locked}));
        }
        let id = match r.id {
            Some(id) => id,
            None => match a.active_id() {
                Some(id) => id,
                None => return Ok(json!({"ok": true, "locked": 0})),
            },
        };
        if !a.is_unlocked(&id) {
            return Ok(json!({"ok": true, "locked": 0}));
        }
        if signing && a.active_id().as_deref() == Some(id.as_str()) {
            return Err((
                StatusCode::CONFLICT,
                "The wallet is signing a transaction. Stop the signing first, or wait for it."
                    .into(),
            ));
        }
        if a.lock_one(&id, "by hand") {
            Ok(json!({"ok": true, "locked": 1}))
        } else {
            Err((
                StatusCode::CONFLICT,
                "The wallet is busy right now and was not locked. Try again in a moment.".into(),
            ))
        }
    })
    .await
    {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct UseReq {
    id: String,
}

/// Makes another wallet the active one: one click. An unlocked wallet
/// becomes active at once and the one that was active stays unlocked; a
/// locked one is selected and asks for its own password.
async fn wallet_use(State(app): S, Json(r): Json<UseReq>) -> Response {
    let a = app.clone();
    match blocking(move || -> Result<Value, String> {
        not_updating(&a)?;
        a.activate(&r.id)?;
        Ok(json!({"ok": true, "unlocked": a.is_unlocked(&r.id)}))
    })
    .await
    {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct DeleteReq {
    id: String,
    /// The wallet's name as the owner typed it.
    #[serde(default)]
    typed_name: String,
    /// Needed when the wallet is locked.
    #[serde(default)]
    password: String,
    /// Delete the files for good instead of moving them to the Recycle Bin.
    #[serde(default)]
    permanent: bool,
    /// The owner read that this cannot be undone.
    #[serde(default)]
    confirm_permanent: bool,
    /// The owner read that the backup of the recovery phrase was never
    /// confirmed, and that without the phrase the coins are lost.
    #[serde(default)]
    confirm_no_backup: bool,
}

/// Removes a wallet from this computer, after every confirmation the page
/// asks for has been given here as well: the name typed exactly, the wallet
/// unlocked or its password, an unconfirmed backup acknowledged, and for a
/// deletion for good, that too. By default the files go to the Recycle Bin.
async fn wallet_delete(State(app): S, Json(r): Json<DeleteReq>) -> Response {
    let a = app.clone();
    let result = blocking(move || -> Result<Value, (StatusCode, String)> {
        not_updating(&a).map_err(|e| (StatusCode::CONFLICT, e))?;
        let Some(entry) = a.vault.lock().entry(&r.id).cloned() else {
            return Err(b400("No such wallet."));
        };
        if r.typed_name.trim() != entry.name {
            return Err(b400(
                "Type the name of the wallet exactly as it is shown to confirm.",
            ));
        }
        if !entry.backup_confirmed && !r.confirm_no_backup {
            return Err((
                StatusCode::PRECONDITION_REQUIRED,
                "The backup of this wallet's recovery phrase was never confirmed. Confirm that you have the phrase, or that you accept losing the coins.".into(),
            ));
        }
        if r.permanent && !r.confirm_permanent {
            return Err((
                StatusCode::PRECONDITION_REQUIRED,
                "Confirm that the wallet file is deleted for good.".into(),
            ));
        }
        let active = a.active_id().as_deref() == Some(r.id.as_str());
        if active && a.signing.is_active() {
            return Err((
                StatusCode::CONFLICT,
                "The wallet is signing a transaction. Wait for it to finish.".into(),
            ));
        }
        let miner = a.miner.view();
        if a.miner.is_running() && entry.mining_address.as_deref() == Some(miner.address.as_str())
        {
            return Err((
                StatusCode::CONFLICT,
                "The miner pays its rewards to this wallet. Stop mining first, or mine to another wallet.".into(),
            ));
        }
        if !a.is_unlocked(&r.id) {
            let Some(path) = a.vault.lock().path_of(&r.id) else {
                return Err(b400("No such wallet."));
            };
            if r.password.is_empty() {
                return Err((
                    StatusCode::LOCKED,
                    "Unlock the wallet, or type its password, to delete it.".into(),
                ));
            }
            // The password is checked against the file; the wallet is
            // dropped at once and its keys with it.
            if Wallet::open(&path, &r.password, None).is_err() {
                std::thread::sleep(Duration::from_millis(700));
                a.log.line("delete_refused", &[("wallet", &r.id)]);
                return Err(b400("Wrong password."));
            }
        } else if !a.lock_one(&r.id, "delete") {
            return Err((
                StatusCode::CONFLICT,
                "The wallet is busy right now. Try again in a moment.".into(),
            ));
        }
        let how = if r.permanent {
            vault::Removal::Permanent
        } else {
            vault::Removal::RecycleBin
        };
        let trash = a.trash.lock().clone();
        let removed = a
            .vault
            .lock()
            .remove(&r.id, how, trash.as_ref())
            .map_err(|e| (StatusCode::CONFLICT, e.to_string()))?;
        if a.quiz.lock().as_ref().is_some_and(|(id, _)| *id == r.id) {
            *a.quiz.lock() = None;
        }
        // The active wallet went: another unlocked one takes its place, if
        // there is one.
        if active && let Some(next) = a.unlocked_ids().first().cloned() {
            let _ = a.activate(&next);
        }
        a.log.line(
            "wallet_deleted",
            &[
                ("wallet", &r.id),
                (
                    "how",
                    &if r.permanent {
                        "permanent"
                    } else {
                        "recycle_bin"
                    },
                ),
            ],
        );
        Ok(json!({
            "ok": true,
            "how": if r.permanent { "permanent" } else { "recycle_bin" },
            "name": removed.entry.name,
            "files": removed.files,
        }))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct RenameReq {
    id: String,
    name: String,
}

async fn wallet_rename(State(app): S, Json(r): Json<RenameReq>) -> Response {
    let renamed = app.vault.lock().rename(&r.id, &r.name);
    match renamed {
        Ok(()) => {
            let name = app.vault.lock().entry(&r.id).map(|e| e.name.clone());
            if let Some(s) = app.snapshot.lock().as_mut()
                && s["id"] == r.id.as_str()
                && let Some(o) = s.as_object_mut()
            {
                o.insert("name".into(), json!(name));
            }
            let parked = app.parked.lock().get(&r.id).cloned();
            if let Some(p) = parked
                && let Some(o) = p.snapshot.lock().as_object_mut()
            {
                o.insert("name".into(), json!(name));
            }
            ok(json!({"ok": true, "name": name}))
        }
        Err(e) => bad(e.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Things that need the open wallet
// ---------------------------------------------------------------------------

type WalletResult = Result<Value, (StatusCode, String)>;

/// Runs `f` with the open wallet and the node, off the async runtime. The
/// page's copy of the wallet is refreshed afterwards.
pub(crate) async fn with_wallet(
    app: &Arc<App>,
    need_node: bool,
    f: impl FnOnce(
        &Arc<App>,
        &mut crate::app::Session,
        Option<&crate::chain::NodeSource>,
    ) -> WalletResult
    + Send
    + 'static,
) -> Response {
    let a = app.clone();
    let result = blocking(move || -> WalletResult {
        let source = match a.source() {
            Ok(s) => Some(s),
            Err(e) if need_node => return Err((StatusCode::SERVICE_UNAVAILABLE, e)),
            Err(_) => None,
        };
        let mut guard = a.session.try_lock_for(Duration::from_secs(5)).ok_or((
            StatusCode::CONFLICT,
            "The wallet is busy signing. Try again in a moment.".to_string(),
        ))?;
        // Checked under the wallet's lock: the automatic installation sets
        // this flag under the same lock (`App::maybe_install_update`).
        if a.updating.load(std::sync::atomic::Ordering::SeqCst) {
            return Err((
                StatusCode::CONFLICT,
                "The wallet is installing an update and restarts in a moment.".to_string(),
            ));
        }
        let Some(session) = guard.as_mut() else {
            return Err((StatusCode::LOCKED, "Unlock the wallet first.".into()));
        };
        let out = f(&a, session, source.as_ref());
        *a.snapshot.lock() = Some(a.snapshot_of(session));
        out
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

fn b400(e: impl ToString) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, e.to_string())
}

#[derive(Deserialize)]
struct LabelReq {
    #[serde(default)]
    label: String,
    #[serde(default)]
    address: String,
}

fn clean_label(l: &str) -> String {
    l.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect()
}

async fn receive_new(State(app): S, Json(r): Json<LabelReq>) -> Response {
    with_wallet(&app, false, move |_, session, _| {
        let label = clean_label(&r.label);
        let address = session
            .wallet
            .new_address((!label.is_empty()).then_some(label.as_str()))
            .map_err(|e| {
                b400(match e {
                    qubiqoin_wallet_core::WalletError::Refused(_) => "Twenty addresses in a row have not received anything yet. Use one of them first: a wallet restored from the recovery phrase would not look further than that.".to_string(),
                    other => other.to_string(),
                })
            })?;
        session.wallet.save().map_err(b400)?;
        Ok(json!({"address": address.encode()}))
    })
    .await
}

async fn receive_label(State(app): S, Json(r): Json<LabelReq>) -> Response {
    with_wallet(&app, false, move |_, session, _| {
        let known = session
            .wallet
            .addresses()
            .iter()
            .any(|a| a.address == r.address);
        if !known {
            return Err(b400("That is not an address of this wallet."));
        }
        session.wallet.set_label(&r.address, &clean_label(&r.label));
        session.wallet.save().map_err(b400)?;
        Ok(json!({"ok": true}))
    })
    .await
}

#[derive(Deserialize)]
struct QrQ {
    d: String,
}

/// A QR code as rows of modules, computed here: nothing leaves this
/// computer and the page draws it itself.
async fn qr(Query(q): Query<QrQ>) -> Response {
    match crate::qr::matrix(&q.d) {
        Ok(v) => ok(v),
        Err(e) => bad(e),
    }
}

#[derive(Deserialize)]
struct CheckReq {
    recipient: String,
    #[serde(default)]
    amount: String,
}

async fn send_check(State(app): S, Json(r): Json<CheckReq>) -> Response {
    with_wallet(&app, true, move |_, session, source| {
        let source = source.ok_or_else(|| b400("no node"))?;
        spend::check_recipient(session, source, &r.recipient, &r.amount).map_err(b400)
    })
    .await
}

#[derive(Deserialize)]
struct RateQ {
    #[serde(default)]
    rate: u64,
    #[serde(default)]
    size: usize,
}

// A target interval is not a clock. Use the node's observed sample, only
// while caught up, and leave durations unknown without a complete queue.
fn fee_timing(app: &App, value: &mut Value) {
    let chain = app.chain.lock();
    if !chain.reachable || chain.stage != Stage::Ready {
        return;
    }
    let info = &chain.info;
    let Some(interval) = info["block_time_avg"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
    else {
        return;
    };
    let Some(count) = info["block_time_window"].as_u64().filter(|v| *v > 0) else {
        return;
    };
    apply_sample(value, interval, count);
}

fn apply_sample(value: &mut Value, interval: f64, count: u64) {
    value["block_secs"] = json!(interval);
    value["block_time_window"] = json!(count);
    let time = |row: &mut Value| {
        if let Some(blocks) = row["blocks"].as_u64() {
            row["secs"] = json!((interval * blocks as f64).round().max(1.0) as u64);
        }
    };
    if let Some(steps) = value["steps"].as_array_mut() {
        steps.iter_mut().for_each(time);
    } else {
        time(value);
    }
}

#[test]
fn observed_interval_scales_with_block_position_without_inventing_missing_data() {
    let mut data = json!({"steps":[{"blocks":2},{"blocks":1},{"blocks":null}]});
    apply_sample(&mut data, 42.75, 108);
    assert_eq!(data["steps"][0]["secs"], 86);
    assert_eq!(data["steps"][1]["secs"], 43);
    assert!(data["steps"][2]["secs"].is_null());
    let mut review = json!({"blocks":2});
    apply_sample(&mut review, 65.2, 96);
    assert_eq!(review["secs"], 130);
}

// Zero explicitly asks for the cheapest available option. A requested
// nonzero rate that disappeared must never silently switch to another fee.
fn selected_rate(menu: &Value, requested: u64) -> Option<u64> {
    let steps = menu["steps"].as_array()?;
    steps
        .iter()
        .filter_map(|step| step["rate"].as_u64())
        .find(|rate| requested == 0 || requested == *rate)
}

#[test]
fn stale_user_rate_never_switches_to_a_different_quote() {
    let menu = json!({"steps":[{"rate":10},{"rate":1000}], "min_relay":10});
    assert_eq!(selected_rate(&menu, 0), Some(10));
    assert_eq!(selected_rate(&menu, 10), Some(10));
    assert_eq!(selected_rate(&menu, 1000), Some(1000));
    for rate in [1, 11, 1001, u64::MAX] {
        assert_eq!(selected_rate(&menu, rate), None);
    }
    assert_eq!(selected_rate(&json!({"steps":[],"min_relay":1}), 0), None);
}

async fn send_options(State(app): S, Query(q): Query<RateQ>) -> Response {
    with_wallet(&app, true, move |a, session, source| {
        let source = source.ok_or_else(|| b400("no node"))?;
        let mut v = spend::options(session, source, q.size).map_err(b400)?;
        let rate = selected_rate(&v, q.rate);
        v["stale_rate"] = json!(q.rate != 0 && rate.is_none());
        v["max"] = rate.map_or(Value::Null, |r| spend::max_amount(session, r));
        v["rate"] = json!(rate);
        v["wallet"] = json!(session.id);
        fee_timing(a, &mut v);
        Ok(v)
    })
    .await
}

#[derive(Deserialize)]
struct PlanReq {
    #[serde(default)]
    wallet: Option<String>,
    #[serde(default)]
    express: bool,
    #[serde(default)]
    invoice_expires: Option<u64>,
    recipient: String,
    #[serde(default)]
    amount: String,
    #[serde(default)]
    max: bool,
    fee_rate: u64,
    #[serde(default)]
    coins: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SplitReq {
    #[serde(default)]
    express: bool,
    wallet: String,
    recipients: Vec<spend::SplitRow>,
    fee_rate: u64,
}

async fn split_plan(State(app): S, Json(r): Json<SplitReq>) -> Response {
    with_wallet(&app, true, move |a, session, source| {
        if a.signing.is_active() || session.id != r.wallet || a.plan.lock().is_some() {
            return Err(b400(
                "Finish the current review and check the active wallet.",
            ));
        }
        let source = source.ok_or_else(|| b400("No node"))?;
        let mut pending =
            spend::plan_split(a, session, source, &r.recipients, r.fee_rate).map_err(b400)?;
        spend::review_fee(&mut pending, session, source, r.fee_rate, r.express).map_err(b400)?;
        fee_timing(a, &mut pending.summary["fee_estimate"]);
        let summary = pending.summary.clone();
        *a.plan.lock() = Some(pending);
        a.signing.reset();
        Ok(summary)
    })
    .await
}

async fn send_plan(State(app): S, Json(r): Json<PlanReq>) -> Response {
    if app.signing.is_active() {
        return err(StatusCode::CONFLICT, "The wallet is signing already.");
    }
    with_wallet(&app, true, move |a, session, source| {
        let source = source.ok_or_else(|| b400("no node"))?;
        if r.wallet.as_ref().is_some_and(|id| *id != session.id) {
            return Err(b400("The selected wallet changed. Check the amount again."));
        }
        let coins = match r.coins {
            Some(list) if !list.is_empty() => Some(
                list.iter()
                    .map(|s| {
                        crate::chain::parse_outpoint(s)
                            .ok_or_else(|| b400("A chosen coin is not valid."))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            _ => None,
        };
        let req = spend::PaymentRequest {
            recipient: r.recipient,
            amount: r.amount,
            max: r.max,
            fee_rate: r.fee_rate,
            coins,
        };
        if r.invoice_expires
            .is_some_and(|end| end <= qubiqoin_core::now())
        {
            return Err(b400("This invoice has expired."));
        }
        let mut pending = spend::plan_payment(a, session, source, &req).map_err(b400)?;
        spend::review_fee(&mut pending, session, source, r.fee_rate, r.express).map_err(b400)?;
        fee_timing(a, &mut pending.summary["fee_estimate"]);
        if let Some(end) = r.invoice_expires {
            pending.summary["invoice_expires"] = json!(end);
        }
        let summary = pending.summary.clone();
        *a.plan.lock() = Some(pending);
        a.signing.reset();
        Ok(summary)
    })
    .await
}

#[derive(Deserialize)]
struct ExecuteReq {
    id: String,
    #[serde(default)]
    acknowledged: bool,
}

async fn send_execute(State(app): S, Json(r): Json<ExecuteReq>) -> Response {
    if app.snapshot.lock().is_none() {
        return err(StatusCode::LOCKED, "Unlock the wallet first.");
    }
    match spend::start(&app, &r.id, r.acknowledged) {
        Ok(()) => ok(json!({"started": true})),
        Err(e) => bad(e),
    }
}

async fn send_cancel(State(app): S) -> Response {
    // True only while signatures are being made. Later the transaction is
    // already being checked and handed to the network, and the page says so.
    let stopping = app.signing.request_stop();
    ok(json!({"ok": true, "stopping": stopping}))
}

async fn send_discard(State(app): S) -> Response {
    if app.signing.is_active() {
        return err(StatusCode::CONFLICT, "Stop the signing first.");
    }
    *app.plan.lock() = None;
    app.signing.reset();
    ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct FeeCeilingReq {
    /// In QBQ, as typed.
    ceiling: String,
}

async fn set_fee_ceiling(State(app): S, Json(r): Json<FeeCeilingReq>) -> Response {
    let ceiling = match amount::parse(&r.ceiling) {
        Ok(v) => v,
        Err(e) => return bad(e.to_string()),
    };
    with_wallet(&app, false, move |_, session, _| {
        session.wallet.settings_mut().fee_ceiling = ceiling;
        session.wallet.save().map_err(b400)?;
        Ok(json!({"fee_ceiling": ceiling}))
    })
    .await
}

#[derive(Deserialize)]
struct IdQ {
    id: String,
}

fn clean_tx_json(v: &Value, own: &dyn Fn(&str) -> bool) -> Value {
    let c = |x: &Value, n: usize| x.as_str().map(|s| crate::chain::clean_text(s, n));
    let inputs: Vec<Value> = v["inputs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(200)
        .map(|i| {
            let address = c(&i["address"], 120);
            json!({
                "txid": c(&i["txid"], 64),
                "index": i["index"].as_u64(),
                "value": i["value"].as_u64(),
                "mine": address.as_deref().is_some_and(own),
                "address": address,
                "reward": i["reward"].as_bool(),
            })
        })
        .collect();
    let outputs: Vec<Value> = v["outputs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(200)
        .map(|o| {
            let address = c(&o["address"], 120);
            json!({
                "index": o["index"].as_u64(),
                "kind": c(&o["kind"], 20),
                "value": o["value"].as_u64(),
                "mine": address.as_deref().is_some_and(own),
                "address": address,
                // Text from the chain: shown as text, never as markup.
                "name": c(&o["name"], 40),
                "op": c(&o["op"], 20),
                "target": c(&o["target"], 120),
                "data": c(&o["data"], 200),
                "spent": !o["spent_by"].is_null(),
            })
        })
        .collect();
    json!({
        "size": v["size"].as_u64(),
        "fee": v["fee"].as_u64(),
        "status": c(&v["status"], 20),
        "height": v["height"].as_u64(),
        "block": c(&v["block"], 64),
        "confirmations": v["confirmations"].as_u64(),
        "inputs": inputs,
        "outputs": outputs,
    })
}

async fn history_detail(State(app): S, Query(q): Query<IdQ>) -> Response {
    if q.id.len() != 64 || !q.id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return bad("not a transaction id");
    }
    let a = app.clone();
    let result = blocking(move || -> WalletResult {
        let snapshot = a.snapshot.lock().clone();
        let Some(snapshot) = snapshot else {
            return Err((StatusCode::LOCKED, "Unlock the wallet first.".into()));
        };
        let row = snapshot["history"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == q.id.as_str()).cloned());
        let Some(row) = row else {
            return Err(b400("That transaction is not in this wallet's history."));
        };
        let own: Vec<String> = {
            let guard = a.session.try_lock_for(Duration::from_secs(2));
            guard
                .as_ref()
                .and_then(|g| g.as_ref())
                .map(|s| s.wallet.addresses().into_iter().map(|x| x.address).collect())
                .unwrap_or_default()
        };
        let is_own = |addr: &str| own.iter().any(|o| o == addr);
        // A mining payout is made by consensus: there is no transaction.
        let tx = if row["kind"] == "mined" {
            Value::Null
        } else {
            match a.source() {
                Ok(s) => s
                    .get_json(&format!("/v1/tx/{}", q.id))
                    .map(|v| clean_tx_json(&v, &is_own))
                    .unwrap_or(Value::Null),
                Err(_) => Value::Null,
            }
        };
        let full = a.settings.lock().dna_mode == DnaMode::Full;
        Ok(json!({
            "row": row,
            "tx": tx,
            "note": if row["kind"] == "mined" {
                "A mining payout is created by the consensus rules in the block itself; it has no inputs and pays no fee."
            } else if full {
                "Inputs and outputs as your own DNA holds them."
            } else {
                "Inputs and outputs as the Light DNA node reports them. The wallet's own figures above come from blocks it checked against verified headers."
            },
        }))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

// ---------------------------------------------------------------------------
// Q-ID
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct NameQ {
    name: String,
}

async fn qid_lookup(State(app): S, Query(q): Query<NameQ>) -> Response {
    let name = match spend::clean_name(&q.name) {
        Ok(n) => n,
        Err(e) => return bad(e),
    };
    with_wallet(&app, true, move |a, session, source| {
        let source = source.ok_or_else(|| b400("no node"))?;
        let params = a.network.params();
        let next = session.wallet.next_height();
        let info = source.name_record(name.as_bytes()).map_err(b400)?;
        let live = info
            .as_ref()
            .filter(|i| i.record.is_live(next, params.qid_grace));
        let fee = qubiqoin_core::names::name_fee_for_len(name.len());
        let mine = session.wallet.names().iter().any(|n| n.name == name);
        let confusable = spend::confusable_with(session, &name);
        let (state, text) = match live {
            Some(i) if i.record.is_active(next) => (
                "active",
                format!("{name}.q is registered until height {}.", i.record.expiry),
            ),
            Some(i) => (
                "grace",
                format!(
                    "{name}.q expired at height {} and is in its grace period until height {}: only its last owner can renew it. After that anyone can register it.",
                    i.record.expiry,
                    i.record.expiry.saturating_add(params.qid_grace)
                ),
            ),
            None if next < params.qid_open_height => (
                "opening_soon",
                format!(
                    "Name registration opens at height {}. The next block is {next}.",
                    params.qid_open_height
                ),
            ),
            None => ("available", format!("{name}.q is available.")),
        };
        let (owner, target) = match live.map(|i| &i.output) {
            Some(qubiqoin_core::tx::TxOut::Name {
                commitment, target, ..
            }) => (
                Some(crate::view::address_of(a.network, commitment)),
                Some(crate::view::address_of(a.network, target)),
            ),
            _ => (None, None),
        };
        Ok(json!({
            "name": name,
            "state": state,
            "text": text,
            "owner": owner,
            "target": target,
            "registered": live.map(|i| i.record.registered),
            "expiry": live.map(|i| i.record.expiry),
            "fee_to_register": fee,
            "open_height": params.qid_open_height,
            "next_height": next,
            "mine": mine,
            "confusable_with": confusable,
            "registering": a.qid_jobs.lock().iter().any(|j| j.wallet == session.id && j.name == name
                && matches!(j.state, qidjobs::JobState::CommitSent | qidjobs::JobState::RegisterSent)),
            "verification": spend::verification_note(source),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct NamePlanReq {
    /// `register`, `renew`, `update` or `transfer`.
    op: String,
    name: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    fee_rate: u64,
}

async fn qid_plan(State(app): S, Json(r): Json<NamePlanReq>) -> Response {
    if app.signing.is_active() {
        return err(StatusCode::CONFLICT, "The wallet is signing already.");
    }
    with_wallet(&app, true, move |a, session, source| {
        let source = source.ok_or_else(|| b400("no node"))?;
        let req = match r.op.as_str() {
            "register" => spend::NameRequest::Commit { name: r.name },
            "renew" => spend::NameRequest::Renew { name: r.name },
            "update" => spend::NameRequest::Update {
                name: r.name,
                target: r.address,
            },
            "transfer" => spend::NameRequest::Transfer {
                name: r.name,
                owner: r.address,
            },
            _ => return Err(b400("unknown operation")),
        };
        let rate = if r.fee_rate > 0 {
            r.fee_rate
        } else {
            source
                .fee_estimate()
                .map(|f| f.six.max(f.min_relay))
                .map_err(b400)?
        };
        if rate < spend::RELAY_RATE {
            return Err(b400("Q-ID operations require the compatible fee rate."));
        }
        let pending = spend::plan_name(a, session, source, &req, rate).map_err(b400)?;
        // The salt of a new commitment is in the wallet now: keep it.
        session.wallet.save().map_err(b400)?;
        let summary = pending.summary.clone();
        *a.plan.lock() = Some(pending);
        a.signing.reset();
        Ok(summary)
    })
    .await
}

async fn qid_dismiss(State(app): S, Json(r): Json<NameQ>) -> Response {
    let Some(id) = app.vault.lock().registry.active.clone() else {
        return bad("No wallet.");
    };
    qidjobs::dismiss(&app, &id, &r.name);
    ok(json!({"ok": true}))
}

// ---------------------------------------------------------------------------
// Mining
// ---------------------------------------------------------------------------

async fn mining_devices(State(app): S) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let result = blocking(|| -> Result<Value, String> {
        let out = crate::proc::hidden(
            std::process::Command::new(crate::proc::sibling("qubiqoin-miner"))
                .args(["--list-devices", "--json"]),
        )
        .output()
        .map_err(|e| format!("The miner program could not be started: {e}."))?;
        miner::devices_from_json(&String::from_utf8_lossy(&out.stdout))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct MineReq {
    backend: String,
    #[serde(default = "half")]
    max_cpu: u32,
    #[serde(default)]
    threads: u32,
}

fn half() -> u32 {
    50
}

/// The Start button. Mining starts here and, if the owner turned "resume
/// after restart" on, at the next start; nowhere else.
async fn mining_start(State(app): S, Json(r): Json<MineReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    if !miner::backend_ok(&r.backend) {
        return bad("Unknown mining device.");
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        // The payout address: from the open wallet, or the one this wallet
        // was mining to before it was locked. Never a key.
        let address = {
            let v = a.vault.lock();
            v.active().and_then(|e| e.mining_address.clone())
        };
        let Some(address) = address else {
            return Err("Unlock the wallet once so the miner knows which address to pay.".into());
        };
        a.start_miner(
            &address,
            &r.backend,
            r.max_cpu.clamp(1, 100),
            r.threads.min(1024),
        )?;
        a.log.line("mining_started", &[("backend", &r.backend)]);
        Ok(json!({"ok": true, "address": address}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

async fn mining_stop(State(app): S) -> Response {
    let a = app.clone();
    match blocking(move || {
        let outcome = a.stop_miner();
        a.log
            .line("mining_stopped", &[("how", &format!("{outcome:?}"))]);
        outcome
    })
    .await
    {
        Ok(outcome) => ok(json!({
            "ok": true,
            "clean": outcome != crate::proc::StopOutcome::Killed,
        })),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct PauseReq {
    paused: bool,
}

async fn mining_pause(State(app): S, Json(r): Json<PauseReq>) -> Response {
    if app.miner.send(if r.paused { "pause" } else { "resume" }) {
        ok(json!({"ok": true}))
    } else {
        bad("The miner is not running.")
    }
}

// ---------------------------------------------------------------------------
// The DNA
// ---------------------------------------------------------------------------

fn clean_health(v: &Value) -> Value {
    let c = |x: &Value, n: usize| x.as_str().map(|s| crate::chain::clean_text(s, n));
    let reasons: Vec<String> = v["reasons"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(12)
        .filter_map(|r| c(r, 200))
        .collect();
    let versions: Vec<Value> = v["versions"]
        .as_object()
        .map(|m| {
            m.iter()
                .take(20)
                .map(|(k, n)| json!({"version": crate::chain::clean_text(k, 40), "nodes": n.as_u64()}))
                .collect()
        })
        .unwrap_or_default();
    json!({
        "status": c(&v["status"], 20),
        "reasons": reasons,
        "hashrate": v["hashrate"].as_f64(),
        "hashrate_change_24h_ppm": v["hashrate_change_24h_ppm"].as_i64(),
        "block_time_avg": v["block_time_avg"].as_f64(),
        "top1_share_ppm": v["top1_share_ppm"].as_u64(),
        "top3_share_ppm": v["top3_share_ppm"].as_u64(),
        "reorgs_24h": {
            "count": v["reorgs_24h"]["count"].as_u64(),
            "max_depth": v["reorgs_24h"]["max_depth"].as_u64(),
        },
        "nodes_observed": v["nodes_observed"].as_u64(),
        "peers": v["peers"].as_u64(),
        "versions": versions,
        "thresholds": {
            "block_time_min": v["thresholds"]["block_time_min"].as_f64(),
            "block_time_max": v["thresholds"]["block_time_max"].as_f64(),
            "peers_min": v["thresholds"]["peers_min"].as_u64(),
        },
    })
}

fn clean_peers(v: &Value) -> Vec<Value> {
    let c = |x: &Value, n: usize| x.as_str().map(|s| crate::chain::clean_text(s, n));
    v["peers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(200)
        .map(|p| {
            json!({
                "direction": c(&p["direction"], 10),
                "height": p["height"].as_u64(),
                // A peer names itself: shown as text, bounded.
                "user_agent": c(&p["user_agent"], 60),
                "capabilities": p["capabilities"].as_array().map(|a| a.iter().take(8).filter_map(|x| c(x, 16)).collect::<Vec<_>>()),
                "connected_for": p["connected_for"].as_u64(),
            })
        })
        .collect()
}

/// Counts per country (`countries`, `peer_countries` of `/v1/netmap`): a
/// two-letter code, a count, and a centre in whole degrees or none.
fn clean_countries(list: &Value) -> Vec<Value> {
    list.as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter_map(|x| {
            let code = x["country"]
                .as_str()
                .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase()))?;
            let nodes = x["nodes"].as_u64().filter(|&n| n > 0)?;
            // Whole degrees on the globe, or no position at all.
            let lat = x["lat"].as_i64().filter(|d| (-90..=90).contains(d));
            let lon = x["lon"].as_i64().filter(|d| (-180..=180).contains(d));
            let (lat, lon) = lat.zip(lon).unzip();
            Some(json!({"country": code, "lat": lat, "lon": lon, "nodes": nodes}))
        })
        .take(300)
        .collect()
}

/// The DNA Map for the page. Geography is never per node: a node entry
/// carries no country and no position, whatever the DNA sends. Only counts
/// per country leave here, each at the centre of its country in whole
/// degrees (docs/spec/api.md, section 8), with the credit of the source of
/// the country table. `peer_countries` counts the DNA's own connections
/// the same way (`peers_reported` is false for a DNA older than 1.0.2,
/// which does not say).
pub(crate) fn clean_netmap(v: &Value) -> Value {
    let c = |x: &Value, n: usize| x.as_str().map(|s| crate::chain::clean_text(s, n));
    let nodes: Vec<Value> = v["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .take(2000)
        .map(|n| {
            json!({
                // A keyed hash, not an address; shortened for display.
                "id": c(&n["id"], 12),
                "kind": c(&n["kind"], 12),
                "version": c(&n["version"], 40),
                "state": c(&n["state"], 12),
                "last_seen": n["last_seen"].as_u64(),
            })
        })
        .collect();
    let geo = v["geography"].as_str() == Some("country");
    let countries = if geo {
        clean_countries(&v["countries"])
    } else {
        Vec::new()
    };
    let peers_reported = geo && v["peer_countries"].is_array();
    let peer_countries = if peers_reported {
        clean_countries(&v["peer_countries"])
    } else {
        Vec::new()
    };
    json!({
        "nodes": nodes,
        "nodes_total": v["nodes_total"].as_u64(),
        "observer": c(&v["observer"], 400),
        "at": v["at"].as_u64(),
        "geography": if geo { "country" } else { "none" },
        "geography_attribution": if geo { c(&v["geography_attribution"], 200) } else { None },
        "countries": countries,
        "peers_reported": peers_reported,
        "peer_countries": peer_countries,
    })
}

async fn dna_details(State(app): S) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let a = app.clone();
    let result = blocking(move || -> Value {
        match a.source() {
            Ok(s) => json!({
                "available": true,
                "health": s.get_json("/v1/health").map(|v| clean_health(&v)).unwrap_or(Value::Null),
                "peers": s.get_json("/v1/peers").map(|v| clean_peers(&v)).unwrap_or_default(),
                "netmap": s.get_json("/v1/netmap").map(|v| clean_netmap(&v)).unwrap_or(Value::Null),
            }),
            Err(e) => json!({"available": false, "why": e}),
        }
    })
    .await;
    match result {
        Ok(v) => ok(v),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct DashQ {
    #[serde(default)]
    range: String,
}

/// The chain data of the dashboard and the live DNA Map (`dashboard`).
async fn dashboard(State(app): S, Query(q): Query<DashQ>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let a = app.clone();
    match blocking(move || crate::dashboard::for_app(&a, &q.range)).await {
        Ok(v) => ok(v),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct ModeReq {
    mode: String,
    #[serde(default)]
    node: String,
    #[serde(default)]
    full_settings: Option<FirstRunReq>,
}

/// The single switch between Full DNA and Light DNA. Wallet files, the
/// wallet's history and the DNA's chain data all stay where they are.
async fn dna_mode(State(app): S, Json(r): Json<ModeReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let mode = match r.mode.as_str() {
        "full" => DnaMode::Full,
        "light" => DnaMode::Light,
        _ => return bad("unknown mode"),
    };
    let node = r.node.trim().trim_end_matches('/').to_string();
    if !node.is_empty() && !settings::node_url_ok(&node) {
        return bad(
            "A node address is https://host, or http://host:port on this computer or your own network.",
        );
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        if a.signing.is_active() {
            return Err("The wallet is signing. Wait for it to finish.".into());
        }
        {
            let mut current = a.settings.lock();
            let mut s = current.clone();
            if !node.is_empty() {
                s.light_nodes = vec![node];
            }
            if mode == DnaMode::Light && s.light_nodes.is_empty() {
                return Err(
                    "Light DNA needs the address of a node to read from. Enter one first.".into(),
                );
            }
            s.dna_mode = mode;
            if mode == DnaMode::Full
                && let Some(full) = r.full_settings
            {
                s.allow_inbound = full.allow_inbound;
                s.upnp = full.allow_inbound && full.upnp;
                s.first_run_done = true;
            }
            if s.dna_setup_pending {
                s.dna_setup_pending = false;
                s.first_run_done = true;
            }
            settings::save(&a.dir, &s).map_err(|e| e.to_string())?;
            *current = s;
        }
        // A miner that is running keeps mining, on the node of the new mode.
        let mining = a.miner.is_running().then(|| a.miner.view());
        if mining.is_some() {
            a.miner.stop();
        }
        a.forget_source();
        a.apply_dna_mode();
        if let Some(m) = mining {
            let s = a.settings.lock().mining.clone();
            let _ = a.start_miner(&m.address, &m.backend, s.max_cpu, s.threads);
        }
        a.log.line("dna_mode", &[("mode", &mode.as_str())]);
        Ok(json!({"ok": true, "mode": mode.as_str()}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct FirstRunReq {
    allow_inbound: bool,
    upnp: bool,
}

/// The answer to the first-run question, and later the same two switches in
/// Settings: may other DNAs connect, and may the router be asked to open
/// the port. The DNA is started again with the new answer.
async fn dna_inbound(State(app): S, Json(r): Json<FirstRunReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        {
            let mut s = a.settings.lock();
            s.allow_inbound = r.allow_inbound;
            // The router is only ever asked when inbound is allowed.
            s.upnp = r.upnp && r.allow_inbound;
            s.first_run_done = true;
            settings::save(&a.dir, &s).map_err(|e| e.to_string())?;
        }
        a.restart_dna();
        Ok(json!({"ok": true}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct PeerReq {
    peer: String,
    #[serde(default)]
    remove: bool,
}

async fn dna_peer(State(app): S, Json(r): Json<PeerReq>) -> Response {
    if let Some(x) = refuse_unlaunched(&app) {
        return x;
    }
    let peer = r.peer.trim().to_string();
    if !settings::peer_ok(&peer) {
        return bad("A peer is host:port, such as 203.0.113.7:40333.");
    }
    let a = app.clone();
    let result = blocking(move || -> Result<Value, String> {
        {
            let mut s = a.settings.lock();
            s.manual_peers.retain(|p| p != &peer);
            if !r.remove {
                if s.manual_peers.len() >= 16 {
                    return Err("At most 16 peers can be added by hand.".into());
                }
                s.manual_peers.push(peer);
            }
            settings::save(&a.dir, &s).map_err(|e| e.to_string())?;
        }
        // The DNA takes its peers at start: it is started again.
        a.restart_dna();
        let peers = a.settings.lock().manual_peers.clone();
        Ok(json!({"ok": true, "peers": peers}))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) => bad(e),
        Err(x) => x,
    }
}

// ---------------------------------------------------------------------------
// Settings, security, updates
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SettingsReq {
    sounds: Option<bool>,
    light_theme: Option<bool>,
    hide_header_balance: Option<bool>,
    auto_lock_minutes: Option<u32>,
    auto_update: Option<bool>,
    update_check_minutes: Option<u32>,
    resume_mining: Option<bool>,
    max_cpu: Option<u32>,
    backend: Option<String>,
}

async fn save_settings(State(app): S, Json(r): Json<SettingsReq>) -> Response {
    let mut s = app.settings.lock();
    if let Some(m) = r.auto_lock_minutes {
        if !settings::AUTO_LOCK_CHOICES.contains(&m) {
            return bad("Choose one of the offered times.");
        }
        if m != s.auto_lock_minutes {
            app.log.line(
                "auto_lock_changed",
                &[("minutes", &settings::auto_lock_label(m))],
            );
        }
        s.auto_lock_minutes = m;
    }
    if let Some(v) = r.light_theme {
        s.light_theme = Some(v);
    }
    if let Some(v) = r.hide_header_balance {
        s.hide_header_balance = v;
    }
    if let Some(v) = r.sounds {
        s.sounds = v;
    }
    if let Some(v) = r.auto_update {
        s.auto_update = v;
    }
    if let Some(m) = r.update_check_minutes {
        if !settings::UPDATE_CHECK_CHOICES.contains(&m) {
            return bad("Choose one of the offered times.");
        }
        s.update_check_minutes = m;
    }
    if let Some(v) = r.resume_mining {
        s.mining.resume = v;
        s.mining.was_running = app.miner.is_running();
    }
    if let Some(v) = r.max_cpu {
        s.mining.max_cpu = v.clamp(1, 100);
    }
    if let Some(b) = r.backend {
        if !miner::backend_ok(&b) {
            return bad("Unknown mining device.");
        }
        s.mining.backend = b;
    }
    if let Err(e) = settings::save(&app.dir, &s) {
        return bad(format!("The settings could not be saved: {e}"));
    }
    drop(s);
    ok(settings_json(&app))
}

/// Shows the recovery phrase again, after the password was typed again.
/// The phrase leaves in the body of this one answer and is never logged.
async fn reveal(State(app): S, Json(r): Json<PasswordReq>) -> Response {
    let a = app.clone();
    let result = blocking(move || -> Result<Value, (StatusCode, String)> {
        let Some(id) = a
            .snapshot
            .lock()
            .as_ref()
            .and_then(|s| s["id"].as_str().map(str::to_string))
        else {
            return Err((StatusCode::LOCKED, "Unlock the wallet first.".into()));
        };
        let Some(path) = a.vault.lock().path_of(&id) else {
            return Err(b400("No such wallet."));
        };
        // The password is checked against the file, not against memory.
        let wallet = Wallet::open(&path, &r.password, None).map_err(|_| {
            std::thread::sleep(Duration::from_millis(700));
            b400("Wrong password.")
        })?;
        let phrase = wallet.recovery_phrase().map_err(b400)?;
        a.log.line("phrase_revealed", &[("wallet", &id)]);
        Ok(json!({
            "tokens": tokens_of(&a, &phrase),
            "fixture": a.opts.fixture,
            "seconds": 60,
        }))
    })
    .await;
    match result {
        Ok(Ok(v)) => ok(v),
        Ok(Err((s, e))) => err(s, e),
        Err(x) => x,
    }
}

#[derive(Deserialize)]
struct ChangePasswordReq {
    current: String,
    new: String,
}

async fn change_password(State(app): S, Json(r): Json<ChangePasswordReq>) -> Response {
    let strength = password::strength(&r.new);
    if !strength.ok {
        return bad(strength.hint);
    }
    with_wallet(&app, false, move |a, session, _| {
        let Some(path) = a.vault.lock().path_of(&session.id) else {
            return Err(b400("No such wallet."));
        };
        if Wallet::open(&path, &r.current, None).is_err() {
            std::thread::sleep(Duration::from_millis(700));
            return Err(b400("The current password is wrong."));
        }
        session
            .wallet
            .save_as(&path, &r.new, vault::kdf())
            .map_err(b400)?;
        a.log.line("password_changed", &[("wallet", &session.id)]);
        Ok(json!({"ok": true}))
    })
    .await
}

async fn update_check(State(app): S) -> Response {
    let a = app.clone();
    match blocking(move || {
        let state = a.look_for_update();
        let automatic = a.settings.lock().auto_update;
        json!({"state": state, "screen": update::screen(&state, automatic)})
    })
    .await
    {
        Ok(v) => ok(v),
        Err(x) => x,
    }
}

/// "Install and restart": `install::run`, which says in its first lines why
/// a build without the production release key never gets further.
async fn update_install(State(app): S) -> Response {
    let a = app.clone();
    match blocking(move || crate::install::run(&a, &crate::install::OsStarter)).await {
        Ok(Ok(version)) => ok(json!({"started": true, "version": version})),
        Ok(Err(why)) => {
            app.log
                .line("install_refused", &[("why", &format!("{why:?}"))]);
            err(StatusCode::CONFLICT, why.text())
        }
        Err(x) => x,
    }
}

/// Shows the main window again (a second start of the wallet asks for it).
async fn window_show(State(app): S) -> Response {
    let native = app
        .ui
        .lock()
        .as_ref()
        .is_some_and(|ask| ask(UiCmd::ShowMain));
    ok(json!({"ok": true, "native": native}))
}

async fn invoice_new(State(app): S, Json(r): Json<crate::incoming::Request>) -> Response {
    with_wallet(&app, false, move |_, session, _| {
        crate::incoming::issue(session, r).map_err(b400)
    })
    .await
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/chrome", get(index))
        .route("/ui/{*path}", get(asset))
        .route("/assets/{*path}", get(asset))
        .route("/api/ping", get(|| async { PING }))
        .route("/api/chrome/{op}", post(crate::companion::chrome))
        .route("/api/bitcoin/{op}", post(crate::echange::bitcoin))
        .route(
            "/api/market/{op}",
            post(crate::market::route).layer(DefaultBodyLimit::max(80 * 1024)),
        )
        .route(
            "/api/market/funding",
            post(crate::market::funding::submit).layer(DefaultBodyLimit::max(2_200_000)),
        )
        .route("/api/market/locked", get(crate::market::locked::feed))
        .route(
            "/api/market/locked/submit",
            post(crate::market::locked::submit).layer(DefaultBodyLimit::max(8192)),
        )
        .route("/api/echange/{op}", post(crate::echange::order))
        .route("/api/echange", get(crate::echange::book))
        .route("/api/plans", get(crate::plans::list))
        .route(
            "/api/plans/{op}",
            post(crate::plans::handle).layer(DefaultBodyLimit::max(768 * 1024)),
        )
        .route("/api/payments/invoice", post(invoice_new))
        .route("/api/payments/incoming", get(crate::incoming::pending))
        .route("/api/payments/events", get(crate::receipt_events::wait))
        .route("/api/state", get(state))
        .route("/api/activity", post(activity))
        .route("/api/quit", post(quit))
        .route("/api/open", post(open_link))
        .route("/api/network", post(set_network))
        .route("/api/window", post(window_show))
        .route("/api/password/strength", post(password_strength))
        .route("/api/phrase/check", post(phrase_check))
        .route("/api/wallets/create", post(wallet_create))
        .route("/api/wallets/restore", post(wallet_restore))
        .route("/api/wallets/backup-quiz", post(backup_quiz))
        .route("/api/wallets/confirm-backup", post(confirm_backup))
        .route("/api/wallets/use", post(wallet_use))
        .route("/api/wallets/rename", post(wallet_rename))
        .route("/api/wallets/delete", post(wallet_delete))
        .route("/api/unlock", post(unlock))
        .route("/api/lock", post(lock))
        .route("/api/receive/new", post(receive_new))
        .route("/api/receive/label", post(receive_label))
        .route("/api/qr", get(qr))
        .route("/api/send/options", get(send_options))
        .route("/api/send/check", post(send_check))
        .route("/api/send/plan", post(send_plan))
        .route(
            "/api/send/split",
            post(split_plan).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route("/api/send/execute", post(send_execute))
        .route("/api/send/cancel", post(send_cancel))
        .route("/api/send/discard", post(send_discard))
        .route("/api/send/fee-ceiling", post(set_fee_ceiling))
        .route("/api/history/detail", get(history_detail))
        .route("/api/qid/lookup", get(qid_lookup))
        .route("/api/qid/plan", post(qid_plan))
        .route("/api/qid/dismiss", post(qid_dismiss))
        .route("/api/mining/devices", get(mining_devices))
        .route("/api/mining/start", post(mining_start))
        .route("/api/mining/stop", post(mining_stop))
        .route("/api/mining/pause", post(mining_pause))
        .route("/api/dna/details", get(dna_details))
        .route("/api/dashboard", get(dashboard))
        .route("/api/dna/mode", post(dna_mode))
        .route("/api/dna/inbound", post(dna_inbound))
        .route("/api/dna/peer", post(dna_peer))
        .route("/api/settings", post(save_settings))
        .route("/api/security/reveal", post(reveal))
        .route("/api/security/password", post(change_password))
        .route("/api/update/check", post(update_check))
        .route("/api/update/install", post(update_install))
        .fallback(|| async { err(StatusCode::NOT_FOUND, "not found") })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

/// Checks the headers of a request the way [`guard`] does, for callers that
/// have no router (the window's navigation rule uses the same origin).
pub fn same_origin(app: &App, url: &str) -> bool {
    let origin = app.origin.lock().clone();
    !origin.is_empty() && (url == origin || url.starts_with(&format!("{origin}/")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::options;
    use crate::proc::testing::FakeLauncher;
    use qubiqoin_core::Network;

    #[tokio::test]
    async fn desktop_setup_waits_before_download_and_preserves_light_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let open = || {
            let mut opts = options(dir.path(), Network::Mainnet);
            opts.headless = false;
            let app = App::new(opts, launcher.clone()).unwrap();
            app.apply_dna_mode();
            app
        };
        let app = open();
        assert_eq!(settings_json(&app)["dna_mode"], "full");
        assert_eq!(settings_json(&app)["dna_setup_pending"], true);
        assert_eq!(
            settings_json(&app)["suggested_light_node"],
            settings::MAINNET_LIGHT_NODE
        );
        assert_eq!(
            settings_json(&app)["seed_peers"],
            json!(Network::Mainnet.params().seeds)
        );
        app.restart_dna();
        app.round();
        assert!(app.source().is_err());
        assert!(app.miner_node_url().is_err());
        assert!(!app.dir.join("dna").exists());
        app.shutdown();
        drop(app);
        let app = open();
        assert!(app.settings.lock().dna_setup_pending);
        for node in [
            "",
            "http://node.example.org",
            "https://node.example.org:bad",
        ] {
            let r = ModeReq {
                mode: "light".into(),
                node: node.into(),
                full_settings: None,
            };
            assert_eq!(
                dna_mode(State(app.clone()), Json(r)).await.status(),
                StatusCode::BAD_REQUEST
            );
            assert!(app.settings.lock().dna_setup_pending);
        }
        let r = ModeReq {
            mode: "light".into(),
            node: "http://127.0.0.1:42861/".into(),
            full_settings: None,
        };
        assert_eq!(
            dna_mode(State(app.clone()), Json(r)).await.status(),
            StatusCode::OK
        );
        app.shutdown();
        drop(app);
        let app = open();
        let s = app.settings.lock();
        assert!(s.first_run_done && !s.dna_setup_pending);
        assert_eq!(s.dna_mode, DnaMode::Light);
        assert_eq!(s.light_nodes, ["http://127.0.0.1:42861"]);
        assert!(!app.dir.join("dna").exists());
        assert_eq!(launcher.count(), 0);
    }

    #[tokio::test]
    async fn desktop_setup_full_starts_with_seeds_and_selected_inbound_options() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let mut opts = options(dir.path(), Network::Mainnet);
        opts.headless = false;
        let app = App::new(opts, launcher.clone()).unwrap();
        let r = ModeReq {
            mode: "full".into(),
            node: String::new(),
            full_settings: Some(FirstRunReq {
                allow_inbound: false,
                upnp: true,
            }),
        };
        assert_eq!(
            dna_mode(State(app.clone()), Json(r)).await.status(),
            StatusCode::OK
        );
        let s = settings::load(&app.dir);
        assert!(s.first_run_done && !s.dna_setup_pending);
        assert!(!s.allow_inbound && !s.upnp);
        assert!(s.light_nodes.is_empty());
        assert_eq!(launcher.count(), 1);
        assert!(
            !launcher.launched.lock()[0]
                .args
                .iter()
                .any(|a| a == "--no-seeds")
        );
        app.shutdown();
    }

    #[test]
    fn desktop_setup_preserves_older_settings_and_headless_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::obedient();
        let app = App::new(options(dir.path(), Network::Mainnet), launcher.clone()).unwrap();
        assert!(!app.settings.lock().dna_setup_pending);
        let file = app.dir.join("settings.json");
        drop(app);
        std::fs::write(file, br#"{"dna_mode":"light","light_nodes":["https://node.example.org"],"allow_inbound":false}"#).unwrap();
        let mut opts = options(dir.path(), Network::Mainnet);
        opts.headless = false;
        let app = App::new(opts, launcher.clone()).unwrap();
        app.apply_dna_mode();
        let s = app.settings.lock();
        assert!(!s.dna_setup_pending && !s.allow_inbound);
        assert_eq!(s.dna_mode, DnaMode::Light);
        assert_eq!(s.light_nodes, ["https://node.example.org"]);
        assert_eq!(launcher.count(), 0);
    }

    #[test]
    fn the_map_carries_country_counts_and_their_credit_never_a_place_of_a_node() {
        let from_dna = json!({
            "at": 1_765_000_800u64,
            "nodes_total": 5,
            "observer": "What one node observes.",
            "geography": "country",
            "geography_attribution": "IP Geolocation by DB-IP (https://db-ip.com)\u{7}",
            "nodes": [
                // Whatever a DNA sends, a node keeps no country and no position.
                {"id": "0011223344556677", "kind": "full", "version": "qubiqoind/1.0.1",
                 "country": "DE", "lat": 51.2, "lon": 10.4, "state": "connected", "last_seen": 1_765_000_800u64},
            ],
            "countries": [
                {"country": "DE", "lat": 51, "lon": 10, "nodes": 3},
                {"country": "XK", "lat": null, "lon": null, "nodes": 1},
                {"country": "US", "lat": 37, "lon": 500, "nodes": 1},
                {"country": "de", "lat": 1, "lon": 1, "nodes": 1},
                {"country": "FR", "lat": 46, "lon": 2, "nodes": 0},
                {"country": "NL", "lat": 52.4, "lon": 5, "nodes": 2},
            ],
        });
        let m = clean_netmap(&from_dna);
        assert_eq!(m["geography"], "country");
        assert_eq!(
            m["geography_attribution"],
            "IP Geolocation by DB-IP (https://db-ip.com)"
        );
        let node = m["nodes"][0].as_object().unwrap();
        for gone in ["country", "lat", "lon"] {
            assert!(!node.contains_key(gone), "{gone}");
        }
        assert_eq!(node["id"], "001122334455");
        assert_eq!(
            m["countries"],
            json!([
                {"country": "DE", "lat": 51, "lon": 10, "nodes": 3},
                {"country": "XK", "lat": null, "lon": null, "nodes": 1},
                // A centre off the globe, or not in whole degrees, is no centre.
                {"country": "US", "lat": null, "lon": null, "nodes": 1},
                {"country": "NL", "lat": null, "lon": null, "nodes": 2},
            ])
        );

        // A DNA without a table: no geography, whatever else it sends.
        let mut none = from_dna.clone();
        none["geography"] = json!("none");
        let m = clean_netmap(&none);
        assert_eq!(m["geography"], "none");
        assert_eq!(m["geography_attribution"], Value::Null);
        assert_eq!(m["countries"], json!([]));
        let m = clean_netmap(&json!({"nodes": []}));
        assert_eq!(m["geography"], "none");
        assert_eq!(m["countries"], json!([]));
    }

    #[test]
    fn the_countries_of_the_dnas_own_connections_are_counts_too() {
        let mut from_dna = json!({
            "geography": "country",
            "nodes": [],
            "countries": [{"country": "FR", "lat": 46, "lon": 2, "nodes": 18}],
            "peer_countries": [
                {"country": "FR", "lat": 46, "lon": 2, "nodes": 1},
                {"country": "fr", "lat": 46, "lon": 2, "nodes": 1},
                {"country": "CH", "lat": 47.5, "lon": 8, "nodes": 1},
                {"country": "DE", "lat": 51, "lon": 10, "nodes": 0},
            ],
        });
        let m = clean_netmap(&from_dna);
        assert_eq!(m["peers_reported"], true);
        assert_eq!(
            m["peer_countries"],
            json!([
                {"country": "FR", "lat": 46, "lon": 2, "nodes": 1},
                {"country": "CH", "lat": null, "lon": null, "nodes": 1},
            ])
        );
        // A DNA of 1.0.1 does not say; one without geography says nothing.
        from_dna.as_object_mut().unwrap().remove("peer_countries");
        let m = clean_netmap(&from_dna);
        assert_eq!(m["peers_reported"], false);
        assert_eq!(m["peer_countries"], json!([]));
        from_dna["peer_countries"] = json!([{"country": "FR", "lat": 46, "lon": 2, "nodes": 1}]);
        from_dna["geography"] = json!("none");
        let m = clean_netmap(&from_dna);
        assert_eq!(m["peers_reported"], false);
        assert_eq!(m["peer_countries"], json!([]));
    }
}
