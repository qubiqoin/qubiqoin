// Derived from Genoryn Krypton (kryptond/src/netmap.rs); see NOTICE.

//! The network map (`GET /v1/netmap`): what this node observes of the
//! network.
//!
//! One snapshot a minute, the same for everyone, so any number of viewers
//! costs one build a minute. It is built from the network layer's
//! `network_map()`, which contains no IP address, no port and no host name,
//! and nothing an address can be computed from: a node is named by a hash
//! of its node identifier, and times are rounded to the hour.
//!
//! `country`, `lat` and `lon` are always `null`: this node holds no
//! geolocation database, and looking a peer's address up anywhere would
//! disclose it. An observer that wants a geographic map must bring its own
//! data for the nodes it is itself connected to.

use crate::node::Node;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use qubiqoin_p2p::{Capabilities, MapObservation, MapState};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// How old a snapshot may be.
pub const EVERY: Duration = Duration::from_secs(60);
/// The most observations in one snapshot.
const MAX_NODES: usize = 1_000;

/// Snapshots by node (several nodes can run in one process in tests).
type Snaps = Mutex<Vec<(usize, Instant, Bytes)>>;
static SNAPS: LazyLock<Snaps> = LazyLock::new(|| Mutex::new(Vec::new()));

/// `full`, `light`, `archive`, `relay` or `unknown`. (`seed` is never
/// reported: a seed is an ordinary node and nothing marks it.)
pub fn kind_of(c: Capabilities) -> &'static str {
    if c.contains(Capabilities::ARCHIVE) {
        "archive"
    } else if c.contains(Capabilities::RELAY) {
        "relay"
    } else if c.contains(Capabilities::FULL) || c.contains(Capabilities::PRUNED) {
        "full"
    } else if c.contains(Capabilities::LIGHT) {
        "light"
    } else {
        "unknown"
    }
}

pub fn state_of(s: MapState) -> &'static str {
    match s {
        MapState::Connected => "connected",
        MapState::Stale => "stale",
        MapState::Offline => "offline",
    }
}

pub fn observation_json(o: &MapObservation) -> Value {
    json!({
        "id": o.node,
        "kind": kind_of(o.capabilities),
        "capabilities": crate::node::cap_names(o.capabilities),
        "version": o.user_agent,
        "country": Value::Null,
        "lat": Value::Null,
        "lon": Value::Null,
        "state": state_of(o.state),
        "last_seen": o.last_seen,
    })
}

pub fn build(node: &Node) -> Value {
    let mut all = node.net.network_map();
    let total = all.len();
    all.truncate(MAX_NODES);
    let nodes: Vec<Value> = all.iter().map(observation_json).collect();
    json!({
        "at": qubiqoin_p2p::message::round_to_hour(qubiqoin_core::now()),
        "every_secs": EVERY.as_secs(),
        "network": node.chain.params().network.as_str(),
        "observer": "What one node observes from its own connections and the signed node records it holds. It is not a census of the network, and it contains no address.",
        "nodes": nodes,
        "nodes_total": total,
    })
}

fn cached(node: &Arc<Node>) -> Option<Bytes> {
    let key = Arc::as_ptr(node) as usize;
    {
        let s = SNAPS.lock();
        if let Some((_, at, b)) = s.iter().find(|(k, _, _)| *k == key)
            && at.elapsed() < EVERY
        {
            return Some(b.clone());
        }
    }
    let b = Bytes::from(serde_json::to_vec(&build(node)).ok()?);
    let mut s = SNAPS.lock();
    s.retain(|(k, at, _)| *k != key && at.elapsed() < EVERY * 10);
    s.push((key, Instant::now(), b.clone()));
    Some(b)
}

pub async fn netmap(State(node): State<Arc<Node>>) -> Response {
    let body = tokio::task::spawn_blocking(move || cached(&node))
        .await
        .ok()
        .flatten();
    let Some(body) = body else {
        return crate::api::ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "the network map is not ready; try again in a moment",
        )
        .into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "public, max-age=30"),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_follows_the_capabilities() {
        assert_eq!(
            kind_of(Capabilities::FULL.union(Capabilities::ARCHIVE)),
            "archive"
        );
        assert_eq!(
            kind_of(Capabilities::FULL.union(Capabilities::RELAY)),
            "relay"
        );
        assert_eq!(kind_of(Capabilities::FULL), "full");
        assert_eq!(kind_of(Capabilities::PRUNED), "full");
        assert_eq!(kind_of(Capabilities::LIGHT), "light");
        assert_eq!(kind_of(Capabilities::NONE), "unknown");
    }

    #[test]
    fn an_observation_has_no_place_for_an_address() {
        let o = MapObservation {
            node: "00112233445566778899aabbccddeeff".into(),
            kind: qubiqoin_p2p::NodeKind::Full,
            capabilities: Capabilities::FULL,
            user_agent: Some("qubiqoind/0.1.0".into()),
            state: MapState::Connected,
            last_seen: 1_796_342_400,
        };
        let v = observation_json(&o);
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "capabilities",
                "country",
                "id",
                "kind",
                "last_seen",
                "lat",
                "lon",
                "state",
                "version"
            ]
        );
        assert!(v["country"].is_null() && v["lat"].is_null() && v["lon"].is_null());
    }
}
