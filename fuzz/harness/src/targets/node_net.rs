//! `qubiqoind`: what the node does with a `Headers` answer
//! (`apps/qubiqoind/src/headersync.rs`), through a real connection.
//!
//! `on_headers` is private to the node and acts only on an answer to the
//! node's own question, from a connected peer. So the target is a peer:
//! it connects to a devnet node in this process over loopback TCP
//! (handshake, `Hello`), announces a branch, serves the first block of it
//! when asked, and that block is declined for its difficulty (the node's
//! tip has more than sixteen times its difficulty). The node then asks for
//! headers, and the answer is made from the input: the true headers of the
//! branch, changed, cut, reordered, mixed with the node's own, or raw bytes.
//!
//! Needs a loopback listener: container or `QBQ_FUZZ_NET=1` only.

use super::common::Gen;
use super::p2p_net::runtime;
use crate::prop;
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_p2p::message::{Capabilities, HELLO_VERSION, Hello, Message, PayloadLimits};
use qubiqoin_p2p::session::{HandshakeConfig, HandshakeStats, Session, initiate};
use qubiqoin_p2p::{Config, NetworkIdentity};
use qubiqoind::chain::{Chain, StoreMode};
use qubiqoind::headersync::HeaderSyncStats;
use qubiqoind::memstore::MemStore;
use qubiqoind::node::{Node, NodeHandler, NodeOptions};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;

/// Headers the node asks for in one question (small, so that a full batch
/// and a second question happen).
const HEADER_BATCH: u32 = 4;

struct Fixture {
    node: Arc<Node>,
    addr: SocketAddr,
    tip: Hash32,
    tip_height: u64,
    /// Headers of the node's own chain, height 1 first.
    main: Vec<BlockHeader>,
    /// A devnet chain at its genesis block, with the miner's dataset: the
    /// branches served to the node are mined on it and undone again.
    side: Mutex<MemChain>,
    counter: AtomicU64,
    untriggered: AtomicU64,
}

async fn start_node() -> Fixture {
    let params = Network::Devnet.params();
    // The node's chain: blocks one second apart, so the difficulty climbs
    // until a block of the initial difficulty is far below a sixteenth of
    // the tip's.
    let miner = [0x4d; 32];
    let mut main = MemChain::new(Network::Devnet);
    let mut blocks: Vec<Block> = Vec::new();
    while blocks.len() < 7 || main.tip().difficulty / 16 <= params.initial_difficulty * 2 {
        let ts = main.tip().timestamp + 1;
        let mut b = main.template(miner, vec![], vec![], ts).expect("template");
        main.mine(&mut b.header);
        main.accept(&b).expect("fixture block");
        blocks.push(b);
        assert!(blocks.len() < 40, "the fixture difficulty does not climb");
    }
    let clock_time = main.tip().timestamp + 1_000_000;
    let chain: Chain = Arc::new(MemStore::new(params.clone(), StoreMode::Full));
    let mut cfg = Config::new(NetworkIdentity {
        magic: params.magic,
        chain_id: params.chain_id.to_string(),
        genesis_hash: chain.genesis_hash(),
        default_port: params.p2p_port,
        dns_seeds: Vec::new(),
        fallback_addrs: Vec::new(),
        allow_private_addresses: true,
    });
    cfg.listen = Some("127.0.0.1:0".parse().expect("address"));
    cfg.max_inbound_per_ip = 64;
    // A peer that sends invalid headers is banned at once; the next input
    // is a new peer and must get in.
    cfg.timing.ban_duration = Duration::from_millis(1);
    let (handler, slot) = NodeHandler::new(chain.clone());
    let net = qubiqoin_p2p::start(cfg, handler)
        .await
        .expect("network layer");
    let addr = net.local_addr().expect("the node listens");
    let options = NodeOptions {
        clock: Arc::new(move || clock_time),
        header_batch: HEADER_BATCH,
        header_retry: Duration::from_millis(1),
        ..NodeOptions::default()
    };
    let node = Node::new(chain, net, options);
    let _ = slot.set(Arc::downgrade(&node));
    for b in &blocks {
        node.submit_block(b.clone()).await.expect("fixture block");
    }
    let tip = node.chain.tip();
    Fixture {
        tip: tip.hash,
        tip_height: tip.height(),
        main: blocks.iter().map(|b| b.header.clone()).collect(),
        node,
        addr,
        side: Mutex::new(MemChain::new(Network::Devnet)),
        counter: AtomicU64::new(0),
        untriggered: AtomicU64::new(0),
    }
}

async fn fixture() -> &'static Fixture {
    static F: tokio::sync::OnceCell<Fixture> = tokio::sync::OnceCell::const_new();
    F.get_or_init(start_node).await
}

struct Peer {
    session: Session,
    limits: PayloadLimits,
}

impl Peer {
    async fn send(&mut self, m: &Message) -> bool {
        self.session.send.send(&m.encode()).await.is_ok()
    }
    /// The next message, `None` when the node closed the connection.
    async fn recv(&mut self) -> Option<Message> {
        loop {
            let frame =
                tokio::time::timeout(Duration::from_secs(10), self.session.recv.recv()).await;
            let Ok(frame) = frame else {
                panic!(
                    "PROPERTY VIOLATED: the node neither answered nor closed the connection within 10 s"
                );
            };
            match frame {
                Ok(bytes) => match Message::decode(&bytes, &self.limits) {
                    Ok(Some(m)) => return Some(m),
                    Ok(None) => continue,
                    Err(e) => panic!(
                        "PROPERTY VIOLATED: the node sent a message that does not decode: {e}"
                    ),
                },
                Err(_) => return None,
            }
        }
    }
}

fn tamper(h: &mut BlockHeader, g: &mut Gen) {
    match g.range(0, 11) {
        0 => h.nonce = h.nonce.wrapping_add(1 + u64::from(g.u8())),
        1 => h.timestamp = h.timestamp.wrapping_add(1 + u64::from(g.u8())),
        2 => h.timestamp = u64::MAX - u64::from(g.u8()),
        3 => h.difficulty = h.difficulty.saturating_mul(16),
        4 => h.difficulty = u128::MAX,
        5 => h.difficulty = 0,
        6 => h.height = h.height.wrapping_add(1 + u64::from(g.u8())),
        7 => h.prev[usize::from(g.u8()) % 32] ^= 1,
        8 => h.version ^= 1 << (g.u8() % 32),
        9 => h.mmr_root[0] ^= 1,
        10 => h.timestamp = 0,
        _ => h.miner[0] ^= 1,
    }
}

struct Answer {
    headers: Vec<Vec<u8>>,
    /// The answer is the true headers of the branch, untouched.
    honest: bool,
    /// Every entry is 300 bytes that decode as a header.
    decodes: bool,
}

fn make_answer(branch: &[BlockHeader], main: &[BlockHeader], g: &mut Gen) -> Answer {
    let mut headers: Vec<BlockHeader> = branch.to_vec();
    let mut raw: Option<(usize, Vec<u8>)> = None;
    let mut honest = false;
    match g.range(0, 11) {
        0 | 1 => honest = true,
        2 | 3 => {
            let i = g.range(0, headers.len().saturating_sub(1));
            if let Some(h) = headers.get_mut(i) {
                tamper(h, g);
            }
        }
        4 => {
            let i = g.range(0, headers.len().saturating_sub(1));
            let n = match g.range(0, 3) {
                0 => 299,
                1 => 301,
                2 => 0,
                _ => 300,
            };
            let mut bytes = g.bytes(n);
            bytes.resize(n, g.u8());
            raw = Some((i, bytes));
        }
        5 => headers.reverse(),
        6 => {
            if let Some(first) = headers.first().cloned() {
                headers.insert(0, first);
            }
        }
        7 => {
            if !headers.is_empty() {
                headers.remove(0);
            }
        }
        8 => {
            // The node's own chain, then the branch: not one chain.
            let n = g.range(1, main.len().max(1));
            let mut v: Vec<BlockHeader> = main.iter().take(n).cloned().collect();
            v.extend(headers);
            headers = v;
        }
        9 => headers = main.iter().take(g.range(0, main.len())).cloned().collect(),
        10 => headers.clear(),
        _ => {
            // A long answer: the last header repeated.
            if let Some(last) = headers.last().cloned() {
                for _ in 0..g.range(1, 12) {
                    headers.push(last.clone());
                }
            }
        }
    }
    let mut out: Vec<Vec<u8>> = headers.iter().map(BlockHeader::to_bytes).collect();
    let mut decodes = true;
    if let Some((i, bytes)) = raw {
        decodes = BlockHeader::from_bytes(&bytes).is_ok();
        if i < out.len() {
            out[i] = bytes;
        } else {
            out.push(bytes);
        }
    }
    // A header whose version was changed may not decode either.
    decodes &= out.iter().all(|b| BlockHeader::from_bytes(b).is_ok());
    Answer {
        headers: out,
        honest,
        decodes,
    }
}

async fn headers_round(data: &[u8]) {
    let fx = fixture().await;
    let mut g = Gen::new(data);
    let n = fx.counter.fetch_add(1, Ordering::SeqCst);
    let before: HeaderSyncStats = fx.node.header_sync_stats();

    // A fresh branch on the genesis block: 1 to 3 blocks of the initial
    // difficulty, with a miner no input has used before (so the node has
    // never seen or declined it).
    let k = g.range(1, 3);
    let mut miner = [0u8; 32];
    miner[..8].copy_from_slice(&n.to_le_bytes());
    miner[8] = 0xfb;
    let branch: Vec<Block> = {
        let mut side = fx.side.lock().unwrap_or_else(|e| e.into_inner());
        let mut blocks = Vec::with_capacity(k);
        for _ in 0..k {
            let b = side.mine_block(miner, vec![], vec![]);
            side.accept(&b).expect("branch block");
            blocks.push(b);
        }
        for _ in 0..k {
            side.undo();
        }
        blocks
    };
    let branch_headers: Vec<BlockHeader> = branch.iter().map(|b| b.header.clone()).collect();
    let first = branch.first().expect("a branch has a block").clone();
    let first_hash = first.hash();
    let answers: Vec<Answer> = (0..g.range(1, 2))
        .map(|_| make_answer(&branch_headers, &fx.main, &mut g))
        .collect();

    // Connect as a peer that claims a longer chain.
    let params = Network::Devnet.params();
    let stream = TcpStream::connect(fx.addr)
        .await
        .expect("connect to the node");
    let _ = stream.set_nodelay(true);
    let session = initiate(
        stream,
        &HandshakeConfig::new(params.magic),
        &HandshakeStats::default(),
    )
    .await
    .expect("handshake with the node");
    let mut peer = Peer {
        session,
        limits: PayloadLimits::default(),
    };
    let hello = Message::Hello(Hello {
        version: HELLO_VERSION,
        chain_id: params.chain_id.into(),
        genesis: params.genesis_hash(),
        height: fx.tip_height + 5,
        best: branch.last().map(Block::hash).unwrap_or(first_hash),
        user_agent: "qbq-fuzz/0".into(),
        // The listening port is part of the key a ban is recorded under on
        // loopback: every input is another node.
        listen_port: 1024 + (n % 60_000) as u16,
        nonce: 0x0f0f_0000_0000_0000 | n,
        capabilities: Capabilities::FULL,
    });
    assert!(peer.send(&hello).await, "the node closed before the hello");

    let mut answered = 0usize;
    let mut served_block = false;
    let mut hashes_given = false;
    // A ping after every answer: frames of one peer are handled in order,
    // so its pong says the answer before it was dealt with. If no new
    // question came before that pong, the node has nothing more to ask.
    let mut ping_nonce = 0x5a5a_0000_0000_0000 | (n << 8);
    let mut pinged = false;
    let mut closed = false;
    let mut quiet_since = tokio::time::Instant::now();
    loop {
        // A node that asks nothing at all (it did not take the bait): one
        // ping after a short silence ends the round.
        if !pinged && quiet_since.elapsed() > Duration::from_millis(400) {
            pinged = true;
            if !peer.send(&Message::Ping(ping_nonce)).await {
                closed = true;
                break;
            }
        }
        let next = tokio::time::timeout(Duration::from_millis(50), peer.recv()).await;
        let Ok(next) = next else { continue };
        let Some(m) = next else {
            closed = true;
            break;
        };
        quiet_since = tokio::time::Instant::now();
        match m {
            Message::Ping(x) => {
                peer.send(&Message::Pong(x)).await;
            }
            Message::Pong(x) if pinged && x == ping_nonce => break,
            Message::GetHashes { .. } => {
                let v = if hashes_given {
                    vec![]
                } else {
                    vec![first_hash]
                };
                hashes_given = true;
                peer.send(&Message::Hashes(v)).await;
            }
            Message::GetBlocks(wanted) => {
                if wanted.contains(&first_hash) {
                    served_block = true;
                    peer.send(&Message::Block(first.to_bytes())).await;
                }
            }
            Message::GetHeaders { locator, max } => {
                prop!(
                    served_block,
                    "the node asked for headers before a block was declined"
                );
                prop!(
                    max == HEADER_BATCH,
                    "the node asked for {max} headers, its batch is {HEADER_BATCH}"
                );
                prop!(!locator.is_empty(), "GetHeaders with an empty locator");
                let v = answers
                    .get(answered)
                    .map(|a| a.headers.clone())
                    .unwrap_or_default();
                answered += 1;
                peer.send(&Message::Headers(v)).await;
                ping_nonce += 1;
                pinged = true;
                peer.send(&Message::Ping(ping_nonce)).await;
            }
            _ => {}
        }
    }

    // Whatever was sent: the node's chain is where it was, nothing was
    // proven heavier (a branch of the initial difficulty cannot be), and
    // the counters only went up.
    let after = fx.node.header_sync_stats();
    let tip = fx.node.chain.tip();
    prop!(
        tip.hash == fx.tip && tip.height() == fx.tip_height,
        "headers from a peer changed the node's tip"
    );
    prop!(
        after.proven == before.proven,
        "a branch lighter than the node's chain was admitted as heavier"
    );
    prop!(
        after.verified >= before.verified
            && after.invalid >= before.invalid
            && after.not_heavier >= before.not_heavier,
        "a header-sync counter went down"
    );
    for b in &branch {
        prop!(
            !fx.node.chain.has_block(&b.hash()).unwrap_or(true),
            "a block of a declined branch was stored"
        );
    }
    if answered == 0 {
        // The node never asked: the input exercised nothing.
        let quiet = fx.untriggered.fetch_add(1, Ordering::SeqCst) + 1;
        prop!(
            quiet < 20 || quiet * 4 < n + 1,
            "the node did not ask for headers in {quiet} of {} rounds: the target does not reach headersync",
            n + 1
        );
        return;
    }
    let sent: usize = answers.iter().take(answered).map(|a| a.headers.len()).sum();
    let verified = after.verified - before.verified;
    prop!(
        verified as usize <= sent,
        "the node verified {verified} headers of {sent} sent"
    );
    let first_answer = answers.first().expect("an answer");
    if first_answer.honest {
        // The true headers of a lighter branch: verified, judged not
        // heavier, nothing held against the peer.
        prop!(
            after.invalid == before.invalid || answered > 1,
            "the true headers of a branch were scored as invalid"
        );
        prop!(
            verified as usize >= branch.len().min(sent),
            "the true headers of a branch were not verified ({verified} of {})",
            branch.len()
        );
        if answered == 1 {
            prop!(
                !closed,
                "the node dropped a peer that sent the true headers of its branch"
            );
            prop!(
                after.not_heavier > before.not_heavier,
                "a lighter branch was not judged"
            );
        }
    }
    if !first_answer.decodes {
        prop!(
            after.invalid > before.invalid,
            "an answer with a header that does not decode was not counted as invalid"
        );
    }
}

/// The node's handling of a `Headers` answer.
pub fn node_headers(data: &[u8]) {
    runtime().block_on(headers_round(data));
}
