// Derived from Genoryn Krypton (apps/krypton-wallet); see NOTICE.

//! The QUBIQOIN desktop wallet.
//!
//! A native window (WebView2 on Windows) shows a page served by a local
//! server on `127.0.0.1`; the server holds the wallet, supervises the
//! wallet's own DNA (`qubiqoind`) and miner (`qubiqoin-miner`) as child
//! processes, and talks to the DNA over its REST API.
//!
//! Module map:
//!
//! * [`server`]: the local server and its protections; every route.
//! * [`app`]: the application state and the background work.
//! * [`chain`]: the node client and the verifying chain source.
//! * [`dna`], [`miner`], [`proc`]: the supervised child processes.
//! * [`vault`]: the wallet files of this installation.
//! * [`spend`], [`qidjobs`]: planning, signing and sending transactions.
//! * [`view`]: what the page is shown about a wallet.
//! * [`dashboard`]: the chain data of the full-screen dashboard and the DNA Map.
//! * [`update`]: what the page is shown about updates.
//! * [`settings`], [`amount`], [`qr`], [`oplog`], [`assets`], [`window`].

#![forbid(unsafe_code)]

pub mod amount;
pub mod app;
pub mod assets;
mod bitcoin;
pub mod chain;
#[cfg(test)]
mod channel;
mod companion;
pub mod dashboard;
pub mod dna;
mod echange;
mod fx;
mod incoming;
pub mod install;
mod market;
pub mod miner;
mod observer;
pub mod oplog;
mod plans;
pub mod proc;
pub mod qidjobs;
pub mod qr;
mod receipt_events;
pub mod server;
pub mod settings;
pub mod spend;
pub mod update;
pub mod vault;
pub mod view;
pub mod window;

use anyhow::{Result, anyhow};
use app::App;
use std::sync::Arc;

/// The file a running wallet leaves its address in, for a second start.
pub const INSTANCE_FILE: &str = "wallet-instance.url";

/// Runs the local server until the wallet quits. Sends the window's address
/// (with the session token in its fragment) once it listens.
pub async fn serve(app: Arc<App>, ready: std::sync::mpsc::Sender<Result<String>>) -> Result<()> {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", app.opts.port)).await {
        Ok(l) => l,
        Err(e) => {
            let _ = ready.send(Err(anyhow!(
                "cannot listen on 127.0.0.1:{}: {e}",
                app.opts.port
            )));
            return Err(e.into());
        }
    };
    let addr = listener.local_addr()?;
    let origin = format!("http://{addr}");
    *app.origin.lock() = origin.clone();
    // The token travels in the fragment: a browser keeps it to itself.
    let url = format!("{origin}/#{}", app.token);
    let instance_file = app.dir.join(INSTANCE_FILE);
    let _ = std::fs::write(&instance_file, &url);
    // The address with its token is in that file only (inside the user's
    // own data directory): printed, it would end up in scrollback and logs.
    println!(
        "QUBIQOIN wallet ({}) running at {origin}/ (the link with its session token is in {})",
        app.network.as_str(),
        instance_file.display()
    );
    {
        let a = app.clone();
        tokio::task::spawn_blocking(move || a.apply_dna_mode()).await?;
    }
    let background = app::spawn_background(app.clone());
    let presence = tokio::spawn(market::maintain_presence(app.clone()));
    let _ = ready.send(Ok(url));
    let router = server::router(app.clone());
    let q = app.clone();
    let served = axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = q.quit.notified() => {},
            }
        })
        .await;
    presence.abort();
    let _ = std::fs::remove_file(&instance_file);
    // The miner and the DNA are asked to end, waited for, and killed only
    // as the last resort.
    let a = app.clone();
    tokio::task::spawn_blocking(move || {
        a.shutdown();
        let _ = background.join();
    })
    .await?;
    served?;
    Ok(())
}

/// Starts this program again on another network. The new process uses the
/// same options except `--network`. True when it was started.
/// Set for the wallet that [`relaunch`] starts. Its window was asked for by
/// a click in the window that is closing, so it comes to the front
/// (`window::show`); a newly started process is not given the foreground by
/// Windows once the window that started it is gone.
pub const RELAUNCHED_ENV: &str = "QUBIQOIN_WALLET_RELAUNCHED";

pub fn relaunch(app: &App, network: qubiqoin_core::Network) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut args: Vec<String> = Vec::new();
    let mut skip = false;
    for a in std::env::args().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if a == "--network" {
            skip = true;
            continue;
        }
        if a.starts_with("--network=") {
            continue;
        }
        args.push(a);
    }
    args.push("--network".into());
    args.push(network.as_str().into());
    let started = proc::hidden(
        std::process::Command::new(exe)
            .args(&args)
            .env(RELAUNCHED_ENV, "1"),
    )
    .spawn()
    .is_ok();
    app.log.line(
        "relaunch",
        &[("network", &network.as_str()), ("started", &started)],
    );
    started
}

/// If a wallet already runs on this data directory, its address.
pub fn running_instance(dir: &std::path::Path, patient: bool) -> Option<String> {
    use std::io::{Read, Write};
    let (connect, read) = if patient { (2_000, 6_000) } else { (600, 800) };
    let url = std::fs::read_to_string(dir.join(INSTANCE_FILE)).ok()?;
    let host = url
        .trim()
        .strip_prefix("http://")?
        .split('/')
        .next()?
        .to_string();
    let addr: std::net::SocketAddr = host.parse().ok()?;
    // The file is only a hint: the window opens nothing but a wallet on this
    // computer.
    if !addr.ip().is_loopback() {
        return None;
    }
    let mut s =
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(connect))
            .ok()?;
    s.set_read_timeout(Some(std::time::Duration::from_millis(read)))
        .ok()?;
    write!(s, "GET /api/ping HTTP/1.0\r\nHost: {host}\r\n\r\n").ok()?;
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    buf.contains(server::PING).then(|| url.trim().to_string())
}

/// Asks the wallet that already runs to show its window. True when it has a
/// native window and did.
pub fn ask_main_window(url: &str) -> bool {
    use std::io::{Read, Write};
    let Some((origin, token)) = url.trim().split_once("/#") else {
        return false;
    };
    let Some(host) = origin.strip_prefix("http://") else {
        return false;
    };
    let Ok(addr) = host.parse::<std::net::SocketAddr>() else {
        return false;
    };
    if !addr.ip().is_loopback() || token.is_empty() || !token.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return false;
    }
    let Ok(mut s) =
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(2_000))
    else {
        return false;
    };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(4_000)));
    let body = "{}";
    let sent = write!(
        s,
        "POST /api/window HTTP/1.0\r\nHost: {host}\r\n{}: {token}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        server::TOKEN_HEADER,
        body.len()
    );
    if sent.is_err() {
        return false;
    }
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    buf.starts_with("HTTP/1.") && buf.contains(" 200 ") && buf.contains("\"native\":true")
}
