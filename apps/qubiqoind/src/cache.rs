//! `Cache-Control` and `ETag` for every answer of the HTTP interface, so
//! that a reverse proxy and a content network in front of a public node can
//! cache what may be cached and nothing else.
//!
//! Three kinds of answer:
//!
//! * [`Cache::Immutable`]: the answer is a pure function of a hash in the
//!   path (a header, a raw block or a filter asked for by block hash). It
//!   can never change, at any depth and whatever the chain does.
//!   `public, max-age=31536000, immutable`.
//! * [`Cache::Public`]: public data that changes with the chain. A short
//!   `max-age` near the tip, a longer one for answers about blocks buried
//!   under [`DEEP_CONFIRMATIONS`] blocks. Such answers are not immutable:
//!   they carry `confirmations` and `in_main_chain`, and no depth is final.
//! * [`Cache::NoStore`]: the mempool, the health report, unspent-output
//!   lookups, everything that is not a `GET`, and every error.
//!
//! A handler that knows more than its path says (by hash or by height, how
//! deep) puts a [`Cache`] into the response extensions; otherwise the path
//! decides ([`Cache::of_path`]).
//!
//! `ETag`: a cacheable JSON answer of at most [`MAX_ETAG_BODY`] bytes gets a
//! strong tag made from its bytes, and a request whose `If-None-Match` names
//! it is answered `304` without the body. A raw block's tag is its hash.

use axum::body::{Body, HttpBody};
use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;

/// Confirmations after which an answer about a block or a transaction is
/// given the longer `max-age`.
pub const DEEP_CONFIRMATIONS: u64 = 100;
/// `max-age` of answers that follow the tip, seconds.
pub const TIP_SECS: u32 = 5;
/// `max-age` of answers about deeply buried blocks, and of the listings
/// that are rebuilt at most this often, seconds.
pub const DEEP_SECS: u32 = 60;
/// Largest JSON body an `ETag` is computed for.
pub const MAX_ETAG_BODY: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    NoStore,
    /// Shared caches may keep the answer for this many seconds.
    Public(u32),
    Immutable,
}

impl Cache {
    /// What a path is given when its handler says nothing.
    pub fn of_path(path: &str) -> Cache {
        let p = path.trim_end_matches('/');
        let under = |prefix: &str| {
            p == prefix || p.strip_prefix(prefix).is_some_and(|r| r.starts_with('/'))
        };
        if !p.starts_with("/v1/") {
            return Cache::NoStore;
        }
        if under("/v1/mempool")
            || under("/v1/health")
            || under("/v1/utxo")
            || under("/v1/node")
            || under("/v1/reach")
            || under("/v1/ws")
            || under("/v1/swap")
            || under("/v1/mining")
        {
            return Cache::NoStore;
        }
        if under("/v1/richlist") || under("/v1/distribution") || under("/v1/netmap") {
            return Cache::Public(30);
        }
        // Decided by its input alone.
        if under("/v1/validate") {
            return Cache::Public(3600);
        }
        let known = [
            "/v1/info",
            "/v1/supply",
            "/v1/header",
            "/v1/headers",
            "/v1/block",
            "/v1/rawblock",
            "/v1/blocks",
            "/v1/tx",
            "/v1/rawtx",
            "/v1/txproof",
            "/v1/fee",
            "/v1/filter",
            "/v1/filters",
            "/v1/mmrproof",
            "/v1/flyclient",
            "/v1/address",
            "/v1/name",
            "/v1/names",
            "/v1/miner",
            "/v1/shares",
            "/v1/peers",
            "/v1/stats",
        ];
        if known.iter().any(|k| under(k)) {
            Cache::Public(TIP_SECS)
        } else {
            Cache::NoStore
        }
    }

    /// The policy of an answer about a block `confirmations` deep.
    pub fn by_depth(confirmations: u64) -> Cache {
        if confirmations >= DEEP_CONFIRMATIONS {
            Cache::Public(DEEP_SECS)
        } else {
            Cache::Public(TIP_SECS)
        }
    }

    pub fn header_value(self) -> HeaderValue {
        match self {
            Cache::NoStore => HeaderValue::from_static("no-store"),
            Cache::Immutable => HeaderValue::from_static("public, max-age=31536000, immutable"),
            Cache::Public(secs) => HeaderValue::from_str(&format!("public, max-age={secs}"))
                .unwrap_or(HeaderValue::from_static("no-store")),
        }
    }
}

/// The tag of a body: the first 16 bytes of its BLAKE3 hash, quoted.
pub fn etag_of(body: &[u8]) -> String {
    let h = qubiqoin_crypto::hash::blake3(body);
    format!("\"{}\"", hex::encode(&h[..16]))
}

/// Whether an `If-None-Match` header names `tag`. Weak tags compare by
/// their value, as the weak comparison of conditional requests does.
pub fn matches(if_none_match: &str, tag: &str) -> bool {
    let strip = |t: &str| t.trim().trim_start_matches("W/").to_string();
    let want = strip(tag);
    if_none_match
        .split(',')
        .any(|t| t.trim() == "*" || strip(t) == want)
}

fn not_modified(tag: HeaderValue, cache: Cache) -> Response {
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::NOT_MODIFIED;
    r.headers_mut().insert(header::ETAG, tag);
    r.headers_mut()
        .insert(header::CACHE_CONTROL, cache.header_value());
    r
}

/// The middleware: gives every answer its `Cache-Control`, and cacheable
/// answers an `ETag`.
pub async fn headers(req: Request, next: Next) -> Response {
    let readable = matches!(*req.method(), Method::GET | Method::HEAD);
    let path = req.uri().path().to_string();
    let if_none_match = req
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut resp = next.run(req).await;
    let cache = if !readable || resp.status() != StatusCode::OK {
        // A switch to the event stream, an error, a write: never kept.
        Cache::NoStore
    } else {
        resp.extensions()
            .get::<Cache>()
            .copied()
            .unwrap_or_else(|| Cache::of_path(&path))
    };
    if resp.status() == StatusCode::SWITCHING_PROTOCOLS {
        return resp;
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, cache.header_value());
    if cache == Cache::NoStore {
        return resp;
    }
    // A tag the handler set (a raw block: its hash).
    if let Some(tag) = resp.headers().get(header::ETAG).cloned() {
        if let (Some(inm), Ok(t)) = (&if_none_match, tag.to_str())
            && matches(inm, t)
        {
            return not_modified(tag, cache);
        }
        return resp;
    }
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let small = resp
        .body()
        .size_hint()
        .exact()
        .is_some_and(|n| n <= MAX_ETAG_BODY);
    if !is_json || !small {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, MAX_ETAG_BODY as usize).await else {
        // Cannot happen for a body of a known small size; answer without it
        // rather than with half of it.
        let mut r = Response::new(Body::empty());
        *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
        return r;
    };
    let tag = etag_of(&bytes);
    let Ok(value) = HeaderValue::from_str(&tag) else {
        return Response::from_parts(parts, Body::from(bytes));
    };
    if if_none_match
        .as_deref()
        .is_some_and(|inm| matches(inm, &tag))
    {
        return not_modified(value, cache);
    }
    parts.headers.insert(header::ETAG, value);
    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_has_a_policy() {
        for p in [
            "/v1/mempool",
            "/v1/health",
            "/v1/utxo/ab/0",
            "/v1/node/self",
            "/v1/reach",
            "/v1/ws",
            "/v1/swap/offers",
            "/v1/mining/template",
            "/rpc",
            "/",
            "/v1/unknown",
            "/v1/infox",
        ] {
            assert_eq!(Cache::of_path(p), Cache::NoStore, "{p}");
        }
        for p in [
            "/v1/info",
            "/v1/supply",
            "/v1/blocks",
            "/v1/block/7",
            "/v1/header/7",
            "/v1/headers",
            "/v1/tx/ab",
            "/v1/fee",
            "/v1/filters",
            "/v1/address/x/txs",
            "/v1/name/alice",
            "/v1/names/market",
            "/v1/miner/x",
            "/v1/shares",
            "/v1/peers",
            "/v1/stats",
            "/v1/txproof/ab",
        ] {
            assert_eq!(Cache::of_path(p), Cache::Public(TIP_SECS), "{p}");
        }
        for p in [
            "/v1/richlist",
            "/v1/distribution",
            "/v1/netmap",
            "/v1/netmap/",
        ] {
            assert_eq!(Cache::of_path(p), Cache::Public(30), "{p}");
        }
        assert_eq!(Cache::of_path("/v1/validate/x"), Cache::Public(3600));
    }

    #[test]
    fn the_header_values() {
        assert_eq!(Cache::NoStore.header_value(), "no-store");
        assert_eq!(Cache::Public(5).header_value(), "public, max-age=5");
        assert_eq!(
            Cache::Immutable.header_value(),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(Cache::by_depth(99), Cache::Public(TIP_SECS));
        assert_eq!(Cache::by_depth(100), Cache::Public(DEEP_SECS));
    }

    #[test]
    fn tags_and_conditional_requests() {
        let a = etag_of(b"{\"height\":1}");
        let b = etag_of(b"{\"height\":2}");
        assert_ne!(a, b);
        assert_eq!(a.len(), 34, "sixteen bytes in hex, quoted");
        assert!(a.starts_with('"') && a.ends_with('"'));
        assert!(matches(&a, &a));
        assert!(matches(&format!("\"x\", {a}"), &a));
        assert!(matches(&format!("W/{a}"), &a));
        assert!(matches("*", &a));
        assert!(!matches(&b, &a));
        assert!(!matches("", &a));
    }
}
