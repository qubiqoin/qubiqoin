// Derived from Genoryn Krypton (kryptond/src/guard.rs); see NOTICE.

//! Per-client request budgets and a global concurrency cap for the HTTP API.
//!
//! Clients are told apart by IP (IPv6 by /64). A reverse proxy names the real client in
//! `X-Real-IP`. That header is honoured only on connections from a **trusted proxy**: this
//! machine itself (loopback), and the addresses the operator listed with
//! `--trusted-proxy`. From anyone else the header is ignored and the client is the
//! connection's own address, so nobody can pick an identity. Local requests without the
//! header (this computer's wallet and miner) are not limited.
//!
//! Three budgets apply to every request of a client, per cost class of the route:
//!
//! * the client's own;
//! * its network's (IPv4 by /24, IPv6 by /48), eight clients' worth, so a block of
//!   addresses counts as a few clients, not thousands;
//! * the node's, for all clients together (see [`Class::global_share`]), so that many
//!   networks at once cannot ask for more than the node will do.
//!
//! A full table of clients refuses only new ones; each client has at most a few requests
//! in flight at once, and there is a cap on requests in flight in all.

use axum::extract::{ConnectInfo, Request};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;

/// Requests per minute and burst size for one client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// Cheap reads (info, headers, single lookups).
    Read,
    /// Reads that touch many blocks or index entries.
    Scan,
    /// Reads that return or compute a lot at once: bulk headers and filters, sampled
    /// proofs, the rich list, the distribution.
    Heavy,
    Template,
    Submit,
    Tx,
    /// Publishing to the name market.
    Market,
    Rpc,
}

impl Class {
    fn budget(self) -> (f64, f64) {
        match self {
            Class::Read => (3000.0, 600.0),
            Class::Scan => (600.0, 120.0),
            Class::Heavy => (60.0, 20.0),
            Class::Template => (120.0, 30.0),
            // The whole network finds about 32 shares a minute.
            Class::Submit => (240.0, 60.0),
            // Every submitted transaction costs signature verifications.
            Class::Tx => (30.0, 10.0),
            Class::Market => (10.0, 5.0),
            Class::Rpc => (300.0, 60.0),
        }
    }

    /// How many clients' worth of this class the node serves for all clients together.
    pub fn global_share(self) -> f64 {
        match self {
            Class::Read => 64.0,
            Class::Scan | Class::Rpc | Class::Tx | Class::Template => 32.0,
            Class::Heavy | Class::Market => 16.0,
            Class::Submit => 64.0,
        }
    }

    /// The budget a JSON-RPC method draws on besides the general one: the same as the
    /// REST endpoint it stands for, so `/rpc` is no way around a limit.
    pub fn rpc_method(method: &str) -> Option<Class> {
        match method {
            "sendrawtransaction" => Some(Class::Tx),
            "getblock" | "getrawmempool" | "name_history" | "name_list" => Some(Class::Scan),
            _ => None,
        }
    }

    pub fn of(method: &Method, path: &str) -> Class {
        let p = path.trim_end_matches('/');
        match (method == Method::POST, p) {
            (true, "/v1/tx") => Class::Tx,
            (true, "/v1/names/market") => Class::Market,
            (true, "/v1/mining/template") => Class::Template,
            (true, "/v1/mining/submit") => Class::Submit,
            (true, _) => Class::Rpc,
            _ if p.starts_with("/v1/headers")
                || p.starts_with("/v1/filters")
                || p.starts_with("/v1/flyclient")
                || p.starts_with("/v1/richlist")
                || p.starts_with("/v1/distribution") =>
            {
                Class::Heavy
            }
            _ if p.starts_with("/v1/blocks")
                || p.starts_with("/v1/mmrproof")
                || p.starts_with("/v1/txproof")
                || p.starts_with("/v1/tx/")
                || p.starts_with("/v1/name/")
                || p.starts_with("/v1/rawblock")
                || p.starts_with("/v1/rawtx")
                || p.starts_with("/v1/address/")
                || p.starts_with("/v1/names")
                || p.starts_with("/v1/stats")
                || p.starts_with("/v1/health")
                || p.starts_with("/v1/miner")
                || p.starts_with("/v1/mempool")
                || p.starts_with("/v1/block/") =>
            {
                Class::Scan
            }
            _ => Class::Read,
        }
    }
}

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// A client's budget (level 0), its network's (level 1), or the node's for all clients
/// together (level 2, under the unspecified address).
type Key = (IpAddr, Class, u8);

/// The key of the budget all clients share.
const EVERYONE: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

#[derive(Default)]
struct Buckets {
    map: HashMap<Key, Bucket>,
    /// When the table was last cleared of clients whose budget had refilled.
    swept: Option<Instant>,
}

pub struct Guard {
    /// Proxies whose `X-Real-IP` is honoured, besides this machine.
    trusted: Vec<IpAddr>,
    buckets: Mutex<Buckets>,
    inflight: Semaphore,
    /// Requests each client has in flight.
    busy: Mutex<HashMap<IpAddr, u32>>,
    /// Open WebSocket subscriptions, in all and per client.
    pub ws: Arc<Semaphore>,
    ws_each: Mutex<HashMap<IpAddr, u32>>,
}

const MAX_INFLIGHT: usize = 512;
const MAX_INFLIGHT_EACH: u32 = 16;
const MAX_WEBSOCKETS: usize = 256;
const MAX_WEBSOCKETS_EACH: u32 = 4;
const MAX_CLIENTS: usize = 100_000;
/// A network's budget is this many clients' worth.
const NETWORK_SHARE: f64 = 8.0;

impl Default for Guard {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Guard {
    /// A guard that honours `X-Real-IP` from this machine and from `trusted`.
    pub fn new(trusted: Vec<IpAddr>) -> Self {
        Self {
            trusted: trusted.iter().map(IpAddr::to_canonical).collect(),
            buckets: Mutex::new(Buckets::default()),
            inflight: Semaphore::new(MAX_INFLIGHT),
            busy: Mutex::new(HashMap::new()),
            ws: Arc::new(Semaphore::new(MAX_WEBSOCKETS)),
            ws_each: Mutex::new(HashMap::new()),
        }
    }
}

/// Who a request is from. Set by [`limit`] for every request that is not
/// from this machine's own software.
#[derive(Clone, Copy, Debug)]
pub struct ClientKey {
    pub ip: IpAddr,
}

/// The network a client belongs to for the shared budget: IPv4 by /24, IPv6 by /48.
fn network(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            IpAddr::V4(Ipv4Addr::new(o[0], o[1], o[2], 0))
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], 0, 0, 0, 0, 0))
        }
    }
}

/// The header a trusted proxy names the client in.
pub const CLIENT_HEADER: &str = "x-real-ip";

/// One budget for an address: IPv6 by /64.
fn grouped(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let s = v6.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        v4 => v4,
    }
}

impl Guard {
    /// Whether `X-Real-IP` on a connection from `peer` is honoured: only from this
    /// machine and from the proxies the operator listed.
    pub fn trusts(&self, peer: IpAddr) -> bool {
        // An IPv4 peer seen through a dual-stack socket is that IPv4 peer.
        let ip = peer.to_canonical();
        ip.is_loopback() || self.trusted.contains(&ip)
    }

    /// Whether a request reached the API directly from this machine's own software: a
    /// loopback connection that no proxy put a client's name on.
    pub fn is_local(&self, peer: SocketAddr, headers: &axum::http::HeaderMap) -> bool {
        peer.ip().to_canonical().is_loopback() && !headers.contains_key(CLIENT_HEADER)
    }

    /// The client a request comes from, or None for this machine's own software.
    pub fn client(&self, peer: SocketAddr, headers: &axum::http::HeaderMap) -> Option<IpAddr> {
        let peer_ip = peer.ip().to_canonical();
        let ip = match (self.trusts(peer_ip), headers.get(CLIENT_HEADER)) {
            // The proxy always sets the header; if it can't be read, all such requests
            // share one budget rather than being treated as this machine's own software.
            (true, Some(h)) => h
                .to_str()
                .ok()
                .and_then(|s| s.trim().parse::<IpAddr>().ok())
                .unwrap_or(EVERYONE),
            (true, None) if peer_ip.is_loopback() => return None,
            // A proxy elsewhere that named nobody is itself the client; and from anyone
            // who is not a trusted proxy the header means nothing.
            _ => peer_ip,
        };
        Some(grouped(ip))
    }

    /// Takes one request from the client's budget for `class`, and from its network's.
    pub fn allow(&self, ip: IpAddr, class: Class) -> bool {
        self.allow_at(ip, class, Instant::now())
    }

    /// [`Guard::allow`] at a given moment.
    pub fn allow_at(&self, ip: IpAddr, class: Class, now: Instant) -> bool {
        let (per_min, burst) = class.budget();
        let mut b = self.buckets.lock();
        let keys = [
            (ip, class, 0u8),
            (network(ip), class, 1u8),
            (EVERYONE, class, 2u8),
        ];
        let new = keys.iter().filter(|k| !b.map.contains_key(*k)).count();
        if new > 0 && b.map.len() + new > MAX_CLIENTS {
            // Forget clients whose budget has refilled (they lose nothing), at most once a
            // second. Clients already known are never refused because the table is full.
            if b.swept.is_none_or(|s| now.duration_since(s).as_secs() >= 1) {
                b.swept = Some(now);
                b.map
                    .retain(|_, x| now.duration_since(x.at).as_secs() < 120);
            }
            if b.map.len() + new > MAX_CLIENTS {
                return false;
            }
        }
        let mut ok = true;
        for (k, share) in [
            (keys[0], 1.0),
            (keys[1], NETWORK_SHARE),
            (keys[2], class.global_share()),
        ] {
            let (rate, cap) = (per_min * share, burst * share);
            let e = b.map.entry(k).or_insert(Bucket {
                tokens: cap,
                at: now,
            });
            let refill = now.duration_since(e.at).as_secs_f64() * rate / 60.0;
            e.tokens = (e.tokens + refill).min(cap);
            e.at = now;
            ok &= e.tokens >= 1.0;
        }
        if ok {
            for k in keys {
                if let Some(e) = b.map.get_mut(&k) {
                    e.tokens -= 1.0;
                }
            }
        }
        ok
    }

    /// One more request in flight for `ip`, unless it has its share already.
    fn start(self: &Arc<Self>, ip: IpAddr) -> Option<Busy> {
        let mut m = self.busy.lock();
        let n = m.entry(ip).or_insert(0);
        if *n >= MAX_INFLIGHT_EACH {
            return None;
        }
        *n += 1;
        Some(Busy {
            g: self.clone(),
            ip,
        })
    }

    /// One more WebSocket subscription for `ip`, unless it has its share already.
    pub fn ws_slot(self: &Arc<Self>, ip: IpAddr) -> Option<WsSlot> {
        let mut m = self.ws_each.lock();
        let n = m.entry(ip).or_insert(0);
        if *n >= MAX_WEBSOCKETS_EACH {
            return None;
        }
        *n += 1;
        Some(WsSlot {
            g: self.clone(),
            ip,
        })
    }
}

/// An open subscription; its client's count goes down when it closes.
pub struct WsSlot {
    g: Arc<Guard>,
    ip: IpAddr,
}

impl Drop for WsSlot {
    fn drop(&mut self) {
        let mut m = self.g.ws_each.lock();
        if let Some(n) = m.get_mut(&self.ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.remove(&self.ip);
            }
        }
    }
}

/// A request in flight; its client's count goes down when it is done.
struct Busy {
    g: Arc<Guard>,
    ip: IpAddr,
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut m = self.g.busy.lock();
        if let Some(n) = m.get_mut(&self.ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.remove(&self.ip);
            }
        }
    }
}

fn busy(m: &str) -> Response {
    let mut r =
        crate::api::ApiError::new(StatusCode::TOO_MANY_REQUESTS, "rate_limited", m).into_response();
    r.headers_mut()
        .insert("retry-after", axum::http::HeaderValue::from_static("10"));
    r
}

pub async fn limit(
    axum::extract::State(g): axum::extract::State<Arc<Guard>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(ip) = g.client(peer, req.headers()) else {
        return next.run(req).await;
    };
    let class = Class::of(req.method(), req.uri().path());
    if !g.allow(ip, class) {
        return busy("too many requests from your address; slow down");
    }
    let Some(_mine) = g.start(ip) else {
        return busy("too many requests at once from your address; slow down");
    };
    let Ok(_permit) = g.inflight.try_acquire() else {
        return busy("the node is busy; try again shortly");
    };
    req.extensions_mut().insert(ClientKey { ip });
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client of a request as a guard without configured proxies sees it.
    fn client(peer: SocketAddr, headers: &axum::http::HeaderMap) -> Option<IpAddr> {
        Guard::default().client(peer, headers)
    }

    #[test]
    fn the_forwarded_header_counts_only_from_a_trusted_proxy() {
        let mut named = axum::http::HeaderMap::new();
        named.insert(CLIENT_HEADER, "203.0.113.7".parse().unwrap());
        let none = axum::http::HeaderMap::new();
        let proxy: SocketAddr = "10.0.0.5:4000".parse().unwrap();
        let stranger: SocketAddr = "198.51.100.1:5000".parse().unwrap();
        let visitor: IpAddr = "203.0.113.7".parse().unwrap();

        // Nothing configured: this machine is the only proxy there is.
        let plain = Guard::default();
        assert!(plain.trusts("127.0.0.1".parse().unwrap()));
        assert!(plain.trusts("::1".parse().unwrap()));
        assert!(plain.trusts("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!plain.trusts(proxy.ip()));
        assert_eq!(
            plain.client(proxy, &named),
            Some(proxy.ip()),
            "the header is ignored"
        );

        // A proxy on another machine, named by the operator.
        let g = Guard::new(vec![proxy.ip()]);
        assert!(g.trusts(proxy.ip()) && g.trusts("::ffff:10.0.0.5".parse().unwrap()));
        assert_eq!(g.client(proxy, &named), Some(visitor));
        assert_eq!(
            g.client("[::ffff:10.0.0.5]:4000".parse().unwrap(), &named),
            Some(visitor),
            "the proxy over a dual-stack socket"
        );
        // A proxy that names nobody is itself the client, never "local".
        assert_eq!(g.client(proxy, &none), Some(proxy.ip()));
        // Anyone else cannot pick an identity, with or without a list.
        assert_eq!(g.client(stranger, &named), Some(stranger.ip()));
        assert_eq!(
            g.client("10.0.0.6:1".parse().unwrap(), &named),
            Some("10.0.0.6".parse().unwrap())
        );
        // Only a loopback connection without the header is this machine's software.
        assert!(g.is_local("127.0.0.1:9".parse().unwrap(), &none));
        assert!(!g.is_local("127.0.0.1:9".parse().unwrap(), &named));
        assert!(!g.is_local(proxy, &none));
        assert_eq!(g.client("127.0.0.1:9".parse().unwrap(), &none), None);
        // A header that is not an address: one shared budget, not no budget.
        let mut junk = axum::http::HeaderMap::new();
        junk.insert(CLIENT_HEADER, "not-an-address".parse().unwrap());
        assert_eq!(g.client(proxy, &junk), Some(EVERYONE));
        assert_eq!(
            g.client("127.0.0.1:9".parse().unwrap(), &junk),
            Some(EVERYONE)
        );
    }

    #[test]
    fn all_clients_together_have_a_budget_too() {
        let g = Guard::default();
        // One moment for the whole test: nothing refills in between.
        let now = Instant::now();
        // Addresses of different networks, each well inside its own budget and its
        // network's: together they reach the node's budget for the class.
        let (per_min, burst) = Class::Heavy.budget();
        let all = (burst * Class::Heavy.global_share()) as u32;
        let mut served = 0u32;
        let mut refused = 0u32;
        for net in 0..(all / 4 + 50) {
            let ip = IpAddr::V4(Ipv4Addr::from(0x0b00_0000 + net * 256 + 1));
            for _ in 0..4 {
                if g.allow_at(ip, Class::Heavy, now) {
                    served += 1;
                } else {
                    refused += 1;
                }
            }
        }
        assert_eq!(served, all, "sixteen clients' worth of the Heavy burst");
        assert_eq!(refused, 200);
        // Other classes are not affected, and the budget refills with time: a minute
        // later a new client is served again, at the node's rate for the class.
        assert!(g.allow_at("203.0.113.1".parse().unwrap(), Class::Read, now));
        let later = now + std::time::Duration::from_secs(60);
        let mut again = 0u32;
        for net in 0..400u32 {
            let ip = IpAddr::V4(Ipv4Addr::from(0x0c00_0000 + net * 256 + 1));
            for _ in 0..4 {
                again += g.allow_at(ip, Class::Heavy, later) as u32;
            }
        }
        assert_eq!(
            again,
            all.min((per_min * Class::Heavy.global_share()) as u32)
        );
        assert!(Class::Heavy.global_share() >= NETWORK_SHARE);
        for c in [
            Class::Read,
            Class::Scan,
            Class::Tx,
            Class::Market,
            Class::Rpc,
            Class::Submit,
            Class::Template,
        ] {
            assert!(c.global_share() >= NETWORK_SHARE, "{c:?}");
        }
    }

    #[test]
    fn routes_have_cost_classes() {
        let get = Method::GET;
        for p in [
            "/v1/info",
            "/v1/supply",
            "/v1/header/5",
            "/v1/utxo/ab/0",
            "/v1/fee",
            "/v1/filter/5",
            "/v1/validate/x",
            "/v1/peers",
            "/v1/netmap",
            "/v1/shares",
        ] {
            assert_eq!(Class::of(&get, p), Class::Read, "{p}");
        }
        for p in [
            "/v1/blocks",
            "/v1/block/5",
            "/v1/rawblock/5",
            "/v1/tx/ab",
            "/v1/rawtx/ab",
            "/v1/txproof/ab",
            "/v1/mempool",
            "/v1/address/x",
            "/v1/address/x/txs",
            "/v1/name/alice",
            "/v1/name/alice/history",
            "/v1/names",
            "/v1/names/sales",
            "/v1/mmrproof",
            "/v1/stats",
            "/v1/health",
            "/v1/miner/x",
        ] {
            assert_eq!(Class::of(&get, p), Class::Scan, "{p}");
        }
        for p in [
            "/v1/headers",
            "/v1/filters",
            "/v1/flyclient",
            "/v1/richlist",
            "/v1/distribution",
        ] {
            assert_eq!(Class::of(&get, p), Class::Heavy, "{p}");
        }
    }

    #[test]
    fn local_software_is_not_limited_but_proxied_clients_are() {
        let h = axum::http::HeaderMap::new();
        assert_eq!(client("127.0.0.1:5000".parse().unwrap(), &h), None);
        let mut h2 = axum::http::HeaderMap::new();
        h2.insert("x-real-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(
            client("127.0.0.1:5000".parse().unwrap(), &h2),
            Some("203.0.113.7".parse().unwrap())
        );
        // A remote peer cannot pick its identity with the header.
        assert_eq!(
            client("198.51.100.1:5000".parse().unwrap(), &h2),
            Some("198.51.100.1".parse().unwrap())
        );
    }

    #[test]
    fn mapped_ipv4_clients_are_themselves() {
        let mut h = axum::http::HeaderMap::new();
        h.insert("x-real-ip", "203.0.113.9".parse().unwrap());
        assert_eq!(
            client("[::ffff:127.0.0.1]:5000".parse().unwrap(), &h),
            Some("203.0.113.9".parse().unwrap()),
            "the proxy over a dual-stack socket"
        );
        assert_eq!(
            client(
                "[::ffff:198.51.100.4]:1".parse().unwrap(),
                &Default::default()
            ),
            Some("198.51.100.4".parse().unwrap())
        );
    }

    #[test]
    fn ipv6_clients_are_grouped_by_64() {
        let a = client(
            "[2001:db8:1:2:3:4:5:6]:1".parse().unwrap(),
            &Default::default(),
        );
        let b = client(
            "[2001:db8:1:2:ffff::1]:1".parse().unwrap(),
            &Default::default(),
        );
        assert_eq!(a, b);
    }

    #[test]
    fn writes_have_their_own_budgets() {
        let post = Method::POST;
        assert_eq!(Class::of(&post, "/v1/tx"), Class::Tx);
        assert_eq!(Class::of(&post, "/v1/names/market"), Class::Market);
        assert_eq!(Class::of(&post, "/v1/mining/template"), Class::Template);
        assert_eq!(Class::of(&post, "/v1/mining/submit"), Class::Submit);
        assert_eq!(Class::of(&post, "/rpc"), Class::Rpc);
        assert_eq!(Class::rpc_method("sendrawtransaction"), Some(Class::Tx));
        assert_eq!(Class::rpc_method("getblock"), Some(Class::Scan));
        assert!(Class::rpc_method("getblockcount").is_none());
    }

    #[test]
    fn budgets_refill_and_are_per_class() {
        let g = Guard::default();
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let mut n = 0;
        while g.allow(ip, Class::Market) {
            n += 1;
        }
        assert_eq!(n, 5);
        assert!(g.allow(ip, Class::Read));
        assert_eq!(Class::of(&Method::GET, "/v1/blocks"), Class::Scan);
        assert_eq!(Class::of(&Method::GET, "/v1/info"), Class::Read);
        assert_eq!(Class::of(&Method::GET, "/v1/names/market"), Class::Scan);
    }

    #[test]
    fn a_network_of_addresses_shares_one_larger_budget() {
        let g = Guard::default();
        // 64 addresses of one /48 each spend their own budget; together they hit the
        // network's (8 clients' worth) long before 64 budgets are used up.
        let mut n = 0;
        for k in 0..64u16 {
            let ip: IpAddr = format!("2001:db8:7:{k:x}::1").parse().unwrap();
            while g.allow(ip, Class::Market) {
                n += 1;
            }
        }
        assert_eq!(n, 40, "eight clients' worth of the Market burst (5 each)");
        // Another network is not affected.
        assert!(g.allow("2001:db8:8::1".parse().unwrap(), Class::Market));
    }

    #[test]
    fn a_full_table_refuses_only_new_clients() {
        let g = Guard::default();
        let known: IpAddr = "198.51.100.7".parse().unwrap();
        assert!(g.allow(known, Class::Read));
        {
            let mut b = g.buckets.lock();
            let now = Instant::now();
            for k in 0..MAX_CLIENTS as u32 {
                let ip = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + k));
                b.map.insert(
                    (ip, Class::Read, 0),
                    Bucket {
                        tokens: 0.0,
                        at: now,
                    },
                );
            }
            b.swept = Some(now);
        }
        assert!(
            g.allow(known, Class::Read),
            "a known client keeps its budget"
        );
        assert!(
            !g.allow("203.0.113.200".parse().unwrap(), Class::Read),
            "a new one waits"
        );
    }

    #[test]
    fn a_client_has_a_few_requests_in_flight_at_most() {
        let g = Arc::new(Guard::default());
        let ip: IpAddr = "203.0.113.5".parse().unwrap();
        let held: Vec<_> = (0..MAX_INFLIGHT_EACH)
            .map(|_| g.start(ip).unwrap())
            .collect();
        assert!(g.start(ip).is_none());
        assert!(g.start("203.0.113.6".parse().unwrap()).is_some());
        drop(held);
        let again = g.start(ip);
        assert!(again.is_some() && g.busy.lock().len() == 1);
        drop(again);
        assert!(g.busy.lock().is_empty());
    }
}
