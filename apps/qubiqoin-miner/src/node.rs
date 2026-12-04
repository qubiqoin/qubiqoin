// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `Client`,
// `answer`, `clean`); see NOTICE.

//! The miner's side of the work protocol of `docs/spec/api.md`:
//!
//! ```text
//! POST /v1/mining/template  {"address": "<payout address>"}
//!   -> {job_id, header (hex, nonce zero), height, difficulty,
//!       share_difficulty, epoch, seed}
//! POST /v1/mining/submit    {"job_id": <as received>, "nonce": <u64>}
//!   -> {accepted: true, kind: "share" | "block", hash}
//!      or the rejection reason
//! ```
//!
//! Errors follow section 1 of that document: an HTTP status plus
//! `{"error": {"code": "...", "message": "..."}}`. A rejection may also come
//! as `{"accepted": false, "reason": "..."}`. Both forms are understood.
//!
//! Nothing a node sends is trusted: answers are read up to a fixed size,
//! templates are verified by [`crate::work`], and text from the node is
//! cleaned before it is printed.

use serde_json::{Value, json};
use std::time::Duration;

/// The most a node's answer may be: a mining job is a few kilobytes.
const MAX_ANSWER: u64 = 4 << 20;

/// Why a request to the node gave no usable answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeError {
    /// No HTTP answer at all (refused, timed out, not a node).
    Unreachable(String),
    /// The node answered with an error status.
    Status { status: u16, message: String },
    /// The node answered with something that is not the API's JSON.
    Malformed(String),
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(m) => write!(f, "the node cannot be reached: {m}"),
            Self::Status { status, message } => write!(f, "the node answered {status}: {message}"),
            Self::Malformed(m) => write!(f, "the node's answer is not understood: {m}"),
        }
    }
}

impl std::error::Error for NodeError {}

/// What the node did with a submitted nonce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submission {
    /// Credited as a share, or accepted as a block.
    Accepted { block: bool, hash: String },
    /// The job is no longer current (the tip moved on). Not a fault of the
    /// miner or of the solution.
    Stale(String),
    /// The node could not look at the solution now (it is busy checking
    /// work, or limits requests). Nothing was decided about the solution:
    /// it is worth sending again.
    Busy(String),
    /// Refused for another reason.
    Rejected(String),
}

/// Text from the node as this miner prints it: control characters replaced
/// and the length bounded, so a node cannot write lines of its own into the
/// log or into the JSON event stream.
pub fn clean(s: &str) -> String {
    s.chars()
        .take(300)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// The reason inside an error or rejection body, in either form.
fn reason_of(v: &Value) -> (String, String) {
    let text = |v: &Value| v.as_str().map(clean).unwrap_or_default();
    let error = v.get("error");
    let code = error
        .and_then(|e| e.get("code"))
        .map(text)
        .unwrap_or_default();
    let message = [
        error.and_then(|e| e.get("message")).map(text),
        error.map(text),
        v.get("reason").map(text),
        v.get("message").map(text),
    ]
    .into_iter()
    .flatten()
    .find(|m| !m.is_empty())
    .unwrap_or_default();
    (code, message)
}

/// Whether a rejection means "this job is no longer current".
fn is_stale(code: &str, message: &str) -> bool {
    let c = code.to_ascii_lowercase();
    let m = message.to_ascii_lowercase();
    c.contains("stale")
        || c == "unknown_job"
        || c == "job_not_found"
        || m.contains("stale")
        || m.contains("unknown job")
        // The node daemon forgets old jobs and answers 404 `not_found`,
        // "unknown or expired job".
        || m.contains("expired job")
}

/// Whether an answer means "not now": HTTP 429 or 503, or the node daemon's
/// codes for them.
fn is_busy(status: u16, code: &str) -> bool {
    matches!(status, 429 | 503) || matches!(code, "busy" | "rate_limited")
}

/// Interprets the answer to a submission.
pub fn submission_of(status: u16, v: &Value) -> Submission {
    if (200..300).contains(&status) && v.get("accepted").and_then(Value::as_bool) == Some(true) {
        return Submission::Accepted {
            block: v.get("kind").and_then(Value::as_str) == Some("block"),
            hash: v
                .get("hash")
                .and_then(Value::as_str)
                .map(clean)
                .unwrap_or_default(),
        };
    }
    let (code, message) = reason_of(v);
    let reason = match (code.is_empty(), message.is_empty()) {
        (true, true) => format!("HTTP {status}"),
        (true, false) => message.clone(),
        (false, true) => code.clone(),
        (false, false) => format!("{code}: {message}"),
    };
    if is_stale(&code, &message) {
        Submission::Stale(reason)
    } else if is_busy(status, &code) {
        Submission::Busy(reason)
    } else {
        Submission::Rejected(reason)
    }
}

/// A node's API, as far as a miner uses it.
#[derive(Clone)]
pub struct Node {
    base: String,
    http: reqwest::blocking::Client,
    address: String,
}

impl Node {
    /// `base` is the node's API URL; `address` the payout address sent with
    /// every template request.
    pub fn new(base: &str, address: &str) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/').to_string();
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err("the node URL must start with http:// or https://".into());
        }
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .user_agent(concat!("qubiqoin-miner/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            base,
            http,
            address: address.to_string(),
        })
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The node's answer as (status, JSON), read only up to [`MAX_ANSWER`].
    fn answer(r: reqwest::blocking::Response) -> Result<(u16, Value), NodeError> {
        use std::io::Read;
        let status = r.status().as_u16();
        let mut b = Vec::new();
        r.take(MAX_ANSWER + 1)
            .read_to_end(&mut b)
            .map_err(|e| NodeError::Unreachable(clean(&e.to_string())))?;
        if b.len() as u64 > MAX_ANSWER {
            return Err(NodeError::Malformed("the answer is too large".into()));
        }
        match serde_json::from_slice(&b) {
            Ok(v) => Ok((status, v)),
            Err(_) if !(200..300).contains(&status) => Ok((status, Value::Null)),
            Err(_) => Err(NodeError::Malformed("the answer is not JSON".into())),
        }
    }

    fn post(&self, path: &str, body: &Value) -> Result<(u16, Value), NodeError> {
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .json(body)
            .send()
            .map_err(|e| NodeError::Unreachable(clean(&describe(&e))))?;
        Self::answer(r)
    }

    fn get(&self, path: &str) -> Result<(u16, Value), NodeError> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .send()
            .map_err(|e| NodeError::Unreachable(clean(&describe(&e))))?;
        Self::answer(r)
    }

    /// Asks for work paying the configured address. The answer is raw: it
    /// must go through [`crate::work::verify_template`] before use.
    pub fn template(&self) -> Result<Value, NodeError> {
        let (status, v) = self.post("/v1/mining/template", &json!({"address": self.address}))?;
        if !(200..300).contains(&status) {
            let (code, message) = reason_of(&v);
            let message = match (code.is_empty(), message.is_empty()) {
                (true, true) => "no reason given".to_string(),
                (true, false) => message,
                (false, true) => code,
                (false, false) => format!("{code}: {message}"),
            };
            return Err(NodeError::Status { status, message });
        }
        Ok(v)
    }

    /// Submits a nonce for a job. `job_id` is sent back exactly as the node
    /// gave it.
    pub fn submit(&self, job_id: &Value, nonce: u64) -> Result<Submission, NodeError> {
        let (status, v) = self.post(
            "/v1/mining/submit",
            &json!({"job_id": job_id, "nonce": nonce}),
        )?;
        Ok(submission_of(status, &v))
    }

    /// Network figures for the status line (`GET /v1/info`,
    /// `GET /v1/miner/{address}`). Informational: nothing the miner does
    /// depends on them.
    pub fn net_view(&self) -> Option<NetView> {
        let (s1, info) = self.get("/v1/info").ok()?;
        if !(200..300).contains(&s1) {
            return None;
        }
        let unpaid = self
            .get(&format!("/v1/miner/{}", self.address))
            .ok()
            .filter(|(s, _)| (200..300).contains(s))
            .and_then(|(_, m)| m.get("unpaid").and_then(Value::as_u64));
        Some(NetView {
            hashrate: info
                .get("hashrate")
                .and_then(Value::as_f64)
                .filter(|h| h.is_finite() && *h >= 0.0),
            unpaid,
        })
    }
}

/// What the node reports about the network and this miner's account.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetView {
    /// The node's estimate of the network hashrate, H/s.
    pub hashrate: Option<f64>,
    /// Unpaid credit of the payout address, in qubit.
    pub unpaid: Option<u64>,
}

/// A transport error with its cause (reqwest's own message stops at "error
/// sending request").
fn describe(e: &reqwest::Error) -> String {
    use std::error::Error as _;
    let mut text = if e.is_timeout() {
        "timed out".to_string()
    } else if e.is_connect() {
        "connection failed".to_string()
    } else {
        "request failed".to_string()
    };
    let mut source = e.source();
    while let Some(s) = source {
        text = format!("{text}: {s}");
        source = s.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from upstream `node_text_cannot_write_log_lines`.
    #[test]
    fn node_text_cannot_write_log_lines() {
        let s = clean("bad\n{\"event\":\"status\"}\r\u{1b}[2J");
        assert!(
            !s.contains('\n') && !s.contains('\r') && !s.contains('\u{1b}'),
            "{s}"
        );
        assert_eq!(clean(&"x".repeat(1000)).len(), 300);
    }

    #[test]
    fn submissions_are_classified() {
        let accepted = |v: Value| submission_of(200, &v);
        assert_eq!(
            accepted(json!({"accepted": true, "kind": "share", "hash": "ab"})),
            Submission::Accepted {
                block: false,
                hash: "ab".into()
            }
        );
        assert_eq!(
            accepted(json!({"accepted": true, "kind": "block", "hash": "cd"})),
            Submission::Accepted {
                block: true,
                hash: "cd".into()
            }
        );
        // Stale, in both forms the API allows.
        assert_eq!(
            accepted(json!({"accepted": false, "reason": "stale"})),
            Submission::Stale("stale".into())
        );
        assert_eq!(
            submission_of(
                409,
                &json!({"error": {"code": "stale_job", "message": "the tip moved on"}})
            ),
            Submission::Stale("stale_job: the tip moved on".into())
        );
        assert!(matches!(
            submission_of(
                404,
                &json!({"error": {"code": "unknown_job", "message": "no such job"}})
            ),
            Submission::Stale(_)
        ));
        // The answers of the node daemon (`apps/qubiqoind/src/mining.rs`, read
        // when it had mining routes; not yet run against it). An expired
        // job and a job overtaken by the chain are stale, not rejected.
        assert_eq!(
            submission_of(
                404,
                &json!({"error": {"code": "not_found", "message": "unknown or expired job"}})
            ),
            Submission::Stale("not_found: unknown or expired job".into())
        );
        for reason in [
            "stale job: height 5 is outside the share window at height 40",
            "stale job: it builds on a block that is not on the main chain",
        ] {
            assert_eq!(
                accepted(json!({"accepted": false, "reason": reason})),
                Submission::Stale(reason.into())
            );
        }
        assert_eq!(
            accepted(
                json!({"accepted": false, "reason": "solution does not meet the share target"})
            ),
            Submission::Rejected("solution does not meet the share target".into())
        );
        // A 404 for anything else is not a stale job.
        assert!(matches!(
            submission_of(
                404,
                &json!({"error": {"code": "not_found", "message": "no such route"}})
            ),
            Submission::Rejected(_)
        ));
        // "Not now" decides nothing about the solution.
        assert_eq!(
            submission_of(
                503,
                &json!({"error": {"code": "busy", "message": "busy checking work; retry in a moment"}})
            ),
            Submission::Busy("busy: busy checking work; retry in a moment".into())
        );
        assert!(matches!(
            submission_of(
                429,
                &json!({"error": {"code": "rate_limited", "message": "slow down"}})
            ),
            Submission::Busy(_)
        ));
        assert_eq!(
            submission_of(503, &Value::Null),
            Submission::Busy("HTTP 503".into())
        );
        // Other rejections keep their reason.
        assert_eq!(
            accepted(json!({"accepted": false, "reason": "insufficient proof of work"})),
            Submission::Rejected("insufficient proof of work".into())
        );
        assert_eq!(
            submission_of(
                400,
                &json!({"error": {"code": "bad_request", "message": "nonce"}})
            ),
            Submission::Rejected("bad_request: nonce".into())
        );
        assert_eq!(
            submission_of(400, &json!({"error": "share already credited"})),
            Submission::Rejected("share already credited".into())
        );
        // An answer without any reason, an accepted flag on an error status,
        // and something that is not an object.
        assert_eq!(
            submission_of(500, &Value::Null),
            Submission::Rejected("HTTP 500".into())
        );
        assert_eq!(
            submission_of(500, &json!({"accepted": true})),
            Submission::Rejected("HTTP 500".into())
        );
        assert_eq!(
            accepted(json!({"accepted": "yes"})),
            Submission::Rejected("HTTP 200".into())
        );
        // A reason cannot carry control characters into the log.
        let s = accepted(json!({"accepted": false, "reason": "no\n{\"event\":\"block\"}"}));
        assert!(matches!(s, Submission::Rejected(r) if !r.contains('\n')));
    }

    #[test]
    fn the_node_url_must_be_http() {
        assert!(Node::new("http://127.0.0.1:40334/", "x").is_ok());
        assert_eq!(
            Node::new(" http://127.0.0.1:40334// ", "x").unwrap().base(),
            "http://127.0.0.1:40334"
        );
        assert!(Node::new("127.0.0.1:40334", "x").is_err());
        assert!(Node::new("file:///etc/passwd", "x").is_err());
    }
}
