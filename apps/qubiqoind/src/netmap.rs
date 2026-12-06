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
//! The `country`, `lat` and `lon` of an observed node are always `null`.
//! Geography leaves the node only in aggregate: when the operator gave this
//! node a table of address ranges by country (`--geo-db`, see
//! [`crate::geo`]), `countries` lists how many observed nodes are in each
//! country, with the approximate centre of that country in whole degrees.
//! No count is tied to a node of `nodes`. Nothing finer than the country is
//! derived from an address, the lookup is made inside the network layer,
//! and no service is ever asked about an address (that would disclose it).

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

/// One observed node. Its `country` is never part of it: see [`countries`].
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

/// How many of `all` are in each country: `{country, lat, lon, nodes}`,
/// most nodes first, then by code. `lat`/`lon` are the centre of the
/// country in whole degrees (`null` for a code without a known centre).
/// Nodes whose country is not known are not counted.
pub fn countries(all: &[MapObservation]) -> Vec<Value> {
    let mut by: std::collections::BTreeMap<[u8; 2], u64> = std::collections::BTreeMap::new();
    for c in all.iter().filter_map(|o| o.country) {
        *by.entry(c).or_default() += 1;
    }
    let mut v: Vec<([u8; 2], u64)> = by.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter()
        .filter_map(|(code, nodes)| {
            let name = std::str::from_utf8(&code).ok()?.to_string();
            let place = crate::geo::centroid(&code);
            Some(json!({
                "country": name,
                "lat": place.map(|p| p.0),
                "lon": place.map(|p| p.1),
                "nodes": nodes,
            }))
        })
        .collect()
}

/// How many of this node's own current connections are in each country,
/// in the shape of [`countries`]: where the blocks and transactions this
/// node receives come in from. Empty in public mode, where the peers of a
/// node are not shown either (docs/spec/api.md, section 7.3).
pub fn peer_countries(all: &[MapObservation], public_api: bool) -> Vec<Value> {
    if public_api {
        return Vec::new();
    }
    let connected: Vec<MapObservation> = all
        .iter()
        .filter(|o| matches!(o.state, MapState::Connected))
        .cloned()
        .collect();
    countries(&connected)
}

pub fn build(node: &Node) -> Value {
    let mut all = node.net.network_map();
    let total = all.len();
    let geo = node.options.geo.is_some();
    let by_country = if geo { countries(&all) } else { Vec::new() };
    let by_peer = if geo {
        peer_countries(&all, node.options.public_api)
    } else {
        Vec::new()
    };
    all.truncate(MAX_NODES);
    let nodes: Vec<Value> = all.iter().map(observation_json).collect();
    json!({
        "at": qubiqoin_p2p::message::round_to_hour(qubiqoin_core::now()),
        "every_secs": EVERY.as_secs(),
        "network": node.chain.params().network.as_str(),
        "observer": "What one node observes from its own connections and the signed node records it holds. It is not a census of the network, and it contains no address.",
        "nodes": nodes,
        "nodes_total": total,
        // Whether this node counts nodes by country at all, and the credit
        // the source of the country data asks for.
        "geography": if geo { "country" } else { "none" },
        "geography_attribution": node.options.geo_attribution,
        "countries": by_country,
        "peer_countries": by_peer,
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
            country: None,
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
        // A node whose country is known: still nothing of it in the entry.
        let placed = MapObservation {
            country: Some(*b"DE"),
            ..o.clone()
        };
        assert_eq!(observation_json(&placed), v);
    }

    #[test]
    fn countries_are_counts_tied_to_no_node() {
        let o = |id: &str, country: Option<[u8; 2]>| MapObservation {
            node: id.into(),
            kind: qubiqoin_p2p::NodeKind::Full,
            capabilities: Capabilities::FULL,
            user_agent: None,
            state: MapState::Connected,
            last_seen: 0,
            country,
        };
        let all = [
            o("a", Some(*b"JP")),
            o("b", Some(*b"DE")),
            o("c", None),
            o("d", Some(*b"DE")),
            o("e", Some(*b"QQ")),
        ];
        let c = countries(&all);
        assert_eq!(
            serde_json::Value::Array(c.clone()),
            json!([
                {"country": "DE", "lat": 51, "lon": 10, "nodes": 2},
                {"country": "JP", "lat": 36, "lon": 138, "nodes": 1},
                {"country": "QQ", "lat": null, "lon": null, "nodes": 1},
            ])
        );
        for e in &c {
            let mut keys: Vec<&str> = e.as_object().unwrap().keys().map(String::as_str).collect();
            keys.sort();
            assert_eq!(keys, ["country", "lat", "lon", "nodes"]);
        }
        assert!(countries(&[o("c", None)]).is_empty());
    }

    #[test]
    fn the_countries_of_peers_count_only_current_connections_and_not_in_public_mode() {
        let o = |id: &str, country: Option<[u8; 2]>, state: MapState| MapObservation {
            node: id.into(),
            kind: qubiqoin_p2p::NodeKind::Full,
            capabilities: Capabilities::FULL,
            user_agent: None,
            state,
            last_seen: 0,
            country,
        };
        let all = [
            o("seed", Some(*b"FR"), MapState::Connected),
            o("b", Some(*b"FR"), MapState::Connected),
            o("c", Some(*b"CH"), MapState::Connected),
            o("d", Some(*b"US"), MapState::Stale),
            o("e", Some(*b"DE"), MapState::Offline),
            o("f", None, MapState::Connected),
        ];
        assert_eq!(
            Value::Array(peer_countries(&all, false)),
            json!([
                {"country": "FR", "lat": 46, "lon": 2, "nodes": 2},
                {"country": "CH", "lat": 47, "lon": 8, "nodes": 1},
            ])
        );
        assert!(peer_countries(&all, true).is_empty());
    }
}
