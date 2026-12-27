//! Loopback-only public request relay. No money, credentials, addresses or
//! contact fields are accepted. Only the wallet's dedicated signing key can
//! mutate a request. See deploy/market.
mod book;
mod history;
mod quote;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use book::Book;
use qubiqoin_wallet_core::market::{Presence, Signed, is_hex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Semaphore;
struct Limits {
    since: Instant,
    total: usize,
    ips: HashMap<IpAddr, usize>,
}
impl Limits {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            total: 0,
            ips: HashMap::new(),
        }
    }
    fn charge(&mut self, ip: IpAddr, weight: usize) -> bool {
        if self.since.elapsed() >= Duration::from_secs(60) {
            *self = Self::new()
        }
        let bucket = match ip {
            IpAddr::V6(v) => IpAddr::V6(Ipv6Addr::from(u128::from(v) & (u128::MAX << 64))),
            other => other,
        };
        if self.total + weight > 16000 || self.ips.get(&bucket).copied().unwrap_or(0) + weight > 360
        {
            return false;
        }
        self.total += weight;
        *self.ips.entry(bucket).or_default() += weight;
        true
    }
}
struct Relay {
    fx: Option<std::path::PathBuf>,
    book: Mutex<Book>,
    limits: Mutex<Limits>,
    verify: Arc<Semaphore>,
    reads: Arc<Semaphore>,
}
type Shared = Arc<Relay>;
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn fail(code: StatusCode, reason: &str) -> Response {
    (code, Json(json!({"error":{"message":reason}}))).into_response()
}
fn denied() -> Response {
    fail(
        StatusCode::TOO_MANY_REQUESTS,
        "Market busy. Retry after one minute.",
    )
}
fn ok(v: Value) -> Response {
    Json(v).into_response()
}
fn allow(s: &Relay, h: &HeaderMap, n: usize) -> bool {
    let ip = h
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<IpAddr>().ok())
        .unwrap_or(IpAddr::from([127, 0, 0, 1]));
    s.limits.lock().is_ok_and(|mut l| l.charge(ip, n))
}
async fn feed(State(s): State<Shared>, h: HeaderMap) -> Response {
    if !allow(&s, &h, 1) {
        return denied();
    }
    let path = s.fx.clone();
    read(s, move |b| {
        let t = now();
        let fx = path.as_deref().and_then(|p| quote::read(p, t));
        let mut data = b.index(t, fx.as_ref());
        if let Some(fx) = fx {
            data["fx"] = fx;
        }
        if let Some(days) = path.as_deref().and_then(|p| quote::days(p, t)) {
            data["btc_usd_days"] = days;
        }
        ok(data)
    })
    .await
}

async fn observe(s: Shared, root: std::path::PathBuf) {
    let mut ticks = tokio::time::interval(Duration::from_secs(300));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let relay = s.clone();
        let path = root.clone();
        let result = tokio::task::spawn_blocking(move || {
            let checkpoint = {
                let Ok(mut book) = relay.book.lock() else {
                    return false;
                };
                let at = now();
                let fx = relay.fx.as_deref().and_then(|p| quote::read(p, at));
                book.checkpoint(at, fx.as_ref())
            };
            // An optional observation must never hold up the request journal.
            checkpoint.is_none_or(|history| history.persist(&path))
        })
        .await;
        if !matches!(result, Ok(true)) {
            eprintln!("Unable to save daily market observations.");
        }
    }
}
// Disk synchronization holds the write lock. A burst of readers must not
// occupy the two network workers or queue unlimited copies of a large feed.
async fn read(s: Shared, job: impl FnOnce(&Book) -> Response + Send + 'static) -> Response {
    let Ok(permit) = s.reads.clone().try_acquire_owned() else {
        return denied();
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Ok(b) = s.book.lock() else {
            return denied();
        };
        job(&b)
    })
    .await
    .unwrap_or_else(|_| denied())
}
async fn proof(State(s): State<Shared>, Path(id): Path<String>, h: HeaderMap) -> Response {
    if !allow(&s, &h, 3) {
        return denied();
    }
    read(s, move |b| {
        if is_hex(&id, 64)
            && let Some(p) = b.proof(&id, now())
        {
            return Json(p).into_response();
        }
        fail(StatusCode::NOT_FOUND, "Unknown request.")
    })
    .await
}
// Both message types reject unknown fields. The existing 80 KiB route,
// rate budgets and verifier concurrency bound apply to both.
#[derive(Deserialize)]
#[serde(untagged)]
enum Submission {
    Request(Signed),
    Presence(Presence),
}

async fn submit(State(s): State<Shared>, h: HeaderMap, body: axum::body::Bytes) -> Response {
    if !matches!(
        h.get("x-qbq-wallet").and_then(|v| v.to_str().ok()),
        Some("native-v1" | "chrome-v1")
    ) || h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) != Some("application/json")
    {
        return fail(StatusCode::BAD_REQUEST, "Signed wallet requests only.");
    }
    if !allow(&s, &h, 15) {
        return denied();
    }
    let Ok(permit) = s.verify.clone().try_acquire_owned() else {
        return denied();
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let Ok(event) = serde_json::from_slice::<Submission>(&body) else {
            return fail(StatusCode::BAD_REQUEST, "Malformed signed request.");
        };
        let signature = match &event {
            Submission::Request(request) => request.verify(),
            Submission::Presence(pulse) => {
                if pulse.deadline(now()).is_none() {
                    return fail(StatusCode::CONFLICT, "Stale presence.");
                }
                pulse.verify()
            }
        };
        let Ok(owner) = signature else {
            return fail(StatusCode::BAD_REQUEST, "Signature or terms rejected.");
        };
        let Ok(mut b) = s.book.lock() else {
            return denied();
        };
        let result = match event {
            Submission::Request(request) => b.accept(request, owner, now()),
            Submission::Presence(pulse) => b.presence(&pulse, &owner, now()),
        };
        match result {
            Ok(v) => ok(v),
            Err(msg) => fail(StatusCode::CONFLICT, msg),
        }
    })
    .await
    .unwrap_or_else(|_| denied())
}
#[tokio::main(worker_threads = 2)]
async fn main() -> std::io::Result<()> {
    let root = std::env::var_os("QBQ_MARKET_DATA")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| std::io::Error::other("Set QBQ_MARKET_DATA"))?;
    let port: u16 = std::env::var("QBQ_MARKET_PORT")
        .unwrap_or_else(|_| "40923".to_string())
        .parse()
        .map_err(std::io::Error::other)?;
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let relay = Arc::new(Relay {
        fx: std::env::var_os("QBQ_MARKET_FX").map(Into::into),
        book: Mutex::new(Book::load(&root, now())?),
        limits: Mutex::new(Limits::new()),
        verify: Arc::new(Semaphore::new(4)),
        reads: Arc::new(Semaphore::new(8)),
    });
    let _sampler = tokio::spawn(observe(relay.clone(), root));
    let app = Router::new()
        .route("/v1/market", get(feed).post(submit))
        .route("/v1/market/{id}", get(proof))
        .layer(DefaultBodyLimit::max(80 * 1024))
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .with_state(relay);
    axum::serve(listener, app).await
}
#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_wallet_core::{
        RecoveryPhrase,
        market::{self, Action, PRESENCE_TTL},
    };

    #[tokio::test]
    async fn only_a_recent_maker_pulse_shows_presence_and_leaves_no_journal_trace() {
        let dir = tempfile::tempdir().unwrap();
        let relay = Arc::new(Relay {
            fx: None,
            book: Mutex::new(Book::load(dir.path(), now()).unwrap()),
            limits: Mutex::new(Limits::new()),
            verify: Arc::new(Semaphore::new(1)),
            reads: Arc::new(Semaphore::new(1)),
        });
        let mut headers = HeaderMap::new();
        headers.insert("x-qbq-wallet", "native-v1".parse().unwrap());
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        let post = |body: Value| {
            let bytes = serde_json::to_vec(&body).unwrap();
            assert!(bytes.len() < 80 * 1024);
            submit(State(relay.clone()), headers.clone(), bytes.into())
        };
        let seller = RecoveryPhrase::generate().unwrap();
        let t = now();
        let event = market::sign(
            &seller,
            Action {
                kind: "publish".into(),
                side: "sell".into(),
                id: String::new(),
                qbq_qubits: 100_000_000,
                btc_sats: 2000,
                created: t,
                expires: t + 3600,
                nonce: "aa".repeat(16),
            },
        )
        .unwrap();
        assert_eq!(post(json!(event)).await.status(), StatusCode::OK);
        let path = dir.path().join(format!("{}.json", event.id()));
        let original = std::fs::read(&path).unwrap();
        let index = |at| relay.book.lock().unwrap().index(at, None);
        let outsider = Presence::sign(&RecoveryPhrase::generate().unwrap(), now()).unwrap();
        assert_eq!(post(json!(outsider)).await.status(), StatusCode::CONFLICT);
        let pulse = Presence::sign(&seller, now()).unwrap();
        let until = pulse.presence + PRESENCE_TTL;
        let mut changed = json!(pulse);
        changed["presence"] = json!(pulse.presence - 1);
        assert_eq!(post(changed).await.status(), StatusCode::BAD_REQUEST);
        let mut hybrid = json!(event);
        hybrid["presence"] = json!(pulse.presence);
        assert_eq!(post(hybrid).await.status(), StatusCode::BAD_REQUEST);
        assert!(index(now())["requests"][0]["maker_online_until"].is_null());
        for _ in 0..2 {
            assert_eq!(post(json!(pulse)).await.status(), StatusCode::OK);
            for section in ["requests", "activity"] {
                assert_eq!(index(now())[section][0]["maker_online_until"], until);
            }
        }
        // Replay at the deadline cannot extend availability.
        let maker = pulse.verify().unwrap();
        assert!(
            relay
                .book
                .lock()
                .unwrap()
                .presence(&pulse, &maker, until)
                .is_err()
        );
        assert_eq!(index(until)["requests"][0]["maker_online_until"], until);
        assert!(index(t + 3600)["activity"][0]["maker_online_until"].is_null());
        assert_eq!(std::fs::read(path).unwrap(), original);
        let restarted = Book::load(dir.path(), now()).unwrap();
        assert!(restarted.index(now(), None)["requests"][0]["maker_online_until"].is_null());
    }

    #[test]
    fn throttles_ipv6_prefixes_before_signature_verification() {
        let mut l = Limits::new();
        for _ in 0..24 {
            assert!(l.charge("2001:db8::1".parse().unwrap(), 15))
        }
        assert!(!l.charge("2001:db8::2".parse().unwrap(), 1));
        assert!(l.charge("2001:db8:0:1::1".parse().unwrap(), 1));
    }
}
