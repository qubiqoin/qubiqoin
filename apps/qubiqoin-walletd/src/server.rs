//! The HTTP side of the daemon and its start and stop.
//!
//! One route, `POST /` (also `POST /wallet/<name>`, which Bitcoin Core
//! clients use): JSON-RPC as Bitcoin Core speaks it. A request is looked
//! at, **before a byte of its body is read**, in this order:
//!
//! 1. it has no `Origin` header (a page in a browser is refused; the
//!    daemon never sends a CORS header);
//! 2. its `Host` is this computer (unless the operator bound another
//!    address with the explicit flag);
//! 3. its credentials are right (HTTP Basic; 401 after a pause otherwise).
//!
//! Only then is the body read, up to [`MAX_BODY_BYTES`] and within
//! [`BODY_TIMEOUT`]. A connection that does not send a complete request
//! head within [`REQUEST_HEAD_TIMEOUT`] (at its start, or between two
//! requests) is closed, and at most [`MAX_CONNECTIONS`] are open at once:
//! a program without credentials can hold a few sockets for half a minute
//! and nothing else. Parameters are never logged: one of them is the
//! wallet's passphrase.
//!
//! One daemon runs on a data directory: the directory is locked first, the
//! port is bound next, and only then is the cookie written, so a second
//! start touches nothing of the first.

use crate::auth::{Auth, AuthResult, FAILED_AUTH_DELAY, host_is_local};
use crate::config::{Args, Config};
use crate::engine::{self, Core, Handle};
use crate::error::{RPC_INVALID_PARAMS, RPC_INVALID_REQUEST, RPC_PARSE_ERROR, RpcError};
use crate::json::{Param, RawRequest};
use crate::obj;
use crate::rpc::{Shared, dispatch};
use crate::signer::{self, Signer};
use axum::Router;
use axum::body::Body;
use axum::extract::connect_info::{ConnectInfo, Connected};
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::serve::{IncomingStream, Listener};
use serde_json::value::RawValue;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The largest request body: a 4 MiB PSQT in Base64 with room to spare.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Requests in one batch.
pub const MAX_BATCH: usize = 50;
/// How long a connection may take to send a complete request head, from
/// its start or from the end of the answer before (as Bitcoin Core's
/// `rpcservertimeout`).
pub const REQUEST_HEAD_TIMEOUT: Duration = Duration::from_secs(30);
/// How long an authenticated request may take to send its body.
pub const BODY_TIMEOUT: Duration = Duration::from_secs(60);
/// Connections open at once; a further one waits to be accepted.
pub const MAX_CONNECTIONS: usize = 128;
/// The file that is locked while a daemon runs on a data directory.
pub const LOCK_FILE: &str = ".lock";

/// What the server knows about one connection.
#[derive(Debug, Default)]
pub struct ConnState {
    /// A request's head has arrived and its answer is not finished.
    busy: AtomicBool,
}

/// The per-connection state, as axum hands it to the request handlers.
#[derive(Clone, Debug)]
pub struct ConnInfo(Arc<ConnState>);

impl Connected<IncomingStream<'_, Guarded>> for ConnInfo {
    fn connect_info(stream: IncomingStream<'_, Guarded>) -> Self {
        stream.remote_addr().clone()
    }
}

/// Marks a connection as answering a request for as long as it lives.
struct Busy(Arc<ConnState>);

impl Busy {
    fn enter(state: Arc<ConnState>) -> Self {
        state.busy.store(true, Ordering::SeqCst);
        Self(state)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::SeqCst);
    }
}

/// A connection that is closed if no complete request head arrives in
/// time. The time runs while the server waits for a request (at the start
/// of the connection and after every answer), not while a request is
/// being answered: a send signs for many seconds.
pub struct TimedIo {
    inner: TcpStream,
    state: Arc<ConnState>,
    deadline: Option<Pin<Box<tokio::time::Sleep>>>,
    _permit: OwnedSemaphorePermit,
}

impl AsyncRead for TimedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        if this.state.busy.load(Ordering::SeqCst) {
            this.deadline = None;
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        }
        // One deadline for the whole head: bytes that trickle in do not
        // move it.
        let deadline = this
            .deadline
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(REQUEST_HEAD_TIMEOUT)));
        if deadline.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "no complete request arrived in time",
            )));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for TimedIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        // An answer is on its way: the wait for the next request begins
        // after it.
        self.deadline = None;
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        self.deadline = None;
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }
    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

/// The listener: a bounded number of connections, each with a time limit
/// for its request heads.
pub struct Guarded {
    inner: TcpListener,
    permits: Arc<Semaphore>,
}

impl Guarded {
    pub fn new(inner: TcpListener) -> Self {
        Self {
            inner,
            permits: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
        }
    }
}

impl Listener for Guarded {
    type Io = TimedIo;
    type Addr = ConnInfo;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            // A connection is accepted only when there is room for it.
            let Ok(permit) = self.permits.clone().acquire_owned().await else {
                std::future::pending::<()>().await;
                continue;
            };
            match self.inner.accept().await {
                Ok((stream, _)) => {
                    let _ = stream.set_nodelay(true);
                    let state = Arc::new(ConnState::default());
                    return (
                        TimedIo {
                            inner: stream,
                            state: state.clone(),
                            deadline: None,
                            _permit: permit,
                        },
                        ConnInfo(state),
                    );
                }
                // Out of file descriptors and the like: wait, try again.
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(ConnInfo(Arc::new(ConnState::default())))
    }
}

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

/// What is decided from the head of a request, before its body is read:
/// the origin, the host and the credentials.
async fn gate(State(sh): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    // From here until the answer is made the connection is not waiting
    // for a request.
    let _busy = req
        .extensions()
        .get::<ConnectInfo<ConnInfo>>()
        .map(|c| Busy::enter(c.0.0.clone()));
    let headers = req.headers();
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
    next.run(req).await
}

async fn handle(State(sh): State<Arc<Shared>>, body: Body) -> Response {
    // The caller is authenticated (`gate`). Its body is read now, with a
    // limit on its size and on the time it takes.
    let body = match tokio::time::timeout(BODY_TIMEOUT, axum::body::to_bytes(body, MAX_BODY_BYTES))
        .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                "the request body is larger than this daemon reads, or broke off",
            )
                .into_response();
        }
        Err(_) => {
            return (
                StatusCode::REQUEST_TIMEOUT,
                "the request body did not arrive in time",
            )
                .into_response();
        }
    };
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
        .layer(axum::middleware::from_fn_with_state(sh.clone(), gate))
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

/// Takes the lock of the data directory, creating the directory if it is
/// not there. The returned file must be kept: the lock ends with it.
fn lock_datadir(datadir: &std::path::Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(datadir)
        .map_err(|e| format!("cannot create {}: {}", datadir.display(), e.kind()))?;
    let path = datadir.join(LOCK_FILE);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {}", path.display(), e.kind()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(format!(
            "another qubiqoin-walletd is running on the data directory {}; nothing was changed",
            datadir.display()
        )),
        Err(std::fs::TryLockError::Error(e)) => {
            Err(format!("cannot lock {}: {}", path.display(), e.kind()))
        }
    }
}

/// Says so in the log if the wallet file or the daemon's state can be read
/// by other accounts of this computer. The files are created for their
/// owner only; a file that was copied here, or a file system without
/// permissions, is not changed by the daemon.
fn warn_if_readable_by_others(cfg: &Config) {
    let mut files = vec![cfg.wallet.clone()];
    for name in [
        engine::STATE_FILE,
        engine::LEDGER_FILE,
        engine::STATE_KEY_FILE,
    ] {
        files.push(cfg.datadir.join(name));
    }
    for file in files {
        if file.is_file() && !qubiqoin_wallet_core::file::is_owner_only(&file) {
            tracing::warn!(
                "{} can be read by other accounts of this computer; restrict it to the account the daemon runs as",
                file.display()
            );
        }
    }
}

/// What the daemon prepared before its asynchronous runtime starts.
pub struct Prepared {
    cfg: Arc<Config>,
    core: Core,
    listener: std::net::TcpListener,
    auth: Auth,
    /// The lock of the data directory, held until the process ends.
    _lock: std::fs::File,
}

/// Everything of the start that blocks: the configuration (which may look
/// at the node URLs), the lock of the data directory, the state and the
/// node clients, the port and the credentials. It runs before the
/// asynchronous runtime does, because the blocking HTTP client of the node
/// source must not be made or dropped on a runtime thread (a build with
/// debug assertions stops there). Returns the exit code on failure.
pub fn prepare(args: &Args) -> Result<Prepared, i32> {
    let Some(filter) = log_filter(&args.log_level) else {
        eprintln!("qubiqoin-walletd: unknown log level: use error, warn, info, debug or trace");
        return Err(2);
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
    let cfg: Config =
        match crate::config::read_conf(args).and_then(|file| crate::config::resolve(args, file)) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("qubiqoin-walletd: {e}");
                return Err(2);
            }
        };
    if !cfg.wallet.is_file() {
        eprintln!(
            "qubiqoin-walletd: there is no wallet file at {}; make one with `qubiqoin-wallet-cli new`",
            cfg.wallet.display()
        );
        return Err(1);
    }
    let cfg = Arc::new(cfg);
    // One daemon per data directory. The lock is taken before anything in
    // the directory is read or written, and is held until the process
    // ends: a second start touches nothing of the first, not its cookie
    // and not its state.
    let lock = lock_datadir(&cfg.datadir).map_err(|e| {
        eprintln!("qubiqoin-walletd: {e}");
        1
    })?;
    let core = Core::open(cfg.clone()).map_err(|e| {
        eprintln!("qubiqoin-walletd: {e}");
        1
    })?;
    // The port before the cookie: a daemon that cannot listen writes no
    // credentials.
    let listener = std::net::TcpListener::bind(cfg.bind)
        .and_then(|l| l.set_nonblocking(true).map(|()| l))
        .map_err(|e| {
            eprintln!("qubiqoin-walletd: cannot listen on {}: {e}", cfg.bind);
            1
        })?;
    let auth = match (&cfg.rpcuser, &cfg.rpcpassword) {
        (Some(user), Some(password)) => Auth::with_password(user, password),
        _ => Auth::with_cookie(&cfg.datadir).map_err(|e| {
            eprintln!("qubiqoin-walletd: {e}");
            1
        })?,
    };
    Ok(Prepared {
        cfg,
        core,
        listener,
        auth,
        _lock: lock,
    })
}

/// Starts the daemon and runs it until it is told to stop: [`prepare`]
/// outside the runtime, then [`serve`] in it. Returns the process exit
/// code.
pub fn main_with(args: &Args) -> i32 {
    let prepared = match prepare(args) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            prepared.auth.remove_cookie();
            eprintln!("qubiqoin-walletd: cannot start: {e}");
            return 1;
        }
    };
    let code = runtime.block_on(serve(prepared));
    // A thread blocked on the console must not keep the process alive.
    runtime.shutdown_background();
    code
}

/// Runs a prepared daemon until it is told to stop. Returns the process
/// exit code.
pub async fn serve(prepared: Prepared) -> i32 {
    let Prepared {
        cfg,
        core,
        listener,
        auth,
        _lock,
    } = prepared;
    let listener = match TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            auth.remove_cookie();
            eprintln!("qubiqoin-walletd: cannot listen on {}: {e}", cfg.bind);
            // The node clients are not dropped on a runtime thread.
            let _ = tokio::task::spawn_blocking(move || drop(core)).await;
            return 1;
        }
    };
    warn_if_readable_by_others(&cfg);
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
    // The background work that needs the signer: the second half of
    // `name_register`, and more keys for the watch-only wallet whenever it
    // runs low while the wallet is unlocked (a first scan of the chain
    // asks for them as it finds addresses that were paid).
    let worker = {
        let sh = sh.clone();
        let mut stop = stop_rx.clone();
        let poll = cfg.poll;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop.changed() => break,
                    _ = tokio::time::sleep(poll) => {
                        crate::send::advance_registrations(&sh).await;
                        crate::send::refill_if_low(&sh).await;
                    }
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
    let served = axum::serve(
        Guarded::new(listener),
        app.into_make_service_with_connect_info::<ConnInfo>(),
    )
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
