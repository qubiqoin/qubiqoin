//! Proof by headers that a competing branch carries more work.
//!
//! The chain store keeps a side-branch block unasked only when the block's
//! own difficulty is at least 1/16 of the tip's: that is what makes filling
//! a node's disk with cheap branches cost real work. On its own that rule
//! also refuses a branch that left the main chain where the difficulty was
//! low and has since gathered more work than this chain: its first blocks
//! are "cheap" by the standard of this tip, they are never stored, and the
//! blocks after them never find their parents. A node on the lighter side
//! of a partition then stays there for ever (finding QBQ-N-1).
//!
//! So when a peer's block is declined for its difficulty, this node asks
//! that peer for the **headers** of its chain (`GetHeaders`, 300 bytes a
//! block) and verifies them itself, one after the other from a block it
//! knows: linkage, timestamps, the difficulty the rules require on that
//! branch, and the proof of work. Nothing a peer says about work is
//! believed; the sum of the verified difficulties is the branch's work.
//!
//! * If the verified headers carry **strictly more** cumulative work than
//!   this node's tip, the branch is admitted
//!   ([`crate::chain::ChainStore::admit_side_blocks`]): its blocks are then
//!   stored whatever their own difficulty and downloaded as any others
//!   (hashes, then blocks in bounded batches). They are still checked on
//!   arrival and fully validated before the chain switches, by total work,
//!   exactly as before.
//! * If they do not, nothing of the branch is stored and nothing is held
//!   against the peer: following a lighter chain is not misbehaviour. The
//!   verified position is kept, so asking the same peer again later costs
//!   only the headers that are new.
//! * A header that breaks a rule is invalid data and is scored as such.
//!
//! Headers are taken only in answer to a question of this node. The first
//! new header of a proof, whose parent this node stores, is checked within
//! the budget of `crate::powgate` when it is in an epoch far from the tip;
//! the later headers of the same proof have their parents only in the proof
//! session, so the gate lets them through (audit finding QBQ-A2-5). That is
//! no amplification: each of them is linked, has the height and the
//! difficulty of rule A checked before its proof of work, and reaching
//! another epoch takes 16,384 consecutive headers with valid proof of work.
//!
//! Bounds: one proof at a time; at most [`MAX_CANDIDATE_HEADERS`] headers
//! (32 bytes of memory each) in one proof; one question per peer per
//! `NodeOptions::header_retry`; headers are only taken in answer to a
//! question of this node.

use crate::chain::BlockStatus;
use crate::node::Node;
use qubiqoin_core::consensus::{ParentContext, check_header};
use qubiqoin_core::difficulty::WINDOW;
use qubiqoin_core::{BlockHeader, CoreError, Hash32};
use qubiqoin_p2p::message::HEADERS_HELLO_VERSION;
use qubiqoin_p2p::{Message, PeerId, Report};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Headers of one branch a node verifies before it gives up on the proof.
/// About two years of blocks.
pub const MAX_CANDIDATE_HEADERS: usize = 1 << 20;
/// How long an answer to `GetHeaders` is waited for.
pub const HEADER_SYNC_TIMEOUT: Duration = Duration::from_secs(30);

/// The state of one proof.
pub struct HeaderSync {
    pub peer: PeerId,
    /// Set while an answer is awaited.
    asked: Option<Instant>,
    /// Headers asked for in the question that is open.
    asked_max: usize,
    /// Verified headers of the branch whose blocks this node does not
    /// hold, in chain order.
    hashes: Vec<Hash32>,
    /// The last header verified (or known), with its hash.
    last: Option<(Hash32, BlockHeader)>,
    /// (timestamp, difficulty) of the blocks ending with `last`.
    history: Vec<(u64, u128)>,
    /// Cumulative work of the branch up to `last`.
    work: u128,
}

impl HeaderSync {
    fn new(peer: PeerId) -> Self {
        Self {
            peer,
            asked: None,
            asked_max: 0,
            hashes: Vec::new(),
            last: None,
            history: Vec::new(),
            work: 0,
        }
    }

    /// The first block of the branch this node does not hold.
    pub fn first(&self) -> Option<Hash32> {
        self.hashes.first().copied()
    }
}

/// What a batch of headers showed.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// The branch carries more work than this node's tip.
    Proven,
    /// Not yet, and the peer has more headers.
    More,
    /// The peer's chain ends without carrying more work.
    NotHeavier,
    /// A header breaks a rule.
    Invalid(&'static str),
    /// The answer cannot be used (it starts from a block this node does
    /// not know, runs through a block it found invalid, or is too long).
    Stop,
}

/// What the header proofs of this node did, for tests and diagnosis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeaderSyncStats {
    /// `GetHeaders` questions sent.
    pub asked: u64,
    /// Headers whose proof of work this node verified.
    pub verified: u64,
    /// Branches proven heavier and admitted.
    pub proven: u64,
    /// Proofs that ended without more work.
    pub not_heavier: u64,
    /// Answers with a header that breaks a rule.
    pub invalid: u64,
}

impl Node {
    /// The block a parked proof for `p` starts with: a branch this node
    /// verified not to carry more work.
    pub(crate) fn declined_branch_of(&self, p: PeerId) -> Option<Hash32> {
        let hs = self.header_sync.lock();
        hs.as_ref()
            .filter(|s| s.peer == p && s.asked.is_none())
            .and_then(HeaderSync::first)
    }

    pub(crate) fn forget_header_sync(&self, p: PeerId) {
        let mut hs = self.header_sync.lock();
        if hs.as_ref().is_some_and(|s| s.peer == p) {
            *hs = None;
        }
        self.header_asks.lock().remove(&p);
    }

    pub fn header_sync_stats(&self) -> HeaderSyncStats {
        *self.header_stats.lock()
    }

    /// Asks `p` for the headers of its chain, to find out whether a branch
    /// whose blocks this node declined carries more work than its own
    /// chain. At most one question is open at a time, and one per peer per
    /// `header_retry`.
    pub(crate) fn start_header_sync(&self, p: PeerId) {
        if !self
            .net
            .peer_info(p)
            .is_some_and(|i| i.version >= HEADERS_HELLO_VERSION)
        {
            return;
        }
        let now = Instant::now();
        let after = {
            let mut asks = self.header_asks.lock();
            if asks
                .get(&p)
                .is_some_and(|t| t.elapsed() < self.options.header_retry)
            {
                return;
            }
            let mut hs = self.header_sync.lock();
            if hs
                .as_ref()
                .is_some_and(|s| s.asked.is_some_and(|t| t.elapsed() < HEADER_SYNC_TIMEOUT))
            {
                return;
            }
            // A proof for the same peer goes on where it stopped.
            if !hs.as_ref().is_some_and(|s| s.peer == p) {
                *hs = Some(HeaderSync::new(p));
            }
            let Some(s) = hs.as_mut() else { return };
            s.asked = Some(now);
            s.asked_max = self.options.header_batch as usize;
            asks.insert(p, now);
            s.last.as_ref().map(|(h, _)| *h)
        };
        self.ask_headers(p, after);
    }

    fn ask_headers(&self, p: PeerId, after: Option<Hash32>) {
        match self.chain.locator() {
            Ok(main) => {
                // Led by the last header verified: the peer answers from the
                // first entry on its main chain.
                let locator: Vec<Hash32> = match after {
                    Some(h) if !main.contains(&h) => std::iter::once(h).chain(main).collect(),
                    _ => main,
                };
                self.header_stats.lock().asked += 1;
                self.net.send(
                    p,
                    &Message::GetHeaders {
                        locator,
                        max: self.options.header_batch,
                    },
                );
            }
            Err(e) => tracing::error!("storage error: {e}"),
        }
    }

    /// Headers from `p`. Taken only in answer to this node's question.
    pub(crate) async fn on_headers(
        self: &Arc<Self>,
        p: PeerId,
        raw: Vec<Vec<u8>>,
    ) -> anyhow::Result<()> {
        let session = {
            let mut hs = self.header_sync.lock();
            match hs.as_ref() {
                Some(s) if s.peer == p && s.asked.is_some() => hs.take(),
                _ => None,
            }
        };
        let Some(mut session) = session else {
            return Ok(());
        };
        let mut headers = Vec::with_capacity(raw.len());
        for bytes in &raw {
            match BlockHeader::from_bytes(bytes) {
                Ok(h) => headers.push(h),
                Err(_) => {
                    tracing::warn!("peer {p} sent a header that does not decode");
                    self.header_stats.lock().invalid += 1;
                    self.net.report(p, Report::InvalidData);
                    return Ok(());
                }
            }
        }
        // Proof-of-work checks, off the async runtime.
        let me = self.clone();
        let (session, verdict) = tokio::task::spawn_blocking(move || {
            let v = me.verify_headers(&mut session, headers);
            (session, v)
        })
        .await?;
        let mut session = session;
        match verdict? {
            Verdict::Proven => {
                tracing::info!(
                    headers = session.hashes.len(),
                    "peer {p}: its branch carries more work by its headers; fetching it"
                );
                self.header_stats.lock().proven += 1;
                self.chain.admit_side_blocks(&session.hashes);
                self.forget_dropped(&session.hashes);
                self.header_asks.lock().remove(&p);
                self.request_hashes(p);
            }
            Verdict::More => {
                let after = session.last.as_ref().map(|(h, _)| *h);
                session.asked = Some(Instant::now());
                *self.header_sync.lock() = Some(session);
                self.ask_headers(p, after);
            }
            Verdict::NotHeavier => {
                tracing::debug!("peer {p}: its branch does not carry more work");
                self.header_stats.lock().not_heavier += 1;
                // Nothing of it is fetched; the proof is kept to go on from.
                for h in &session.hashes {
                    self.remember_dropped(*h);
                }
                session.asked = None;
                *self.header_sync.lock() = Some(session);
            }
            Verdict::Invalid(why) => {
                tracing::warn!("peer {p} sent invalid headers: {why}");
                self.header_stats.lock().invalid += 1;
                self.net.report(p, Report::InvalidData);
            }
            Verdict::Stop => {
                tracing::debug!("peer {p}: its headers cannot be used");
            }
        }
        Ok(())
    }

    /// Verifies a batch of headers on top of the proof so far.
    fn verify_headers(
        &self,
        s: &mut HeaderSync,
        headers: Vec<BlockHeader>,
    ) -> anyhow::Result<Verdict> {
        let chain = &self.chain;
        let Some(first) = headers.first() else {
            return Ok(if s.hashes.is_empty() {
                Verdict::Stop
            } else {
                Verdict::NotHeavier
            });
        };
        // A new proof, or the peer answered from somewhere else than where
        // the proof stood (its chain changed): start from a known block.
        if s.last.as_ref().map(|(h, _)| *h) != Some(first.prev) {
            let Some(rec) = chain.header_record(&first.prev)? else {
                return Ok(Verdict::Stop);
            };
            if rec.status == BlockStatus::Invalid {
                return Ok(Verdict::Stop);
            }
            let Some(history) = chain.branch_history(&first.prev)? else {
                return Ok(Verdict::Stop);
            };
            s.hashes.clear();
            s.history = history;
            s.work = rec.work;
            s.last = Some((first.prev, rec.header));
        }
        let full = headers.len() >= s.asked_max.max(1);
        let now = self.now();
        let pow = chain.pow();
        let tip_work = chain.tip().work;
        let mut ended = false;
        let mut verified = 0u64;
        for h in headers {
            let Some((last_hash, last_header)) = s.last.as_ref() else {
                return Ok(Verdict::Stop);
            };
            if h.prev != *last_hash {
                return Ok(Verdict::Invalid("headers are not in chain order"));
            }
            let hash = h.hash();
            match chain.header_record(&hash)? {
                Some(rec) if rec.status == BlockStatus::Invalid => return Ok(Verdict::Stop),
                // Known already (this node's own chain below the fork, or a
                // side block it stored): verified when it was stored.
                Some(rec) => {
                    s.work = rec.work;
                    if !chain.has_block(&hash)? {
                        s.hashes.push(hash);
                    }
                }
                None => {
                    // A header in an epoch far from the tip costs a cache
                    // (audit finding QBQ-C-3): within the budget only. When
                    // it is spent the proof ends here for now and goes on
                    // from this header the next time the peer is asked.
                    if self.pow_gate(s.peer, &h, true) != crate::powgate::Gate::Check {
                        ended = true;
                        break;
                    }
                    let ctx = ParentContext {
                        parent: last_header,
                        history: &s.history,
                        // Checked against the state when the block connects.
                        mmr_root: h.mmr_root,
                    };
                    match check_header(chain.params(), &pow, &ctx, &h, now) {
                        Ok(()) => {}
                        // Too early for this node's clock: the proof ends
                        // here for now. Nobody's fault.
                        Err(CoreError::Future) => {
                            ended = true;
                            break;
                        }
                        Err(CoreError::Storage(e)) => anyhow::bail!(e),
                        Err(_) => {
                            self.header_stats.lock().verified += verified;
                            return Ok(Verdict::Invalid("a header breaks the rules"));
                        }
                    }
                    verified += 1;
                    s.work = s.work.saturating_add(h.difficulty);
                    s.hashes.push(hash);
                }
            }
            s.history.push((h.timestamp, h.difficulty));
            if s.history.len() > WINDOW + 1 {
                s.history.remove(0);
            }
            s.last = Some((hash, h));
            if s.work > tip_work {
                self.header_stats.lock().verified += verified;
                return Ok(Verdict::Proven);
            }
            if s.hashes.len() > MAX_CANDIDATE_HEADERS {
                self.header_stats.lock().verified += verified;
                return Ok(Verdict::Stop);
            }
        }
        self.header_stats.lock().verified += verified;
        Ok(if full && !ended {
            Verdict::More
        } else {
            Verdict::NotHeavier
        })
    }
}
