//! The HTTP side of the daemon and its start and stop.
//!
//! One route, `POST /` (also `POST /wallet/<name>`, which Bitcoin Core
//! clients use): JSON-RPC as Bitcoin Core speaks it. A request is answered
//! only after, in this order:
//!
//! 1. it has no `Origin` header (a page in a browser is refused; the
//!    daemon never sends a CORS header);
//! 2. its `Host` is this computer (unless the operator bound another
//!    address with the explicit flag);
//! 3. its credentials are right (HTTP Basic; 401 after a pause otherwise).
//!
//! Bodies are limited to [`MAX_BODY_BYTES`]. Parameters are never logged:
//! one of them is the wallet's passphrase.

use crate::auth::{Auth, AuthResult, FAILED_AUTH_DELAY, host_is_local};
use crate::config::{Args, Config};
use crate::engine::{self, Core, Handle};
use crate::error::{RPC_INVALID_PARAMS, RPC_INVALID_REQUEST, RPC_PARSE_ERROR, RpcError};
use crate::json::{Param, RawRequest};
use crate::obj;
use crate::rpc::{Shared, dispatch};
use crate::signer::{self, Signer};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::value::RawValue;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

/// The largest request body: a 4 MiB PSQT in Base64 with room to spare.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Requests in one batch.
pub const MAX_BATCH: usize = 50;

fn json_response(status: u16, body: String) -> Response {
    (
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

fn error_body(e: &RpcError, id: &str) -> String {
    let mut out = String::from("{\"result\":null,\"error\":");
    obj! {"code" => e.code, "message" => e.message.clone()}.write(&mut out);
    out.push_str(",\"id\":");
    out.push_str(id);
    out.push('}');
    out
}

/// Answers one request object. Returns the body and the HTTP status
/// Bitcoin Core would use.
async fn one(sh: &Arc<Shared>, raw: &RawValue) -> (String, u16) {
    let fail = |e: RpcError, id: &str| {
        let status = e.http_status();
        (error_body(&e, id), status)
    };
    let Ok(req) = serde_json::from_str::<RawRequest>(raw.get()) else {
        return fail(
            RpcError::new(RPC_INVALID_REQUEST, "Invalid Request object"),
            "null",
        );
    };
    let id = req
        .id
        .as_ref()
        .map_or_else(|| "null".to_string(), |v| v.get().to_string());
    let Some(method) = req
        .method
        .as_ref()
        .and_then(|m| serde_json::from_str::<String>(m.get()).ok())
    else {
        return fail(
            RpcError::new(
                RPC_INVALID_REQUEST,
                "Missing method, or method is not a string",
            ),
            &id,
        );
    };
    let params: Vec<Param> = match req.params.as_ref().map(|p| p.get().trim()) {
        None | Some("null") => Vec::new(),
        Some(text) if text.starts_with('[') => {
            match serde_json::from_str::<Vec<Box<RawValue>>>(text) {
                Ok(items) => items.into_iter().map(Param).collect(),
                Err(_) => {
                    return fail(
                        RpcError::new(RPC_INVALID_REQUEST, "Params must be an array"),
                        &id,
                    );
                }
            }
        }
        Some(_) => {
            return fail(
                RpcError::new(
                    RPC_INVALID_PARAMS,
                    "Parameters are positional: pass them as an array",
                ),
                &id,
            );
        }
    };
    tracing::debug!("request: {method}");
    match dispatch(sh, &method, params).await {
        Ok(result) => {
            let mut out = String::from("{\"result\":");
            result.write(&mut out);
            out.push_str(",\"error\":null,\"id\":");
            out.push_str(&id);
            out.push('}');
            (out, 200)
        }
        Err(e) => fail(e, &id),
    }
}

async fn handle(State(sh): State<Arc<Shared>>, headers: HeaderMap, body: Bytes) -> Response {
    // A browser page always states its origin. No page is served by this
    // daemon, so no origin is welcome.
    if headers.contains_key(header::ORIGIN) {
        return (StatusCode::FORBIDDEN, "requests from web pages are refused").into_response();
    }
    if !sh.cfg.risk_bind {
        let host_ok = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_some_and(host_is_local);
        if !host_ok {
            return (
                StatusCode::FORBIDDEN,
                "this daemon answers this computer only",
            )
                .into_response();
        }
    }
    let credentials = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok());
    match sh.auth.check(credentials) {
        AuthResult::Ok => {}
        AuthResult::Busy => {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                "too many failed authentication attempts are waiting",
            )
                .into_response();
        }
        AuthResult::Denied => {
            tokio::time::sleep(FAILED_AUTH_DELAY).await;
            sh.auth.failure_answered();
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"jsonrpc\"")],
            )
                .into_response();
        }
    }
    let Ok(top) = serde_json::from_slice::<Box<RawValue>>(&body) else {
        let e = RpcError::new(RPC_PARSE_ERROR, "Parse error");
        return json_response(e.http_status(), error_body(&e, "null"));
    };
    if top.get().trim_start().starts_with('[') {
        let Ok(batch) = serde_json::from_str::<Vec<Box<RawValue>>>(top.get()) else {
            let e = RpcError::new(RPC_PARSE_ERROR, "Parse error");
            return json_response(e.http_status(), error_body(&e, "null"));
        };
        if batch.is_empty() || batch.len() > MAX_BATCH {
            let e = RpcError::new(
                RPC_INVALID_REQUEST,
                format!("a batch holds 1 to {MAX_BATCH} requests"),
            );
            return json_response(e.http_status(), error_body(&e, "null"));
        }
        let mut out = String::from("[");
        for (i, r) in batch.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&one(&sh, r).await.0);
        }
        out.push(']');
        return json_response(200, out);
    }
    let (body, status) = one(&sh, &top).await;
    json_response(status, body)
}

pub fn router(sh: Arc<Shared>) -> Router {
    Router::new()
        .route("/", post(handle))
        .route("/wallet/{name}", post(handle))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(sh)
}

/// Resolves on Ctrl-C. A process without a console cannot be sent one:
/// then this never resolves (a failure to listen is not a stop).
async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Ctrl-C, or (on Unix) the service manager's stop.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => ctrl_c().await,
        }
    }
    #[cfg(not(unix))]
    {
        ctrl_c().await;
    }
}

/// Sends `true` on the returned channel when a line `stop` arrives on
/// standard input. The end of the input is not a stop.
fn stdin_stop(stop: tokio::sync::watch::Sender<bool>) {
    let spawned = std::thread::Builder::new()
        .name("stdin-control".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) if line.trim() == "stop" => {
                        let _ = stop.send(true);
                        return;
                    }
                    Ok(_) => {}
                }
            }
        });
    if spawned.is_err() {
        tracing::warn!("cannot read standard input; --stdin-control is ignored");
    }
}

/// The filter for the log: a level (`error`, `warn`, `info`, `debug`,
/// `trace`) or a list of `target=level` directives.
fn log_filter(s: &str) -> Option<tracing_subscriber::EnvFilter> {
    let known = |level: &str| {
        matches!(
            level.to_ascii_lowercase().as_str(),
            "error" | "warn" | "warning" | "info" | "debug" | "trace"
        )
    };
    let ok = !s.is_empty()
        && s.split(',').all(|part| match part.split_once('=') {
            Some((target, level)) => !target.is_empty() && known(level),
            None => known(part),
        });
    if !ok {
        return None;
    }
    tracing_subscriber::EnvFilter::try_new(s.replace("warning", "warn")).ok()
}

/// Runs the daemon until it is told to stop. Returns the process exit code.
pub async fn run(args: Args) -> i32 {
    let Some(filter) = log_filter(&args.log_level) else {
        eprintln!("qubiqoin-walletd: unknown log level: use error, warn, info, debug or trace");
        return 2;
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
    let cfg: Config = match crate::config::read_conf(&args)
        .and_then(|file| crate::config::resolve(&args, file))
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("qubiqoin-walletd: {e}");
            return 2;
        }
    };
    if !cfg.wallet.is_file() {
        eprintln!(
            "qubiqoin-walletd: there is no wallet file at {}; make one with `qubiqoin-wallet-cli new`",
            cfg.wallet.display()
        );
        return 1;
    }
    let cfg = Arc::new(cfg);
    let core = match Core::open(cfg.clone()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("qubiqoin-walletd: {e}");
            return 1;
        }
    };
    let auth = match (&cfg.rpcuser, &cfg.rpcpassword) {
        (Some(user), Some(password)) => Auth::with_password(user, password),
        _ => match Auth::with_cookie(&cfg.datadir) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("qubiqoin-walletd: {e}");
                return 1;
            }
        },
    };
    let listener = match tokio::net::TcpListener::bind(cfg.bind).await {
        Ok(l) => l,
        Err(e) => {
            auth.remove_cookie();
            eprintln!("qubiqoin-walletd: cannot listen on {}: {e}", cfg.bind);
            return 1;
        }
    };
    let address = listener.local_addr().unwrap_or(cfg.bind);
    if !address.ip().is_loopback() {
        tracing::warn!(
            "JSON-RPC is served on {address}, which is not this computer only. Whoever reaches it with the credentials can move all funds."
        );
    }

    let unlocked_until = Arc::new(AtomicU64::new(0));
    let source = core.source.clone();
    let (engine_handle, engine_jobs) = Handle::<Core>::new();
    let (signer_handle, signer_jobs) = Handle::<Signer>::new();
    let signer = Signer::new(
        cfg.wallet.clone(),
        cfg.network,
        source,
        unlocked_until.clone(),
    );
    let engine_thread = std::thread::Builder::new()
        .name("walletd-engine".into())
        .spawn(move || engine::run(core, engine_jobs));
    let signer_thread = std::thread::Builder::new()
        .name("walletd-signer".into())
        .spawn(move || signer::run(signer, signer_jobs));
    let (Ok(engine_thread), Ok(signer_thread)) = (engine_thread, signer_thread) else {
        auth.remove_cookie();
        eprintln!("qubiqoin-walletd: cannot start a thread");
        return 1;
    };
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let sh = Arc::new(Shared {
        cfg: cfg.clone(),
        engine: engine_handle,
        signer: signer_handle,
        unlocked_until,
        auth,
        stop: stop_tx.clone(),
        started: Instant::now(),
    });
    if cfg.stdin_control {
        stdin_stop(stop_tx.clone());
    }
    {
        let stop_tx = stop_tx.clone();
        tokio::spawn(async move {
            stop_signal().await;
            let _ = stop_tx.send(true);
        });
    }
    // The background half of `name_register`.
    let worker = {
        let sh = sh.clone();
        let mut stop = stop_rx.clone();
        let poll = cfg.poll;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop.changed() => break,
                    _ = tokio::time::sleep(poll) => crate::send::advance_registrations(&sh).await,
                }
            }
        })
    };

    // One line a script can wait for.
    println!(
        "qubiqoin-walletd ready rpc={address} auth={}",
        if sh.auth.cookie_path().is_some() {
            "cookie"
        } else {
            "password"
        }
    );
    let app = router(sh.clone());
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = stop_rx.changed().await;
        })
        .await;
    if let Err(e) = served {
        tracing::warn!("the server ended with an error: {e}");
    }
    tracing::info!("shutting down");
    let _ = stop_tx.send(true);
    let _ = worker.await;
    // Closing the channels ends the two threads; the engine saves first.
    sh.signer.close();
    sh.engine.close();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = signer_thread.join();
        let _ = engine_thread.join();
    })
    .await;
    sh.auth.remove_cookie();
    println!("qubiqoin-walletd stopped");
    0
}
