//! Shared helpers of the network tests: a development-network configuration
//! with short timings, an event recorder, and a raw protocol client.

#![allow(dead_code)]

use qubiqoin_p2p::session::{self, HandshakeConfig, HandshakeStats, Session};
use qubiqoin_p2p::{
    Capabilities, Config, DisconnectReason, Event, Handle, Handler, Hello, Message,
    NetworkIdentity, PayloadLimits, PeerId, PeerInfo, Timing, Tip,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

pub const MAGIC: [u8; 4] = *b"QBD1";
pub const CHAIN_ID: &str = "qubiqoin-devnet-1";
pub const GENESIS: [u8; 32] = [0x11; 32];
pub const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// A development network: private addresses are allowed, so the nodes of a
/// test can all live on the loopback address.
pub fn network() -> NetworkIdentity {
    NetworkIdentity {
        magic: MAGIC,
        chain_id: CHAIN_ID.into(),
        genesis_hash: GENESIS,
        default_port: 42333,
        dns_seeds: Vec::new(),
        fallback_addrs: Vec::new(),
        allow_private_addresses: true,
    }
}

/// The protocol's rules with shorter waits. The rate limits and the backoff
/// shape are the real ones; only intervals are shortened.
pub fn timing() -> Timing {
    Timing {
        tick: Duration::from_millis(100),
        prefix_timeout: Duration::from_secs(2),
        handshake_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(3),
        hello_timeout: Duration::from_secs(5),
        idle_timeout: Duration::from_secs(60),
        ping_interval: Duration::from_secs(5),
        ping_timeout: Duration::from_secs(5),
        request_timeout: Duration::from_secs(5),
        backoff_base: Duration::from_millis(500),
        backoff_cap: Duration::from_secs(4),
        addr_interval: Duration::from_secs(10),
        save_interval: Duration::from_secs(600),
        dht_refresh_interval: Duration::from_secs(10),
        lookup_timeout: Duration::from_secs(10),
        discovery_cooldown: Duration::from_millis(500),
        seed_retry: Duration::from_secs(1),
        seed_grace: Duration::from_millis(300),
        feeler_interval: Duration::from_secs(1),
        ban_duration: Duration::from_secs(120),
    }
}

/// A listening node of the test network on a port chosen by the system.
pub fn config() -> Config {
    let mut c = Config::new(network());
    c.listen = Some(SocketAddr::new(LOOPBACK, 0));
    c.user_agent = "qubiqoind/0.1.0".into();
    c.timing = timing();
    c.payload_limits = PayloadLimits {
        max_block_bytes: 64 * 1024,
        max_tx_bytes: 16 * 1024,
        max_share_bytes: 512,
    };
    c
}

#[derive(Default)]
pub struct Log {
    pub connected: Vec<(PeerId, PeerInfo)>,
    pub disconnected: Vec<(PeerId, DisconnectReason)>,
    pub messages: Vec<(PeerId, Message)>,
}

/// A node layer that only writes down what it is told.
#[derive(Clone, Default)]
pub struct Recorder(pub Arc<Mutex<Log>>);

impl Recorder {
    pub fn connected(&self) -> usize {
        self.0.lock().unwrap().connected.len()
    }
    pub fn disconnected(&self) -> Vec<(PeerId, DisconnectReason)> {
        self.0.lock().unwrap().disconnected.clone()
    }
    pub fn messages(&self) -> Vec<(PeerId, Message)> {
        self.0.lock().unwrap().messages.clone()
    }
    pub fn infos(&self) -> Vec<(PeerId, PeerInfo)> {
        self.0.lock().unwrap().connected.clone()
    }
}

impl Handler for Recorder {
    fn tip(&self) -> Tip {
        Tip {
            height: 7,
            best: [9; 32],
        }
    }

    async fn on_event(&self, event: Event) {
        let mut log = self.0.lock().unwrap();
        match event {
            Event::PeerConnected { peer, info } => log.connected.push((peer, info)),
            Event::PeerDisconnected { peer, reason } => log.disconnected.push((peer, reason)),
            Event::Message { peer, message } => log.messages.push((peer, message)),
        }
    }
}

pub async fn start(config: Config) -> (Handle, Recorder) {
    let rec = Recorder::default();
    let handle = qubiqoin_p2p::start(config, rec.clone())
        .await
        .expect("the node starts");
    (handle, rec)
}

/// Polls `ok` until it holds, or fails the test after `limit`.
pub async fn wait_for(what: &str, limit: Duration, mut ok: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    while !ok() {
        assert!(
            started.elapsed() < limit,
            "timed out after {limit:?} waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    started.elapsed()
}

/// True when `ok` holds for the whole of `span`.
pub async fn holds_for(span: Duration, mut ok: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < span {
        if !ok() {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

/// The endpoints of a node's ready peers: the dialed address of an outbound
/// peer, the claimed listening endpoint of an inbound one.
pub fn peer_endpoints(h: &Handle) -> Vec<SocketAddr> {
    h.detailed_peers(LOOPBACK)
        .unwrap()
        .into_iter()
        .filter(|p| p.ready)
        .map(|p| {
            if p.inbound {
                SocketAddr::new(p.address.ip(), p.listen_port)
            } else {
                p.address
            }
        })
        .collect()
}

pub fn outbound_endpoints(h: &Handle) -> Vec<SocketAddr> {
    h.detailed_peers(LOOPBACK)
        .unwrap()
        .into_iter()
        .filter(|p| p.ready && !p.inbound)
        .map(|p| p.address)
        .collect()
}

pub fn hello(listen_port: u16) -> Hello {
    Hello {
        version: 1,
        chain_id: CHAIN_ID.into(),
        genesis: GENESIS,
        height: 0,
        best: [0; 32],
        user_agent: "raw-client/0.0.1".into(),
        listen_port,
        nonce: rand::random(),
        capabilities: Capabilities::LIGHT,
    }
}

/// A protocol client driven by the test, byte for byte: it can send what a
/// real node never would.
pub struct RawClient {
    pub session: Session,
    limits: PayloadLimits,
}

impl RawClient {
    /// Connects and completes the transport handshake.
    pub async fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).await.expect("connect");
        let session = session::initiate(
            stream,
            &HandshakeConfig::new(MAGIC),
            &HandshakeStats::default(),
        )
        .await
        .expect("transport handshake");
        Self {
            session,
            limits: config().payload_limits,
        }
    }

    /// Connects, sends a valid `Hello` and waits for the node's.
    pub async fn ready(addr: SocketAddr, listen_port: u16) -> (Self, Hello) {
        let mut c = Self::connect(addr).await;
        c.send(&Message::Hello(hello(listen_port))).await;
        let theirs = loop {
            match c.recv().await {
                Some(Message::Hello(h)) => break h,
                Some(_) => continue,
                None => panic!("the node closed before its hello"),
            }
        };
        (c, theirs)
    }

    pub async fn send(&mut self, m: &Message) {
        let _ = self.session.send.send(&m.encode()).await;
    }

    pub async fn send_raw(&mut self, bytes: &[u8]) {
        let _ = self.session.send.send(bytes).await;
    }

    /// The next message, or `None` once the connection is closed. Fails the
    /// test if nothing happens for ten seconds.
    pub async fn recv(&mut self) -> Option<Message> {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(10), self.session.recv.recv())
                .await
                .expect("the node neither sent nor closed");
            match frame {
                Ok(bytes) => match Message::decode(&bytes, &self.limits) {
                    Ok(Some(m)) => return Some(m),
                    Ok(None) => continue,
                    Err(e) => panic!("the node sent a malformed message: {e}"),
                },
                Err(_) => return None,
            }
        }
    }

    /// Reads until the node closes the connection; true if it did within
    /// `limit`.
    pub async fn closed_within(&mut self, limit: Duration) -> bool {
        tokio::time::timeout(limit, async {
            while self.session.recv.recv().await.is_ok() {}
        })
        .await
        .is_ok()
    }
}
