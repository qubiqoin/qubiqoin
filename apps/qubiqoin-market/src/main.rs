//! Loopback-only relay. V1 accepts legacy cancellations only. V2 verifies
//! previously funded quotes on both networks. No payment or settlement API.
mod book;
mod collateral;
mod quote;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use book::{Book, CANCEL_ONLY, Verified};
use qubiqoin_wallet_core::market::{Presence, Signed, is_hex};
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
    locked: Arc<collateral::Locked>,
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
async fn locked(State(s): State<Shared>, h: HeaderMap) -> Response {
    if !allow(&s, &h, 1) {
        return denied();
    }
    let Ok(permit) = s.reads.clone().try_acquire_owned() else {
        return denied();
    };
    tokio::task::spawn_blocking(move || {
        let _p = permit;
        ok(s.locked.index())
    })
    .await
    .unwrap_or_else(|_| denied())
}
async fn locked_status(State(s): State<Shared>, h: HeaderMap, Path(id): Path<String>) -> Response {
    locked_read(s, h, move |book| match book.status(&id) {
        Some(v) => ok(v),
        None => fail(StatusCode::NOT_FOUND, "Unknown locked quote."),
    })
    .await
}
async fn locked_recovery(State(s): State<Shared>, h: HeaderMap) -> Response {
    locked_read(s, h, |book| match book.recovery() {
        Some(v) => ok(v),
        None => fail(
            StatusCode::SERVICE_UNAVAILABLE,
            "Recovery hints unavailable.",
        ),
    })
    .await
}
async fn locked_read(
    s: Shared,
    h: HeaderMap,
    read: impl FnOnce(&collateral::Locked) -> Response + Send + 'static,
) -> Response {
    if !allow(&s, &h, 2) {
        return denied();
    }
    let Ok(permit) = s.reads.clone().try_acquire_owned() else {
        return denied();
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read(&s.locked)
    })
    .await
    .unwrap_or_else(|_| denied())
}

async fn feed(State(s): State<Shared>, h: HeaderMap) -> Response {
    if !allow(&s, &h, 1) {
        return denied();
    }
    let path = s.fx.clone();
    read(s, move |b| {
        let t = now();
        let fx = path.as_deref().and_then(|p| quote::read(p, t));
        let mut data = b.index(t);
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
        if let Ok(p) = serde_json::from_slice::<qubiqoin_wallet_core::locked_quote::Proof>(&body) {
            return match s.locked.submit(p) {
                Ok(receipt) => ok(receipt),
                Err(message) => fail(StatusCode::CONFLICT, message),
            };
        }
        // Preserve the v1 cancellation encoding. Reject legacy publication,
        // matching and presence traffic before expensive verification.
        let Ok(request) = serde_json::from_slice::<Signed>(&body) else {
            if serde_json::from_slice::<Presence>(&body).is_ok() {
                return fail(StatusCode::CONFLICT, CANCEL_ONLY);
            }
            return fail(StatusCode::BAD_REQUEST, "Malformed signed cancellation.");
        };
        if request.action.kind != "cancel" {
            return fail(StatusCode::CONFLICT, CANCEL_ONLY);
        }
        let Ok(verified) = Verified::verify(request) else {
            return fail(StatusCode::BAD_REQUEST, "Signature or terms rejected.");
        };
        let Ok(mut b) = s.book.lock() else {
            return denied();
        };
        match b.accept(verified, now()) {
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
        locked: collateral::Locked::open(&root)?,
        limits: Mutex::new(Limits::new()),
        verify: Arc::new(Semaphore::new(4)),
        reads: Arc::new(Semaphore::new(8)),
    });
    let app = Router::new()
        .route("/v1/market", get(feed).post(submit))
        .route("/v1/market/locked", get(locked))
        .route("/v1/market/locked/recovery", get(locked_recovery))
        .route("/v1/market/locked/{id}", get(locked_status))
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
    use book::fixture::{follow, legacy};
    use qubiqoin_wallet_core::RecoveryPhrase;

    #[tokio::test]
    async fn http_only_accepts_legacy_cancellation_and_its_exact_retry() {
        let dir = tempfile::tempdir().unwrap();
        let maker = RecoveryPhrase::generate().unwrap();
        let taker = RecoveryPhrase::generate().unwrap();
        let t = now();
        let record = legacy(dir.path(), &maker, Some(&taker), t);
        let path = dir.path().join(format!("{}.json", record.publish.id()));
        let original = std::fs::read(&path).unwrap();
        let relay = Arc::new(Relay {
            fx: None,
            locked: collateral::Locked::open(dir.path()).unwrap(),
            book: Mutex::new(Book::load(dir.path(), now()).unwrap()),
            limits: Mutex::new(Limits::new()),
            verify: Arc::new(Semaphore::new(1)),
            reads: Arc::new(Semaphore::new(1)),
        });
        let post = |body: Value, client: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-qbq-wallet", client.parse().unwrap());
            headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
            let bytes = serde_json::to_vec(&body).unwrap();
            assert!(bytes.len() < 80 * 1024);
            submit(State(relay.clone()), headers, bytes.into())
        };
        let pulse = Presence::sign(&maker, now()).unwrap();
        let mut new_terms = record.publish.action.clone();
        new_terms.nonce = "cd".repeat(16);
        let new_request = qubiqoin_wallet_core::market::sign(&maker, new_terms).unwrap();
        for denied in [
            json!(new_request),
            json!(record.publish),
            json!(record.matching),
            json!(pulse),
        ] {
            for client in ["native-v1", "chrome-v1"] {
                assert_eq!(
                    post(denied.clone(), client).await.status(),
                    StatusCode::CONFLICT
                );
            }
        }
        let cancel = follow(&record.publish, &taker, "cancel", now());
        let mut invalid = json!(cancel);
        invalid["action"]["btc_sats"] = json!(30000);
        assert_eq!(
            post(invalid, "native-v1").await.status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        assert_eq!(
            std::fs::read(dir.path().join("locked-v2/orders")).unwrap()[32..],
            *b"[]"
        );
        assert_eq!(relay.locked.index()["quotes"], json!([]));
        assert_eq!(
            relay.book.lock().unwrap().index(now())["legacy_requests"][0]["state"],
            "matched"
        );
        for client in ["native-v1", "chrome-v1"] {
            assert_eq!(post(json!(cancel), client).await.status(), StatusCode::OK);
        }
        let restarted = Book::load(dir.path(), now()).unwrap();
        assert_eq!(restarted.index(now())["activity"][0]["state"], "cancelled");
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
