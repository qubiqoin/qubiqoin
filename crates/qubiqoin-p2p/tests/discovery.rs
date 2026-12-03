//! Discovery without the founder: a network that started from one bootstrap
//! node keeps itself together, and admits newcomers, after that node is gone.

mod common;

use common::{LOOPBACK, config, outbound_endpoints, peer_endpoints, start, wait_for};
use qubiqoin_p2p::{Handle, NetworkState};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

const NODES: usize = 40;
const SLOTS: usize = 8;

/// As `wait_for`, and on a timeout prints what every node sees before failing.
async fn wait_or_dump(
    what: &str,
    limit: Duration,
    nodes: &[Handle],
    mut ok: impl FnMut() -> bool,
) -> Duration {
    let started = Instant::now();
    while !ok() {
        if started.elapsed() >= limit {
            for (i, n) in nodes.iter().enumerate() {
                let s = n.status();
                println!(
                    "node {i}: {:?} out {} in {} tried {} new {} fixed {} dht {} {:?}",
                    s.state,
                    s.outbound,
                    s.inbound,
                    s.book_tried,
                    s.book_new,
                    s.book_fixed,
                    s.dht_nodes,
                    s.counters
                );
            }
            panic!("timed out after {limit:?} waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    started.elapsed()
}

fn outbound_counts(nodes: &[Handle]) -> (usize, usize) {
    let counts: Vec<usize> = nodes.iter().map(|n| n.status().outbound).collect();
    (
        counts.iter().copied().min().unwrap_or(0),
        counts.iter().copied().max().unwrap_or(0),
    )
}

/// 40 nodes on loopback. Every node but the first is configured with exactly
/// one address: the bootstrap node's. After they have found each other the
/// bootstrap node is shut down. Then:
///
/// * every surviving node still fills all of its outbound slots, with peers
///   that are not the bootstrap node;
/// * a new 41st node that is given the address of one survivor, and nothing
///   else, reaches at least 8 distinct peers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_node_joins_through_any_survivor_after_the_bootstrap_node_is_gone() {
    let began = Instant::now();
    let (bootstrap, _) = start(config()).await;
    let bootstrap_addr = bootstrap.local_addr().unwrap();

    let mut nodes: Vec<Handle> = Vec::new();
    let first_start = Instant::now();
    for _ in 1..NODES {
        let mut c = config();
        // The only thing a node knows at start.
        c.network.fallback_addrs = vec![bootstrap_addr];
        let (h, _) = start(c).await;
        assert_eq!(h.status().book_tried + h.status().book_new, 0);
        assert_eq!(h.status().book_fixed, 1);
        nodes.push(h);
    }
    assert_eq!(nodes.len() + 1, NODES);

    // Discovery: peer exchange and the DHT, starting from one address. (The
    // bootstrap node itself has every other node as an inbound peer, so it
    // has nobody left to dial.)
    wait_or_dump(
        "every node to fill its outbound slots",
        Duration::from_secs(120),
        &nodes,
        || nodes.iter().all(|n| n.status().outbound >= SLOTS),
    )
    .await;
    // Measured from the start of the first node that had anything to find.
    let discovery = first_start.elapsed();
    let bootstrap_inbound = bootstrap.status().inbound;
    assert!(bootstrap_inbound > 0);
    let (min_before, max_before) = outbound_counts(&nodes);
    let known: Vec<usize> = nodes
        .iter()
        .map(|n| n.status().book_tried + n.status().book_new)
        .collect();
    let dht: Vec<usize> = nodes.iter().map(|n| n.status().dht_nodes).collect();
    println!(
        "discovery: {NODES} nodes, each started with 1 address; all outbound slots full after \
         {discovery:.1?}; bootstrap node has {bootstrap_inbound} inbound peers; outbound per node \
         {min_before}..{max_before}; addresses known per node {}..{}; DHT records per node {}..{}",
        known.iter().min().unwrap(),
        known.iter().max().unwrap(),
        dht.iter().min().unwrap(),
        dht.iter().max().unwrap(),
    );
    assert!(max_before <= SLOTS, "no node exceeds its outbound slots");
    assert!(
        known.iter().all(|k| *k >= SLOTS),
        "every node knows more addresses than the one it started with"
    );

    // The founder's node is switched off.
    let had_bootstrap = nodes
        .iter()
        .filter(|n| outbound_endpoints(n).contains(&bootstrap_addr))
        .count();
    let switched_off = Instant::now();
    bootstrap.shutdown().await;
    assert!(
        tokio::net::TcpStream::connect(bootstrap_addr)
            .await
            .is_err(),
        "nothing listens at the bootstrap address any more"
    );
    wait_for(
        "every node to notice the bootstrap node is gone",
        Duration::from_secs(60),
        || {
            nodes
                .iter()
                .all(|n| !peer_endpoints(n).contains(&bootstrap_addr))
        },
    )
    .await;

    // Existing nodes keep their outbound slots filled, without it.
    wait_or_dump(
        "every survivor to refill its outbound slots",
        Duration::from_secs(120),
        &nodes,
        || nodes.iter().all(|n| n.status().outbound >= SLOTS),
    )
    .await;
    // Measured from the moment the bootstrap node was switched off.
    let refill = switched_off.elapsed();
    let (min_after, max_after) = outbound_counts(&nodes);
    for n in &nodes {
        let out = outbound_endpoints(n);
        assert!(out.len() >= SLOTS);
        assert!(!out.contains(&bootstrap_addr));
        let distinct: HashSet<SocketAddr> = out.iter().copied().collect();
        assert_eq!(distinct.len(), out.len(), "no peer is dialed twice");
        assert_eq!(n.status().state, NetworkState::Connected);
    }
    println!(
        "bootstrap node shut down ({had_bootstrap} of {} survivors had an outbound connection to \
         it); every survivor back to full outbound slots after {refill:.1?}; outbound per node \
         {min_after}..{max_after}",
        nodes.len()
    );

    // A new node that knows one survivor and nothing else.
    let survivor = nodes[17].local_addr().unwrap();
    let mut c = config();
    c.manual_peers = vec![survivor.to_string()];
    let (newcomer, _) = start(c).await;
    assert_eq!(newcomer.status().book_fixed, 1);
    assert_eq!(newcomer.status().book_tried + newcomer.status().book_new, 0);
    let joined = wait_or_dump(
        "the 41st node to reach 8 distinct peers",
        Duration::from_secs(120),
        std::slice::from_ref(&newcomer),
        || {
            let peers: HashSet<SocketAddr> = peer_endpoints(&newcomer).into_iter().collect();
            peers.len() >= 8 && newcomer.status().outbound >= SLOTS
        },
    )
    .await;
    let peers: HashSet<SocketAddr> = peer_endpoints(&newcomer).into_iter().collect();
    let survivors: HashSet<SocketAddr> = nodes.iter().map(|n| n.local_addr().unwrap()).collect();
    assert!(peers.len() >= 8, "{} distinct peers", peers.len());
    assert!(!peers.contains(&bootstrap_addr));
    assert!(
        peers.is_subset(&survivors),
        "every peer of the newcomer is a surviving node"
    );
    assert!(
        peers.iter().filter(|p| **p != survivor).count() >= 7,
        "peers it was never told about"
    );
    let s = newcomer.status();
    println!(
        "41st node, given 1 survivor address: {} distinct peers ({} outbound, {} inbound) after \
         {joined:.1?}; it knows {} addresses and {} DHT records",
        peers.len(),
        s.outbound,
        s.inbound,
        s.book_tried + s.book_new,
        s.dht_nodes,
    );

    // Nobody in an honest network trips a limit of another node.
    let bans: u64 = nodes
        .iter()
        .chain([&newcomer])
        .map(|n| n.status().counters.bans_issued)
        .sum();
    assert_eq!(bans, 0, "no honest node was banned by anyone");
    let rejected: u64 = nodes
        .iter()
        .chain([&newcomer])
        .map(|n| n.status().counters.records_rejected)
        .sum();
    assert_eq!(rejected, 0, "every node record that was verified was valid");
    // The detailed view is for this machine only.
    assert!(newcomer.detailed_peers("8.8.8.8".parse().unwrap()).is_err());
    assert!(newcomer.detailed_peers(LOOPBACK).is_ok());
    println!("whole test: {:.1?}", began.elapsed());

    newcomer.shutdown().await;
    for n in &nodes {
        n.shutdown().await;
    }
}
