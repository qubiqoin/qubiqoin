//! Nodes talking over real loopback TCP: connection, relay, local bans,
//! partition recovery, restart, limits.

mod common;

use common::{
    CHAIN_ID, GENESIS, LOOPBACK, RawClient, config, hello, holds_for, outbound_endpoints,
    peer_endpoints, start, wait_for,
};
use qubiqoin_p2p::message::kind;
use qubiqoin_p2p::{
    Capabilities, ChainHealth, DisconnectReason, MapState, Message, NameMarketError, NetworkState,
    NodeKind, Report,
};
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WAIT: Duration = Duration::from_secs(30);

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_nodes_connect_exchange_messages_and_show_no_address_in_public_views() {
    let mut ca = config();
    ca.capabilities = Capabilities::FULL | Capabilities::ARCHIVE | Capabilities::RELAY;
    let (a, a_log) = start(ca).await;
    let a_addr = a.local_addr().unwrap();
    let mut cb = config();
    cb.manual_peers = vec![a_addr.to_string()];
    cb.capabilities = Capabilities::FULL | Capabilities::MINING;
    let (b, b_log) = start(cb).await;

    wait_for("both sides to report the peer", WAIT, || {
        a_log.connected() == 1 && b_log.connected() == 1
    })
    .await;
    // Each side learned the other's capabilities, direction and tip.
    let (pa, info_at_a) = a_log.infos()[0].clone();
    let (pb, info_at_b) = b_log.infos()[0].clone();
    assert!(info_at_a.inbound);
    assert!(!info_at_b.inbound);
    assert_eq!(
        info_at_a.capabilities,
        Capabilities::FULL | Capabilities::MINING
    );
    assert!(info_at_b.capabilities.contains(Capabilities::ARCHIVE));
    assert!(info_at_b.capabilities.contains(Capabilities::RELAY));
    assert_eq!(info_at_b.height, 7);
    assert_eq!(info_at_b.best, [9; 32]);
    assert_eq!(info_at_b.user_agent, "qubiqoind/0.1.0");
    assert_eq!(a.peer_info(pa), Some(info_at_a));
    assert_ne!(a.node_id(), b.node_id());

    // Opaque payloads travel unchanged, both ways.
    assert!(b.send(pb, &Message::Block(vec![1, 2, 3, 4])));
    assert!(a.send(
        pa,
        &Message::Inv {
            blocks: vec![[5; 32]],
            txs: vec![[6; 32], [7; 32]],
        }
    ));
    a.broadcast(&Message::Shares(vec![vec![8; 300]]), None);
    wait_for("the messages to arrive", WAIT, || {
        a_log.messages().len() == 1 && b_log.messages().len() == 2
    })
    .await;
    assert_eq!(a_log.messages()[0], (pa, Message::Block(vec![1, 2, 3, 4])));
    assert_eq!(
        b_log.messages()[1],
        (pb, Message::Shares(vec![vec![8; 300]]))
    );
    // The crate's own messages never reach the node layer.
    for (_, m) in a_log.messages().iter().chain(b_log.messages().iter()) {
        assert!(!matches!(
            m,
            Message::Hello(_)
                | Message::Ping(_)
                | Message::Pong(_)
                | Message::GetAddr
                | Message::Addr(_)
                | Message::FindNode { .. }
                | Message::Nodes(_)
        ));
    }
    // A message for a peer that does not exist is refused, not queued.
    assert!(!a.send(pa + 1000, &Message::Ping(1)));

    // The public views carry no address.
    let public = format!("{:?} {:?}", a.public_peers(), b.public_peers());
    wait_for("each node to learn the other's record", WAIT, || {
        a.network_map().len() == 1 && b.network_map().len() == 1
    })
    .await;
    let map = format!("{:?} {:?}", a.network_map(), b.network_map());
    for view in [&public, &map] {
        assert!(!view.contains("127.0.0.1"), "{view}");
        assert!(!view.contains(&a_addr.to_string()), "{view}");
        assert!(!view.contains("address"), "{view}");
    }
    let peers = b.public_peers();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].user_agent, "qubiqoind/0.1.0");
    assert_eq!(peers[0].height, 7);
    assert_eq!(peers[0].connected_since % 3600, 0);
    assert!(!peers[0].inbound);
    assert_eq!(peers[0].id.len(), 8);
    // The map names the node by a hash of its identifier, the same on both
    // sides of the network, and shows what it is.
    let seen_by_b = &b.network_map()[0];
    assert_eq!(seen_by_b.node.len(), 32);
    assert_eq!(seen_by_b.kind, NodeKind::Archive);
    assert_eq!(seen_by_b.state, MapState::Connected);
    assert_eq!(seen_by_b.user_agent.as_deref(), Some("qubiqoind/0.1.0"));
    assert_eq!(seen_by_b.last_seen % 3600, 0);
    assert!(!seen_by_b.node.contains(&hex_of(&a.node_id())[..16]));
    assert_eq!(a.network_map()[0].kind, NodeKind::Full);

    // The detailed view has the addresses and is for this machine only.
    assert!(b.detailed_peers("203.0.113.9".parse().unwrap()).is_err());
    assert!(b.detailed_peers("::ffff:8.8.8.8".parse().unwrap()).is_err());
    let detailed = b.detailed_peers("::1".parse().unwrap()).unwrap();
    assert_eq!(detailed[0].address, a_addr);
    assert_eq!(detailed[0].node_id, Some(a.node_id()));
    assert_eq!(outbound_endpoints(&b), vec![a_addr]);

    // Closing one side is seen by the other.
    b.shutdown().await;
    wait_for("a to see b leave", WAIT, || a_log.disconnected().len() == 1).await;
    assert_eq!(a_log.disconnected()[0].0, pa);
    wait_for("b's node layer to hear of its own shutdown", WAIT, || {
        b_log.disconnected() == vec![(pb, DisconnectReason::Shutdown)]
    })
    .await;
    assert_eq!(a.status().state, NetworkState::Isolated);
    a.shutdown().await;
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nodes_of_another_network_or_chain_are_refused() {
    let (a, a_log) = start(config()).await;
    let a_addr = a.local_addr().unwrap();
    let kem_before = a.handshake_stats().kem_ops.load(Ordering::Relaxed);

    // Another magic: refused at the six-byte prefix, at no cryptographic cost.
    let mut other_magic = config();
    other_magic.network.magic = *b"QBT1";
    other_magic.manual_peers = vec![a_addr.to_string()];
    let (b, b_log) = start(other_magic).await;
    wait_for("a to refuse a handshake at the prefix", WAIT, || {
        a.handshake_stats().prefix_rejected.load(Ordering::Relaxed) >= 1
    })
    .await;
    assert_eq!(
        a.handshake_stats().kem_ops.load(Ordering::Relaxed),
        kem_before,
        "no KEM operation for a peer of another network"
    );
    assert_eq!(a.handshake_stats().completed.load(Ordering::Relaxed), 0);
    assert_eq!(a_log.connected() + b_log.connected(), 0);
    b.shutdown().await;

    // The right magic but another genesis: the transport handshake
    // completes, the Hello does not match, nobody is told of a peer.
    let mut other_chain = config();
    other_chain.network.genesis_hash = [0x22; 32];
    other_chain.manual_peers = vec![a_addr.to_string()];
    let (c, c_log) = start(other_chain).await;
    wait_for("the transport handshake with c", WAIT, || {
        a.handshake_stats().completed.load(Ordering::Relaxed) >= 1
    })
    .await;
    assert!(
        holds_for(Duration::from_secs(2), || {
            a_log.connected() + c_log.connected() == 0
                && a.ready_peers().is_empty()
                && c.ready_peers().is_empty()
        })
        .await
    );
    assert_eq!(c.status().state, NetworkState::Bootstrapping);
    c.shutdown().await;

    // Another chain id likewise.
    let mut raw = RawClient::connect(a_addr).await;
    let mut h = hello(0);
    h.chain_id = "qubiqoin-mainnet-1".into();
    raw.send(&Message::Hello(h)).await;
    assert!(raw.closed_within(Duration::from_secs(5)).await);
    assert_eq!(a_log.connected(), 0);
    assert_eq!(a.status().bans, 0, "a wrong network is not misbehaviour");
    a.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_peer_that_sends_garbage_is_banned_locally_and_other_nodes_are_unaffected() {
    let (victim, victim_log) = start(config()).await;
    let v_addr = victim.local_addr().unwrap();
    let mut c1 = config();
    c1.manual_peers = vec![v_addr.to_string()];
    let (h1, h1_log) = start(c1).await;
    let mut c2 = config();
    c2.manual_peers = vec![v_addr.to_string(), h1.local_addr().unwrap().to_string()];
    let (h2, h2_log) = start(c2).await;
    let (h1_addr, h2_addr) = (h1.local_addr().unwrap(), h2.local_addr().unwrap());
    // The three honest nodes form a triangle (whichever side dialed).
    let triangle = || {
        let (v, a, b) = (
            peer_endpoints(&victim),
            peer_endpoints(&h1),
            peer_endpoints(&h2),
        );
        v.contains(&h1_addr)
            && v.contains(&h2_addr)
            && a.contains(&v_addr)
            && b.contains(&v_addr)
            && (a.contains(&h2_addr) || b.contains(&h1_addr))
    };
    wait_for("the honest nodes to connect", WAIT, triangle).await;
    assert_eq!(victim.status().inbound, 2);

    // The offender introduces itself properly, then sends a frame that
    // authenticates but is not a message.
    const OFFENDER_PORT: u16 = 4242;
    let offender_endpoint = SocketAddr::new(LOOPBACK, OFFENDER_PORT);
    let (mut offender, _) = RawClient::ready(v_addr, OFFENDER_PORT).await;
    wait_for("the offender to be a peer", WAIT, || {
        victim.status().inbound == 3
    })
    .await;
    assert!(!victim.is_banned(offender_endpoint));
    let mut garbage = vec![kind::BLOCK];
    garbage.extend_from_slice(&u32::MAX.to_le_bytes());
    garbage.extend_from_slice(b"not a block");
    offender.send_raw(&garbage).await;
    assert!(
        offender.closed_within(Duration::from_secs(5)).await,
        "the victim closes the connection"
    );

    // Banned, locally, for a bounded time.
    wait_for("the ban to be recorded", WAIT, || victim.status().bans == 1).await;
    assert!(victim.is_banned(offender_endpoint));
    assert_eq!(victim.status().counters.bans_issued, 1);
    assert_eq!(victim.status().inbound, 2);
    wait_for("the victim's node layer to hear of it", WAIT, || {
        victim_log
            .disconnected()
            .iter()
            .any(|(_, r)| *r == DisconnectReason::Banned)
    })
    .await;

    // The offender is refused when it comes back.
    let mut again = RawClient::connect(v_addr).await;
    again.send(&Message::Hello(hello(OFFENDER_PORT))).await;
    assert!(again.closed_within(Duration::from_secs(5)).await);
    assert_eq!(victim.status().inbound, 2);

    // Other nodes are unaffected: still connected to the victim and to each
    // other, banning nobody, told nothing. The ban exists in one place only.
    assert!(
        holds_for(Duration::from_secs(2), || {
            triangle() && victim.status().inbound == 2
        })
        .await
    );
    for h in [&h1, &h2] {
        assert_eq!(h.status().bans, 0);
        assert_eq!(h.status().counters.bans_issued, 0);
        assert!(!h.is_banned(offender_endpoint));
        assert!(!h.is_banned(v_addr));
    }
    assert!(h1_log.messages().is_empty() && h2_log.messages().is_empty());
    assert!(h1_log.disconnected().is_empty() && h2_log.disconnected().is_empty());
    // An honest node sharing the offender's (loopback) address still gets in.
    let mut c3 = config();
    c3.manual_peers = vec![v_addr.to_string()];
    let (h3, _) = start(c3).await;
    let h3_addr = h3.local_addr().unwrap();
    wait_for("a new honest node to connect to the victim", WAIT, || {
        peer_endpoints(&victim).contains(&h3_addr) && peer_endpoints(&h3).contains(&v_addr)
    })
    .await;
    // The offender itself can still talk to everyone else: the victim's
    // ban is the victim's alone.
    let (_other, _) = RawClient::ready(h1_addr, OFFENDER_PORT).await;
    wait_for("the offender to connect elsewhere", WAIT, || {
        peer_endpoints(&h1).contains(&offender_endpoint)
    })
    .await;

    // A type byte of the unassigned core range is garbage too.
    let (mut second, _) = RawClient::ready(v_addr, 4343).await;
    second.send_raw(&[0x20, 1, 2, 3]).await;
    assert!(second.closed_within(Duration::from_secs(5)).await);
    wait_for("the second ban", WAIT, || victim.status().bans == 2).await;

    for h in [&victim, &h1, &h2, &h3] {
        h.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_reserved_messages_are_ignored_and_the_connection_lives_on() {
    let (node, log) = start(config()).await;
    let (mut raw, theirs) = RawClient::ready(node.local_addr().unwrap(), 0).await;
    assert_eq!(theirs.chain_id, CHAIN_ID);
    assert_eq!(theirs.genesis, GENESIS);
    assert_eq!(theirs.listen_port, node.local_addr().unwrap().port());
    assert_eq!(theirs.user_agent, "qubiqoind/0.1.0");
    wait_for("the raw client to be a peer", WAIT, || log.connected() == 1).await;

    for t in [0x40u8, 0x41, 0x99, 0xff] {
        raw.send_raw(&[t, 0xde, 0xad, 0xbe, 0xef]).await;
    }
    raw.send(&Message::Ping(0x1234)).await;
    let pong = loop {
        match raw.recv().await {
            Some(Message::Pong(n)) => break n,
            Some(_) => continue,
            None => panic!("the node closed the connection over an unknown message"),
        }
    };
    assert_eq!(pong, 0x1234);
    assert_eq!(node.status().bans, 0);
    assert_eq!(node.status().inbound, 1);
    assert!(log.messages().is_empty(), "nothing was passed up");
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn early_blocks_and_local_errors_are_never_held_against_a_peer() {
    let (a, a_log) = start(config()).await;
    let mut cb = config();
    cb.manual_peers = vec![a.local_addr().unwrap().to_string()];
    let (b, _) = start(cb).await;
    wait_for("the nodes to connect", WAIT, || a_log.connected() == 1).await;
    let peer = a_log.infos()[0].0;

    for _ in 0..5_000 {
        a.report(peer, Report::TooEarly);
        a.report(peer, Report::LocalError);
    }
    let detail = &a.detailed_peers(LOOPBACK).unwrap()[0];
    assert_eq!(detail.misbehaviour, 0);
    assert!(a.is_connected(peer));
    assert_eq!(a.status().bans, 0);

    // Useful data is no misbehaviour either; a timeout is a little.
    a.report(peer, Report::UsefulBlock);
    a.report(peer, Report::UsefulTx);
    a.report(peer, Report::Timeout);
    assert_eq!(a.detailed_peers(LOOPBACK).unwrap()[0].misbehaviour, 10);
    assert!(a.is_connected(peer));

    // Invalid data ends it: a local ban, for the configured time.
    a.report(peer, Report::InvalidData);
    assert!(!a.is_connected(peer));
    assert_eq!(a.status().bans, 1);
    wait_for("the disconnect event", WAIT, || {
        a_log.disconnected() == vec![(peer, DisconnectReason::Banned)]
    })
    .await;
    // The banned node is not let back in while the ban lasts.
    assert!(
        holds_for(Duration::from_secs(3), || a.status().inbound == 0).await,
        "b keeps trying and is refused"
    );
    assert_eq!(b.status().bans, 0, "b was told nothing and bans nobody");
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_local_ban_is_capped_at_a_day_and_applies_to_one_node_only() {
    let (a, a_log) = start(config()).await;
    let a_addr = a.local_addr().unwrap();
    let mut cb = config();
    cb.manual_peers = vec![a_addr.to_string()];
    let (b, _) = start(cb).await;
    let mut cc = config();
    cc.manual_peers = vec![a_addr.to_string()];
    let (c, _) = start(cc).await;
    wait_for("both to connect", WAIT, || a_log.connected() == 2).await;
    let b_port = b.local_addr().unwrap().port();
    let victim = a
        .detailed_peers(LOOPBACK)
        .unwrap()
        .into_iter()
        .find(|p| p.listen_port == b_port)
        .unwrap()
        .peer;

    let applied = a
        .ban(
            victim,
            "operator's choice",
            Duration::from_secs(10 * 365 * 86_400),
        )
        .unwrap();
    assert_eq!(
        applied,
        Duration::from_secs(86_400),
        "never more than a day"
    );
    assert!(a.is_banned(b.local_addr().unwrap()));
    assert!(!a.is_banned(c.local_addr().unwrap()));
    assert_eq!(a.ban(victim, "again", Duration::from_secs(1)), None);
    assert!(
        holds_for(Duration::from_secs(2), || a.status().inbound == 1).await,
        "c stays, b is refused"
    );
    assert_eq!(peer_endpoints(&a), vec![c.local_addr().unwrap()]);
    for h in [&a, &b, &c] {
        h.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_partition_report_triggers_discovery_from_other_sources() {
    // b and c are the node's peers; d is a node only a DNS seed knows of.
    let (b, _) = start(config()).await;
    let (c, _) = start(config()).await;
    let (d, _) = start(config()).await;
    let d_addr = d.local_addr().unwrap();
    let mut ca = config();
    ca.max_outbound = 2;
    ca.manual_peers = vec![
        b.local_addr().unwrap().to_string(),
        c.local_addr().unwrap().to_string(),
    ];
    // An IP literal resolves without any DNS server.
    ca.network.dns_seeds = vec![d_addr.to_string()];
    // The manual peers get a generous head start over the seed, so that a
    // slow machine cannot make the node turn to it before they connect.
    ca.timing.seed_grace = Duration::from_secs(25);
    let (a, _) = start(ca).await;
    wait_for("a to connect to b and c", WAIT, || a.status().outbound == 2).await;

    // With its slots full and the chain healthy, the node leaves the seed
    // alone and runs no discovery round.
    assert!(
        holds_for(Duration::from_secs(2), || {
            let s = a.status();
            s.counters.seed_resolutions == 0
                && s.counters.discovery_rounds == 0
                && s.state == NetworkState::Connected
        })
        .await
    );
    assert!(!outbound_endpoints(&a).contains(&d_addr));
    let before = a.status().counters;

    // The node layer reports that the tip has stopped advancing.
    let stalled = ChainHealth::TipStalled {
        stalled_for: Duration::from_secs(1800),
    };
    a.report_chain_health(stalled);
    let s = a.status();
    assert_eq!(s.state, NetworkState::PartitionSuspected);
    assert_eq!(s.partition_reason, Some(stalled));
    let since = s.partition_since.unwrap();
    assert!(since <= unix_now() && since + 60 > unix_now());

    // Discovery: peers are asked for addresses, random identifiers are
    // looked up in the DHT, the seed is asked again.
    wait_for("a discovery round", WAIT, || {
        let now = a.status().counters;
        now.discovery_rounds > before.discovery_rounds
            && now.seed_resolutions > before.seed_resolutions
            && now.addr_requests_sent > before.addr_requests_sent
            && now.dht_lookups_started >= before.dht_lookups_started + 3
    })
    .await;
    // The new source yields a new peer, beyond the regular slots.
    wait_for("a to reach the node only the seed knew", WAIT, || {
        outbound_endpoints(&a).contains(&d_addr)
    })
    .await;
    assert_eq!(a.status().outbound, 3);
    assert_eq!(a.status().state, NetworkState::PartitionSuspected);
    // The old peers were not dropped on a suspicion.
    assert!(outbound_endpoints(&a).contains(&b.local_addr().unwrap()));
    assert!(outbound_endpoints(&a).contains(&c.local_addr().unwrap()));

    // The other way of saying it is taken the same way.
    a.report_chain_health(ChainHealth::PeersShareStaleTip);
    assert_eq!(
        a.status().partition_reason,
        Some(ChainHealth::PeersShareStaleTip)
    );
    assert_eq!(
        a.status().partition_since,
        Some(since),
        "since the first report"
    );

    // The chain moves again.
    a.report_chain_health(ChainHealth::Healthy);
    let s = a.status();
    assert_eq!(s.state, NetworkState::Connected);
    assert_eq!(s.partition_reason, None);
    assert_eq!(s.partition_since, None);
    for h in [&a, &b, &c, &d] {
        h.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_peer_book_and_identity_survive_a_restart_without_any_seed() {
    let dir = tempfile::tempdir().unwrap();
    // `seed` plays the founder's server; `other` is an ordinary node.
    let (seed, _) = start(config()).await;
    let seed_addr = seed.local_addr().unwrap();
    let mut co = config();
    co.network.fallback_addrs = vec![seed_addr];
    // Its one outbound slot goes to the seed, so it is the node under test
    // that has to dial it (and so verifies its address).
    co.max_outbound = 1;
    let (other, _) = start(co).await;
    let other_addr = other.local_addr().unwrap();

    let mut cn = config();
    cn.data_dir = Some(dir.path().to_path_buf());
    cn.network.fallback_addrs = vec![seed_addr];
    let (node, _) = start(cn).await;
    wait_for(
        "the node to find the ordinary node through the seed",
        WAIT,
        || outbound_endpoints(&node).contains(&other_addr) && node.status().book_tried >= 1,
    )
    .await;
    let id = node.node_id();
    node.shutdown().await;
    assert!(dir.path().join("peers.dat").exists());
    assert!(dir.path().join("node-identity.key").exists());
    assert!(!dir.path().join("peers.dat.tmp").exists());
    assert_eq!(node.status().counters.book_saves, 1);

    // The founder's server goes away for good.
    seed.shutdown().await;

    // The node starts again with no seed, no fallback address and no manual
    // peer: all it has is its own book.
    let mut cn = config();
    cn.data_dir = Some(dir.path().to_path_buf());
    let (again, _) = start(cn).await;
    assert_eq!(again.node_id(), id, "the same identity");
    assert!(again.status().book_tried >= 1, "the book was loaded");
    assert_eq!(again.status().book_fixed, 0);
    wait_for("the node to reconnect from its own book", WAIT, || {
        outbound_endpoints(&again).contains(&other_addr)
    })
    .await;
    assert_eq!(again.status().counters.seed_resolutions, 0);

    // A damaged book file does not stop a start: it is set aside.
    again.shutdown().await;
    let path = dir.path().join("peers.dat");
    let mut bytes = std::fs::read(&path).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    std::fs::write(&path, &bytes).unwrap();
    let mut cn = config();
    cn.data_dir = Some(dir.path().to_path_buf());
    let (third, _) = start(cn).await;
    assert_eq!(third.node_id(), id);
    assert_eq!(third.status().book_tried + third.status().book_new, 0);
    let kept: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("peers.dat.corrupt-"))
        .collect();
    assert_eq!(kept.len(), 1, "the bad file is kept: {kept:?}");
    assert_eq!(std::fs::read(dir.path().join(&kept[0])).unwrap(), bytes);
    third.shutdown().await;
    other.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unresponsive_peer_is_dropped_and_its_slot_refilled() {
    let mut c = config();
    c.timing.ping_timeout = Duration::from_secs(2);
    let (node, log) = start(c).await;
    // A peer that completes the introduction and then never answers.
    let (mut silent, _) = RawClient::ready(node.local_addr().unwrap(), 0).await;
    wait_for("the silent peer to be a peer", WAIT, || {
        log.connected() == 1
    })
    .await;
    let peer = log.infos()[0].0;
    // It is pinged...
    let pinged = loop {
        match silent.recv().await {
            Some(Message::Ping(_)) => break true,
            Some(_) => continue,
            None => break false,
        }
    };
    assert!(pinged, "the node pings its peers");
    // ...does not answer, and is dropped.
    assert!(silent.closed_within(Duration::from_secs(10)).await);
    wait_for("the timeout to be reported", WAIT, || {
        log.disconnected() == vec![(peer, DisconnectReason::Timeout)]
    })
    .await;
    assert_eq!(node.status().bans, 0, "silence is not a reason for a ban");

    // A peer that answers stays.
    let (mut alive, _) = RawClient::ready(node.local_addr().unwrap(), 0).await;
    loop {
        match alive.recv().await {
            Some(Message::Ping(n)) => {
                alive.send(&Message::Pong(n)).await;
                break;
            }
            Some(_) => continue,
            None => panic!("a peer that answers its pings was dropped"),
        }
    }
    assert!(
        holds_for(Duration::from_secs(4), || node.status().inbound == 1).await,
        "well past the ping timeout, the answering peer is still connected"
    );
    node.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inbound_slots_are_bounded() {
    let mut c = config();
    c.max_inbound = 3;
    let (node, _) = start(c).await;
    let addr = node.local_addr().unwrap();
    let mut others = Vec::new();
    for _ in 0..8 {
        let mut co = config();
        co.manual_peers = vec![addr.to_string()];
        others.push(start(co).await.0);
    }
    wait_for("the inbound slots to fill", WAIT, || {
        node.status().inbound == 3
    })
    .await;
    assert!(
        holds_for(Duration::from_secs(3), || node.status().inbound <= 3).await,
        "never more inbound peers than configured"
    );
    // A node that does not listen takes no inbound peers at all.
    let mut quiet = config();
    quiet.listen = None;
    quiet.manual_peers = vec![addr.to_string()];
    let (q, _) = start(quiet).await;
    assert_eq!(q.local_addr(), None);
    assert!(!q.status().listening);
    node.shutdown().await;
    q.shutdown().await;
    for o in &others {
        o.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_peers_are_connected_whether_or_not_a_slot_is_free() {
    let (b, _) = start(config()).await;
    let (c, _) = start(config()).await;
    let (b_addr, c_addr) = (b.local_addr().unwrap(), c.local_addr().unwrap());
    let mut ca = config();
    ca.max_outbound = 1;
    ca.manual_peers = vec![b_addr.to_string()];
    let (a, _) = start(ca).await;
    wait_for("the configured manual peer", WAIT, || {
        outbound_endpoints(&a).contains(&b_addr)
    })
    .await;
    // One added at run time, by the operator.
    assert!(a.add_manual_peer(&c_addr.to_string()));
    assert!(
        a.add_manual_peer(&c_addr.to_string()),
        "adding it twice is fine"
    );
    assert!(!a.add_manual_peer("not an address"));
    wait_for("the manual peer added at run time", WAIT, || {
        let out = outbound_endpoints(&a);
        out.contains(&b_addr) && out.contains(&c_addr)
    })
    .await;
    assert_eq!(a.status().book_fixed, 2);
    // Removed again: no longer dialed once the connection ends.
    assert!(a.remove_manual_peer(&c_addr.to_string()));
    assert!(!a.remove_manual_peer(&c_addr.to_string()));
    assert_eq!(a.status().book_fixed, 1);
    for h in [&a, &b, &c] {
        h.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn name_market_payloads_are_relayed_once_bounded_and_rate_limited() {
    let (a, a_log) = start(config()).await;
    let mut cb = config();
    cb.manual_peers = vec![a.local_addr().unwrap().to_string()];
    let (b, b_log) = start(cb).await;
    wait_for("the nodes to connect", WAIT, || {
        a_log.connected() == 1 && b_log.connected() == 1
    })
    .await;
    let expiry = unix_now() + 600;

    // One payload goes through, with its expiry, exactly once.
    assert_eq!(b.publish_name_market(b"offer-1", expiry, None), Ok(1));
    wait_for("the payload to arrive", WAIT, || {
        a_log.messages().len() == 1
    })
    .await;
    assert_eq!(
        a_log.messages()[0].1,
        Message::NameMarket {
            expiry,
            payload: b"offer-1".to_vec()
        }
    );
    assert_eq!(
        b.publish_name_market(b"offer-1", expiry, None),
        Err(NameMarketError::Duplicate)
    );
    // The receiver may relay it on, naming where it came from; it does not
    // travel back to the sender.
    let from = a_log.messages()[0].0;
    assert_eq!(a.publish_name_market(b"offer-1", expiry, Some(from)), Ok(0));

    // Bounds.
    assert_eq!(
        b.publish_name_market(&vec![0u8; 8193], expiry, None),
        Err(NameMarketError::TooLarge)
    );
    assert_eq!(
        b.publish_name_market(b"old", unix_now() - 1, None),
        Err(NameMarketError::Expiry)
    );
    assert_eq!(
        b.publish_name_market(b"far", unix_now() + 8 * 86_400, None),
        Err(NameMarketError::Expiry)
    );
    assert_eq!(b.publish_name_market(&vec![7u8; 8192], expiry, None), Ok(1));
    wait_for("the largest payload to arrive", WAIT, || {
        a_log.messages().len() == 2
    })
    .await;

    // More than the rate allows: 45 distinct payloads at once. The receiver
    // takes its burst and drops the rest. That is noted against the sender,
    // and is not yet a reason to close the connection.
    for i in 0..45u32 {
        let payload = format!("burst-{i}");
        assert_eq!(
            b.publish_name_market(payload.as_bytes(), expiry, None),
            Ok(1)
        );
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    let got = a_log.messages().len() - 2;
    // 30 at once less the two taken above, plus what refills in two seconds.
    assert!((26..=32).contains(&got), "{got} of 45 were accepted");
    assert_eq!(a.status().inbound, 1, "the sender is still connected");
    let noted = a.detailed_peers(LOOPBACK).unwrap()[0].misbehaviour;
    assert!((20..100).contains(&noted), "{noted} points");
    assert_eq!(a.status().bans, 0);

    // A real flood crosses the threshold: a temporary, local ban.
    for i in 0..200u32 {
        let payload = format!("flood-{i}");
        let _ = b.publish_name_market(payload.as_bytes(), expiry, None);
    }
    wait_for("the flooding peer to be banned locally", WAIT, || {
        a.status().bans == 1 && a.status().inbound == 0
    })
    .await;
    assert!(a.is_banned(b.local_addr().unwrap()));
    assert!(
        a_log.messages().len() <= 2 + 40,
        "the flood was not passed up"
    );
    a.shutdown().await;
    b.shutdown().await;
}
