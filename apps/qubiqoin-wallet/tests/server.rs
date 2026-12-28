//! The local server as a program on this computer sees it: real sockets,
//! hand-written HTTP requests, so that `Host`, `Origin` and every other
//! header are exactly what the test says.
//!
//! No DNA and no miner are started here: the launcher refuses, as it would
//! if the programs were missing. The end-to-end run with the real programs
//! is `tests/e2e_devnet.py`.

use qubiqoin_core::Network;
use qubiqoin_wallet::app::{App, Options};
use qubiqoin_wallet::proc::{Launcher, Spawned};
use qubiqoin_wallet::server::{CSP, TOKEN_HEADER};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

// Obviously fake: these exist only in tests.
const PASSWORD: &str = "test-only-not-a-real-password-1";
const OTHER_PASSWORD: &str = "test-only-another-fake-password-2";

struct NoPrograms;

impl Launcher for NoPrograms {
    fn launch(&self, _program: &Path, _args: &[String]) -> std::io::Result<Spawned> {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no programs in this test",
        ))
    }
}

struct Wallet {
    app: Arc<App>,
    addr: SocketAddr,
    token: String,
    thread: Option<std::thread::JoinHandle<anyhow::Result<()>>>,
    _dir: tempfile::TempDir,
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

impl Wallet {
    fn start(network: Network, fixture: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let app = App::new(
            Options {
                network,
                base_dir: dir.path().to_path_buf(),
                port: 0,
                headless: true,
                fixture,
                dna_api_port: Some(42795),
                dna_p2p_port: Some(42794),
            },
            Arc::new(NoPrograms),
        )
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let served = app.clone();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(qubiqoin_wallet::serve(served, tx))
        });
        let url = rx.recv().unwrap().unwrap();
        let (origin, token) = url.split_once("/#").unwrap();
        let addr: SocketAddr = origin.strip_prefix("http://").unwrap().parse().unwrap();
        assert!(addr.ip().is_loopback(), "bound to this computer only");
        assert_eq!(token.len(), 64, "256 random bits");
        Self {
            app,
            addr,
            token: token.to_string(),
            thread: Some(thread),
            _dir: dir,
        }
    }

    fn host(&self) -> String {
        self.addr.to_string()
    }

    /// A raw request with exactly these headers.
    fn raw(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&str>) -> Reply {
        let mut s = TcpStream::connect_timeout(&self.addr, Duration::from_secs(5)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
        let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if let Some(b) = body {
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        req.push_str("\r\n");
        if let Some(b) = body {
            req.push_str(b);
        }
        s.write_all(req.as_bytes()).unwrap();
        let mut buf = Vec::new();
        let _ = s.read_to_end(&mut buf);
        let text = String::from_utf8_lossy(&buf).to_string();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        let body = if head
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            dechunk(body)
        } else {
            body.to_string()
        };
        Reply {
            status,
            headers,
            body,
        }
    }

    /// A request as the wallet's own page sends it.
    fn get(&self, path: &str) -> Reply {
        let host = self.host();
        self.raw(
            "GET",
            path,
            &[("Host", &host), (TOKEN_HEADER, &self.token)],
            None,
        )
    }

    fn post(&self, path: &str, body: Value) -> Reply {
        let host = self.host();
        let origin = format!("http://{host}");
        self.raw(
            "POST",
            path,
            &[
                ("Host", &host),
                ("Origin", &origin),
                (TOKEN_HEADER, &self.token),
                ("Content-Type", "application/json"),
            ],
            Some(&body.to_string()),
        )
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.app.log.path()).unwrap_or_default()
    }
}

impl Drop for Wallet {
    fn drop(&mut self) {
        let _ = self.post("/api/quit", json!({}));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn dechunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 || tail.len() < n {
            break;
        }
        out.push_str(&tail[..n]);
        rest = tail[n..].trim_start_matches("\r\n");
    }
    out
}

#[test]
fn desktop_theme_is_applied_before_paint_and_does_not_override_the_companion() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    for (light, theme) in [(true, "light"), (false, "dark")] {
        let reply = w.post(
            "/api/settings",
            json!({"light_theme": light, "hide_header_balance": light}),
        );
        assert_eq!(reply.status, 200);
        let r = w.raw("GET", "/", &[("Host", &host)], None);
        assert!(r.body.contains(&format!(
            r#"data-wallet-theme="{theme}" data-theme="{theme}""#
        )));
        let chrome = w.raw("GET", "/chrome", &[("Host", &host)], None);
        assert_eq!(chrome.status, 200);
        assert!(!chrome.body.contains("data-wallet-theme="));
        assert_eq!(
            w.get("/api/state").json()["settings"]["hide_header_balance"],
            light
        );
    }
}

#[test]
fn the_page_is_served_under_a_strict_policy_and_without_cors() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    let r = w.raw("GET", "/", &[("Host", &host)], None);
    assert_eq!(r.status, 200);
    assert_eq!(r.header("content-security-policy"), Some(CSP));
    // The policy allows this origin only: no inline code, no other host.
    for part in [
        "default-src 'none'",
        "script-src 'self'",
        "style-src 'self'",
        "connect-src 'self'",
        "frame-ancestors 'none'",
        "form-action 'none'",
        "base-uri 'none'",
    ] {
        assert!(CSP.contains(part), "{part}");
    }
    assert!(!CSP.contains("unsafe-inline") && !CSP.contains("unsafe-eval"));
    assert!(!CSP.contains("http:") && !CSP.contains("https:") && !CSP.contains('*'));
    assert_eq!(r.header("x-frame-options"), Some("DENY"));
    assert_eq!(r.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(r.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert!(r.body.contains("QBQ Wallet"));
    assert!(r.body.contains(r#"<html lang="en" data-theme="dark">"#));
    assert!(
        r.body.find("/assets/theme-init.js").unwrap() < r.body.find("/assets/tokens.css").unwrap()
    );
    assert!(
        !r.body.contains(&w.token),
        "the page does not carry the token"
    );
    // No answer of any kind carries a CORS header.
    for reply in [
        r,
        w.get("/api/state"),
        w.raw("GET", "/api/state", &[("Host", &host)], None),
        w.raw("GET", "/assets/tokens.css", &[("Host", &host)], None),
        w.raw("GET", "/nothing-here", &[("Host", &host)], None),
    ] {
        assert!(
            !reply
                .headers
                .iter()
                .any(|(k, _)| k.to_ascii_lowercase().starts_with("access-control-")),
            "{:?}",
            reply.headers
        );
    }
    // A preflight is not answered: nothing may be sent from another origin.
    let pre = w.raw(
        "OPTIONS",
        "/api/state",
        &[
            ("Host", &host),
            ("Origin", "https://evil.example"),
            ("Access-Control-Request-Method", "POST"),
            ("Access-Control-Request-Headers", TOKEN_HEADER),
        ],
        None,
    );
    assert!(pre.status == 403 || pre.status == 405, "{}", pre.status);
    // Embedded files only; nothing outside them.
    assert_eq!(
        w.raw("GET", "/ui/app.js", &[("Host", &host)], None).status,
        200
    );
    assert_eq!(
        w.raw("GET", "/ui/../Cargo.toml", &[("Host", &host)], None)
            .status,
        404
    );
    assert_eq!(
        w.raw(
            "GET",
            "/assets/%2e%2e/%2e%2e/Cargo.toml",
            &[("Host", &host)],
            None
        )
        .status,
        404
    );
}

#[test]
fn only_requests_addressed_to_this_wallet_are_answered() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    let port = w.addr.port();
    let other_port = format!("127.0.0.1:{}", port.wrapping_add(1));
    let localhost = format!("localhost:{port}");
    let rebinding = format!("evil.example:{port}");
    let lookalike = format!("127.0.0.1.evil.example:{port}");
    // With the right token and everything else right, the Host decides.
    for bad in [
        "evil.example",
        rebinding.as_str(),
        lookalike.as_str(),
        localhost.as_str(),
        other_port.as_str(),
        "127.0.0.1",
        "",
    ] {
        let r = w.raw(
            "GET",
            "/api/state",
            &[("Host", bad), (TOKEN_HEADER, &w.token)],
            None,
        );
        // (An empty Host is already refused by the HTTP layer.)
        let refused = |s: u16| s == 403 || (bad.is_empty() && s == 400);
        assert!(refused(r.status), "Host {bad:?}: {}", r.status);
        let page = w.raw("GET", "/", &[("Host", bad)], None);
        assert!(refused(page.status), "the page itself, Host {bad:?}");
    }
    // Two Host headers are refused, whichever comes first.
    let r = w.raw(
        "GET",
        "/api/state",
        &[
            ("Host", &host),
            ("Host", "evil.example"),
            (TOKEN_HEADER, &w.token),
        ],
        None,
    );
    assert_ne!(r.status, 200);
    // No Host at all.
    let r = w.raw("GET", "/api/state", &[(TOKEN_HEADER, &w.token)], None);
    assert_ne!(r.status, 200);
    // The real one.
    assert_eq!(w.get("/api/state").status, 200);
    assert_eq!(
        w.raw("GET", "/api/ping", &[("Host", &host)], None).body,
        "qubiqoin-wallet"
    );
}

#[test]
fn requests_from_other_pages_are_refused() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    let own = format!("http://{host}");
    let other_port = format!("http://127.0.0.1:{}", w.addr.port().wrapping_add(1));
    let tls = format!("https://{host}");
    let suffix = format!("http://{host}.evil.example");
    for origin in [
        "https://evil.example",
        "http://evil.example",
        "null",
        "",
        "http://localhost",
        other_port.as_str(),
        tls.as_str(),
        suffix.as_str(),
        "file://",
    ] {
        // Even with the right Host and the right token.
        let r = w.raw(
            "POST",
            "/api/lock",
            &[
                ("Host", &host),
                ("Origin", origin),
                (TOKEN_HEADER, &w.token),
                ("Content-Type", "application/json"),
            ],
            Some("{}"),
        );
        assert_eq!(r.status, 403, "Origin {origin:?}");
        let r = w.raw(
            "GET",
            "/api/state",
            &[
                ("Host", &host),
                ("Origin", origin),
                (TOKEN_HEADER, &w.token),
            ],
            None,
        );
        assert_eq!(r.status, 403, "GET with Origin {origin:?}");
    }
    // A browser also says where a request comes from in Sec-Fetch-Site.
    for site in ["cross-site", "same-site"] {
        let r = w.raw(
            "GET",
            "/api/state",
            &[
                ("Host", &host),
                ("Sec-Fetch-Site", site),
                (TOKEN_HEADER, &w.token),
            ],
            None,
        );
        assert_eq!(r.status, 403, "Sec-Fetch-Site {site}");
    }
    // The wallet's own page.
    let r = w.raw(
        "GET",
        "/api/state",
        &[
            ("Host", &host),
            ("Origin", &own),
            ("Sec-Fetch-Site", "same-origin"),
            (TOKEN_HEADER, &w.token),
        ],
        None,
    );
    assert_eq!(r.status, 200);
    // A simple cross-site form post (no preflight) carries no JSON type and
    // a foreign origin: refused twice over.
    let r = w.raw(
        "POST",
        "/api/quit",
        &[
            ("Host", &host),
            (TOKEN_HEADER, &w.token),
            ("Content-Type", "text/plain"),
        ],
        Some("{}"),
    );
    assert_eq!(r.status, 415);
    assert_eq!(w.get("/api/state").status, 200, "the wallet did not quit");
}

#[test]
fn the_api_needs_the_session_token_in_its_header() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    let last = if w.token.ends_with('0') { '1' } else { '0' };
    let almost = format!("{}{last}", &w.token[..63]);
    assert_ne!(almost, w.token);
    let longer = format!("{}00", w.token);
    let cases: [Option<&str>; 5] = [None, Some(""), Some("0"), Some(&almost), Some(&longer)];
    for token in cases {
        let mut headers = vec![("Host", host.as_str())];
        if let Some(t) = token {
            headers.push((TOKEN_HEADER, t));
        }
        for path in ["/api/state", "/api/qr?d=abc", "/api/dna/details"] {
            let r = w.raw("GET", path, &headers, None);
            assert_eq!(r.status, 401, "{path} with token {token:?}");
            assert!(!r.body.contains("wallets"), "nothing leaks: {}", r.body);
        }
        let mut post = headers.clone();
        post.push(("Content-Type", "application/json"));
        let r = w.raw("POST", "/api/quit", &post, Some("{}"));
        assert_eq!(r.status, 401);
    }
    // The token in the address instead of the header is not accepted.
    let in_query = format!("/api/state?token={}", w.token);
    assert_eq!(
        w.raw("GET", &in_query, &[("Host", &host)], None).status,
        401
    );
    // The token in the address as well as in the header is refused too: it
    // must never be part of an address.
    assert_eq!(w.get(&in_query).status, 400);
    assert_eq!(w.get("/api/state").status, 200);
    // The token is not in the state, in the page or in the log.
    assert!(!w.get("/api/state").body.contains(&w.token));
    assert!(!w.log().contains(&w.token));
    // Only the session file inside the wallet's own data directory has it.
    let file = std::fs::read_to_string(w.app.dir.join(qubiqoin_wallet::INSTANCE_FILE)).unwrap();
    assert!(file.ends_with(&format!("/#{}", w.token)), "in the fragment");
    assert!(!file.contains('?'));
}

#[test]
fn chrome_pairing_is_single_use_read_only_and_revoked_by_locking() {
    let w = Wallet::start(Network::Devnet, false);
    let host = w.host();
    let navigate = [
        ("Host", host.as_str()),
        ("Sec-Fetch-Site", "cross-site"),
        ("Sec-Fetch-Mode", "navigate"),
        ("Sec-Fetch-Dest", "document"),
    ];
    assert_eq!(w.raw("GET", "/chrome", &navigate, None).status, 200);
    for path in [
        "/chrome?bad",
        "/",
        "/api/state",
        "/api/chrome/issue",
        "/ui/app.js",
    ] {
        assert_eq!(w.raw("GET", path, &navigate, None).status, 403);
    }
    assert_ne!(w.post("/api/chrome/issue", json!({})).status, 200);
    assert_eq!(
        w.post(
            "/api/wallets/create",
            json!({"name":"Companion","password":PASSWORD})
        )
        .status,
        200
    );
    let grant = w.post("/api/chrome/issue", json!({})).json();
    let secret = grant["code"].as_str().unwrap().rsplit('-').next().unwrap();
    let post = |path: &str, key: &str| {
        w.raw(
            "POST",
            path,
            &[
                ("Host", &host),
                (TOKEN_HEADER, key),
                ("Content-Type", "application/json"),
            ],
            Some("{}"),
        )
    };
    let read = |key: &str| {
        w.raw(
            "GET",
            "/api/state",
            &[("Host", &host), (TOKEN_HEADER, key)],
            None,
        )
    };
    assert_eq!(read(secret).status, 401);
    let res = post("/api/chrome/redeem", secret).json();
    let cap = res["token"].as_str().unwrap();
    assert_ne!(cap, w.token);
    assert_eq!(post("/api/chrome/redeem", secret).status, 401);
    assert_eq!(read(cap).status, 200);
    let scoped = read(cap).json();
    assert_eq!(scoped["wallets"].as_array().unwrap().len(), 1);
    assert_eq!(scoped["app"]["data_dir"], "");
    assert_eq!(scoped["settings"]["manual_peers"], json!([]));
    assert_eq!(scoped["qid_jobs"], json!([]));
    assert!(scoped["plan"].is_null());
    for path in [
        "/api/lock",
        "/api/open",
        "/api/settings",
        "/api/security/reveal",
        "/api/send/execute",
        "/api/bitcoin/psbt",
        "/api/recovery",
        "/api/recovery/vault",
        "/api/echange/keys",
        "/api/market/presence",
        "/api/chrome/issue",
        "/api/quit",
    ] {
        assert_eq!(post(path, cap).status, 401);
    }
    assert_eq!(w.post("/api/lock", json!({})).status, 200);
    assert_eq!(read(cap).status, 401);
    assert!(!w.log().contains(secret) && !w.log().contains(cap));
}

#[test]
fn passwords_and_phrases_never_reach_the_log_or_an_answer() {
    let w = Wallet::start(Network::Devnet, false);
    let created = w.post(
        "/api/wallets/create",
        json!({"name": "Test wallet", "password": PASSWORD}),
    );
    assert_eq!(created.status, 200, "{}", created.body);
    let created = created.json();
    let tokens: Vec<String> = created["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    assert_eq!(tokens.len(), 24);
    assert_eq!(created["fixture"], false);
    let id = created["id"].as_str().unwrap().to_string();
    let phrase = tokens.join(" ");

    let mut answers: Vec<String> = Vec::new();
    let mut note = |r: Reply| {
        answers.push(r.body.clone());
        r
    };

    let state = note(w.get("/api/state")).json();
    assert_eq!(state["unlocked"], true);
    assert_eq!(state["wallet"]["backup_confirmed"], false);
    assert_eq!(state["wallet"]["balance"]["available"], 0);

    // A weak password is refused with a hint, not echoed.
    let weak = note(w.post(
        "/api/wallets/create",
        json!({"name": "x", "password": "short"}),
    ));
    assert_eq!(weak.status, 400);

    // Lock; a wrong password; the right one.
    assert_eq!(note(w.post("/api/lock", json!({}))).status, 200);
    let locked = note(w.get("/api/state")).json();
    assert_eq!(locked["unlocked"], false);
    assert!(locked["wallet"].is_null(), "a locked wallet shows nothing");
    let wrong = note(w.post("/api/unlock", json!({"id": id, "password": OTHER_PASSWORD})));
    assert_eq!(wrong.status, 400);
    assert!(wrong.body.contains("Wrong password"));
    // Locked: what needs the wallet is refused.
    let r = note(w.post(
        "/api/send/plan",
        json!({"recipient": "alice.q", "amount": "1", "fee_rate": 1000}),
    ));
    assert!(r.status == 423 || r.status == 503, "{}", r.status);
    assert_eq!(
        note(w.post("/api/security/reveal", json!({"password": PASSWORD}))).status,
        423
    );
    assert_eq!(
        note(w.post("/api/unlock", json!({"id": id, "password": PASSWORD}))).status,
        200
    );

    // The phrase check names a position, never a word.
    let mut broken = tokens.clone();
    broken[4] = "notaword-07".into();
    let check = note(w.post("/api/phrase/check", json!({"phrase": broken.join(" ")})));
    let check = check.json();
    assert_eq!(check["ok"], false);
    assert_eq!(check["position"], 5);
    assert!(!check["message"].as_str().unwrap().contains("notaword"));
    assert_eq!(
        note(w.post("/api/phrase/check", json!({"phrase": phrase}))).json()["ok"],
        true
    );
    // Restoring with a broken phrase fails without repeating it.
    let r = note(w.post(
        "/api/wallets/restore",
        json!({"name": "r", "password": OTHER_PASSWORD, "phrase": broken.join(" ")}),
    ));
    assert_eq!(r.status, 400);
    assert!(r.body.contains("word 5"), "{}", r.body);

    // The backup quiz: wrong answers name positions only; right ones confirm.
    let quiz = note(w.post("/api/wallets/backup-quiz", json!({}))).json();
    let positions: Vec<usize> = quiz["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap() as usize)
        .collect();
    assert_eq!(positions.len(), 4);
    let wrong: Vec<Value> = positions
        .iter()
        .map(|p| json!({"position": p, "token": "wrong-00"}))
        .collect();
    let r = note(w.post("/api/wallets/confirm-backup", json!({"answers": wrong}))).json();
    assert_eq!(r["ok"], false);
    assert_eq!(r["wrong"].as_array().unwrap().len(), 4);
    let right: Vec<Value> = positions
        .iter()
        .map(|p| json!({"position": p, "token": tokens[p - 1]}))
        .collect();
    let r = w.post("/api/wallets/confirm-backup", json!({"answers": right}));
    assert_eq!(r.json()["ok"], true, "{}", r.body);
    assert_eq!(
        note(w.get("/api/state")).json()["wallet"]["backup_confirmed"],
        true
    );

    // Showing the phrase again needs the password again.
    let r = note(w.post("/api/security/reveal", json!({"password": OTHER_PASSWORD})));
    assert_eq!(r.status, 400);
    let shown = w.post("/api/security/reveal", json!({"password": PASSWORD}));
    assert_eq!(shown.status, 200);
    assert_eq!(shown.json()["tokens"].as_array().unwrap().len(), 24);

    // Changing the password: the old one stops working, the new one works.
    let r = note(w.post(
        "/api/security/password",
        json!({"current": OTHER_PASSWORD, "new": OTHER_PASSWORD}),
    ));
    assert_eq!(r.status, 400);
    let r = note(w.post(
        "/api/security/password",
        json!({"current": PASSWORD, "new": OTHER_PASSWORD}),
    ));
    assert_eq!(r.status, 200, "{}", r.body);
    note(w.post("/api/lock", json!({})));
    assert_eq!(
        note(w.post("/api/unlock", json!({"id": id, "password": PASSWORD}))).status,
        400
    );
    assert_eq!(
        note(w.post("/api/unlock", json!({"id": id, "password": OTHER_PASSWORD}))).status,
        200
    );

    // Nothing that was answered (other than the two answers whose purpose
    // is to show the phrase) repeats a password or a word of the phrase.
    for body in &answers {
        assert!(!body.contains(PASSWORD), "{body}");
        assert!(!body.contains(OTHER_PASSWORD), "{body}");
        for t in &tokens {
            assert!(!body.contains(t.as_str()), "a phrase word in: {body}");
        }
    }
    // The log saw all of it and holds none of it.
    let log = w.log();
    for event in [
        "wallet_created",
        "wallet_locked",
        "unlock_failed",
        "wallet_unlocked",
        "backup_confirmed",
        "phrase_revealed",
        "password_changed",
    ] {
        assert!(log.contains(event), "{event} is missing from the log");
    }
    assert!(!log.contains(PASSWORD) && !log.contains(OTHER_PASSWORD));
    for t in &tokens {
        assert!(!log.contains(t.as_str()), "a phrase word is in the log");
    }
    assert!(!log.contains("notaword"));
    // Nor does any other file of the data directory, except the encrypted
    // wallet file (which holds the phrase encrypted).
    let mut stack = vec![w.app.dir.clone()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains(PASSWORD), "{}", path.display());
            assert!(!text.contains(OTHER_PASSWORD), "{}", path.display());
            for t in &tokens {
                assert!(!text.contains(t.as_str()), "{}", path.display());
            }
        }
    }
}

/// A Recycle Bin that is a directory of the test, so that nothing of a test
/// ever lands in the real one.
struct DirTrash(std::path::PathBuf);

impl qubiqoin_wallet::vault::Trash for DirTrash {
    fn recycle(&self, files: &[std::path::PathBuf]) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.0)?;
        for f in files {
            std::fs::rename(f, self.0.join(f.file_name().unwrap()))?;
        }
        Ok(())
    }
}

fn find<'a>(state: &'a Value, id: &str) -> &'a Value {
    state["wallets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == id)
        .unwrap_or(&Value::Null)
}

#[test]
fn several_wallets_are_open_together_and_a_locked_one_shows_no_amount() {
    let w = Wallet::start(Network::Devnet, false);
    let mut ids = Vec::new();
    for name in ["Savings", "Spending", "Cold"] {
        let r = w.post(
            "/api/wallets/create",
            json!({"name": name, "password": PASSWORD}),
        );
        assert_eq!(r.status, 200, "{}", r.body);
        ids.push(r.json()["id"].as_str().unwrap().to_string());
    }
    let (a, b, c) = (&ids[0], &ids[1], &ids[2]);
    // Creating a wallet keeps the others unlocked; the newest is active.
    let s = w.get("/api/state").json();
    assert_eq!(s["active"], c.as_str());
    assert_eq!(s["wallet"]["name"], "Cold");
    assert_eq!(s["wallet_totals"]["unlocked"], 3);
    for id in &ids {
        assert_eq!(find(&s, id)["unlocked"], true);
        assert_eq!(find(&s, id)["balance"]["total"], 0);
        assert!(find(&s, id)["locks_in_secs"].as_u64().is_some());
    }

    // Lock one by its id: only that one.
    let r = w.post("/api/lock", json!({"id": c}));
    assert_eq!(r.status, 200, "{}", r.body);
    let s = w.get("/api/state").json();
    assert_eq!(s["unlocked"], false, "C was the active one");
    assert_eq!(find(&s, c)["unlocked"], false);
    assert!(
        find(&s, c)["balance"].is_null(),
        "no amount for a locked wallet"
    );
    assert!(find(&s, c)["locks_in_secs"].is_null());
    assert_eq!(find(&s, a)["unlocked"], true);
    assert_eq!(s["wallet_totals"]["unlocked"], 2);
    assert_eq!(s["wallet_totals"]["locked"], 1);

    // One click to an unlocked wallet: no password, nothing else locks.
    let r = w.post("/api/wallets/use", json!({"id": a}));
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["unlocked"], true);
    let s = w.get("/api/state").json();
    assert_eq!(s["unlocked"], true);
    assert_eq!(s["wallet"]["name"], "Savings");
    assert_eq!(find(&s, b)["unlocked"], true);
    // Unlocking an unlocked wallet only switches to it.
    let r = w.post("/api/unlock", json!({"id": b, "password": ""}));
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(w.get("/api/state").json()["wallet"]["name"], "Spending");
    // Unlocking the locked one keeps the other two.
    let r = w.post("/api/unlock", json!({"id": c, "password": PASSWORD}));
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(w.get("/api/state").json()["wallet_totals"]["unlocked"], 3);

    // "Never" is a choice and is said plainly; old minute values remain.
    let r = w.post("/api/settings", json!({"auto_lock_minutes": 0}));
    assert_eq!(r.status, 200, "{}", r.body);
    let st = r.json();
    assert_eq!(st["auto_lock_never"], true);
    assert_eq!(st["auto_lock_label"], "Never");
    assert!(
        st["auto_lock_sentence"]
            .as_str()
            .unwrap()
            .contains("anyone at this computer can spend")
    );
    assert!(w.get("/api/state").json()["locks_in_secs"].is_null());
    let r = w.post("/api/settings", json!({"auto_lock_minutes": 720}));
    assert_eq!(r.json()["auto_lock_label"], "12 hours");

    // Lock all.
    let r = w.post("/api/lock", json!({"all": true}));
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["locked"], 3);
    let s = w.get("/api/state").json();
    assert_eq!(s["wallet_totals"]["unlocked"], 0);
    assert_eq!(s["wallet_totals"]["total"], 0);
    assert!(
        s["wallets"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["balance"].is_null())
    );
    let log = w.log();
    assert!(log.contains("wallet_parked"));
    assert!(!log.contains(PASSWORD));
}

#[test]
fn deleting_a_wallet_takes_every_confirmation_and_goes_to_the_recycle_bin() {
    let w = Wallet::start(Network::Devnet, false);
    let bin = w.app.dir.join("test-bin");
    *w.app.trash.lock() = Arc::new(DirTrash(bin.clone()));
    let mut ids = Vec::new();
    for name in ["Old", "Main"] {
        let r = w.post(
            "/api/wallets/create",
            json!({"name": name, "password": PASSWORD}),
        );
        assert_eq!(r.status, 200, "{}", r.body);
        ids.push(r.json()["id"].as_str().unwrap().to_string());
    }
    let (old, main) = (ids[0].clone(), ids[1].clone());
    let file = format!("wallet-{old}.qbqw");
    let wallets = w.app.dir.join("wallets");
    assert_eq!(w.post("/api/lock", json!({"id": old})).status, 200);
    let del = |body: Value| w.post("/api/wallets/delete", body);

    // The name must be typed exactly.
    let r = del(json!({"id": old, "typed_name": "old", "password": PASSWORD}));
    assert_eq!(r.status, 400, "{}", r.body);
    // The backup was never confirmed: an explicit acknowledgement first.
    let r = del(json!({"id": old, "typed_name": "Old", "password": PASSWORD}));
    assert_eq!(r.status, 428, "{}", r.body);
    assert!(r.body.contains("never confirmed"), "{}", r.body);
    // Locked: its password, the right one.
    let base = json!({"id": old, "typed_name": " Old ", "confirm_no_backup": true});
    let r = del(base.clone());
    assert_eq!(r.status, 423, "{}", r.body);
    let mut wrong = base.clone();
    wrong["password"] = json!(OTHER_PASSWORD);
    let r = del(wrong);
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("Wrong password"));
    // For good needs its own confirmation.
    let mut forever = base.clone();
    forever["password"] = json!(PASSWORD);
    forever["permanent"] = json!(true);
    assert_eq!(del(forever).status, 428);
    assert!(wallets.join(&file).is_file(), "nothing happened yet");

    // To the Recycle Bin.
    let mut ok_req = base.clone();
    ok_req["password"] = json!(PASSWORD);
    let r = del(ok_req);
    assert_eq!(r.status, 200, "{}", r.body);
    let v = r.json();
    assert_eq!(v["how"], "recycle_bin");
    assert_eq!(v["files"], json!([file]));
    assert!(!wallets.join(&file).exists());
    assert!(bin.join(&file).is_file());
    let s = w.get("/api/state").json();
    assert!(find(&s, &old).is_null());
    assert_eq!(s["active"], main.as_str(), "the other one is untouched");
    assert_eq!(s["unlocked"], true);

    // Restored from the bin: listed again under its name within seconds.
    std::fs::rename(bin.join(&file), wallets.join(&file)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let s = w.get("/api/state").json();
        if find(&s, &old)["name"] == "Old" {
            assert_eq!(find(&s, &old)["unlocked"], false);
            break;
        }
        assert!(std::time::Instant::now() < deadline, "not listed again");
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(
        w.post("/api/unlock", json!({"id": old, "password": PASSWORD}))
            .status,
        200
    );

    // The active, unlocked wallet, deleted for good: no password needed
    // since it is unlocked; the other unlocked one becomes active.
    let r = del(
        json!({"id": old, "typed_name": "Old", "confirm_no_backup": true,
        "permanent": true, "confirm_permanent": true}),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.json()["how"], "permanent");
    assert!(!wallets.join(&file).exists() && !bin.join(&file).exists());
    let s = w.get("/api/state").json();
    assert_eq!(s["active"], main.as_str());
    assert_eq!(s["wallet"]["name"], "Main");
    assert_eq!(s["wallets"].as_array().unwrap().len(), 1);
    let log = w.log();
    assert!(log.contains("wallet_deleted") && log.contains("delete_refused"));
    assert!(!log.contains(PASSWORD) && !log.contains(OTHER_PASSWORD));
}

#[test]
fn the_screenshot_fixture_never_shows_a_real_phrase() {
    let w = Wallet::start(Network::Devnet, true);
    let r = w.post(
        "/api/wallets/create",
        json!({"name": "Fixture", "password": PASSWORD}),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let v = r.json();
    assert_eq!(v["fixture"], true);
    let tokens: Vec<&str> = v["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert_eq!(tokens.len(), 24);
    for (i, t) in tokens.iter().enumerate() {
        assert_eq!(*t, format!("example-{i:02}"));
    }
    let state = w.get("/api/state").json();
    assert_eq!(state["app"]["fixture"], true);
    let shown = w.post("/api/security/reveal", json!({"password": PASSWORD}));
    assert_eq!(shown.status, 200);
    let shown = shown.json();
    assert_eq!(shown["fixture"], true);
    assert_eq!(shown["tokens"][0], "example-00");
    assert_eq!(shown["tokens"][23], "example-23");
    // The password is still checked.
    assert_eq!(
        w.post("/api/security/reveal", json!({"password": OTHER_PASSWORD}))
            .status,
        400
    );
}

#[cfg(not(feature = "test-trust-root"))]
#[test]
fn updates_are_said_to_be_unavailable_in_a_build_without_a_release_key() {
    if qubiqoin_update::trust_root_kind() != qubiqoin_update::TrustRootKind::None {
        eprintln!("skipped: this build carries the release key (release-keys/)");
        return;
    }
    let w = Wallet::start(Network::Devnet, false);
    let s = w.get("/api/state").json();
    assert_eq!(s["update"]["state"]["state"], "no_release_key");
    let screen = &s["update"]["screen"];
    assert_eq!(screen["title"], "Updates are not available in this build");
    assert!(screen["text"].as_str().unwrap().contains("developer build"));
    assert_eq!(screen["can_check"], false);
    assert!(screen["banner"].is_null());
    assert_eq!(s["settings"]["auto_update"], true, "the default policy");
    // Asking again changes nothing and pretends nothing.
    let r = w.post("/api/update/check", json!({})).json();
    assert_eq!(r["state"]["state"], "no_release_key");
    // No install button, and the request behind it starts nothing: it is
    // refused with the reason, and the wallet keeps running.
    assert!(screen["install"].is_null());
    let r = w.post("/api/update/install", json!({}));
    assert_eq!(r.status, 409);
    let text = r.json()["error"].as_str().unwrap().to_string();
    assert!(text.contains("has no release key"), "{text}");
    assert!(text.ends_with("Nothing was started."), "{text}");
    assert_eq!(
        w.get("/api/state").json()["update"]["state"]["state"],
        "no_release_key"
    );
    // Turning automatic updates off is remembered.
    let r = w.post("/api/settings", json!({"auto_update": false}));
    assert_eq!(r.json()["auto_update"], false);
    assert_eq!(w.get("/api/state").json()["settings"]["auto_update"], false);
}

#[test]
fn links_and_settings_take_only_what_is_on_their_lists() {
    let w = Wallet::start(Network::Devnet, false);
    let r = w.post("/api/open", json!({"target": "website"})).json();
    assert_eq!(r["url"], "https://qubiqoin.com/");
    assert_eq!(r["opened"], false, "nothing is opened without a window");
    let news = w.post("/api/open", json!({"target": "news"})).json();
    assert_eq!(news["url"], "https://qubiqoin.com/news/");
    assert_eq!(news["opened"], false);
    assert_eq!(w.get("/api/talks").status, 404);
    assert_eq!(w.post("/api/talks", json!({})).status, 404);
    for target in ["docs", "download", "source", "releases", "security"] {
        let r = w.post("/api/open", json!({"target": target}));
        assert_eq!(r.status, 200, "{target}");
        let url = r.json()["url"].as_str().unwrap().to_string();
        assert!(qubiqoin_wallet::server::project_link(&url), "{url}");
    }
    for (target, id) in [
        ("https://evil.example", ""),
        ("evil", ""),
        ("talks", ""),
        ("moderation", ""),
        // Devnet is not on the public explorer: no link pretends it is.
        ("explorer", ""),
        ("explorer-tx", &"ab".repeat(32)),
        ("explorer-block", "12"),
        ("release", ""),
    ] {
        let r = w.post("/api/open", json!({"target": target, "id": id}));
        assert_eq!(r.status, 400, "{target}");
    }
    for no in [
        "http://qubiqoin.com/",
        "https://qubiqoin.com.evil.example/",
        "https://evil.example/qubiqoin.com/",
        "https://github.com/qubiqoin/../evil/repo",
        "https://github.com/evil/qubiqoin",
        "https://qubiqoin.com//evil",
        "https://qubiqoin.com/a b",
        "javascript:alert(1)",
        "file:///C:/Windows",
    ] {
        assert!(!qubiqoin_wallet::server::project_link(no), "{no}");
    }
    // Settings: values off the list are refused, and nothing is changed.
    let r = w.post("/api/settings", json!({"auto_lock_minutes": 100000}));
    assert_eq!(r.status, 400);
    let r = w.post("/api/settings", json!({"backend": "quantum"}));
    assert_eq!(r.status, 400);
    let r = w.post(
        "/api/settings",
        json!({"auto_lock_minutes": 5, "max_cpu": 900}),
    );
    assert_eq!(r.status, 200);
    let s = w.get("/api/state").json();
    assert_eq!(s["settings"]["auto_lock_minutes"], 5);
    assert_eq!(s["settings"]["mining"]["max_cpu"], 100);
    assert_eq!(s["settings"]["mining"]["resume"], false);
    // A Light DNA node must be https, or http on this computer or network.
    for node in ["http://evil.example", "javascript:alert(1)", "ftp://x"] {
        let r = w.post("/api/dna/mode", json!({"mode": "light", "node": node}));
        assert_eq!(r.status, 400, "{node}");
    }
    let r = w.post("/api/dna/mode", json!({"mode": "light"}));
    assert_eq!(r.status, 400, "Light DNA without a node is refused");
    assert_eq!(w.get("/api/state").json()["settings"]["dna_mode"], "full");
    assert_eq!(
        w.post("/api/dna/peer", json!({"peer": "not a peer"}))
            .status,
        400
    );
    // A request body that is too large is refused before anything reads it.
    let big = "x".repeat(200_000);
    let r = w.post("/api/phrase/check", json!({"phrase": big}));
    assert_eq!(r.status, 413);
}

#[test]
fn mining_does_not_start_without_the_start_request_and_needs_an_address() {
    let w = Wallet::start(Network::Devnet, false);
    std::thread::sleep(Duration::from_millis(2500));
    let s = w.get("/api/state").json();
    assert_eq!(s["miner"]["phase"], "stopped", "not on start");
    // No wallet was ever unlocked: there is no address to pay.
    let r = w.post(
        "/api/mining/start",
        json!({"backend": "cpu", "max_cpu": 50}),
    );
    assert_eq!(r.status, 400);
    assert!(r.body.contains("Unlock the wallet"), "{}", r.body);
    // Creating and unlocking a wallet does not start it either.
    let r = w.post(
        "/api/wallets/create",
        json!({"name": "Miner", "password": PASSWORD}),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    std::thread::sleep(Duration::from_millis(2500));
    let s = w.get("/api/state").json();
    assert_eq!(s["unlocked"], true);
    assert_eq!(s["miner"]["phase"], "stopped", "not on unlock");
    let mining_address = s["wallet"]["mining"]["address"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(mining_address.starts_with("dqbq1"));
    // Pressing Start reaches the launcher (which has no program here) and
    // says so; the miner would have been given the address file only.
    let r = w.post(
        "/api/mining/start",
        json!({"backend": "cpu", "max_cpu": 50}),
    );
    assert_eq!(r.status, 400);
    assert!(r.body.contains("could not be started"), "{}", r.body);
    let s = w.get("/api/state").json();
    assert_eq!(s["miner"]["phase"], "error");
    assert_eq!(s["miner"]["problem"]["code"], "not_started");
    let file = std::fs::read_to_string(w.app.dir.join("miner-address.txt")).unwrap();
    assert_eq!(file.trim(), mining_address);
    // The DNA could not be started either, and the page is told why.
    assert_eq!(s["chain"]["stage"], "failed");
    assert!(
        s["chain"]["dna"]["problem"]
            .as_str()
            .unwrap()
            .contains("could not be started")
    );
}
