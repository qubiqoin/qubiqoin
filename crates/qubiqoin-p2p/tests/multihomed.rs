//! A multi-homed node does not change its advertised address with every
//! observation (finding QBQ-N-2).
//!
//! The node of the finding sat on two networks. The peers of one saw it at
//! one address, the peers of the other at another; it adopted whichever it
//! heard last, signed a new node record and wrote a log line each time:
//! 3,267 times in eight hours. Here a node listens on all addresses and has
//! two outbound peers on two loopback networks (127.0.0.1 and 127.1.0.1),
//! each telling it, lookup after lookup, the address it sees the node at.

mod common;

use common::*;
use qubiqoin_p2p::message::Nodes;
use qubiqoin_p2p::session::{self, HandshakeConfig, HandshakeStats};
use qubiqoin_p2p::{Capabilities, Message};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;

/// A peer that answers every `FindNode` with "I see you at `says`" and
/// counts its answers.
async fn reporter(listener: TcpListener, says: IpAddr, answered: Arc<AtomicU64>) {
    let port = listener.local_addr().unwrap().port();
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let answered = answered.clone();
        tokio::spawn(async move {
            let Ok(mut s) = session::respond(
                stream,
                &HandshakeConfig::new(MAGIC),
                &HandshakeStats::default(),
            )
            .await
            else {
                return;
            };
            let limits = config().payload_limits;
            let mut h = hello(port);
            h.capabilities = Capabilities::FULL;
            let _ = s.send.send(&Message::Hello(h).encode()).await;
            while let Ok(bytes) = s.recv.recv().await {
                match Message::decode(&bytes, &limits) {
                    Ok(Some(Message::Ping(n))) => {
                        let _ = s.send.send(&Message::Pong(n).encode()).await;
                    }
                    Ok(Some(Message::FindNode { .. })) => {
                        let nodes = Nodes {
                            observed: Some(says),
                            responder: None,
                            nodes: Vec::new(),
                        };
                        let _ = s.send.send(&Message::Nodes(Box::new(nodes)).encode()).await;
                        answered.fetch_add(1, Ordering::SeqCst);
                    }
                    _ => {}
                }
            }
        });
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_node_on_two_networks_keeps_one_advertised_address() {
    let nets = [
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(127, 1, 0, 1)),
    ];
    let mut counts = Vec::new();
    let mut peers = Vec::new();
    for ip in nets {
        let listener = match TcpListener::bind(SocketAddr::new(ip, 0)).await {
            Ok(l) => l,
            Err(e) => {
                // A system whose loopback interface has one address only.
                eprintln!("skipped: {ip} cannot be bound here ({e})");
                return;
            }
        };
        let count = Arc::new(AtomicU64::new(0));
        peers.push(listener.local_addr().unwrap());
        counts.push(count.clone());
        tokio::spawn(reporter(listener, ip, count));
    }

    // The node listens on all addresses and is not told its public one, so
    // it takes its advertised address from what its outbound peers see. It
    // looks itself up five times a second: every lookup is an observation
    // from each network.
    let mut c = config();
    c.listen = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    c.timing.dht_refresh_interval = Duration::from_millis(200);
    let (node, _) = start(c).await;
    for p in &peers {
        assert!(node.add_manual_peer(&p.to_string()));
    }
    wait_for(
        "both networks to be connected",
        Duration::from_secs(30),
        || node.status().outbound == 2,
    )
    .await;
    let enough = 8;
    wait_for(
        "many observations from each network",
        Duration::from_secs(120),
        || counts.iter().all(|c| c.load(Ordering::SeqCst) >= enough),
    )
    .await;

    let status = node.status();
    let seen: Vec<u64> = counts.iter().map(|c| c.load(Ordering::SeqCst)).collect();
    eprintln!(
        "observations per network {seen:?}; advertised address changes: {}",
        status.counters.advertised_changes
    );
    // One address was adopted, once. Every change is one log line and one
    // new node record, so the counter bounds both.
    assert_eq!(status.counters.advertised_changes, 1);
    assert_eq!(status.advertised_endpoints, 1);
    assert_eq!(status.outbound, 2, "both peers are still connected");
    node.shutdown().await;
}
