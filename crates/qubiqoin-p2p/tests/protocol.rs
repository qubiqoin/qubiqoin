//! A node facing a peer that does not follow the rules: tampered bytes on
//! the wire, and node records that are useless, replayed or forged.

mod common;

use common::{GENESIS, LOOPBACK, MAGIC, RawClient, config, hello, holds_for, start, wait_for};
use qubiqoin_p2p::record::NetworkBinding;
use qubiqoin_p2p::session::INITIATOR_HELLO_LEN;
use qubiqoin_p2p::{Capabilities, MapState, Message, NodeId, NodeIdentity, NodeRecord, Nodes};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const WAIT: Duration = Duration::from_secs(30);

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Forwards a connection to `target`, flipping one bit of the client's
/// stream at byte `flip_at`. Everything else passes untouched.
async fn tampering_proxy(target: SocketAddr, flip_at: usize) -> SocketAddr {
    let listener = TcpListener::bind((LOOPBACK, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (client, _) = listener.accept().await.unwrap();
        let server = TcpStream::connect(target).await.unwrap();
        let (mut cr, mut cw) = client.into_split();
        let (mut sr, mut sw) = server.into_split();
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = sr.read(&mut buf).await {
                if n == 0 || cw.write_all(&buf[..n]).await.is_err() {
                    break;
                }
            }
            let _ = cw.shutdown().await;
        });
        let mut seen = 0usize;
        let mut buf = [0u8; 4096];
        while let Ok(n) = cr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            if (seen..seen + n).contains(&flip_at) {
                buf[flip_at - seen] ^= 0x04;
            }
            seen += n;
            if sw.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
        let _ = sw.shutdown().await;
    });
    addr
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_tampered_with_on_the_wire_closes_the_connection_without_a_ban() {
    let (node, log) = start(config()).await;
    let node_addr = node.local_addr().unwrap();

    // One bit of the first frame after the handshake (the client's Hello).
    let proxy = tampering_proxy(node_addr, INITIATOR_HELLO_LEN + 4 + 10).await;
    let mut victim_of_tampering = RawClient::connect(proxy).await;
    victim_of_tampering.send(&Message::Hello(hello(5151))).await;
    assert!(
        victim_of_tampering
            .closed_within(Duration::from_secs(5))
            .await,
        "the node closes a connection whose frame fails authentication"
    );
    assert_eq!(log.connected(), 0, "the node layer never saw a peer");
    // Bytes changed on the wire prove nothing about the peer: no ban.
    assert_eq!(node.status().bans, 0);
    assert!(!node.is_banned(SocketAddr::new(LOOPBACK, 5151)));

    // One bit of a later frame, on an established connection.
    let hello_frame_len = 4 + Message::Hello(hello(5151)).encode().len() + 16;
    let proxy = tampering_proxy(node_addr, INITIATOR_HELLO_LEN + hello_frame_len + 4 + 3).await;
    let mut second = RawClient::connect(proxy).await;
    second.send(&Message::Hello(hello(5151))).await;
    wait_for("the peer to be accepted", WAIT, || log.connected() == 1).await;
    second.send(&Message::Ping(1)).await;
    assert!(second.closed_within(Duration::from_secs(5)).await);
    wait_for("the peer to be dropped", WAIT, || {
        log.disconnected().len() == 1
    })
    .await;
    assert_eq!(node.status().bans, 0);

    // The same client, untampered, is welcome.
    let (_ok, _) = RawClient::ready(node_addr, 5151).await;
    wait_for("the honest connection", WAIT, || log.connected() == 2).await;

    // A handshake prefix damaged on the wire is refused at the prefix.
    let before = node
        .handshake_stats()
        .prefix_rejected
        .load(std::sync::atomic::Ordering::Relaxed);
    let proxy = tampering_proxy(node_addr, 2).await;
    let stream = TcpStream::connect(proxy).await.unwrap();
    let res = qubiqoin_p2p::session::initiate(
        stream,
        &qubiqoin_p2p::session::HandshakeConfig::new(MAGIC),
        &Default::default(),
    )
    .await;
    assert!(res.is_err());
    assert_eq!(
        node.handshake_stats()
            .prefix_rejected
            .load(std::sync::atomic::Ordering::Relaxed),
        before + 1
    );
    node.shutdown().await;
}

fn binding() -> NetworkBinding {
    NetworkBinding {
        magic: MAGIC,
        genesis: GENESIS,
    }
}

/// A validly signed record of a fresh identity that claims to listen on
/// `port` of the loopback address.
fn record(port: u16, seq: u64, expiry: u64) -> NodeRecord {
    NodeIdentity::generate()
        .sign_record(
            &binding(),
            &[SocketAddr::new(LOOPBACK, port)],
            Capabilities::FULL,
            seq,
            expiry,
        )
        .unwrap()
}

/// A node that waits long for answers to its lookups: the test answers them
/// one at a time, between its own checks, and an answer that came after the
/// node had given up would be dropped as unsolicited.
fn patient() -> qubiqoin_p2p::Config {
    let mut c = config();
    c.timing.request_timeout = Duration::from_secs(30);
    // The records these tests hand out name ports where nothing listens; a
    // lookup should not spend long finding that out before the next one.
    c.timing.lookup_timeout = Duration::from_secs(2);
    c
}

/// Waits for the node's next `FindNode`, answering its pings meanwhile.
async fn next_find_node(c: &mut RawClient) -> NodeId {
    loop {
        match c.recv().await {
            Some(Message::FindNode { target }) => return target,
            Some(Message::Ping(n)) => c.send(&Message::Pong(n)).await,
            Some(_) => {}
            None => panic!("the node closed the connection"),
        }
    }
}

async fn answer(c: &mut RawClient, records: Vec<NodeRecord>) {
    next_find_node(c).await;
    c.send(&Message::Nodes(Box::new(Nodes {
        observed: None,
        responder: None,
        nodes: records,
    })))
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node_records_are_verified_lazily_and_forged_ones_are_scored() {
    let (node, _) = start(patient()).await;
    let node_addr = node.local_addr().unwrap();
    let (mut peer, _) = RawClient::ready(node_addr, 0).await;
    let checked = || {
        let c = node.status().counters;
        (c.records_verified, c.records_rejected)
    };
    let now = unix_now();

    // Sixteen records that could never be stored (they have expired): the
    // node spends no signature verification on them.
    let expired: Vec<NodeRecord> = (0..16).map(|i| record(20_000 + i, 5, now - 10)).collect();
    answer(&mut peer, expired).await;
    // So for records that claim to live for a year, and for unsolicited ones.
    let immortal: Vec<NodeRecord> = (0..16)
        .map(|i| record(20_100 + i, 5, now + 365 * 86_400))
        .collect();
    answer(&mut peer, immortal).await;
    assert!(
        holds_for(Duration::from_secs(1), || checked() == (0, 0)).await,
        "no verification for records that fail the cheap checks"
    );
    assert_eq!(node.status().dht_nodes, 0);

    // Two good records: verified once, stored, shown on the map without
    // any address.
    let ids = [NodeIdentity::generate(), NodeIdentity::generate()];
    let signed = |seq: u64| -> Vec<NodeRecord> {
        ids.iter()
            .zip([20_200u16, 20_201])
            .map(|(id, port)| {
                id.sign_record(
                    &binding(),
                    &[SocketAddr::new(LOOPBACK, port)],
                    Capabilities::FULL,
                    seq,
                    now + 3600,
                )
                .unwrap()
            })
            .collect()
    };
    let good = signed(7);
    answer(&mut peer, good.clone()).await;
    wait_for("the good records to be stored", WAIT, || {
        checked() == (2, 0) && node.status().dht_nodes == 2
    })
    .await;
    let map = node.network_map();
    assert_eq!(map.len(), 2);
    assert!(map.iter().all(|o| o.state != MapState::Connected));
    assert!(map.iter().all(|o| o.user_agent.is_none()));
    let shown = format!("{map:?}");
    assert!(!shown.contains("127.0.0.1") && !shown.contains("20200"));

    // The same records again, and older ones of the same nodes (validly
    // signed, and so replayable by anyone who kept them): the sequence
    // number settles it, no signature is checked again, nothing changes.
    let older = signed(6);
    assert!(
        older[0]
            .clone()
            .verify(
                &binding(),
                now,
                &qubiqoin_p2p::netaddr::AddrPolicy {
                    allow_private: true
                }
            )
            .is_ok(),
        "the older record is genuine"
    );
    answer(
        &mut peer,
        good.iter().chain(older.iter()).cloned().collect(),
    )
    .await;
    assert!(holds_for(Duration::from_secs(1), || checked() == (2, 0)).await);
    assert_eq!(node.status().dht_nodes, 2);

    // Forged records: everything right but the signature.
    let forged = |n: u16| -> Vec<NodeRecord> {
        (0..n)
            .map(|i| {
                let mut r = record(20_300 + i + 100 * n, 9, now + 3600);
                r.signature[17] ^= 0x01;
                r
            })
            .collect()
    };
    answer(&mut peer, forged(3)).await;
    wait_for("the forgeries to be found", WAIT, || checked() == (2, 3)).await;
    assert_eq!(node.status().dht_nodes, 2, "none of them was stored");
    let noted = node.detailed_peers(LOOPBACK).unwrap()[0].misbehaviour;
    assert!((60..100).contains(&noted), "{noted} points");
    assert_eq!(node.status().bans, 0);

    // More of them: a local ban.
    answer(&mut peer, forged(2)).await;
    assert!(peer.closed_within(Duration::from_secs(5)).await);
    wait_for("the ban", WAIT, || node.status().bans == 1).await;
    assert_eq!(checked(), (2, 5));
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_flood_of_node_records_is_cut_off_by_the_verification_budget() {
    let (node, _) = start(patient()).await;
    let (mut peer, _) = RawClient::ready(node.local_addr().unwrap(), 0).await;
    let now = unix_now();
    let began = std::time::Instant::now();
    // Five full answers of valid records, 80 in all, as fast as the node asks.
    let mut sent = 0u16;
    for _ in 0..5 {
        let batch: Vec<NodeRecord> = (0..16)
            .map(|i| record(21_000 + sent + i, 3, now + 3600))
            .collect();
        sent += 16;
        answer(&mut peer, batch).await;
    }
    // The peer's budget is 34 verifications at once and 34 more a minute.
    // Records beyond it are dropped without a verification (as are those
    // whose bucket is full already), so only part of the 80 valid records
    // offered end up stored: never more than the budget allowed.
    wait_for("records to be dropped over the budget", WAIT, || {
        node.status().counters.records_over_budget >= 5
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let c = node.status().counters;
    let stored = node.status().dht_nodes;
    let budget = 34 + (began.elapsed().as_secs_f64() * 34.0 / 60.0).ceil() as usize;
    assert!(
        stored >= 16 && stored <= budget && stored < 80,
        "{stored} of 80 records stored with a budget of {budget}; {} dropped over the budget",
        c.records_over_budget
    );
    assert_eq!(c.records_rejected, 0);
    assert_eq!(node.status().bans, 0, "valid records are no offence");
    node.shutdown().await;
}
