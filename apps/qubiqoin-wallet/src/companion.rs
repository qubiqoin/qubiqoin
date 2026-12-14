//! Short-lived Chrome capabilities and a separate, opt-in Talks client.
//! No browser origin is added to the wallet's trusted origins.
use crate::app::App;
use crate::server::same;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

#[derive(Default)]
pub(crate) struct Session {
    code: Option<(String, Instant)>,
    paired: Option<(String, Instant)>,
    chat: Option<(Zeroizing<String>, String)>,
    pending_chat: Option<[u8; 16]>,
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
                        | "/api/talks"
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

    fn finish_pairing(&mut self, attempt: [u8; 16]) -> bool {
        if self.pending_chat != Some(attempt) {
            return false;
        }
        self.pending_chat = None;
        true
    }
}

// Only the code alphabet issued by the site may leave this device.
fn talks_code(value: &str) -> Option<String> {
    let code = value.trim();
    if code.len() != 12
        && !(code.len() == 14
            && [4, 9]
                .iter()
                .all(|&i| matches!(code.as_bytes()[i], b'-' | b' ')))
    {
        return None;
    }
    let normalized = code.replace(['-', ' '], "").to_ascii_uppercase();
    (normalized.len() == 12
        && normalized
            .bytes()
            .all(|b| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&b)))
    .then_some(normalized)
}

fn valid_link(token: &str, username: &str) -> bool {
    token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && (3..=24).contains(&username.len())
        && username
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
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

async fn request(path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value, String> {
    let fail = || "Talks is unavailable. Check your connection and try again.".to_owned();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(9))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|_| fail())?;
    let url = format!("https://qubiqoin.com/api/talks/{path}");
    let mut req = if let Some(data) = body {
        client.post(url).json(&data)
    } else {
        client.get(url)
    };
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let mut response = req.send().await.map_err(|_| fail())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| fail())? {
        if bytes.len() + chunk.len() > 384 * 1024 {
            return Err(fail());
        }
        bytes.extend_from_slice(&chunk);
    }
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            400 | 403 => {
                if let Ok(reply) = serde_json::from_slice::<Value>(&bytes)
                    && let Some(text) = reply["error"].as_str()
                    && text.len() <= 180
                    && !text.chars().any(char::is_control)
                {
                    return Err(text.to_string());
                }
                "Talks refused the request. Check your message."
            }
            401 => "Your Talks session expired. Pair again.",
            429 => "Too many requests. Wait before trying again.",
            _ => return Err(fail()),
        }
        .into());
    }
    serde_json::from_slice(&bytes).map_err(|_| fail())
}

// Every client reads the same public conversation. Only a canonical,
// JavaScript-safe positive message ID may enter the upstream URL.
fn messages_path(before: Option<&str>) -> Option<String> {
    let Some(raw) = before else {
        return Some("messages".to_owned());
    };
    let id = raw.parse::<u64>().ok()?;
    (id > 0 && id <= 9_007_199_254_740_991 && raw == id.to_string())
        .then(|| format!("messages?before={id}"))
}

pub async fn read_chat(
    State(app): State<Arc<App>>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Some(id) = app.active_id() else {
        return error("Unlock your wallet first.");
    };
    let Some(path) = messages_path(query.get("before").map(String::as_str)) else {
        return error("Invalid message cursor.");
    };
    match request(&path, None, None).await {
        Ok(v) if v["messages"].is_array() => {
            let session = app.companion.lock();
            if app.active_id().as_ref() != Some(&id) {
                return error("Wallet changed. Please reconnect.");
            }
            let username = session.chat.as_ref().map(|x| x.1.clone());
            Json(json!({
                "messages":v["messages"], "username":username,
                "members":v["members"], "online":v["online"],
                "nextBefore":v["nextBefore"], "pinned":v["pinned"]
            }))
            .into_response()
        }
        _ => error("Can't reach Talks. The chat needs an internet connection."),
    }
}

pub async fn write_chat(State(app): State<Arc<App>>, Json(data): Json<Value>) -> Response {
    let Some(id) = app.active_id() else {
        return error("Unlock your wallet first.");
    };
    if let Some(raw) = data.get("code") {
        let Some(code) = raw.as_str().and_then(talks_code) else {
            return error("Invalid pairing code.");
        };
        // A lock or a switch discards the session. Even re-opening the same
        // wallet cannot restore an old attempt or supersede a newer pairing.
        let attempt = rand::random::<[u8; 16]>();
        {
            let mut session = app.companion.lock();
            if app.active_id().as_ref() != Some(&id) {
                return error("Wallet changed. Please reconnect.");
            }
            session.pending_chat = Some(attempt);
        }
        let response = request("pair", Some(json!({"code":code})), None).await;
        let mut session = app.companion.lock();
        if !session.finish_pairing(attempt) || app.active_id() != Some(id) {
            return error("Pairing cancelled. Please reconnect.");
        }
        let v = match response {
            Ok(v) => v,
            Err(e) => return error(&e),
        };
        let (Some(token), Some(name)) = (v["token"].as_str(), v["user"]["username"].as_str())
        else {
            return error("Unexpected Talks response.");
        };
        if !valid_link(token, name) {
            return error("Unexpected Talks response.");
        }
        session.chat = Some((Zeroizing::new(token.to_owned()), name.to_owned()));
        return Json(json!({"username":name})).into_response();
    }
    let disconnect = data["disconnect"] == true;
    let Some((token, _)) = ({
        let mut s = app.companion.lock();
        if app.active_id().as_ref() != Some(&id) {
            return error("Wallet changed. Please reconnect.");
        }
        if disconnect {
            s.pending_chat = None;
            s.chat.take()
        } else {
            s.chat.clone()
        }
    }) else {
        return error("Pair with Talks on the website first.");
    };
    let (path, body) = if disconnect {
        ("logout", json!({}))
    } else if let Some(emoji) = data["emoji"].as_str() {
        ("react", json!({"emoji":emoji,"id":data["id"]}))
    } else {
        let text = data["text"].as_str().unwrap_or("").trim();
        if text.is_empty() || text.chars().count() > 1000 {
            return error("Write a message of 1 to 1000 characters.");
        }
        let mut message = json!({"text":text});
        if !data["replyTo"].is_null() {
            let Some(parent) = data["replyTo"]
                .as_u64()
                .filter(|n| (1..=9_007_199_254_740_991).contains(n))
            else {
                return error("Invalid reply.");
            };
            message["replyTo"] = json!(parent);
        }
        ("messages", message)
    };
    match request(path, Some(body), Some(&token)).await {
        Ok(_) => Json(json!({"ok":true})).into_response(),
        Err(e) => {
            if e.starts_with("Your Talks session expired") {
                let mut session = app.companion.lock();
                if session.chat.as_ref().is_some_and(|(t, _)| *t == token) {
                    session.chat = None;
                }
            }
            error(&e)
        }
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
            ..Default::default()
        };
        assert!(s.accept(b"one", "/api/chrome/redeem", &Method::POST));
        assert!(!s.accept(b"one", "/api/state", &Method::GET));
        assert!(s.accept(b"two", "/api/state", &Method::GET));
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

    #[test]
    fn talks_uses_one_feed_and_a_bounded_history_cursor() {
        assert_eq!(messages_path(None).as_deref(), Some("messages"));
        assert_eq!(
            messages_path(Some("285")).as_deref(),
            Some("messages?before=285")
        );
        for bad in [
            "",
            "0",
            "-1",
            "+1",
            "0042",
            "1&channel=help",
            "9007199254740992",
        ] {
            assert!(messages_path(Some(bad)).is_none());
        }
    }

    #[test]
    fn talks_validates_codes_and_replies() {
        for input in ["ABCD-EFGH-2345", "abcd efgh 2345", "abcdefgh2345"] {
            assert_eq!(talks_code(input).as_deref(), Some("ABCDEFGH2345"));
        }
        for bad in [
            "",
            "ABCD-EFGH-234",
            "ABCD-I0O1-2345",
            "ABCD-EFGH-2345!",
            "abcd/efgh2345",
            "🍵",
        ] {
            assert_eq!(talks_code(bad), None);
        }
        assert!(valid_link(&"a".repeat(43), "alice_22"));
        assert!(!valid_link(&"a".repeat(42), "alice_22"));
        assert!(!valid_link(&"\n".repeat(43), "alice_22"));
        assert!(!valid_link(&"a".repeat(43), "Alice 22"));
    }

    #[test]
    fn talks_accepts_only_the_current_attempt_once() {
        let mut session = Session {
            pending_chat: Some([2; 16]),
            ..Default::default()
        };
        assert!(!session.finish_pairing([1; 16]));
        assert!(session.finish_pairing([2; 16]));
        assert!(!session.finish_pairing([2; 16]));
        let mut reset = Session::default();
        assert!(!reset.finish_pairing([2; 16]));
    }
}
