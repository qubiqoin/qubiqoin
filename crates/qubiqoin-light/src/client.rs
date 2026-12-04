// Derived from Genoryn Krypton (krypton-light/src/client.rs: `verified_tip`,
// `tip_work`, `header_in`; and the light wallet's sync as fixed by audit
// findings L-1, L-3 and L-4); see NOTICE.

//! The light client: a verified header chain fed by one or more
//! [`Source`]s, and verified access to filters, blocks, transactions and
//! payouts.
//!
//! # Synchronisation
//!
//! 1. Every source is asked for its tip. With `precheck` on, it must back
//!    the tip with a sampled proof ([`crate::flyclient`]) **for exactly the
//!    tip it reported**. The proof yields the total work the source claims.
//!    The claim is used to order the sources (heaviest claim first) and to
//!    skip a source that claims no more work than the client has already
//!    verified. It is never stored and never stands in for a header.
//! 2. From the last block the source shares with the client's chain, every
//!    header up to the source's tip is downloaded and verified in full
//!    ([`crate::headers`]) on a branch.
//! 3. The branch replaces the client's chain only if it carries strictly
//!    more verified work. Only then is the state written to disk.
//!
//! A source that serves data failing verification is dropped: the client
//! stops asking it, for the life of this `LightClient`. Sources are dropped
//! locally; nothing is reported to anyone.
//!
//! # Several sources
//!
//! Sources are cross-checked through the chain they lead to: all of them
//! are asked, the heaviest fully verified chain wins, and the report says
//! for each source whether it agrees with the result, is behind it, is on a
//! lighter fork, could not answer or was dropped. Data that is checked
//! against a verified header (filters, blocks, transactions, payouts) is
//! taken from the first source whose answer verifies; one honest source is
//! enough for the data to be right, and a source whose answer does not
//! verify is dropped. What no number of honest-looking answers can replace
//! is asking more than one independently operated source in the first
//! place: a client that only ever talks to one server sees the heaviest
//! chain that server chooses to show.

use crate::error::{LightError, Result};
use crate::flyclient::{request_heights, verify_flyclient};
use crate::headers::{Branch, HeaderChain};
use crate::source::{MAX_FILTERS_PER_REQUEST, MAX_HEADERS_PER_REQUEST, Source, TipClaim};
use crate::state;
use crate::verify::{
    IncludedTx, WatchSet, verify_block, verify_filter, verify_payouts, verify_tx_inclusion,
};
use qubiqoin_core::filter::Filter;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{ChainParams, Hash32};
use std::path::{Path, PathBuf};

/// How a synchronisation run is made.
#[derive(Clone, Copy, Debug)]
pub struct SyncOptions {
    /// This computer's clock, Unix seconds.
    pub now: u64,
    /// Ask every source for a sampled proof of its tip first, to compare
    /// claimed work before downloading headers. Turning it off changes the
    /// order and the cost of a run, never what is accepted: headers are
    /// verified one by one either way.
    pub precheck: bool,
    /// Seed of the sample heights; `None` draws a fresh random one (a server
    /// must not be able to predict the samples).
    pub seed: Option<u64>,
}

impl SyncOptions {
    pub fn at(now: u64) -> Self {
        Self {
            now,
            precheck: true,
            seed: None,
        }
    }
    pub fn without_precheck(mut self) -> Self {
        self.precheck = false;
        self
    }
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }
}

/// What one source contributed to a synchronisation run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceOutcome {
    /// Its tip is the client's verified tip.
    Agrees,
    /// Its headers were verified and became the client's chain.
    Adopted { headers: usize },
    /// Its tip is an earlier block of the client's verified chain.
    Behind,
    /// Its chain is not the client's and does not carry more work: either it
    /// claimed no more work than the client has verified (`verified: false`,
    /// nothing was downloaded), or its headers were verified and add up to
    /// no more (`verified: true`). Not a fault.
    LighterFork { work: u128, verified: bool },
    /// It could not answer. Nothing is concluded about it.
    Unavailable(String),
    /// It served data that failed verification and is no longer asked.
    Dropped(String),
}

/// The result of a synchronisation run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncReport {
    pub tip_height: u64,
    pub tip_hash: Hash32,
    /// Total work of the verified chain after the run.
    pub verified_work: u128,
    /// Whether the verified chain changed in this run.
    pub changed: bool,
    /// Per source, in the order the sources were added: its label and what
    /// came of it.
    pub sources: Vec<(String, SourceOutcome)>,
    /// Set when the chain changed but the state file could not be written.
    pub persist_error: Option<String>,
}

impl SyncReport {
    /// Number of sources whose tip is the verified tip, or that led to it.
    pub fn agreeing(&self) -> usize {
        self.sources
            .iter()
            .filter(|(_, o)| matches!(o, SourceOutcome::Agrees | SourceOutcome::Adopted { .. }))
            .count()
    }
}

struct Slot {
    source: Box<dyn Source>,
    label: String,
    /// Why this source is no longer asked, once it served invalid data.
    dropped: Option<String>,
}

struct Candidate {
    slot: usize,
    claim: TipClaim,
    /// Total work the source backed with a sampled proof (`None` without the
    /// precheck).
    claimed_work: Option<u128>,
}

/// A light client. See the module documentation.
pub struct LightClient {
    chain: HeaderChain,
    slots: Vec<Slot>,
    store: Option<PathBuf>,
}

impl LightClient {
    /// A client that starts at the genesis block of `params` and keeps its
    /// state in memory only.
    pub fn new(params: ChainParams) -> Result<Self> {
        Ok(Self::with_chain(HeaderChain::new(params)?))
    }

    /// A client over an existing verified chain.
    pub fn with_chain(chain: HeaderChain) -> Self {
        Self {
            chain,
            slots: Vec::new(),
            store: None,
        }
    }

    /// A client that keeps its verified chain in the file `path`: loaded
    /// from it if the file exists (see [`crate::state`]), written to it
    /// after every run that verified a heavier chain.
    pub fn open(params: ChainParams, path: &Path) -> Result<Self> {
        let chain = match state::load(params.clone(), path, None)? {
            Some(chain) => chain,
            None => HeaderChain::new(params)?,
        };
        Ok(Self {
            chain,
            slots: Vec::new(),
            store: Some(path.to_path_buf()),
        })
    }

    /// Adds a source. Returns its index in reports.
    pub fn add_source(&mut self, source: Box<dyn Source>) -> usize {
        let label = source.label();
        self.slots.push(Slot {
            source,
            label,
            dropped: None,
        });
        self.slots.len() - 1
    }

    /// The verified header chain.
    pub fn chain(&self) -> &HeaderChain {
        &self.chain
    }
    /// The verified tip.
    pub fn tip(&self) -> &BlockHeader {
        self.chain.tip()
    }
    /// The most total work this client has verified. It never decreases.
    pub fn verified_work(&self) -> u128 {
        self.chain.work()
    }

    /// Confirmations of the block at `height`, counted from the verified tip
    /// (upstream finding L-4: never from a height a server names). `None`
    /// for a height that is not on the verified chain.
    pub fn confirmations(&self, height: u64) -> Option<u64> {
        self.chain.confirmations(height)
    }

    /// Label and state of every source: `None` while it is in use, the
    /// reason once it was dropped.
    pub fn sources(&self) -> Vec<(String, Option<String>)> {
        self.slots
            .iter()
            .map(|s| (s.label.clone(), s.dropped.clone()))
            .collect()
    }

    /// Writes the verified chain to the state file, if the client has one.
    pub fn persist(&self) -> Result<()> {
        match &self.store {
            Some(path) => state::save(path, &self.chain),
            None => Ok(()),
        }
    }

    /// One synchronisation run with the precheck on.
    pub fn sync(&mut self, now: u64) -> SyncReport {
        self.sync_with(SyncOptions::at(now))
    }

    /// One synchronisation run over all sources that have not been dropped.
    pub fn sync_with(&mut self, opts: SyncOptions) -> SyncReport {
        let mut outcomes: Vec<Option<SourceOutcome>> = vec![None; self.slots.len()];
        let mut candidates = Vec::new();
        for (i, outcome) in outcomes.iter_mut().enumerate() {
            if let Some(reason) = self.slots.get(i).and_then(|s| s.dropped.clone()) {
                *outcome = Some(SourceOutcome::Dropped(reason));
                continue;
            }
            match self.candidate(i, &opts) {
                Ok(c) => candidates.push(c),
                Err(e) => *outcome = Some(self.failed(i, e)),
            }
        }
        // The heaviest claim first. Sources without a claim keep their order.
        candidates.sort_by_key(|c| std::cmp::Reverse(c.claimed_work));
        let mut changed = false;
        let mut persist_error = None;
        // Sources whose tip was on the client's chain when they were judged:
        // (source, height, hash and total work of that tip).
        let mut on_chain: Vec<(usize, u64, Hash32, u128)> = Vec::new();
        for c in candidates {
            let outcome = match self.follow(&c, opts.now) {
                Ok(outcome) => {
                    if matches!(outcome, SourceOutcome::Adopted { .. }) {
                        changed = true;
                        // Only now, with every header verified, is anything
                        // written.
                        persist_error = self.persist().err().map(|e| e.to_string());
                    }
                    // What the source led to: its tip, or after a download
                    // that broke off the last header it served.
                    let at = match outcome {
                        SourceOutcome::Adopted { .. } => {
                            Some((self.chain.height(), self.chain.tip_hash()))
                        }
                        SourceOutcome::Agrees | SourceOutcome::Behind => {
                            Some((c.claim.height, c.claim.hash))
                        }
                        _ => None,
                    };
                    if let Some((height, hash)) = at
                        && let Some(work) = self.chain.work_at(height)
                    {
                        on_chain.push((c.slot, height, hash, work));
                    }
                    outcome
                }
                Err(e) => self.failed(c.slot, e),
            };
            outcomes[c.slot] = Some(outcome);
        }
        // A source judged against a chain that a heavier one then replaced
        // is judged again against the result.
        let tip_hash = self.chain.tip_hash();
        for (slot, height, hash, work) in on_chain {
            if hash == tip_hash {
                continue;
            }
            outcomes[slot] = Some(if self.chain.contains(height, &hash) {
                SourceOutcome::Behind
            } else {
                SourceOutcome::LighterFork {
                    work,
                    verified: true,
                }
            });
        }
        let sources = self
            .slots
            .iter()
            .zip(outcomes)
            .map(|(slot, o)| {
                (
                    slot.label.clone(),
                    o.unwrap_or_else(|| SourceOutcome::Unavailable("not asked".into())),
                )
            })
            .collect();
        SyncReport {
            tip_height: self.chain.height(),
            tip_hash,
            verified_work: self.chain.work(),
            changed,
            sources,
            persist_error,
        }
    }

    /// Records a failure of source `i`: a fault drops it.
    fn failed(&mut self, i: usize, e: LightError) -> SourceOutcome {
        if e.is_fault() {
            let reason = e.to_string();
            if let Some(slot) = self.slots.get_mut(i) {
                slot.dropped = Some(reason.clone());
            }
            SourceOutcome::Dropped(reason)
        } else {
            SourceOutcome::Unavailable(e.to_string())
        }
    }

    fn source(&self, i: usize) -> Result<&dyn Source> {
        self.slots
            .get(i)
            .map(|s| s.source.as_ref())
            .ok_or_else(|| LightError::Request("no such source".into()))
    }

    /// Asks source `i` for its tip and, with the precheck, for the sampled
    /// proof of it.
    fn candidate(&self, i: usize, opts: &SyncOptions) -> Result<Candidate> {
        let source = self.source(i)?;
        let genesis = self.chain.genesis_hash();
        // A tip that moved on between the two requests is asked for once more.
        for attempt in 0..2 {
            let claim = source.tip()?;
            if claim.height == 0 && claim.hash != genesis {
                return Err(LightError::invalid(
                    "the source serves another network's chain",
                ));
            }
            // A tip on the client's own verified chain needs no proof.
            if !opts.precheck || self.chain.contains(claim.height, &claim.hash) {
                return Ok(Candidate {
                    slot: i,
                    claim,
                    claimed_work: None,
                });
            }
            // The samples are drawn for the height the source named before
            // it knew them, and its proof must be for a tip of exactly that
            // height: a source naming a far greater height than the tip it
            // proves would otherwise get almost every sample dropped.
            let seed = opts.seed.unwrap_or_else(rand::random);
            let heights = request_heights(self.chain.params(), claim.height, seed);
            let proof = source.flyclient(&heights)?;
            if proof.tip.height != claim.height || proof.tip.hash() != claim.hash {
                if attempt == 0 {
                    continue;
                }
                return Err(LightError::invalid(
                    "the source proved another tip than the one it reported",
                ));
            }
            let work = verify_flyclient(
                self.chain.params(),
                &genesis,
                self.chain.pow(),
                &proof,
                &heights,
                opts.now,
            )?;
            return Ok(Candidate {
                slot: i,
                claim,
                claimed_work: Some(work.total_work),
            });
        }
        Err(LightError::unavailable(
            "the source's tip kept moving; try again",
        ))
    }

    /// Downloads and verifies the headers of a candidate and adopts them if
    /// they carry more work.
    fn follow(&mut self, c: &Candidate, now: u64) -> Result<SourceOutcome> {
        if self.chain.contains(c.claim.height, &c.claim.hash) {
            return Ok(if c.claim.hash == self.chain.tip_hash() {
                SourceOutcome::Agrees
            } else {
                SourceOutcome::Behind
            });
        }
        // Compared before anything is downloaded: a chain that claims no
        // more work than the client has verified cannot replace it.
        if let Some(work) = c.claimed_work
            && work <= self.chain.work()
        {
            return Ok(SourceOutcome::LighterFork {
                work,
                verified: false,
            });
        }
        let branch = self.download(c, now)?;
        // The work the sampled proof named must be the work of the headers
        // it was a proof for.
        if let Some(claimed) = c.claimed_work
            && branch.tip_hash() == c.claim.hash
            && branch.work() != claimed
        {
            return Err(LightError::invalid(
                "the source's MMR commits to another amount of work than its headers carry",
            ));
        }
        let (headers, work) = (branch.len(), branch.work());
        if self.chain.adopt(branch)? {
            Ok(SourceOutcome::Adopted { headers })
        } else {
            Ok(SourceOutcome::LighterFork {
                work,
                verified: true,
            })
        }
    }

    /// The header the source has at `height`, compared with the client's.
    fn same_at(&self, source: &dyn Source, height: u64) -> Result<bool> {
        let served = source.headers(height, 1)?;
        match served.as_slice() {
            [h] if h.height == height => Ok(self.chain.hash_at(height) == Some(h.hash())),
            [] => Err(LightError::unavailable(format!(
                "the source has no header at height {height}"
            ))),
            _ => Err(LightError::invalid(
                "the source answered a header request with other headers",
            )),
        }
    }

    /// The highest block the source's chain shares with the client's.
    fn fork_point(&self, source: &dyn Source, claim: &TipClaim) -> Result<u64> {
        let start = self.chain.start_height();
        if claim.height < start {
            return Err(LightError::invalid(
                "the source's chain ends before the client's trusted starting block",
            ));
        }
        let mut bad = self.chain.height().min(claim.height);
        if self.same_at(source, bad)? {
            return Ok(bad);
        }
        // Step back in growing strides until a shared block is found, then
        // close in on the last shared one.
        let mut step = 1u64;
        let mut good = loop {
            if bad == start {
                return Err(LightError::invalid(
                    "the source's chain does not contain the client's trusted starting block",
                ));
            }
            let h = bad.saturating_sub(step).max(start);
            if self.same_at(source, h)? {
                break h;
            }
            bad = h;
            step = step.saturating_mul(2);
        };
        while bad - good > 1 {
            let mid = good + (bad - good) / 2;
            if self.same_at(source, mid)? {
                good = mid;
            } else {
                bad = mid;
            }
        }
        Ok(good)
    }

    /// Verifies every header of the source's chain after the fork point.
    ///
    /// A header that fails verification discards the whole branch. A source
    /// that stops answering part of the way leaves a branch of the headers
    /// verified so far: each of them passed every check, so if they already
    /// carry more work than the client's chain they are kept, and a long
    /// first synchronisation can resume where it stopped.
    fn download(&self, c: &Candidate, now: u64) -> Result<Branch> {
        let source = self.source(c.slot)?;
        let fork = self.fork_point(source, &c.claim)?;
        let mut branch = self.chain.branch_at(fork)?;
        let mut next = fork + 1;
        while next <= c.claim.height {
            let want = (c.claim.height - next + 1).min(MAX_HEADERS_PER_REQUEST as u64) as u32;
            let batch = match source.headers(next, want) {
                Ok(batch) => batch,
                Err(e) if !e.is_fault() && !branch.is_empty() => break,
                Err(e) => return Err(e),
            };
            if batch.len() > want as usize {
                return Err(LightError::invalid(
                    "the source sent more headers than were asked for",
                ));
            }
            if batch.is_empty() {
                if branch.is_empty() {
                    return Err(LightError::unavailable(
                        "the source's chain ends below the tip it reported",
                    ));
                }
                break;
            }
            for h in &batch {
                match branch.push(h, now) {
                    Ok(()) => {}
                    // Too early for this clock: not invalid. What was
                    // verified before it stands.
                    Err(e @ LightError::Future { .. }) if branch.is_empty() => return Err(e),
                    Err(LightError::Future { .. }) => return Ok(branch),
                    Err(e) => return Err(e),
                }
            }
            next += batch.len() as u64;
        }
        Ok(branch)
    }

    /// Runs `f` against the sources in order until one gives an answer that
    /// verifies. A source whose answer fails verification is dropped.
    pub(crate) fn fetch<T>(
        &mut self,
        what: &str,
        f: impl Fn(&HeaderChain, &dyn Source) -> Result<T>,
    ) -> Result<T> {
        self.fetch_from(what, f).map(|(v, _)| v)
    }

    /// Stops asking source `i`, for `reason`.
    pub(crate) fn drop_source(&mut self, i: usize, reason: String) {
        if let Some(slot) = self.slots.get_mut(i)
            && slot.dropped.is_none()
        {
            slot.dropped = Some(reason);
        }
    }

    /// As [`Self::fetch`], and also says which source answered.
    pub(crate) fn fetch_from<T>(
        &mut self,
        what: &str,
        f: impl Fn(&HeaderChain, &dyn Source) -> Result<T>,
    ) -> Result<(T, usize)> {
        let Self { chain, slots, .. } = self;
        let mut asked = 0usize;
        for (i, slot) in slots.iter_mut().enumerate() {
            if slot.dropped.is_some() {
                continue;
            }
            asked += 1;
            match f(chain, slot.source.as_ref()) {
                Ok(v) => return Ok((v, i)),
                Err(e) if e.is_fault() => slot.dropped = Some(e.to_string()),
                Err(e @ LightError::Request(_)) => return Err(e),
                Err(_) => {}
            }
        }
        Err(LightError::Unavailable(if asked == 0 {
            format!("no source is left to ask for {what}")
        } else {
            format!("no source served a verifiable {what}")
        }))
    }

    fn verified_header(chain: &HeaderChain, height: u64) -> Result<&BlockHeader> {
        chain.header(height).ok_or_else(|| {
            LightError::Request(format!("height {height} is not on the verified chain"))
        })
    }

    /// The compact filters of blocks `from..from + count`, each checked
    /// against its verified header's `filter_hash`.
    pub fn filters(&mut self, from: u64, count: u32) -> Result<Vec<Filter>> {
        let count = count.min(MAX_FILTERS_PER_REQUEST);
        self.fetch("filter", |chain, source| {
            // Fail on an unknown height before asking anyone.
            for h in from..from.saturating_add(count as u64) {
                Self::verified_header(chain, h)?;
            }
            let served = source.filters(from, count)?;
            if served.len() != count as usize {
                return Err(if served.len() > count as usize {
                    LightError::invalid("the source sent more filters than were asked for")
                } else {
                    LightError::unavailable("the source sent fewer filters than were asked for")
                });
            }
            served
                .iter()
                .zip(from..)
                .map(|(bytes, h)| verify_filter(Self::verified_header(chain, h)?, bytes))
                .collect()
        })
    }

    /// Heights in `from..=to` whose verified filter may contain a watched
    /// element. Blocks are not fetched; a match may be a false positive.
    pub fn scan(&mut self, watch: &WatchSet, from: u64, to: u64) -> Result<Vec<u64>> {
        let mut hits = Vec::new();
        let mut next = from;
        while next <= to {
            let count = (to - next + 1).min(MAX_FILTERS_PER_REQUEST as u64) as u32;
            let filters = self.filters(next, count)?;
            for (f, h) in filters.iter().zip(next..) {
                if watch.matches(Self::verified_header(&self.chain, h)?, f) {
                    hits.push(h);
                }
            }
            next += count as u64;
        }
        Ok(hits)
    }

    /// The block at `height`, checked against its verified header.
    pub fn block(&mut self, height: u64) -> Result<Block> {
        self.fetch("block", |chain, source| {
            let header = Self::verified_header(chain, height)?;
            verify_block(header, &source.block(height)?)
        })
    }

    /// The confirmed transaction `txid` with proof of its inclusion in a
    /// verified block. Needs a source that serves inclusion proofs.
    pub fn transaction(&mut self, txid: &Hash32) -> Result<IncludedTx> {
        self.fetch("transaction proof", |chain, source| {
            let proof = source.tx_proof(txid)?;
            // A height above the verified tip is not a fault: the source
            // may simply be ahead.
            let Some(header) = chain.header(proof.height) else {
                return Err(LightError::unavailable(
                    "the transaction is in a block this client has not verified",
                ));
            };
            verify_tx_inclusion(header, &proof, Some(txid))
        })
    }

    /// The transaction `txid` of the block at `height`: by inclusion proof
    /// where a source serves one, otherwise by fetching the whole block.
    pub fn transaction_at(&mut self, height: u64, txid: &Hash32) -> Result<IncludedTx> {
        Self::verified_header(&self.chain, height)?;
        if let Ok(tx) = self.transaction(txid)
            && tx.height == height
        {
            return Ok(tx);
        }
        let block = self.block(height)?;
        block
            .txs
            .iter()
            .enumerate()
            .find(|(_, tx)| tx.txid() == *txid)
            .map(|(index, tx)| IncludedTx {
                height,
                index: index as u64,
                txid: *txid,
                tx: tx.clone(),
                witness_proven: true,
            })
            .ok_or_else(|| {
                LightError::Unavailable(format!("block {height} does not contain the transaction"))
            })
    }

    /// The reward payouts of the block at `height` with their outpoints,
    /// checked against its verified header's `payout_digest`.
    pub fn payouts(&mut self, height: u64) -> Result<Vec<(OutPoint, Payout)>> {
        self.fetch("payout list", |chain, source| {
            let header = Self::verified_header(chain, height)?;
            verify_payouts(header, &source.payouts(height)?)
        })
    }
}
