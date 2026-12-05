//! Partition healing over long and uneven branches (finding QBQ-N-1).
//!
//! A node on the lighter side of a partition must adopt the heavier chain
//! whatever the two branches look like: however long the heavier one is,
//! and also when its blocks have a much lower difficulty than the lighter
//! side's tip. Honest peers that serve the heavier chain are never banned
//! for it. A peer whose branch does not carry more work cannot make a node
//! store it.
//!
//! The minimal case of the finding and its control run with every test run;
//! the longer cases are `#[ignore]`d there and run by the partition step of
//! CI: `cargo test --release --locked -p qubiqoind --test node -- --ignored
//! partition::`.

use crate::common::*;
use crate::sync::RawClient;
use parking_lot::Mutex;
use qubiqoin_core::{Block, BlockHeader, Hash32};
use qubiqoin_p2p::Message;
use qubiqoind::mining::devminer;
use qubiqoind::node::TxOrigin;
use qubiqoind::service::Running;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the blocks of one side are timed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// One target spacing apart: the difficulty stays where it is.
    Target,
    /// As early as the rules allow (median time past plus one): the
    /// difficulty climbs with every block, as it does when a fast miner
    /// works a young chain.
    Fast,
    /// [`STALL`] seconds after its parent: the block after it has the
    /// difficulty floor of the development network, 1.
    Stall,
}

/// The solve time of a [`Pace::Stall`] block. It stays within the clock of
/// the tests (30 days after genesis).
const STALL: u64 = 1_000_000;

/// Mines one block on `r` for wallet `to` at the given pace.
async fn mine_one(r: &Running, to: u32, pace: Pace) -> Block {
    let ts = match pace {
        Pace::Target => devminer::next_timestamp(&r.node),
        // The template raises it to median time past plus one.
        Pace::Fast => 0,
        Pace::Stall => r.node.chain.tip().header.timestamp + STALL,
    };
    let mut block = r
        .node
        .build_block(w(to).commitment(), ts)
        .await
        .expect("template");
    let node = r.node.clone();
    let mut header = block.header.clone();
    let header = tokio::task::spawn_blocking(move || {
        devminer::solve(&node, &mut header, devminer::Target::Block).map(|()| header)
    })
    .await
    .unwrap()
    .expect("solved");
    block.header = header;
    r.node.submit_block(block.clone()).await.expect("valid");
    block
}

/// Mines `n` blocks on `r` for wallet `to` at the given pace.
pub async fn mine_paced(r: &Running, to: u32, n: u64, pace: Pace) -> Vec<Block> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(mine_one(r, to, pace).await);
    }
    out
}

/// Mines on `r` at the target pace until its chain carries more work than
/// `than`, then `extra` blocks more. Returns how many blocks that took.
async fn mine_until_heavier(r: &Running, to: u32, than: u128, extra: u64) -> u64 {
    let mut n = 0;
    while r.node.chain.tip().work <= than {
        mine_one(r, to, Pace::Target).await;
        n += 1;
    }
    mine_paced(r, to, extra, Pace::Target).await;
    n + extra
}

async fn nodes_with_common(n: usize, common: usize) -> Vec<TestNode> {
    let f = fix();
    let mut nodes = Vec::new();
    for _ in 0..n {
        let node = node().await;
        for b in &f.blocks[..common] {
            node.node.submit_block(b.clone()).await.expect("base block");
        }
        nodes.push(node);
    }
    nodes
}

/// [`nodes_with_common`] and one more common block, a [`Pace::Stall`]
/// block, so that the fork lies where the difficulty is 1. From there a
/// block mined as early as the rules allow raises the difficulty by exactly
/// 1 (`ceil(d * 3600 / 3540) = d + 1` below 59; consensus section 8.4), so
/// a branch reaches more than 16 times the difficulty of the first block
/// after the fork (the store's side-branch rule) in 32 blocks, where it
/// would take 160 from the base chain's 200.
async fn nodes_with_low_fork(n: usize, common: usize) -> Vec<TestNode> {
    let nodes = nodes_with_common(n, common).await;
    let stall = mine_one(&nodes[0], 0, Pace::Stall).await;
    for other in &nodes[1..] {
        other
            .node
            .submit_block(stall.clone())
            .await
            .expect("the stall block");
    }
    assert_eq!(nodes[0].node.chain.tip().header.difficulty, 200);
    nodes
}

pub struct Case {
    /// Blocks of the common chain (the first blocks of the base chain).
    pub common: usize,
    /// Whether the common chain ends with a [`Pace::Stall`] block, so that
    /// both sides start from difficulty 1 ([`nodes_with_low_fork`]).
    pub low_fork: bool,
    /// Own blocks of the light side.
    pub light: u64,
    /// How many of them, the first ones, are mined as early as the rules
    /// allow, so that the light side's difficulty ends far above the heavy
    /// side's (as it did in the Docker run of the finding).
    pub light_fast: u64,
    /// Own blocks of the heavy side. `None`: as many as it takes to carry
    /// more work than the light side.
    pub heavy: Option<u64>,
    /// Blocks the heavy side mines beyond that.
    pub heavy_extra: u64,
    /// Seconds to wait for all nodes to agree after the reconnect.
    pub limit: u64,
}

#[derive(Debug)]
pub struct Healed {
    pub healed: bool,
    pub took: Duration,
    /// Local bans on each node, light side first.
    pub bans: Vec<usize>,
    pub light_tip_difficulty: u128,
    pub heavy_blocks: u64,
    /// Branches the light nodes admitted by proof of header work.
    pub proven: u64,
    /// The deepest reorganization a light node went through.
    pub reorg_depth: u64,
    pub tip_height: u64,
}

/// Two nodes on each side of a partition, a common chain, own blocks on
/// each side, then the sides meet again (each light node dials both heavy
/// nodes, as the Docker run attached the island to both networks).
pub async fn partition_case(c: &Case) -> Healed {
    let nodes = if c.low_fork {
        nodes_with_low_fork(4, c.common).await
    } else {
        nodes_with_common(4, c.common).await
    };
    let (l1, l2, h1, h2) = (&nodes[0], &nodes[1], &nodes[2], &nodes[3]);
    connect(l2, l1);
    connect(h2, h1);
    wait_for("the sides to form", 30, || {
        peers(l1) >= 1 && peers(l2) >= 1 && peers(h1) >= 1 && peers(h2) >= 1
    })
    .await;

    mine_paced(l1, 0, c.light_fast, Pace::Fast).await;
    mine_paced(l1, 0, c.light - c.light_fast, Pace::Target).await;
    wait_same("the light side", &[l1, l2]).await;
    let light = l1.node.chain.tip();
    let heavy_blocks = match c.heavy {
        Some(n) => {
            mine_paced(h1, 1, n + c.heavy_extra, Pace::Target).await;
            n + c.heavy_extra
        }
        None => mine_until_heavier(h1, 1, light.work, c.heavy_extra).await,
    };
    wait_same("the heavy side", &[h1, h2]).await;
    let heavy = h1.node.chain.tip();
    assert!(heavy.work > light.work, "the heavy side carries more work");

    let started = Instant::now();
    for l in [l1, l2] {
        connect(l, h1);
        connect(l, h2);
    }
    let want = (tip(h1), digest(h1));
    let mut healed = false;
    while started.elapsed() < Duration::from_secs(c.limit) {
        if nodes.iter().all(|n| (tip(n), digest(n)) == want) {
            healed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let took = started.elapsed();
    let out = Healed {
        healed,
        took,
        bans: nodes.iter().map(|n| n.node.net.status().bans).collect(),
        light_tip_difficulty: light.header.difficulty,
        heavy_blocks,
        proven: l1.node.header_sync_stats().proven + l2.node.header_sync_stats().proven,
        reorg_depth: [l1, l2]
            .iter()
            .flat_map(|n| n.node.reorgs.lock().iter().map(|r| r.depth).max())
            .max()
            .unwrap_or(0),
        tip_height: want.0.0,
    };
    for n in nodes {
        n.stop().await;
    }
    out
}

fn assert_healed(what: &str, r: &Healed) {
    eprintln!("{what}: level {:?} after the sides met: {r:?}", r.took);
    assert!(r.healed, "{what}: the partition did not heal: {r:?}");
    assert_eq!(
        r.bans,
        vec![0, 0, 0, 0],
        "{what}: an honest peer was banned"
    );
}

/// (a) The minimal failing case of finding QBQ-N-1, under the difficulty
/// rule of section 8.4. A common chain of 8 blocks and a stall block, so
/// that the fork lies at difficulty 1 ([`nodes_with_low_fork`]); the
/// lighter side mines 32 blocks so fast that its difficulty climbs from 1
/// to 32; the heavier side mines 529 blocks at the target pace (difficulty
/// 1 each, 529 in all against the lighter side's 528). Every block of the
/// heavier branch is below 1/16 of the lighter tip's difficulty
/// (32 / 16 = 2), so the store refuses to keep any of them unasked: only
/// the proof by headers brings the lighter nodes over (before the fix they
/// stayed where they were, banning the peers that served the heavier
/// chain). With 31 fast blocks (tip difficulty 31, 1/16 of it 1) the same
/// partition heals without it. The numbers are those of the reference
/// implementation (`tools/refimpl`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_heavier_branch_of_much_lower_difficulty_is_adopted() {
    // The control: one block fewer on the lighter side always healed.
    let r = partition_case(&Case {
        common: 8,
        low_fork: true,
        light: 31,
        light_fast: 31,
        heavy: None,
        heavy_extra: 0,
        limit: 120,
    })
    .await;
    assert_healed("31 fast blocks against the minimum", &r);
    assert_eq!(r.light_tip_difficulty, 31);
    assert_eq!(r.heavy_blocks, 497);
    assert_eq!(r.proven, 0, "no proof by headers was needed");

    // The minimal failing case.
    let r = partition_case(&Case {
        common: 8,
        low_fork: true,
        light: 32,
        light_fast: 32,
        heavy: Some(529),
        heavy_extra: 0,
        limit: 120,
    })
    .await;
    assert_healed("32 fast blocks against 529", &r);
    assert_eq!(r.light_tip_difficulty, 32);
    assert!(
        r.light_tip_difficulty / 16 > 1,
        "every heavy block is 'cheap'"
    );
    assert!(r.proven >= 1, "the branch was admitted by its headers");
    assert_eq!(r.reorg_depth, 32);
}

/// (b) Lighter side 32 own blocks, heavier side 600: all nodes converge on
/// the heavier tip with identical state digests, and nobody is banned.
/// Twice: with the lighter side's difficulty far above the heavier side's
/// (the shape of the Docker run, where the lighter tip stood at 86,375,519)
/// and with both sides at the same difficulty.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by the partition step of CI"]
async fn thirty_two_blocks_against_six_hundred() {
    let r = partition_case(&Case {
        common: 8,
        low_fork: true,
        light: 32,
        light_fast: 32,
        heavy: Some(600),
        heavy_extra: 0,
        limit: 300,
    })
    .await;
    assert_healed("32 fast against 600", &r);
    assert!(r.light_tip_difficulty / 16 > 1, "{r:?}");
    assert!(r.proven >= 1, "the branch was admitted by its headers");
    assert_eq!(r.tip_height, 609);
    assert_eq!(r.reorg_depth, 32);

    let r = partition_case(&Case {
        common: 40,
        low_fork: false,
        light: 32,
        light_fast: 0,
        heavy: Some(600),
        heavy_extra: 0,
        limit: 300,
    })
    .await;
    assert_healed("32 against 600, equal difficulty", &r);
    assert_eq!(r.proven, 0, "no proof by headers was needed");
    assert_eq!(r.tip_height, 640);
    assert_eq!(r.reorg_depth, 32);
}

/// (c) Lighter side 40 own blocks (the first 32 of them fast, so that its
/// tip difficulty is far above the heavier side's), heavier side 1,200.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by the partition step of CI"]
async fn forty_blocks_against_twelve_hundred() {
    let r = partition_case(&Case {
        common: 8,
        low_fork: true,
        light: 40,
        light_fast: 32,
        heavy: Some(1_200),
        heavy_extra: 0,
        limit: 600,
    })
    .await;
    assert_healed("40 against 1,200", &r);
    assert!(r.light_tip_difficulty / 16 > 1, "{r:?}");
    assert!(r.proven >= 1, "the branch was admitted by its headers");
    assert_eq!(r.tip_height, 1_209);
    assert_eq!(r.reorg_depth, 40);
}

/// (c, the launch gate) A reorganization deeper than 1,000 blocks: the
/// lighter side has 1,001 own blocks, the heavier side 1,010 of the same
/// difficulty. A lighter node leaves its chain only when it holds more
/// work than its own, so it disconnects 1,001 blocks and connects more
/// than 1,001 in one step. There is no limit on the depth.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by the partition step of CI"]
async fn a_reorganization_deeper_than_a_thousand_blocks() {
    let r = partition_case(&Case {
        common: 8,
        low_fork: false,
        light: 1_001,
        light_fast: 0,
        heavy: Some(1_010),
        heavy_extra: 0,
        limit: 600,
    })
    .await;
    assert_healed("1,001 against 1,010", &r);
    assert_eq!(r.tip_height, 1_018);
    assert_eq!(r.reorg_depth, 1_001);
}
/// (c, the launch gate) One reorganization that connects more than 1,000
/// blocks. The lighter side's 45 fast blocks carry as much work as 1,035
/// blocks of the heavier side, so a lighter node has to hold the whole
/// heavier branch (more than two batches of hashes, proven by its headers)
/// before it can switch, and then validates and connects it in one step.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by the partition step of CI"]
async fn one_reorganization_connects_more_than_a_thousand_blocks() {
    let r = partition_case(&Case {
        common: 8,
        low_fork: true,
        light: 45,
        light_fast: 45,
        heavy: None,
        heavy_extra: 25,
        limit: 600,
    })
    .await;
    assert_healed("45 fast blocks against more than 1,000", &r);
    assert!(r.heavy_blocks > 1_025, "{} heavy blocks", r.heavy_blocks);
    assert!(r.proven >= 1);
    assert_eq!(r.reorg_depth, 45);
}

/// (d) The reverse timing: the sides meet while the heavier side is still
/// mining, and the lighter side's difficulty is far above the heavier
/// side's. The proof by headers and the download run against a branch
/// that keeps growing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long: run by the partition step of CI"]
async fn the_sides_meet_while_the_heavier_one_is_still_mining() {
    let nodes = nodes_with_low_fork(4, 8).await;
    let (l1, l2, h1, h2) = (&nodes[0], &nodes[1], &nodes[2], &nodes[3]);
    connect(l2, l1);
    connect(h2, h1);
    wait_for("the sides to form", 30, || peers(l1) >= 1 && peers(h1) >= 1).await;
    mine_paced(l1, 0, 33, Pace::Fast).await;
    wait_same("the light side", &[l1, l2]).await;
    let light = l1.node.chain.tip();
    assert!(light.header.difficulty / 16 > 1);
    let before = mine_until_heavier(h1, 1, light.work, 5).await;

    let started = Instant::now();
    for l in [l1, l2] {
        connect(l, h1);
        connect(l, h2);
    }
    // The heavier side goes on mining while the lighter nodes learn of its
    // branch, prove it and fetch it.
    let during = 150;
    for _ in 0..during {
        mine_one(h1, 1, Pace::Target).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    wait_same("all four on the heavier chain", &[h1, h2, l1, l2]).await;
    eprintln!(
        "met while mining: {before} blocks before, {during} during; level {:?} after the sides met",
        started.elapsed()
    );
    assert_eq!(tip(l1).0, 9 + before + during);
    for n in &nodes {
        assert_eq!(n.node.net.status().bans, 0, "an honest peer was banned");
    }
    // The heavy nodes never had a reason to leave their chain.
    assert!(h1.node.reorgs.lock().is_empty());
    assert!(h2.node.reorgs.lock().is_empty());
    for l in [l1, l2] {
        assert!(l.node.reorgs.lock().iter().any(|r| r.depth == 33));
        assert!(l.node.header_sync_stats().proven >= 1);
    }
    for n in nodes {
        n.stop().await;
    }
}
/// (e) The lighter side has transactions in its own blocks: after the
/// reorganization those that are still valid are back in the mempool, and
/// they are mined on the new chain.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transactions_of_the_abandoned_branch_return_to_the_mempool() {
    let f = fix();
    let nodes = nodes_with_common(3, 40).await;
    let (l1, l2, h1) = (&nodes[0], &nodes[1], &nodes[2]);
    connect(l2, l1);
    wait_for("the light side to form", 30, || peers(l1) >= 1).await;
    for tx in [&f.pay, &f.commit, &f.spare] {
        l1.node
            .accept_tx(tx.clone(), TxOrigin::Local)
            .await
            .expect("accepted");
    }
    let own = mine_paced(l1, 0, 13, Pace::Fast).await;
    assert_eq!(own[0].txs.len(), 3);
    wait_same("the light side", &[l1, l2]).await;
    // The heavier chain spends the output `pay` spent, another way.
    h1.node
        .accept_tx(f.pay_rbf.clone(), TxOrigin::Local)
        .await
        .expect("accepted");
    mine_until_heavier(h1, 1, l1.node.chain.tip().work, 5).await;

    connect(l1, h1);
    connect(l2, h1);
    wait_same("all three on the heavier chain", &[h1, l1, l2]).await;
    for n in [l1, l2] {
        wait_for("the returned transactions", 20, || {
            let mp = n.node.mempool.lock();
            mp.contains(&f.commit.txid()) && mp.contains(&f.spare.txid())
        })
        .await;
        // `pay` conflicts with the new chain: dropped, not returned.
        assert!(!n.node.mempool.lock().contains(&f.pay.txid()));
        assert_eq!(n.node.mempool.lock().len(), 2);
        assert!(
            n.node
                .chain
                .tx_location(&f.pay_rbf.txid())
                .unwrap()
                .is_some()
        );
        assert_eq!(n.node.net.status().bans, 0);
    }
    let next = mine_paced(l1, 0, 1, Pace::Target).await;
    assert_eq!(next[0].txs.len(), 2, "mined on the new chain");
    wait_same("the block with the returned transactions", &[l1, l2, h1]).await;
    for n in nodes {
        n.stop().await;
    }
}

/// A peer that serves one fixed chain the way a node would, and counts
/// what it was asked for.
struct ChainPeer {
    blocks: Vec<Block>,
    index: HashMap<Hash32, usize>,
    asked: Mutex<Asked>,
}

#[derive(Default, Debug, Clone, Copy)]
struct Asked {
    hashes: u64,
    headers: u64,
    blocks: u64,
}

impl ChainPeer {
    fn new(blocks: Vec<Block>) -> Arc<Self> {
        let index = blocks
            .iter()
            .enumerate()
            .map(|(i, b)| (b.hash(), i))
            .collect();
        Arc::new(Self {
            blocks,
            index,
            asked: Mutex::new(Asked::default()),
        })
    }

    /// The blocks after the first locator entry this chain has.
    fn after(&self, locator: &[Hash32], max: usize) -> &[Block] {
        let start = locator
            .iter()
            .find_map(|h| self.index.get(h))
            .map_or(0, |i| i + 1);
        let end = (start + max).min(self.blocks.len());
        &self.blocks[start.min(end)..end]
    }

    /// Answers the node's questions until the connection closes.
    async fn serve(self: Arc<Self>, mut c: RawClient) {
        loop {
            let Ok(bytes) = c.session.recv.recv().await else {
                return;
            };
            let Ok(Some(m)) = Message::decode(&bytes, &c.limits) else {
                continue;
            };
            match m {
                Message::GetHashes { locator, max } => {
                    self.asked.lock().hashes += 1;
                    let v = self
                        .after(&locator, max.min(2_000) as usize)
                        .iter()
                        .map(Block::hash)
                        .collect();
                    c.send(&Message::Hashes(v)).await;
                }
                Message::GetHeaders { locator, max } => {
                    self.asked.lock().headers += 1;
                    let v = self
                        .after(&locator, max.min(2_000) as usize)
                        .iter()
                        .map(|b| b.header.to_bytes())
                        .collect();
                    c.send(&Message::Headers(v)).await;
                }
                Message::GetBlocks(v) => {
                    for h in v {
                        if let Some(i) = self.index.get(&h) {
                            self.asked.lock().blocks += 1;
                            c.send(&Message::Block(self.blocks[*i].to_bytes())).await;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// The chain of a node from block 1 to its tip.
fn chain_of(r: &Running) -> Vec<Block> {
    (1..=tip(r).0)
        .map(|h| {
            r.node
                .chain
                .block_at(h)
                .unwrap()
                .expect("a main-chain block")
        })
        .collect()
}

fn loopback(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// (f) A peer that feeds a long branch whose headers do not carry more
/// work than the local tip cannot make the node store any of it, cannot
/// get the honest peers banned, and is itself penalised, locally, once it
/// sends blocks nobody asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_branch_without_more_work_is_not_stored() {
    // The victim and an honest peer on a chain whose tip difficulty is 32
    // after 32 fast blocks from a fork at difficulty 1; the other chain has
    // 60 blocks of difficulty 1 (60 of work against 528).
    let nodes = nodes_with_low_fork(3, 8).await;
    let (v, honest, other) = (&nodes[0], &nodes[1], &nodes[2]);
    connect(honest, v);
    wait_for("the honest peer", 30, || peers(v) >= 1).await;
    mine_paced(v, 0, 32, Pace::Fast).await;
    wait_same("the honest pair", &[v, honest]).await;
    assert!(v.node.chain.tip().header.difficulty / 16 > 1);
    mine_paced(other, 1, 60, Pace::Target).await;
    assert!(other.node.chain.tip().work < v.node.chain.tip().work);
    assert!(tip(other).0 > tip(v).0, "longer, but lighter");
    let cheap = chain_of(other);
    let before = (tip(v), digest(v));

    // It announces a tip 28 blocks above the victim's and serves whatever
    // it is asked for.
    let port = 42_495u16;
    let peer = ChainPeer::new(cheap.clone());
    let client = RawClient::ready_at(v.p2p_addr.unwrap(), port, tip(other).0, tip(other).1).await;
    let serving = tokio::spawn(peer.clone().serve(client));

    // The victim asks for the branch, is given its first blocks, declines
    // them, and asks for the headers instead.
    wait_for("the headers to be asked for and judged", 60, || {
        v.node.header_sync_stats().not_heavier >= 1
    })
    .await;
    // It keeps being offered the branch for a while.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let asked = *peer.asked.lock();
    let stats = v.node.header_sync_stats();
    eprintln!("the lighter branch: asked {asked:?}, {stats:?}");
    assert_eq!((tip(v), digest(v)), before, "the victim did not move");
    // Nothing of the branch is stored: no body and no header record.
    for b in &cheap[9..] {
        assert!(!v.node.chain.has_block(&b.hash()).unwrap());
        assert!(v.node.chain.header_record(&b.hash()).unwrap().is_none());
    }
    assert_eq!(stats.proven, 0);
    assert_eq!(stats.invalid, 0);
    // Each header was verified once, not once per question.
    assert_eq!(stats.verified, 60);
    // The bodies were asked for once at most (the first batch).
    assert!(asked.blocks <= 60, "{asked:?}");
    // Nobody is banned for it: not the honest peer, and not this one, which
    // only answered questions.
    assert_eq!(v.node.net.status().bans, 0);
    assert_eq!(honest.node.net.status().bans, 0);
    assert!(peers(v) >= 2);
    serving.abort();

    // Blocks nobody asked for are another matter: that is useless data,
    // and it is scored against the peer that sends it, on this node only.
    let mut pusher = RawClient::ready_at(v.p2p_addr.unwrap(), 42_496, 0, cheap[0].hash()).await;
    for _ in 0..2 {
        for b in &cheap[9..] {
            pusher.send(&Message::Block(b.to_bytes())).await;
        }
    }
    wait_for("the local ban of the pushing peer", 30, || {
        v.node.net.is_banned(loopback(42_496))
    })
    .await;
    assert!(
        !v.node
            .net
            .is_banned(loopback(honest.p2p_addr.unwrap().port()))
    );
    assert_eq!(honest.node.net.status().bans, 0);
    assert_eq!((tip(v), digest(v)), before);
    for b in &cheap[9..] {
        assert!(!v.node.chain.has_block(&b.hash()).unwrap());
    }
    // The honest pair goes on.
    mine_paced(v, 0, 1, Pace::Target).await;
    wait_same("the honest pair after the attack", &[v, honest]).await;
    for n in nodes {
        n.stop().await;
    }
}

/// Headers that break a rule are invalid data: scored at once, locally.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_headers_are_penalised() {
    // The victim's tip difficulty is more than 16 times the other chain's,
    // so that chain's blocks are declined and its headers asked for; the
    // other chain is longer and its honest headers carry less work.
    let nodes = nodes_with_low_fork(2, 8).await;
    let (v, other) = (&nodes[0], &nodes[1]);
    mine_paced(v, 0, 32, Pace::Fast).await;
    assert!(v.node.chain.tip().header.difficulty / 16 > 1);
    mine_paced(other, 1, 40, Pace::Target).await;
    let mut cheap = chain_of(other);
    assert_eq!(cheap.len(), 49);
    // The last ten headers claim sixteen times the work they did.
    for b in cheap.iter_mut().skip(39) {
        b.header.difficulty *= 16;
    }
    let peer = ChainPeer::new(cheap.clone());
    let port = 42_497u16;
    let client = RawClient::ready_at(v.p2p_addr.unwrap(), port, 49, cheap[48].hash()).await;
    let serving = tokio::spawn(peer.serve(client));
    wait_for("the ban for invalid headers", 60, || {
        v.node.net.is_banned(loopback(port))
    })
    .await;
    assert_eq!(v.node.header_sync_stats().invalid, 1);
    assert_eq!(v.node.header_sync_stats().proven, 0);
    assert_eq!(tip(v).0, 41);
    serving.abort();
    for n in nodes {
        n.stop().await;
    }
}

fn misbehaviour(r: &Running, listen_port: u16) -> Option<u32> {
    r.node
        .net
        .detailed_peers("127.0.0.1".parse().unwrap())
        .unwrap()
        .into_iter()
        .find(|p| p.listen_port == listen_port)
        .map(|p| p.misbehaviour)
}

/// `count` distinct shares on a template of `r`'s tip.
fn shares_on(r: &Running, header: &BlockHeader, count: usize) -> Vec<Vec<u8>> {
    let mut h = header.clone();
    let mut out = Vec::new();
    for _ in 0..count {
        devminer::solve(&r.node, &mut h, devminer::Target::ShareOnly).unwrap();
        out.push(h.to_bytes());
    }
    out
}

/// (g) A peer that relays shares of another branch, shares for a height
/// this node has not reached, or shares outside the four-block window is
/// not penalised, however many it sends. A share that would be creditable
/// here but has no work behind it still is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uncreditable_shares_are_not_held_against_a_peer() {
    assert_eq!(qubiqoin_core::params::SHARE_WINDOW, 4);
    let nodes = nodes_with_common(2, 8).await;
    let (v, other) = (&nodes[0], &nodes[1]);
    mine_paced(v, 0, 10, Pace::Target).await;
    // Another branch of the same height, and its template.
    mine_paced(other, 1, 10, Pace::Target).await;
    let other_branch = other
        .node
        .build_block(w(4).commitment(), devminer::next_timestamp(&other.node))
        .await
        .unwrap()
        .header;
    let on_other_branch = shares_on(other, &other_branch, 300);
    // The same branch ten blocks later: above the victim's next block.
    mine_paced(other, 1, 10, Pace::Target).await;
    let ahead = other
        .node
        .build_block(w(4).commitment(), devminer::next_timestamp(&other.node))
        .await
        .unwrap()
        .header;
    let from_ahead = shares_on(other, &ahead, 300);
    // The victim's own chain, but six blocks ago: outside the window.
    let old = {
        let n = nodes_with_common(1, 8).await.remove(0);
        for h in 9..=12 {
            let b = v.node.chain.block_at(h).unwrap().unwrap();
            n.node.submit_block(b).await.unwrap();
        }
        let header = n
            .node
            .build_block(w(4).commitment(), devminer::next_timestamp(&n.node))
            .await
            .unwrap()
            .header;
        let shares = shares_on(&n, &header, 300);
        n.stop().await;
        shares
    };

    // The peer says it is on the victim's chain, at the victim's height:
    // exactly the peer the old rule disconnected for "uncreditable shares".
    let port = 42_498u16;
    let mut client = RawClient::ready_at(v.p2p_addr.unwrap(), port, tip(v).0, tip(v).1).await;
    wait_for("the peer to be ready", 30, || {
        misbehaviour(v, port).is_some()
    })
    .await;
    for set in [&on_other_branch, &from_ahead, &old] {
        for chunk in set.chunks(256) {
            client.send(&Message::Shares(chunk.to_vec())).await;
        }
    }
    // 900 uncreditable shares later the peer is still connected, with a
    // clean record, and nothing was pooled.
    assert!(
        !client.closed_within(Duration::from_secs(3)).await,
        "the connection stays open"
    );
    assert_eq!(misbehaviour(v, port), Some(0));
    assert!(!v.node.net.is_banned(loopback(port)));
    assert_eq!(v.node.net.status().bans, 0);
    assert!(v.node.shares.lock().shares.is_empty());

    // A creditable share is pooled.
    let mine = v
        .node
        .build_block(w(4).commitment(), devminer::next_timestamp(&v.node))
        .await
        .unwrap()
        .header;
    let good = shares_on(v, &mine, 1);
    client.send(&Message::Shares(good)).await;
    wait_for("the creditable share", 20, || {
        v.node.shares.lock().shares.len() == 1
    })
    .await;

    // One that would be creditable but has no work is invalid data.
    let pow = v.node.chain.pow();
    let mut fake = mine.clone();
    fake.miner = w(5).commitment();
    let share_d = qubiqoin_core::reward::share_difficulty(fake.difficulty);
    while qubiqoin_pow::meets_difficulty(
        &pow.pow_hash(fake.height, &fake.pow_hash(), fake.nonce),
        share_d,
    ) {
        fake.nonce += 1;
    }
    client.send(&Message::Shares(vec![fake.to_bytes()])).await;
    wait_for("the ban for a share without work", 20, || {
        v.node.net.is_banned(loopback(port))
    })
    .await;
    for n in nodes {
        n.stop().await;
    }
}
