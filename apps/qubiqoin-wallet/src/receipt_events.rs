//! Node events only wake the usual local mempool scanner. No transaction,
//! address, wallet credential or claimed balance travels over this stream.
use crate::app::App;
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::watch,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[derive(Clone, Copy, Default, Serialize)]
pub(crate) struct Signal {
    seq: u32,
    live: bool,
}

#[derive(Deserialize)]
pub(crate) struct Cursor {
    since: u32,
}

pub(crate) struct Feed {
    url: String,
    owner: String,
    touched: Instant,
    rx: watch::Receiver<Signal>,
}

fn endpoint(base: &str) -> Option<String> {
    if !crate::settings::node_url_ok(base) {
        return None;
    }
    let suffix = base.trim().trim_end_matches('/').strip_prefix("http")?;
    Some(format!("ws{suffix}/v1/ws"))
}

fn relevant(body: &str) -> bool {
    #[derive(Deserialize)]
    struct Event<'a> {
        r#type: &'a str,
    }
    serde_json::from_str::<Event>(body)
        .is_ok_and(|ev| matches!(ev.r#type, "tx" | "block" | "reorg"))
}

async fn listen(url: &str, tx: watch::Sender<Signal>) {
    loop {
        let config = WebSocketConfig::default()
            .read_buffer_size(8192)
            .max_frame_size(Some(32768))
            .max_message_size(Some(32768));
        let connector = if url.starts_with("wss://") {
            let roots =
                rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let tls = rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            Connector::Rustls(Arc::new(tls))
        } else {
            Connector::Plain
        };
        let attempt = connect_async_tls_with_config(url, Some(config), true, Some(connector));
        if let Ok(Ok((mut stream, _))) = timeout(Duration::from_secs(5), attempt).await {
            tx.send_modify(|s| {
                s.live = true;
                s.seq = s.seq.wrapping_add(1);
            });
            let mut budget = 256u32;
            let mut window = Instant::now();
            while let Some(Ok(msg)) = stream.next().await {
                if window.elapsed() >= Duration::from_secs(1) {
                    window = Instant::now();
                    budget = 256;
                }
                if budget == 0 {
                    break;
                }
                budget -= 1;
                match msg {
                    Message::Text(text) if relevant(&text) => {
                        tx.send_modify(|s| s.seq = s.seq.wrapping_add(1));
                    }
                    Message::Close(_) | Message::Binary(_) => break,
                    _ => {}
                }
            }
            tx.send_modify(|s| s.live = false);
        }
        // A custom node can disable WebSockets. Ordinary polling continues.
        sleep(Duration::from_secs(30)).await;
    }
}

pub(crate) async fn wait(
    State(app): State<Arc<App>>,
    Query(cursor): Query<Cursor>,
) -> Result<Json<Signal>, StatusCode> {
    let owner = app.active_id().ok_or(StatusCode::LOCKED)?;
    let a = Arc::clone(&app);
    let url = tokio::task::spawn_blocking(move || {
        a.source().ok().and_then(|source| endpoint(&source.label()))
    })
    .await
    .ok()
    .flatten()
    .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let mut rx = {
        let mut slot = app.receipt_feed.lock();
        if slot.as_ref().is_none_or(|feed| {
            feed.url != url || feed.owner != owner || feed.rx.has_changed().is_err()
        }) {
            let (tx, rx) = watch::channel(Signal::default());
            *slot = Some(Feed {
                url: url.clone(),
                owner: owner.clone(),
                touched: Instant::now(),
                rx,
            });
            let weak = Arc::downgrade(&app);
            let account = owner.clone();
            tokio::spawn(async move {
                let idle = async {
                    loop {
                        sleep(Duration::from_secs(1)).await;
                        let Some(app) = weak.upgrade() else { break };
                        if app.active_id().as_ref() != Some(&account)
                            || app
                                .receipt_feed
                                .lock()
                                .as_ref()
                                .is_none_or(|f| f.touched.elapsed() > Duration::from_secs(8))
                        {
                            break;
                        }
                    }
                };
                tokio::select! {
                    _ = tx.closed() => {},
                    _ = idle => {},
                    _ = listen(&url, tx.clone()) => {},
                }
            });
        }
        let feed = slot.as_mut().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        feed.touched = Instant::now();
        feed.rx.clone()
    };
    if rx.borrow_and_update().seq == cursor.since {
        let _ = timeout(Duration::from_secs(3), rx.changed()).await;
    }
    if app.active_id().as_ref() != Some(&owner) {
        return Err(StatusCode::LOCKED);
    }
    let signal = *rx.borrow();
    Ok(Json(signal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_feed_stays_on_the_configured_node() {
        assert_eq!(
            endpoint("https://example.org/").as_deref(),
            Some("wss://example.org/v1/ws")
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8070").as_deref(),
            Some("ws://127.0.0.1:8070/v1/ws")
        );
        for invalid in [
            "http://example.org",
            "https://user@example.org",
            "https://example.org/path",
            "file:///wallet",
        ] {
            assert_eq!(endpoint(invalid), None);
        }
    }

    #[test]
    fn ignore_balances_peers_and_malformed_hints() {
        for msg in [
            r#"{"type":"tx","amount":-1}"#,
            r#"{"type":"block"}"#,
            r#"{"type":"reorg"}"#,
        ] {
            assert!(relevant(msg));
        }
        for msg in [
            r#"{"type":"share"}"#,
            r#"{"type":"info"}"#,
            r#"{"type":"peers"}"#,
            r#"{"balance":10000}"#,
            "{",
        ] {
            assert!(!relevant(msg));
        }
    }
}
