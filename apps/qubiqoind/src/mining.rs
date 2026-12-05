// Derived from Genoryn Krypton (kryptond/src/rpc.rs: template_for, job_json,
// mining_submit); see NOTICE.

//! Mining support: block templates, jobs, and submitted solutions.
//!
//! A template is a full unmined block built by `qubiqoin-core` from the
//! mempool (highest fee rate first within the block size limit) and the
//! pending shares. A miner receives its header with nonce zero and returns
//! a nonce; the node decides whether the solution is a block or a share.
//!
//! [`devminer`] is a CPU miner for development networks, used by tests.

use crate::chain::Outcome;
use crate::node::{Job, Node, ShareError};
use qubiqoin_core::address::Address;
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK, SHARE_WINDOW};
use qubiqoin_core::reward;
use qubiqoin_core::types::block_len;
use qubiqoin_core::{Block, BlockHeader, Hash32};
use serde_json::{Value, json};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Templates one client may have built per minute.
const TEMPLATES_A_MINUTE_EACH: usize = 60;
/// Templates all clients together may have built per minute.
const TEMPLATES_A_MINUTE: usize = 6_000;
/// Memory the jobs may hold (every job is a full block).
const MAX_JOB_BYTES: usize = 256 * 1024 * 1024;
const MAX_JOBS: usize = 20_000;
/// A template for the same tip and payout address is handed out again for
/// this long even when the mempool or the share pool changed. Intended:
/// every template is a full block built from the mempool, and a miner that
/// polls must not make the node build one per poll. The cost is that a
/// transaction can wait up to this long before a miner's work includes it.
/// A new tip always ends a template at once. The answer says how old the
/// template is (`age_ms`) and how old it can get (`max_age_ms`).
pub const TEMPLATE_REUSE: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum MiningError {
    BadRequest(String),
    NotFound(String),
    TooMany(String),
    Busy(String),
    Internal(String),
}

impl std::fmt::Display for MiningError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(m)
            | Self::NotFound(m)
            | Self::TooMany(m)
            | Self::Busy(m)
            | Self::Internal(m) => f.write_str(m),
        }
    }
}

/// What became of a submitted solution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submitted {
    Accepted {
        /// `block` or `share`.
        kind: &'static str,
        hash: Hash32,
        height: u64,
    },
    Rejected {
        reason: String,
    },
}

impl Submitted {
    pub fn to_json(&self) -> Value {
        match self {
            Submitted::Accepted { kind, hash, height } => json!({
                "accepted": true,
                "kind": kind,
                "hash": hex::encode(hash),
                "height": height,
            }),
            Submitted::Rejected { reason } => json!({
                "accepted": false,
                "reason": reason,
            }),
        }
    }
}

impl Node {
    /// Bytes of transactions a template may carry: the block limit less the
    /// header and a full set of shares.
    pub fn template_tx_room() -> usize {
        MAX_BLOCK_BYTES.saturating_sub(block_len(MAX_SHARES_PER_BLOCK, std::iter::empty()))
    }

    /// Builds an unmined block on the tip paying `miner` from the mempool
    /// and the share pool, with the given timestamp.
    pub async fn build_block(
        self: &Arc<Self>,
        miner: Hash32,
        timestamp: u64,
    ) -> Result<Block, MiningError> {
        let txs = self.mempool.lock().select(Self::template_tx_room());
        let shares = self.shares.lock().for_template();
        let chain = self.chain.clone();
        tokio::task::spawn_blocking(move || chain.template(miner, shares, txs, timestamp))
            .await
            .map_err(|e| MiningError::Internal(e.to_string()))?
            .map_err(|e| MiningError::Internal(e.to_string()))
    }

    /// The job for a payout address: a template on the current tip, reused
    /// while nothing changed.
    pub async fn template_for(
        self: &Arc<Self>,
        address: &str,
        client: Option<IpAddr>,
    ) -> Result<Value, MiningError> {
        let network = self.chain.params().network;
        let addr = Address::decode_for(network, address)
            .map_err(|e| MiningError::BadRequest(format!("payout address: {e}")))?;
        let owner = addr.commitment;
        let tip = self.chain.tip();
        let rev = self.mempool.lock().revision ^ (self.shares.lock().revision << 32);
        if let Some((hash, r, at, job)) = self.templates.lock().get(&owner).copied()
            && hash == tip.hash
            && (r == rev || at.elapsed() < self.options.template_reuse)
            && let Some(v) = self.job_json(job)
        {
            return Ok(v);
        }
        {
            // Bound template building on public endpoints: each client's share, and a high
            // ceiling for everyone together.
            let now = Instant::now();
            let minute = Duration::from_secs(60);
            if let Some(ip) = client {
                let mut each = self.template_each.lock();
                if each.len() >= 100_000 {
                    each.retain(|_, v| v.last().is_some_and(|t| now.duration_since(*t) < minute));
                }
                let v = each.entry(ip).or_default();
                v.retain(|t| now.duration_since(*t) < minute);
                if v.len() >= TEMPLATES_A_MINUTE_EACH {
                    return Err(MiningError::TooMany(
                        "template rate limit; reuse your payout address".into(),
                    ));
                }
                v.push(now);
            }
            let mut b = self.template_budget.lock();
            b.retain(|t| now.duration_since(*t) < minute);
            if b.len() >= TEMPLATES_A_MINUTE {
                return Err(MiningError::TooMany(
                    "the node is building many templates; try again shortly".into(),
                ));
            }
            b.push(now);
        }
        let block = self.build_block(owner, self.now()).await?;
        let id: u64 = rand::random::<u64>() >> 12;
        {
            // Every job holds a full block: bound their memory (oldest go first; miners
            // refresh their template every few seconds).
            let size = block.encoded_len();
            let mut jobs = self.jobs.lock();
            let mut bytes: usize = jobs.values().map(|j| j.bytes).sum::<usize>() + size;
            while bytes > MAX_JOB_BYTES || jobs.len() >= MAX_JOBS {
                let Some(oldest) = jobs.iter().min_by_key(|(_, j)| j.created).map(|(k, _)| *k)
                else {
                    break;
                };
                if let Some(j) = jobs.remove(&oldest) {
                    bytes = bytes.saturating_sub(j.bytes);
                }
            }
            jobs.insert(
                id,
                Job {
                    block,
                    created: Instant::now(),
                    bytes: size,
                },
            );
        }
        {
            let mut t = self.templates.lock();
            // Entries for older tips can never be reused.
            t.retain(|_, e| e.0 == tip.hash);
            t.insert(owner, (tip.hash, rev, Instant::now(), id));
        }
        self.job_json(id)
            .ok_or_else(|| MiningError::Internal("job expired".into()))
    }

    /// `{job_id, header, height, difficulty, share_difficulty, epoch, seed,
    /// prev, txs, age_ms, max_age_ms}`.
    pub fn job_json(&self, id: u64) -> Option<Value> {
        let jobs = self.jobs.lock();
        let job = jobs.get(&id)?;
        let h = &job.block.header;
        let epoch = qubiqoin_pow::epoch_of(h.height);
        Some(json!({
            "job_id": id,
            // The whole header (nonce 0): miners check that it pays them before working on it.
            "header": hex::encode(h.to_bytes()),
            "height": h.height,
            "difficulty": h.difficulty.to_string(),
            "share_difficulty": reward::share_difficulty(h.difficulty).to_string(),
            "epoch": epoch,
            "seed": hex::encode(qubiqoin_pow::epoch_seed(&self.chain.genesis_hash(), epoch)),
            // The tip the template builds on, and what it carries.
            "prev": hex::encode(h.prev),
            "txs": job.block.txs.len(),
            // How long ago the template was built, and how long one is
            // handed out again while the tip stays (see `TEMPLATE_REUSE`).
            "age_ms": u64::try_from(job.created.elapsed().as_millis()).unwrap_or(u64::MAX),
            "max_age_ms": u64::try_from(self.options.template_reuse.as_millis()).unwrap_or(u64::MAX),
        }))
    }

    /// Accepts a solution for a job: a full block when it meets the block
    /// target, otherwise a share when it meets the share target. A solution
    /// that cannot be credited is rejected with the reason.
    pub async fn submit_work(
        self: &Arc<Self>,
        job_id: u64,
        nonce: u64,
    ) -> Result<Submitted, MiningError> {
        // Only the header is copied here; the (up to 4 MiB) body only for a real block.
        let mut h = self
            .jobs
            .lock()
            .get(&job_id)
            .map(|j| j.block.header.clone())
            .ok_or_else(|| MiningError::NotFound("unknown or expired job".into()))?;
        h.nonce = nonce;
        // A stale job is refused before any proof of work is computed.
        let next = self.chain.tip().height() + 1;
        if h.height.saturating_add(SHARE_WINDOW) <= next {
            return Ok(Submitted::Rejected {
                reason: format!(
                    "stale job: height {} is outside the share window at height {next}",
                    h.height
                ),
            });
        }
        match self.chain.main_hash(h.height.saturating_sub(1)) {
            Ok(Some(prev)) if prev == h.prev => {}
            Ok(_) => {
                return Ok(Submitted::Rejected {
                    reason: "stale job: it builds on a block that is not on the main chain".into(),
                });
            }
            Err(e) => return Err(MiningError::Internal(e.to_string())),
        }
        let ph = h.pow_hash();
        let busy = || MiningError::Busy("busy checking work; retry in a moment".into());
        let checking = tokio::time::timeout(Duration::from_secs(5), self.pow_checks.acquire())
            .await
            .map_err(|_| busy())?
            .map_err(|_| busy())?;
        let (meets_block, meets_share) = {
            let (pow, height, diff) = (self.chain.pow(), h.height, h.difficulty);
            tokio::task::spawn_blocking(move || {
                let v = pow.pow_hash(height, &ph, nonce);
                (
                    qubiqoin_pow::meets_difficulty(&v, diff),
                    qubiqoin_pow::meets_difficulty(&v, reward::share_difficulty(diff)),
                )
            })
            .await
            .map_err(|e| MiningError::Internal(e.to_string()))?
        };
        drop(checking);
        if meets_block {
            let block = self.jobs.lock().get(&job_id).map(|j| {
                let mut b = j.block.clone();
                b.header.nonce = nonce;
                b
            });
            let Some(block) = block else {
                return Err(MiningError::NotFound("unknown or expired job".into()));
            };
            let hash = block.hash();
            match self.submit_block(block).await {
                Ok(Outcome::Connected { .. }) => {
                    tracing::info!(height = h.height, "mined block accepted");
                    return Ok(Submitted::Accepted {
                        kind: "block",
                        hash,
                        height: h.height,
                    });
                }
                // A block that lost a race still earns as a share.
                Ok(_) => {}
                Err(e) if e.is_local() => return Err(MiningError::Internal(e.to_string())),
                Err(e) => {
                    return Ok(Submitted::Rejected {
                        reason: e.to_string(),
                    });
                }
            }
        } else if !meets_share {
            return Ok(Submitted::Rejected {
                reason: "solution does not meet the share target".into(),
            });
        }
        // Its work was checked just above.
        let hash = h.hash();
        let height = h.height;
        match self.accept_share(h, None, true).await {
            Ok(_) => Ok(Submitted::Accepted {
                kind: "share",
                hash,
                height,
            }),
            Err(ShareError::Local(e)) => Err(MiningError::Internal(e)),
            Err(e) => Ok(Submitted::Rejected {
                reason: e.to_string(),
            }),
        }
    }
}

/// A CPU miner for development networks, for tests and local experiments.
/// It refuses every network whose proof-of-work parameters are not the
/// development ones, and it is not reachable from the API or the command
/// line.
pub mod devminer {
    use super::*;
    use parking_lot::Mutex;
    use qubiqoin_core::difficulty::TARGET_SPACING;
    use qubiqoin_pow::{Dataset, PowParams};
    use std::collections::HashMap;
    use std::sync::OnceLock;

    /// What a search should find.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Target {
        /// A nonce that meets the block target.
        Block,
        /// A nonce that meets the share target but not the block target.
        ShareOnly,
    }

    fn dataset(node: &Node, height: u64) -> Result<Arc<Dataset>, MiningError> {
        let params = node.chain.params();
        if params.pow != PowParams::DEVNET {
            return Err(MiningError::BadRequest(
                "the development miner only runs on development proof-of-work parameters".into(),
            ));
        }
        type Datasets = Mutex<HashMap<(Hash32, u64), Arc<Dataset>>>;
        static DATASETS: OnceLock<Datasets> = OnceLock::new();
        let epoch = qubiqoin_pow::epoch_of(height);
        let pow = node.chain.pow();
        let mut map = DATASETS.get_or_init(|| Mutex::new(HashMap::new())).lock();
        Ok(map
            .entry((*pow.chain_seed(), epoch))
            .or_insert_with(|| {
                let cache = pow.cache(epoch);
                let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
                Arc::new(Dataset::generate(&params.pow, &cache, threads))
            })
            .clone())
    }

    /// Searches a nonce for `header`, starting after its current nonce.
    pub fn solve(node: &Node, header: &mut BlockHeader, target: Target) -> Result<(), MiningError> {
        let ds = dataset(node, header.height)?;
        let words = qubiqoin_pow::header_words(&header.pow_hash());
        let share_d = reward::share_difficulty(header.difficulty);
        loop {
            header.nonce = header.nonce.wrapping_add(1);
            let hash = qubiqoin_pow::hash_full(&ds, &words, header.nonce);
            let block = qubiqoin_pow::meets_difficulty(&hash, header.difficulty);
            let found = match target {
                Target::Block => block,
                Target::ShareOnly => !block && qubiqoin_pow::meets_difficulty(&hash, share_d),
            };
            if found {
                return Ok(());
            }
        }
    }

    /// The timestamp the development miner gives its next block: one target
    /// spacing after the tip (so the difficulty stays where it is), but
    /// never further ahead of the node's clock than validation allows.
    pub fn next_timestamp(node: &Node) -> u64 {
        let tip = node.chain.tip();
        let spaced = tip.header.timestamp.saturating_add(TARGET_SPACING);
        spaced.min(node.now().saturating_add(240))
    }

    /// Mines one block paying `miner` on the node's tip from its mempool
    /// and share pool, and submits it. Returns the block.
    pub async fn mine_block(node: &Arc<Node>, miner: Hash32) -> Result<Block, MiningError> {
        let mut block = node.build_block(miner, next_timestamp(node)).await?;
        let n = node.clone();
        let mut header = block.header.clone();
        let header = tokio::task::spawn_blocking(move || {
            solve(&n, &mut header, Target::Block).map(|()| header)
        })
        .await
        .map_err(|e| MiningError::Internal(e.to_string()))??;
        block.header = header;
        match node.submit_block(block.clone()).await {
            Ok(Outcome::Connected { .. }) => Ok(block),
            Ok(other) => Err(MiningError::Internal(format!(
                "mined block was not connected: {other:?}"
            ))),
            Err(e) => Err(MiningError::Internal(e.to_string())),
        }
    }

    /// Mines `n` blocks paying `miner`.
    pub async fn mine_blocks(
        node: &Arc<Node>,
        miner: Hash32,
        n: u64,
    ) -> Result<Vec<Block>, MiningError> {
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(mine_block(node, miner).await?);
        }
        Ok(out)
    }

    /// Mines one share for `miner` on the node's tip and hands it to the
    /// node's share pool. Returns the share.
    pub async fn mine_share(node: &Arc<Node>, miner: Hash32) -> Result<BlockHeader, MiningError> {
        let block = node.build_block(miner, next_timestamp(node)).await?;
        let n = node.clone();
        let mut header = block.header;
        header.nonce = rand::random::<u32>() as u64;
        let header = tokio::task::spawn_blocking(move || {
            solve(&n, &mut header, Target::ShareOnly).map(|()| header)
        })
        .await
        .map_err(|e| MiningError::Internal(e.to_string()))??;
        node.accept_share(header.clone(), None, false)
            .await
            .map_err(|e| MiningError::Internal(e.to_string()))?;
        Ok(header)
    }
}
