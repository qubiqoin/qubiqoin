//! Short-lived Chrome capabilities for read-only browser sessions.
//! No browser origin is added to the wallet's trusted origins.
use crate::app::App;
use crate::server::same;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Session {
    code: Option<(String, Instant)>,
    paired: Option<(String, Instant)>,
}

impl Session {
    // The exchange of the code and the token happens only on the local page.
    // A paired tab cannot create a new grant, sign, change settings or unlock.
    pub(crate) fn accept(&self, given: &[u8], path: &str, method: &Method) -> bool {
        let valid = |grant: &Option<(String, Instant)>| {
            grant.as_ref().is_some_and(|(secret, expiry)| {
                Instant::now() < *expiry && same(given, secret.as_bytes())
            })
        };
        if path == "/api/chrome/redeem" && method == Method::POST {
            return valid(&self.code);
        }
        valid(&self.paired)
            && match *method {
                Method::GET => matches!(
                    path,
                    "/api/state"
                        | "/api/qr"
                        | "/api/qid/lookup"
                        | "/api/history/detail"
                        | "/api/dna/details"
                        | "/api/dashboard"
                        | "/api/send/options"
                        | "/api/mining/devices"
                        | "/api/echange"
                ),
                Method::POST => matches!(
                    path,
                    "/api/send/check"
                        | "/api/bitcoin/status"
                        | "/api/echange/preview"
                        | "/api/market/feed"
                ),
                _ => false,
            }
    }
}

fn error(msg: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error":msg}))).into_response()
}

pub async fn chrome(
    State(app): State<Arc<App>>,
    Path(op): Path<String>,
    headers: axum::http::HeaderMap,
) -> Response {
    if app.active_id().is_none() {
        return error("Unlock your wallet first.");
    }
    let mut s = app.companion.lock();
    let now = Instant::now();
    match op.as_str() {
        "issue" => {
            let secret = hex::encode(rand::random::<[u8; 16]>());
            s.code = Some((secret.clone(), now + Duration::from_secs(90)));
            let port = app
                .origin
                .lock()
                .rsplit(':')
                .next()
                .unwrap_or_default()
                .to_owned();
            Json(json!({"code":format!("QBQ-{port}-{secret}")})).into_response()
        }
        "revoke" => {
            s.code = None;
            s.paired = None;
            Json(json!({"ok":true})).into_response()
        }
        "redeem" => {
            let given = headers
                .get(crate::server::TOKEN_HEADER)
                .map(|x| x.as_bytes())
                .unwrap_or_default();
            if !s.accept(given, "/api/chrome/redeem", &Method::POST) {
                return error("Code expired or already used.");
            }
            s.code = None;
            let token = hex::encode(rand::random::<[u8; 32]>());
            s.paired = Some((token.clone(), now + Duration::from_secs(900)));
            Json(json!({"token":token})).into_response()
        }
        _ => error("Unknown pairing action."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grant_scope_and_expiry() {
        let mut s = Session {
            code: Some(("one".into(), Instant::now() + Duration::from_secs(30))),
            paired: Some(("two".into(), Instant::now() + Duration::from_secs(30))),
        };
        assert!(s.accept(b"one", "/api/chrome/redeem", &Method::POST));
        assert!(!s.accept(b"one", "/api/state", &Method::GET));
        assert!(s.accept(b"two", "/api/state", &Method::GET));
        assert!(!s.accept(b"two", "/api/talks", &Method::GET));
        for path in [
            "/api/chrome/issue",
            "/api/lock",
            "/api/open",
            "/api/send/execute",
            "/api/security/reveal",
            "/api/quit",
            "/api/wallets/delete",
            "/api/bitcoin/receive",
            "/api/talks",
            "/api/settings",
            "/api/activity",
        ] {
            assert!(!s.accept(b"two", path, &Method::POST));
        }
        s.paired = Some(("two".into(), Instant::now()));
        assert!(!s.accept(b"two", "/api/state", &Method::GET));
    }
}
