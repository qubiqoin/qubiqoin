//! Light-client tests on a real devnet chain (`common`): header
//! verification, fork choice, persistence, filters, inclusion proofs,
//! payouts and several sources.
//!
//! The regression tests for the light-client findings of the upstream audit
//! `docs/audit/2026-11-26-system-audit-1.0.53.md` are the tests whose names
//! start with `l1_`, `l3_`, `l4_`, `l5_`, `l6_` and `l7_`.

mod common;

use common::*;
use qubiqoin_core::Hash32;
use qubiqoin_core::mmr::{MmrNode, MmrProof};
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::types::BlockHeader;
use qubiqoin_light::flyclient::{header_in_chain, request_heights};
use qubiqoin_light::memory::MemorySource;
use qubiqoin_light::source::{MAX_FILTERS_PER_REQUEST, MAX_HEADERS_PER_REQUEST};
use qubiqoin_light::verify::{
    self, MAX_FILTER_BYTES, check_pending_tx, verify_block, verify_filter, verify_payouts,
    verify_tx_inclusion,
};
use qubiqoin_light::{
    FlyProof, HeaderChain, LightClient, LightError, NameClaim, NameLevel, NameState, ProvenOutput,
    ResolveMode, Source, SourceOutcome, SyncOptions, TipClaim, TxProof, VerifiedRecord, WatchSet,
    state, verify_flyclient,
};

/// A source that is honest except for one thing.
#[derive(Clone)]
struct Evil {
    inner: MemorySource,
    trick: Trick,
}

#[derive(Clone)]
enum Trick {
    /// Reports a tip this much higher than the one it can prove.
    ReportHigherTip(u64),
    /// Leaves samples above this height out of its proof.
    OmitSamplesAbove(u64),
    /// Adds a sample nobody asked for.
    UnrequestedSample(u64),
    /// Sends this many recent headers more than the window needs.
    ExtraRecent(u64),
    /// Raises the work of the first sibling of every sample proof by one.
    AlteredMmrWork,
    /// Claims the largest possible work in every sample proof.
    HugeMmrWork,
    /// Serves the header at this height with another difficulty.
    CorruptHeaderAt(u64),
    /// Returns one header more than asked for (when asked for several).
    ExtraHeaders,
    /// Stops serving headers above this height.
    NoHeadersAbove(u64),
    /// Serves the filter of another block for this height.
    WrongFilterAt(u64),
    /// Serves a megabyte of zeros as every filter.
    OversizedFilters,
    /// Returns one filter more than asked for.
    ExtraFilters,
    /// Serves bytes that are no block.
    GarbageBlocks,
    /// Serves the block of another height.
    BlockOf(u64),
    /// Serves these payouts for every block.
    Payouts(Vec<Payout>),
    /// Serves this as the record of every name.
    Name(Option<NameClaim>),
    /// Serves no inclusion proofs.
    NoProofs,
    /// Serves the proof of this transaction for every transaction.
    ProofOf(Hash32),
}

impl Evil {
    fn boxed(inner: MemorySource, trick: Trick) -> Box<dyn Source> {
        Box::new(Self { inner, trick })
    }
}

impl Source for Evil {
    fn label(&self) -> String {
        format!("evil:{}", self.inner.label())
    }
    fn tip(&self) -> qubiqoin_light::Result<TipClaim> {
        let mut tip = self.inner.tip()?;
        if let Trick::ReportHigherTip(more) = self.trick {
            tip.height += more;
        }
        Ok(tip)
    }
    fn headers(&self, from: u64, count: u32) -> qubiqoin_light::Result<Vec<BlockHeader>> {
        match self.trick {
            Trick::CorruptHeaderAt(height) => {
                let mut v = self.inner.headers(from, count)?;
                for h in v.iter_mut().filter(|h| h.height == height) {
                    h.difficulty += 1;
                }
                Ok(v)
            }
            Trick::ExtraHeaders => {
                let mut v = self.inner.headers(from, count)?;
                if count > 1 && v.len() == count as usize {
                    v.extend(v.last().cloned());
                }
                Ok(v)
            }
            Trick::NoHeadersAbove(height) if from > height => {
                Err(LightError::Unavailable("connection lost".into()))
            }
            Trick::NoHeadersAbove(height) => {
                let mut v = self.inner.headers(from, count)?;
                v.retain(|h| h.height <= height);
                Ok(v)
            }
            _ => self.inner.headers(from, count),
        }
    }
    fn flyclient(&self, heights: &[u64]) -> qubiqoin_light::Result<FlyProof> {
        let mut p = self.inner.build_flyclient(heights)?;
        match self.trick {
            Trick::OmitSamplesAbove(height) => p.samples.retain(|s| s.header.height <= height),
            Trick::UnrequestedSample(height) => {
                let extra = self.inner.build_flyclient(&[height])?;
                p.samples.extend(extra.samples);
            }
            Trick::ExtraRecent(more) => {
                // The real headers before the window as far as there are
                // any, and copies of the earliest one beyond that.
                let first = p.recent.first().map_or(0, |h| h.height);
                let real = more.min(first);
                let mut older = self.inner.headers(first - real, real as u32)?;
                while (older.len() as u64) < more {
                    older.insert(0, older.first().or(p.recent.first()).unwrap().clone());
                }
                older.extend(p.recent);
                p.recent = older;
            }
            Trick::AlteredMmrWork => {
                for s in p.samples.iter_mut() {
                    if let Some(n) = s.proof.siblings.first_mut() {
                        n.work += 1;
                    }
                }
            }
            Trick::HugeMmrWork => {
                for s in p.samples.iter_mut() {
                    for n in s.proof.siblings.iter_mut().chain(s.proof.peaks.iter_mut()) {
                        n.work = u128::MAX;
                    }
                }
            }
            _ => {}
        }
        Ok(p)
    }
    fn mmr_proof(&self, height: u64, tip: u64) -> qubiqoin_light::Result<MmrProof> {
        self.inner.mmr_proof(height, tip)
    }
    fn filters(&self, from: u64, count: u32) -> qubiqoin_light::Result<Vec<Vec<u8>>> {
        match self.trick {
            Trick::WrongFilterAt(height) => {
                let mut v = self.inner.filters(from, count)?;
                if let Some(i) = height.checked_sub(from).filter(|i| *i < v.len() as u64) {
                    v[i as usize] = self.inner.filters(COMMIT_HEIGHT, 1)?.remove(0);
                }
                Ok(v)
            }
            Trick::OversizedFilters => Ok(vec![vec![0u8; MAX_FILTER_BYTES + 1]; count as usize]),
            Trick::ExtraFilters => {
                let mut v = self.inner.filters(from, count)?;
                v.push(vec![0, 0, 0, 0]);
                Ok(v)
            }
            _ => self.inner.filters(from, count),
        }
    }
    fn block(&self, height: u64) -> qubiqoin_light::Result<Vec<u8>> {
        match self.trick {
            Trick::GarbageBlocks => Ok(vec![0xab; 500]),
            Trick::BlockOf(other) => self.inner.block(other),
            _ => self.inner.block(height),
        }
    }
    fn tx_proof(&self, txid: &Hash32) -> qubiqoin_light::Result<TxProof> {
        match self.trick {
            Trick::NoProofs => Err(LightError::Unavailable("no proofs here".into())),
            Trick::ProofOf(other) => self.inner.tx_proof(&other),
            _ => self.inner.tx_proof(txid),
        }
    }
    fn payouts(&self, height: u64) -> qubiqoin_light::Result<Vec<Payout>> {
        match &self.trick {
            Trick::Payouts(p) => Ok(p.clone()),
            _ => self.inner.payouts(height),
        }
    }
    fn name(&self, name: &[u8]) -> qubiqoin_light::Result<Option<NameClaim>> {
        match &self.trick {
            Trick::Name(claim) => Ok(*claim),
            _ => self.inner.name(name),
        }
    }
}

fn dropped(outcome: &SourceOutcome) -> &str {
    match outcome {
        SourceOutcome::Dropped(reason) => reason,
        other => panic!("the source was not dropped: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// A valid chain
// ---------------------------------------------------------------------------

#[test]
fn a_valid_devnet_chain_verifies() {
    let fx = fixture();
    for precheck in [true, false] {
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        assert_eq!(c.chain().height(), 0);
        assert_eq!(c.verified_work(), DIFFICULTY);
        c.add_source(Box::new(fx.source()));
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let r = c.sync_with(opts);
        assert_eq!(r.tip_height, TIP);
        assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
        assert!(r.changed);
        assert_eq!(r.sources[0].1, SourceOutcome::Adopted { headers: 100 });
        assert_eq!(r.agreeing(), 1);
        assert_eq!(r.persist_error, None);
        // The verified work is the sum of the difficulties of every block,
        // which is what the header MMR of the node commits to.
        assert_eq!(r.verified_work, fx.work_at(TIP));
        assert_eq!(c.verified_work(), fx.work_at(TIP));
        assert_eq!(c.chain().headers(), &fx.headers()[..]);
        // A second run finds nothing new.
        let r = c.sync_with(opts);
        assert!(!r.changed);
        assert_eq!(r.sources[0].1, SourceOutcome::Agrees);
    }
    // Header by header, the chain's own MMR root is checked too.
    let mut chain = HeaderChain::new(fx.params.clone()).unwrap();
    for h in &fx.headers()[1..] {
        chain.check_next(h, fx.now).unwrap();
        chain.append(h, fx.now).unwrap();
    }
    assert_eq!(chain.tip_hash(), fx.node.chain.tip().hash());
    assert_eq!(chain.mtp_at(TIP), Some(fx.node.chain.mtp()));
    assert_eq!(chain.hash_at(50), Some(fx.headers()[50].hash()));
}

#[test]
fn a_client_follows_a_growing_chain() {
    let fx = fixture();
    let mut c = fx.client_at(40);
    assert_eq!(c.verified_work(), fx.work_at(40));
    c.add_source(Box::new(fx.source_at(70)));
    let r = c.sync_with(fx.options());
    assert_eq!(
        r.sources[0].1,
        SourceOutcome::Behind,
        "the first source is at 40"
    );
    assert_eq!(r.sources[1].1, SourceOutcome::Adopted { headers: 30 });
    assert_eq!(r.tip_height, 70);
    assert_eq!(r.agreeing(), 1);
}

// ---------------------------------------------------------------------------
// L-1: every header is verified; a sampled proof is never enough
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-1 (critical). A server shows a chain
/// whose headers link correctly and whose tip carries real proof of work
/// and valid MMR proofs, but whose other headers were never worked for.
#[test]
fn l1_a_chain_of_unworked_headers_behind_a_valid_tip_is_rejected() {
    let fx = fixture();
    let honest = fx.headers();
    let fake = fake_chain(&fx.params, fx.pow(), &honest[..=60], 80, Fake::Unworked);
    assert_eq!(fake.len(), 141);
    let tip = fake.last().unwrap();
    // The tip is as good as any honest block, and so is its MMR: any block
    // of the fake chain can be "proven" against it.
    assert!(
        fx.pow()
            .verify(tip.height, &tip.pow_hash(), tip.nonce, tip.difficulty)
    );
    let src = MemorySource::from_headers("fake", &fake);
    for h in [0u64, 30, 61, 100, 139] {
        let proof = src.mmr_proof(h, 140).unwrap();
        assert!(header_in_chain(&fake[h as usize], tip, &proof), "{h}");
    }
    // It claims more work than the honest chain has.
    assert!(DIFFICULTY * 141 > fx.work_at(TIP));

    for precheck in [true, false] {
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        // A wallet that has never synced.
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Box::new(src.clone()));
        let r = c.sync_with(opts);
        assert!(dropped(&r.sources[0].1).contains("proof of work"), "{r:?}");
        assert!(!r.changed);
        assert_eq!(
            c.chain().height(),
            0,
            "nothing of the fake chain was accepted"
        );
        assert_eq!(c.verified_work(), DIFFICULTY);

        // A wallet that follows the honest chain.
        let mut c = fx.client();
        c.add_source(Box::new(src.clone()));
        let r = c.sync_with(opts);
        assert!(dropped(&r.sources[1].1).contains("proof of work"), "{r:?}");
        assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
        assert_eq!(c.verified_work(), fx.work_at(TIP));
        // The source stays dropped.
        let r = c.sync_with(opts);
        assert!(matches!(r.sources[1].1, SourceOutcome::Dropped(_)));
        assert!(c.sources()[1].1.is_some());
    }
    // Without the precheck the failure is the header rule itself.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Box::new(src));
    let r = c.sync_with(fx.options().without_precheck());
    assert_eq!(
        dropped(&r.sources[0].1),
        "invalid: header 61: invalid: insufficient proof of work"
    );
}

/// Regression for L-1, the cheap variant: every made-up header has a nonce
/// that is valid for the difficulty it states, but the difficulty is not
/// the one the rule sets. Such a chain **passes the sampled proof**: that is
/// exactly why a sampled proof is not enough.
#[test]
fn l1_a_chain_with_the_wrong_difficulty_is_rejected_though_its_sampled_proof_passes() {
    let fx = fixture();
    let honest = fx.headers();
    let fake = fake_chain(&fx.params, fx.pow(), &honest[..=30], 120, Fake::Cheap);
    let tip = fake.last().unwrap().clone();
    assert_eq!(tip.height, 150);
    assert!(fake[31..150].iter().all(|h| h.difficulty == 1));
    let src = MemorySource::from_headers("cheap", &fake);

    // The sampled proof of this chain verifies, for any choice of samples:
    // every sample has "proof of work" for its own difficulty and is in the
    // tip's MMR, the recent headers link, and the tip has the difficulty the
    // rule gives after the made-up headers before it.
    for seed in 0..20 {
        let heights = request_heights(&fx.params, tip.height, seed);
        let proof = src.build_flyclient(&heights).unwrap();
        let claim = verify_flyclient(
            &fx.params,
            &fx.params.genesis_hash(),
            fx.pow(),
            &proof,
            &heights,
            fx.now,
        )
        .expect("the sampled proof of the fake chain passes");
        assert_eq!(claim.tip_hash, tip.hash());
        assert_eq!(claim.total_work, 31 * DIFFICULTY + 119 + tip.difficulty);
    }

    // The header chain does not.
    for precheck in [true, false] {
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Box::new(src.clone()));
        let r = c.sync_with(opts);
        assert_eq!(
            dropped(&r.sources[0].1),
            "invalid: header 31: invalid: wrong difficulty"
        );
        assert_eq!(c.chain().height(), 0);
        assert_eq!(c.verified_work(), DIFFICULTY);
    }
    // A client that already holds the honest chain does not even download
    // it: the work it claims is less than the work already verified.
    let mut c = fx.client();
    c.add_source(Box::new(src));
    let r = c.sync_with(fx.options());
    assert_eq!(
        r.sources[1].1,
        SourceOutcome::LighterFork {
            work: 31 * DIFFICULTY + 119 + tip.difficulty,
            verified: false
        }
    );
    assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
}

/// Regression for L-1, first half: "the tip proof must be for exactly the
/// height the node reported". A server that names a far greater height than
/// the tip it proves would have almost every sample fall away.
#[test]
fn l1_a_tip_proof_must_be_for_the_tip_the_source_reported() {
    let fx = fixture();
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Evil::boxed(fx.source(), Trick::ReportHigherTip(100_000)));
    let r = c.sync_with(fx.options());
    assert!(
        dropped(&r.sources[0].1).contains("another tip than the one it reported"),
        "{r:?}"
    );
    assert_eq!(c.chain().height(), 0);

    // Checked by the proof verification as well: samples asked for a tip at
    // 100,100 are not below the tip at 100 that is proven.
    let heights = request_heights(&fx.params, TIP + 100_000, 3);
    let proof = fx.source().build_flyclient(&heights).unwrap();
    assert!(proof.samples.len() < heights.len());
    let e = verify_flyclient(
        &fx.params,
        &fx.params.genesis_hash(),
        fx.pow(),
        &proof,
        &heights,
        fx.now,
    )
    .unwrap_err();
    assert!(e.is_fault(), "{e}");

    // A proof that leaves out requested samples proves nothing.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Evil::boxed(fx.source(), Trick::OmitSamplesAbove(40)));
    let r = c.sync_with(fx.options());
    assert!(
        dropped(&r.sources[0].1).contains("omitted sampled height"),
        "{r:?}"
    );
}

/// Regression for L-1 (port of upstream
/// `headers_need_the_rules_difficulty_work_and_time`): a header handed to a
/// light wallet is checked as a full node checks it.
#[test]
fn l1_every_header_is_checked_as_a_node_checks_it() {
    let fx = fixture();
    let headers = fx.headers();
    let mut chain = HeaderChain::new(fx.params.clone()).unwrap();
    for h in &headers[1..=50] {
        chain.append(h, fx.now).unwrap();
    }
    let good = headers[51].clone();
    chain.check_next(&good, fx.now).unwrap();
    let reject = |h: &BlockHeader| -> String {
        let mut c = chain.clone();
        let before = (c.height(), c.work());
        let e = c.append(h, fx.now).unwrap_err();
        assert!(e.is_fault(), "{e}");
        assert_eq!(
            (c.height(), c.work()),
            before,
            "a rejected header changed the chain"
        );
        e.to_string()
    };
    // No proof of work.
    let mut unworked = good.clone();
    unmine(fx.pow(), &mut unworked);
    assert!(reject(&unworked).contains("insufficient proof of work"));
    // A lower difficulty with real work for it; a higher one too.
    let mut cheap = good.clone();
    cheap.difficulty = 1;
    mine(fx.pow(), &mut cheap);
    assert!(reject(&cheap).contains("wrong difficulty"));
    let mut dear = good.clone();
    dear.difficulty = DIFFICULTY + 1;
    mine(fx.pow(), &mut dear);
    assert!(reject(&dear).contains("wrong difficulty"));
    // Not linked to the tip: another parent, another height.
    let mut loose = good.clone();
    loose.prev = [7; 32];
    mine(fx.pow(), &mut loose);
    assert!(reject(&loose).contains("does not extend its parent"));
    let mut skipped = headers[52].clone();
    skipped.prev = good.prev;
    mine(fx.pow(), &mut skipped);
    assert!(reject(&skipped).contains("does not extend its parent"));
    assert!(reject(&headers[52]).contains("does not extend its parent"));
    assert!(reject(&headers[50]).contains("does not extend its parent"));
    // An unsupported version.
    let mut versioned = good.clone();
    versioned.version = 2;
    mine(fx.pow(), &mut versioned);
    assert!(reject(&versioned).contains("unsupported header version"));
    // Another MMR root: the header does not commit to the chain before it.
    let mut other_mmr = good.clone();
    other_mmr.mmr_root = headers[50].mmr_root;
    mine(fx.pow(), &mut other_mmr);
    assert!(reject(&other_mmr).contains("wrong MMR root"));
    // Signal bits in the version are not a reason to reject (section 12).
    let mut signalling = good.clone();
    signalling.version = 0x0005_0001;
    mine(fx.pow(), &mut signalling);
    chain.check_next(&signalling, fx.now).unwrap();
}

#[test]
fn timestamps_violating_median_time_past_are_rejected() {
    let fx = fixture();
    let mut chain = fx.client().chain().clone();
    let mtp = chain.mtp_at(TIP).unwrap();
    assert_eq!(
        mtp,
        fx.headers()[95].timestamp,
        "the upper median of the last eleven"
    );
    // A header that is right in every other respect: linkage, difficulty,
    // MMR root and real proof of work.
    let template = fx
        .node
        .chain
        .template(fx.miner, vec![], vec![], mtp + 1)
        .unwrap()
        .header;
    // The template raises the timestamp to the parent's (rule 2a).
    let parent = fx.headers()[TIP as usize].timestamp;
    assert!(parent > mtp + 1);
    assert_eq!(template.timestamp, parent);
    for bad in [mtp, mtp - 1, mtp - 3600, 0] {
        let mut h = template.clone();
        h.timestamp = bad;
        mine(fx.pow(), &mut h);
        let e = chain.check_next(&h, fx.now).unwrap_err();
        assert_eq!(
            e,
            LightError::Invalid("header 101: invalid: timestamp not after median time past".into()),
            "timestamp {bad}"
        );
    }
    // One second after the median is not enough when the parent is later.
    for bad in [mtp + 1, parent - 1] {
        let mut h = template.clone();
        h.timestamp = bad;
        mine(fx.pow(), &mut h);
        let e = chain.check_next(&h, fx.now).unwrap_err();
        assert_eq!(
            e,
            LightError::Invalid("header 101: invalid: timestamp below the parent's".into()),
            "timestamp {bad}"
        );
    }
    // The parent's timestamp is enough.
    let mut ok = template.clone();
    mine(fx.pow(), &mut ok);
    chain.check_next(&ok, fx.now).unwrap();

    // A header from the future is not invalid, only too early: it is not
    // accepted now and the source is not at fault.
    let mut future = template.clone();
    future.timestamp = fx.now + 300 + qubiqoin_light::CLOCK_SKEW_SECS + 1;
    mine(fx.pow(), &mut future);
    let e = chain.check_next(&future, fx.now).unwrap_err();
    assert_eq!(e, LightError::Future { height: 101 });
    assert!(!e.is_fault());
    // The same header is fine once the clock has caught up, and a header
    // within the tolerance for a wrong clock is fine at once.
    chain.check_next(&future, fx.now + 1).unwrap();
    let mut near = template.clone();
    near.timestamp = fx.now + 300 + qubiqoin_light::CLOCK_SKEW_SECS;
    mine(fx.pow(), &mut near);
    chain.append(&near, fx.now).unwrap();
    assert_eq!(chain.height(), 101);
}

// ---------------------------------------------------------------------------
// Fork choice and the memory of verified work
// ---------------------------------------------------------------------------

#[test]
fn a_chain_with_less_work_does_not_replace_a_verified_heavier_one() {
    let fx = fixture();
    // A fully valid fork with less total work: it leaves the honest chain
    // after block 90 and has five blocks of its own.
    let mut lighter = fx.node.fork_at(90);
    lighter.mine_empty(fx.bob, 5);
    assert_eq!(lighter.height(), 95);
    let lighter_work = fx.work_at(95);
    assert!(lighter_work < fx.work_at(TIP));
    // Offered alone it is a perfectly good chain.
    let mut fresh = LightClient::new(fx.params.clone()).unwrap();
    fresh.add_source(Box::new(lighter.source("lighter")));
    assert_eq!(fresh.sync_with(fx.options()).verified_work, lighter_work);

    for precheck in [true, false] {
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let mut c = fx.client();
        c.add_source(Box::new(lighter.source("lighter")));
        let r = c.sync_with(opts);
        // With the precheck the claim alone settles it; without, the
        // headers are verified and found to add up to less.
        assert_eq!(
            r.sources[1].1,
            SourceOutcome::LighterFork {
                work: lighter_work,
                verified: !precheck
            }
        );
        assert!(!r.changed);
        assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
        assert_eq!(c.verified_work(), fx.work_at(TIP));
        // A valid lighter chain is not a lie: the source is kept.
        assert_eq!(c.sources()[1].1, None);
    }

    // Equal work does not replace either: the first chain seen stays.
    let mut equal = fx.node.fork_at(95);
    equal.mine_empty(fx.bob, 5);
    assert_eq!(equal.height(), TIP);
    assert_ne!(equal.chain.tip().hash(), fx.node.chain.tip().hash());
    let mut c = fx.client();
    c.add_source(Box::new(equal.source("equal")));
    let r = c.sync_with(fx.options().without_precheck());
    assert_eq!(
        r.sources[1].1,
        SourceOutcome::LighterFork {
            work: fx.work_at(TIP),
            verified: true
        }
    );
    assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
}

#[test]
fn a_verified_heavier_fork_replaces_the_chain() {
    let fx = fixture();
    let mut heavier = fx.node.fork_at(95);
    heavier.mine_empty(fx.bob, 10);
    assert_eq!(heavier.height(), 105);
    for precheck in [true, false] {
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let mut c = fx.client();
        c.add_source(Box::new(heavier.source("heavier")));
        let r = c.sync_with(opts);
        assert_eq!(r.sources[1].1, SourceOutcome::Adopted { headers: 10 });
        // The source of the old chain is now on a lighter fork, whether it
        // was asked before or after the heavier one.
        assert_eq!(
            r.sources[0].1,
            SourceOutcome::LighterFork {
                work: fx.work_at(TIP),
                verified: true
            },
            "{r:?}"
        );
        assert!(r.changed);
        assert_eq!(r.tip_hash, heavier.chain.tip().hash());
        assert_eq!(c.verified_work(), fx.work_at(105));
        // The chain is the fork's from block 96 on, and the honest one before.
        assert_eq!(c.chain().hash_at(95), Some(fx.headers()[95].hash()));
        assert_ne!(c.chain().hash_at(96), Some(fx.headers()[96].hash()));
        assert_eq!(c.chain().headers(), &heavier.chain.headers[..]);
        // And the old chain cannot come back.
        let r = c.sync_with(opts);
        assert!(!r.changed);
        assert_eq!(r.tip_hash, heavier.chain.tip().hash());
    }
}

#[test]
fn persisted_state_round_trips() {
    let fx = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("light.state");

    // Nothing is written before anything was verified.
    let mut c = LightClient::open(fx.params.clone(), &path).unwrap();
    assert_eq!(c.chain().height(), 0);
    assert!(!path.exists());
    c.add_source(Box::new(fx.source_at(60)));
    let r = c.sync_with(fx.options());
    assert_eq!(r.persist_error, None);
    assert_eq!(r.tip_height, 60);
    let stored = std::fs::read(&path).unwrap();
    assert_eq!(stored, state::encode(c.chain()));
    assert!(!dir.path().join("light.state.tmp").exists());

    // A new client, with no source at all, knows the chain and its work.
    let reopened = LightClient::open(fx.params.clone(), &path).unwrap();
    assert_eq!(reopened.chain().height(), 60);
    assert_eq!(reopened.chain().tip_hash(), fx.headers()[60].hash());
    assert_eq!(reopened.verified_work(), fx.work_at(60));
    assert_eq!(reopened.chain().headers(), &fx.headers()[..=60]);
    assert_eq!(reopened.confirmations(11), Some(50));

    // It continues from there, and verifies the next headers against the
    // restored history (difficulty, median time, MMR root).
    let mut reopened = reopened;
    reopened.add_source(Box::new(fx.source()));
    let r = reopened.sync_with(fx.options());
    assert_eq!(r.sources[0].1, SourceOutcome::Adopted { headers: 40 });
    assert_eq!(
        std::fs::read(&path).unwrap(),
        state::encode(reopened.chain())
    );

    // The stored headers survive a full re-verification, and both ways of
    // loading give the same chain.
    let bytes = std::fs::read(&path).unwrap();
    let quick = state::decode(fx.params.clone(), &bytes, None).unwrap();
    let full = state::decode(fx.params.clone(), &bytes, Some(fx.now)).unwrap();
    assert_eq!(quick.tip_hash(), full.tip_hash());
    assert_eq!(quick.work(), full.work());
    assert_eq!(full.work(), fx.work_at(TIP));
    assert_eq!(state::encode(&full), bytes);

    // A file whose headers were swapped for unworked ones (with the
    // checksum and the stored work made to fit) passes the quick load, which
    // trusts the file, and fails the full one.
    let fake = fake_chain(
        &fx.params,
        fx.pow(),
        &fx.headers()[..=60],
        40,
        Fake::Unworked,
    );
    let forged = {
        let chain = state::decode(fx.params.clone(), &state::encode(c.chain()), None).unwrap();
        let mut b = state::encode(&chain);
        b.truncate(b.len() - 32 - 61 * 300 - 8);
        b.extend_from_slice(&(fake.len() as u64).to_le_bytes());
        for h in &fake {
            b.extend_from_slice(&h.to_bytes());
        }
        b[44..60].copy_from_slice(&(DIFFICULTY * 101).to_le_bytes());
        let sum = qubiqoin_crypto::hash::tagged(state::STATE_TAG, &b);
        b.extend_from_slice(&sum);
        b
    };
    assert!(state::decode(fx.params.clone(), &forged, None).is_ok());
    let e = state::decode(fx.params.clone(), &forged, Some(fx.now)).unwrap_err();
    assert!(e.to_string().contains("proof of work"), "{e}");
    // A file of another network is refused.
    let e = state::decode(qubiqoin_core::Network::Testnet.params(), &bytes, None).unwrap_err();
    assert!(e.to_string().contains("another network"), "{e}");
}

#[test]
fn a_malicious_source_cannot_lower_the_remembered_work() {
    let fx = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("light.state");
    let mut c = LightClient::open(fx.params.clone(), &path).unwrap();
    c.add_source(Box::new(fx.source()));
    c.sync_with(fx.options());
    let remembered = std::fs::read(&path).unwrap();
    drop(c);

    let mut lighter = fx.node.fork_at(60);
    lighter.mine_empty(fx.bob, 20);
    let unworked = fake_chain(
        &fx.params,
        fx.pow(),
        &fx.headers()[..=60],
        80,
        Fake::Unworked,
    );
    let cheap = fake_chain(&fx.params, fx.pow(), &fx.headers()[..=30], 120, Fake::Cheap);
    let attacker = |what: &str| -> Box<dyn Source> {
        match what {
            // A valid chain with less work.
            "a lighter fork" => Box::new(lighter.source("lighter")),
            // The honest chain as it was earlier: a rollback.
            "an old tip" => Box::new(fx.source_at(40)),
            // Only the genesis block.
            "an empty chain" => Box::new(fx.source_at(0)),
            // Chains nobody worked for, claiming more.
            "unworked headers" => Box::new(MemorySource::from_headers("unworked", &unworked)),
            "cheap headers" => Box::new(MemorySource::from_headers("cheap", &cheap)),
            // A source that lies about its tip.
            "a tall tale" => Evil::boxed(fx.source_at(40), Trick::ReportHigherTip(1_000_000)),
            // A source whose proof claims the largest possible work.
            "huge work" => Evil::boxed(lighter.source("lighter"), Trick::HugeMmrWork),
            other => panic!("no attacker called {other}"),
        }
    };
    for what in [
        "a lighter fork",
        "an old tip",
        "an empty chain",
        "unworked headers",
        "cheap headers",
        "a tall tale",
        "huge work",
    ] {
        for precheck in [true, false] {
            // A wallet restarted from its state file, with only the
            // attacker to talk to.
            let mut c = LightClient::open(fx.params.clone(), &path).unwrap();
            assert_eq!(c.verified_work(), fx.work_at(TIP));
            c.add_source(attacker(what));
            let opts = if precheck {
                fx.options()
            } else {
                fx.options().without_precheck()
            };
            let r = c.sync_with(opts);
            assert!(!r.changed, "{what}: {r:?}");
            assert_eq!(r.tip_hash, fx.node.chain.tip().hash(), "{what}");
            assert_eq!(c.verified_work(), fx.work_at(TIP), "{what}");
            assert_eq!(c.confirmations(11), Some(90), "{what}");
            assert_eq!(
                std::fs::read(&path).unwrap(),
                remembered,
                "{what}: the state file changed"
            );
            // And the next start still knows the work.
            drop(c);
            let again = LightClient::open(fx.params.clone(), &path).unwrap();
            assert_eq!(again.verified_work(), fx.work_at(TIP), "{what}");
        }
    }
}

// ---------------------------------------------------------------------------
// L-3: only verified work is remembered
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-3: "the work a tip claimed was
/// remembered before the blocks up to it had been checked, so a tip that
/// then failed could keep the wallet from honest nodes for hours".
#[test]
fn l3_nothing_is_remembered_from_a_tip_whose_headers_fail() {
    let fx = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("light.state");
    let mut c = LightClient::open(fx.params.clone(), &path).unwrap();
    c.add_source(Box::new(fx.source_at(50)));
    c.sync_with(fx.options());
    let before = std::fs::read(&path).unwrap();
    assert_eq!(c.verified_work(), fx.work_at(50));

    // This source's tip proof is flawless (it is the honest chain's), and it
    // claims the work of 101 blocks. One header on the way is bad.
    c.add_source(Evil::boxed(fx.source(), Trick::CorruptHeaderAt(80)));
    let r = c.sync_with(fx.options());
    assert!(dropped(&r.sources[1].1).contains("header 80"), "{r:?}");
    // Nothing of the claim was kept: not in memory, not on disk.
    assert!(!r.changed);
    assert_eq!(r.tip_height, 50);
    assert_eq!(c.verified_work(), fx.work_at(50));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let reopened = LightClient::open(fx.params.clone(), &path).unwrap();
    assert_eq!(reopened.verified_work(), fx.work_at(50));

    // And the wallet is not kept from honest nodes: the next honest source
    // with the same tip is followed at once.
    c.add_source(Box::new(fx.source()));
    let r = c.sync_with(fx.options());
    assert_eq!(r.sources[2].1, SourceOutcome::Adopted { headers: 50 });
    assert_eq!(c.verified_work(), fx.work_at(TIP));
    assert_ne!(std::fs::read(&path).unwrap(), before);
}

/// A download that breaks off keeps the headers verified so far (each
/// passed every check); a download with a bad header keeps none.
#[test]
fn a_download_that_breaks_off_keeps_what_was_verified() {
    let fx = fixture();
    let mut c = fx.client_at(50);
    c.add_source(Evil::boxed(fx.source(), Trick::NoHeadersAbove(70)));
    let r = c.sync_with(fx.options());
    assert_eq!(r.sources[1].1, SourceOutcome::Adopted { headers: 20 });
    assert_eq!(r.tip_height, 70);
    assert_eq!(c.verified_work(), fx.work_at(70));
    assert_eq!(
        c.sources()[1].1,
        None,
        "an interrupted source is not a liar"
    );
}

// ---------------------------------------------------------------------------
// L-4: confirmations count from the verified tip
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-4: "payment proofs counted
/// confirmations from the height the node named".
#[test]
fn l4_confirmations_count_from_the_verified_tip() {
    let fx = fixture();
    let mut c = fx.client_at(60);
    assert_eq!(c.confirmations(COMMIT_HEIGHT), Some(50));
    assert_eq!(c.confirmations(60), Some(1));
    assert_eq!(c.confirmations(0), Some(61));
    assert_eq!(c.confirmations(61), None, "not verified, so not confirmed");

    // A source names a tip a million blocks higher. Nothing it can prove
    // backs that, and the count does not move.
    for opts in [fx.options(), fx.options().without_precheck()] {
        let mut c = fx.client_at(60);
        c.add_source(Evil::boxed(
            fx.source_at(60),
            Trick::ReportHigherTip(1_000_000),
        ));
        let r = c.sync_with(opts);
        assert_eq!(r.tip_height, 60, "{r:?}");
        assert!(!r.changed);
        assert!(
            !matches!(
                r.sources[1].1,
                SourceOutcome::Agrees | SourceOutcome::Adopted { .. }
            ),
            "{r:?}"
        );
        assert_eq!(c.confirmations(COMMIT_HEIGHT), Some(50));
        assert_eq!(c.confirmations(61), None);
    }

    // A transaction a source proves in a block the client has not verified
    // is not accepted, however good the proof is.
    let tx = c.transaction(&fx.commit.txid()).unwrap();
    assert_eq!(tx.height, COMMIT_HEIGHT);
    assert_eq!(c.confirmations(tx.height), Some(50));
    let mut early = fx.client_at(5);
    early.add_source(Box::new(fx.source()));
    let e = early.transaction(&fx.commit.txid()).unwrap_err();
    assert!(matches!(e, LightError::Unavailable(_)), "{e}");
    assert_eq!(early.confirmations(COMMIT_HEIGHT), None);
    // The verified chain grows only by verification.
    let r = early.sync_with(fx.options());
    assert_eq!(r.tip_height, TIP);
    assert_eq!(early.confirmations(COMMIT_HEIGHT), Some(90));
}

// ---------------------------------------------------------------------------
// Filters, blocks, transactions, payouts
// ---------------------------------------------------------------------------

#[test]
fn a_filter_that_does_not_match_filter_hash_is_rejected() {
    let fx = fixture();
    let headers = fx.headers();
    let src = fx.source();
    let served = src.filters(COMMIT_HEIGHT, 1).unwrap().remove(0);
    let header = &headers[COMMIT_HEIGHT as usize];
    let filter = verify_filter(header, &served).unwrap();
    assert!(filter.matches(&header.prev, header.height, &fx.bob));

    // One bit off anywhere: not the committed filter.
    for i in 0..served.len() {
        let mut bad = served.clone();
        bad[i] ^= 0x01;
        let e = verify_filter(header, &bad).unwrap_err();
        assert!(e.is_fault() && e.to_string().contains("filter_hash"), "{e}");
    }
    // Truncated, extended, empty, another block's filter.
    assert!(verify_filter(header, &served[..served.len() - 1]).is_err());
    let mut long = served.clone();
    long.push(0);
    assert!(verify_filter(header, &long).is_err());
    assert!(verify_filter(header, &[]).is_err());
    let other = src.filters(12, 1).unwrap().remove(0);
    assert!(verify_filter(header, &other).is_err());
    // The right filter against another header.
    assert!(verify_filter(&headers[12], &served).is_err());

    // Through the client: the source that serves it is dropped, and an
    // honest second source gives the right answer.
    let mut c = fx.client_at(0);
    c.add_source(Evil::boxed(fx.source(), Trick::WrongFilterAt(20)));
    c.add_source(Box::new(fx.source()));
    c.sync_with(fx.options());
    let filters = c.filters(18, 5).unwrap();
    assert_eq!(filters.len(), 5);
    let dropped = c.sources();
    assert_eq!(
        dropped[0].1, None,
        "the first source only knows the genesis block"
    );
    assert!(
        dropped[1].1.as_deref().unwrap().contains("filter_hash"),
        "{dropped:?}"
    );
    assert_eq!(dropped[2].1, None);
    // With only the liar there is no answer, never a wrong one.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Evil::boxed(fx.source(), Trick::WrongFilterAt(20)));
    c.sync_with(fx.options());
    let e = c.filters(18, 5).unwrap_err();
    assert!(matches!(e, LightError::Unavailable(_)), "{e}");
    assert!(c.sources()[0].1.is_some());
    let e = c.filters(18, 5).unwrap_err();
    assert!(e.to_string().contains("no source is left"), "{e}");
}

#[test]
fn filters_find_the_blocks_that_concern_a_wallet() {
    let fx = fixture();
    let mut c = fx.client();
    // Bob is paid in block 11 and becomes the owner of a name in block 20.
    let mut bob = WatchSet::new();
    bob.add_commitment(fx.bob);
    assert_eq!(
        c.scan(&bob, 0, TIP).unwrap(),
        vec![COMMIT_HEIGHT, TRANSFER_HEIGHT]
    );
    // The name: registered in block 14, transferred in block 20.
    let mut name = WatchSet::new();
    name.add_name(NAME);
    assert_eq!(
        c.scan(&name, 0, TIP).unwrap(),
        vec![REGISTER_HEIGHT, TRANSFER_HEIGHT]
    );
    // The targets of the name are elements of the blocks that set them.
    let mut targets = WatchSet::new();
    targets.add_commitment(TARGET_1);
    assert_eq!(c.scan(&targets, 0, TIP).unwrap(), vec![REGISTER_HEIGHT]);
    targets.add_commitment(TARGET_2);
    assert_eq!(
        c.scan(&targets, 0, TIP).unwrap(),
        vec![REGISTER_HEIGHT, TRANSFER_HEIGHT]
    );
    // Alice: owns the commitment output of block 11, spends it in block 14
    // (which also makes her the owner of the name), spends that in block 20.
    let mut alice = WatchSet::new();
    alice.add_commitment(fx.alice);
    assert_eq!(
        c.scan(&alice, 0, TIP).unwrap(),
        vec![COMMIT_HEIGHT, REGISTER_HEIGHT, TRANSFER_HEIGHT]
    );
    // The miner is paid a reward in block 5, among others, and spends it in
    // block 11.
    let mut miner = WatchSet::new();
    miner.add_commitment(fx.miner);
    let hits = c.scan(&miner, 0, 12).unwrap();
    assert!(
        hits.contains(&5) && hits.contains(&COMMIT_HEIGHT),
        "{hits:?}"
    );
    assert!(!hits.contains(&0) && !hits.contains(&12), "{hits:?}");
    // Something nobody used matches nothing; a range can be a single block.
    let mut nobody = WatchSet::new();
    nobody.add_commitment([0x99; 32]).add_name(b"nobody");
    assert_eq!(c.scan(&nobody, 0, TIP).unwrap(), Vec::<u64>::new());
    assert_eq!(c.scan(&bob, 11, 11).unwrap(), vec![11]);
    assert_eq!(c.scan(&bob, 12, 19).unwrap(), Vec::<u64>::new());
    // Heights the client has not verified cannot be scanned.
    let e = c.scan(&bob, 90, TIP + 1).unwrap_err();
    assert!(matches!(e, LightError::Request(_)), "{e}");

    // The block behind a match, checked against its header.
    let block = c.block(COMMIT_HEIGHT).unwrap();
    assert_eq!(block.header, fx.headers()[COMMIT_HEIGHT as usize]);
    assert_eq!(block.txs, vec![fx.commit.clone()]);
    assert_eq!(
        block.txs[0].outputs[1],
        TxOut::Pay {
            value: COIN,
            commitment: fx.bob
        }
    );
}

#[test]
fn a_forged_inclusion_proof_is_rejected() {
    let fx = fixture();
    let headers = fx.headers();
    let src = fx.source();
    let header = &headers[COMMIT_HEIGHT as usize];
    let good = src.tx_proof(&fx.commit.txid()).unwrap();
    let included = verify_tx_inclusion(header, &good, Some(&fx.commit.txid())).unwrap();
    assert_eq!(included.tx, fx.commit);
    assert_eq!((included.height, included.index), (COMMIT_HEIGHT, 0));
    assert!(included.witness_proven);
    assert_eq!(verify_tx_inclusion(header, &good, None).unwrap(), included);
    let fails = |p: &TxProof| {
        let e = verify_tx_inclusion(header, p, Some(&fx.commit.txid())).unwrap_err();
        assert!(e.is_fault(), "{e}");
        e.to_string()
    };

    // Another transaction under the proof of this one.
    let mut p = good.clone();
    p.tx = fx.register.to_bytes();
    assert!(verify_tx_inclusion(header, &p, None).is_err());
    assert!(fails(&p).contains("another transaction"));
    // The transaction with one output value changed (so another txid).
    let mut tampered = fx.commit.clone();
    tampered.outputs[1] = TxOut::Pay {
        value: 1000 * COIN,
        commitment: fx.bob,
    };
    let mut p = good.clone();
    p.tx = tampered.to_bytes();
    assert!(
        verify_tx_inclusion(header, &p, None)
            .unwrap_err()
            .to_string()
            .contains("tx_root")
    );
    // A proof whose shape was changed.
    let mut p = good.clone();
    p.proof.leaf_count = 2;
    assert!(fails(&p).contains("tx_root"));
    let mut p = good.clone();
    p.proof.index = 1;
    assert!(fails(&p).contains("tx_root"));
    let mut p = good.clone();
    p.proof.siblings.push([0x33; 32]);
    assert!(fails(&p).contains("tx_root"));
    // Bytes that are no transaction; a transaction with trailing bytes.
    let mut p = good.clone();
    p.tx = vec![1, 2, 3];
    assert!(fails(&p).contains("transaction proof"));
    let mut p = good.clone();
    p.tx.push(0);
    assert!(fails(&p).contains("trailing bytes"));

    // The witnesses are not covered by the txid: a transaction served with
    // another signature has the same txid and the same tx_root proof. Only
    // the witness proof tells them apart.
    let mut resigned = fx.commit.clone();
    resigned.witnesses[0].auths[0].ml_sig[0] ^= 1;
    assert_eq!(resigned.txid(), fx.commit.txid());
    assert_ne!(resigned.wtxid(), fx.commit.wtxid());
    let mut p = good.clone();
    p.tx = resigned.to_bytes();
    assert!(fails(&p).contains("witness_root"));
    p.witness = None;
    let unproven = verify_tx_inclusion(header, &p, Some(&fx.commit.txid())).unwrap();
    assert!(
        !unproven.witness_proven,
        "the witnesses are then only a claim"
    );
    assert_eq!(unproven.txid, fx.commit.txid());
    // A witness proof for another position.
    let mut p = good.clone();
    p.witness.as_mut().unwrap().index = 1;
    assert!(fails(&p).contains("witness_root"));

    // Through the client: a source that answers with the proof of another
    // transaction is dropped.
    let mut c = fx.client_at(0);
    c.add_source(Evil::boxed(fx.source(), Trick::ProofOf(fx.register.txid())));
    c.add_source(Box::new(fx.source()));
    c.sync_with(fx.options());
    let tx = c.transaction(&fx.commit.txid()).unwrap();
    assert_eq!(tx.tx, fx.commit);
    assert!(
        c.sources()[1]
            .1
            .as_deref()
            .unwrap()
            .contains("another transaction")
    );
    // A transaction that does not exist cannot be proven by anyone.
    let e = c.transaction(&[0x5a; 32]).unwrap_err();
    assert!(matches!(e, LightError::Unavailable(_)), "{e}");
}

#[test]
fn an_inclusion_proof_for_a_different_block_is_rejected() {
    let fx = fixture();
    let headers = fx.headers();
    let src = fx.source();
    let commit = src.tx_proof(&fx.commit.txid()).unwrap();
    let register = src.tx_proof(&fx.register.txid()).unwrap();
    assert_eq!(
        (commit.height, register.height),
        (COMMIT_HEIGHT, REGISTER_HEIGHT)
    );
    // Each proof holds against its own block's header only.
    for (proof, own) in [(&commit, COMMIT_HEIGHT), (&register, REGISTER_HEIGHT)] {
        for h in [0u64, 10, 11, 12, 14, 20, TIP] {
            let result = verify_tx_inclusion(&headers[h as usize], proof, None);
            assert_eq!(
                result.is_ok(),
                h == own,
                "proof of block {own} against block {h}"
            );
            // Relabelling the proof does not help: the root is another.
            let mut relabelled = proof.clone();
            relabelled.height = h;
            let result = verify_tx_inclusion(&headers[h as usize], &relabelled, None);
            assert_eq!(result.is_ok(), h == own, "relabelled {own} -> {h}");
            if h != own {
                let e = result.unwrap_err().to_string();
                assert!(e.contains("tx_root"), "{e}");
            }
        }
    }
    // Empty blocks (and the genesis block) contain no transaction at all.
    let e = verify_tx_inclusion(&headers[12], &commit, None).unwrap_err();
    assert!(e.to_string().contains("another height"), "{e}");

    // The same for whole blocks: a block is the block of one header only.
    let block = src.block(COMMIT_HEIGHT).unwrap();
    assert!(verify_block(&headers[COMMIT_HEIGHT as usize], &block).is_ok());
    let e = verify_block(&headers[12], &block).unwrap_err();
    assert!(e.to_string().contains("another block was served"), "{e}");
    // A block whose body was changed under the right header.
    let mut b = fx.node.block(COMMIT_HEIGHT).unwrap().clone();
    b.txs.clear();
    let e = verify_block(&headers[COMMIT_HEIGHT as usize], &b.to_bytes()).unwrap_err();
    assert!(e.to_string().contains("commitments do not match"), "{e}");
    let mut b = fx.node.block(COMMIT_HEIGHT).unwrap().clone();
    b.txs[0].witnesses[0].auths[0].slh_sig[5] ^= 1;
    let e = verify_block(&headers[COMMIT_HEIGHT as usize], &b.to_bytes()).unwrap_err();
    assert!(e.to_string().contains("commitments do not match"), "{e}");

    // Through the client.
    let mut c = fx.client_at(0);
    c.add_source(Evil::boxed(fx.source(), Trick::BlockOf(REGISTER_HEIGHT)));
    c.add_source(Box::new(fx.source()));
    c.sync_with(fx.options());
    assert_eq!(c.block(COMMIT_HEIGHT).unwrap().txs, vec![fx.commit.clone()]);
    assert!(
        c.sources()[1]
            .1
            .as_deref()
            .unwrap()
            .contains("another block")
    );
    // Without proofs the client falls back to the block, and says the
    // witnesses are proven (the block's witness_root was checked).
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Evil::boxed(fx.source(), Trick::NoProofs));
    c.sync_with(fx.options());
    assert!(c.transaction(&fx.commit.txid()).is_err());
    let tx = c.transaction_at(COMMIT_HEIGHT, &fx.commit.txid()).unwrap();
    assert!(tx.witness_proven);
    assert_eq!(tx.tx, fx.commit);
    assert!(c.transaction_at(12, &fx.commit.txid()).is_err());
}

#[test]
fn payouts_are_checked_against_the_payout_digest() {
    let fx = fixture();
    let headers = fx.headers();
    let src = fx.source();
    let served = src.payouts(5).unwrap();
    assert_eq!(served.len(), 1);
    assert_eq!(served[0].owner, fx.miner);
    let verified = verify_payouts(&headers[5], &served).unwrap();
    // The outpoint is the one consensus gives the reward: the one the
    // commit transaction spends.
    assert_eq!(verified[0].0, fx.commit.inputs[0]);
    assert_eq!(verified[0].1, served[0]);
    assert_eq!(verify_payouts(&headers[4], &[]).unwrap(), vec![]);
    // Another value, another owner, another block, one more, none.
    let mut more = served.clone();
    more[0].value += 1;
    assert!(verify_payouts(&headers[5], &more).is_err());
    let mut other = served.clone();
    other[0].owner = fx.bob;
    assert!(verify_payouts(&headers[5], &other).is_err());
    assert!(verify_payouts(&headers[6], &served).is_err());
    assert!(verify_payouts(&headers[5], &[served[0], served[0]]).is_err());
    assert!(verify_payouts(&headers[5], &[]).is_err());

    let mut c = fx.client_at(0);
    c.add_source(Evil::boxed(
        fx.source(),
        Trick::Payouts(vec![Payout {
            owner: fx.bob,
            value: 1_000_000 * COIN,
        }]),
    ));
    c.add_source(Box::new(fx.source()));
    c.sync_with(fx.options());
    assert_eq!(c.payouts(5).unwrap(), verified);
    assert!(
        c.sources()[1]
            .1
            .as_deref()
            .unwrap()
            .contains("payout_digest")
    );
    assert!(matches!(c.payouts(TIP + 1), Err(LightError::Request(_))));
}

// ---------------------------------------------------------------------------
// MMR proofs
// ---------------------------------------------------------------------------

#[test]
fn an_mmr_proof_with_altered_work_is_rejected() {
    let fx = fixture();
    let headers = fx.headers();
    let src = fx.source();
    let tip = &headers[TIP as usize];
    let h = &headers[37];
    let good = src.mmr_proof(37, TIP).unwrap();
    assert!(header_in_chain(h, tip, &good));
    // The proof also yields the work before the block and the total, both
    // committed by the tip's MMR root.
    let leaf = MmrNode::leaf(&h.hash(), h.difficulty);
    assert_eq!(
        qubiqoin_core::mmr::verify_work(&tip.mmr_root, &leaf, &good),
        Some((37 * DIFFICULTY, 100 * DIFFICULTY))
    );
    // Any altered work value, in a sibling or in a peak, breaks it.
    for i in 0..good.siblings.len() {
        for delta in [1u128, 1000] {
            let mut p = good.clone();
            p.siblings[i].work += delta;
            assert!(!header_in_chain(h, tip, &p), "sibling {i}");
            let mut p = good.clone();
            p.siblings[i].work -= 1;
            assert!(!header_in_chain(h, tip, &p), "sibling {i}");
        }
    }
    for i in 0..good.peaks.len() {
        if i == good.peak_index as usize {
            continue;
        }
        let mut p = good.clone();
        p.peaks[i].work += 1;
        assert!(!header_in_chain(h, tip, &p), "peak {i}");
        let mut p = good.clone();
        p.peaks[i].work = u128::MAX;
        assert!(!header_in_chain(h, tip, &p), "peak {i}");
    }
    // The header with another difficulty than the one in the MMR.
    let mut heavier = h.clone();
    heavier.difficulty += 1;
    assert!(!header_in_chain(&heavier, tip, &good));
    // The proof for another block, another tip, or a block that is not
    // before the tip.
    assert!(!header_in_chain(&headers[38], tip, &good));
    assert!(!header_in_chain(h, &headers[99], &good));
    assert!(!header_in_chain(tip, tip, &good));
    // A block of another branch is not in this chain.
    let mut fork = fx.node.fork_at(30);
    fork.mine_empty(fx.bob, 10);
    let stranger = fork.chain.headers[37].clone();
    assert!(!header_in_chain(&stranger, tip, &good));

    // In a sampled proof: the altered work is caught, and so is a proof
    // that claims the largest possible work (sums saturate, nothing wraps).
    for (trick, seed) in [(Trick::AlteredMmrWork, 1u64), (Trick::HugeMmrWork, 2)] {
        let evil = Evil {
            inner: fx.source(),
            trick,
        };
        let heights = request_heights(&fx.params, TIP, seed);
        let proof = evil.flyclient(&heights).unwrap();
        let e = verify_flyclient(
            &fx.params,
            &fx.params.genesis_hash(),
            fx.pow(),
            &proof,
            &heights,
            fx.now,
        )
        .unwrap_err();
        assert!(e.to_string().contains("is not in the tip's MMR"), "{e}");
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Box::new(evil));
        let r = c.sync_with(fx.options());
        assert!(dropped(&r.sources[0].1).contains("MMR"), "{r:?}");
        assert_eq!(c.verified_work(), DIFFICULTY);
    }
    // The honest proof gives exactly the work of the chain.
    let heights = request_heights(&fx.params, TIP, 9);
    let proof = src.build_flyclient(&heights).unwrap();
    let claim = verify_flyclient(
        &fx.params,
        &fx.params.genesis_hash(),
        fx.pow(),
        &proof,
        &heights,
        fx.now,
    )
    .unwrap();
    assert_eq!(claim.total_work, fx.work_at(TIP));
    assert_eq!((claim.tip_height, claim.tip_hash), (TIP, tip.hash()));
    // Serialized proofs round-trip.
    let json = serde_json::to_string(&proof).unwrap();
    assert_eq!(serde_json::from_str::<FlyProof>(&json).unwrap(), proof);
}

// ---------------------------------------------------------------------------
// L-5: pending transactions
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-5: "payments to the wallet waiting in
/// the mempool were shown without any check". A pending transaction is
/// shown only if it is well formed and its signatures verify on this device
/// against outputs proven to be on the verified chain.
#[test]
fn l5_a_pending_transaction_is_accepted_only_if_it_verifies() {
    let fx = fixture();
    // The wallet is at block 10; the commit transaction (which pays bob) is
    // still in the mempool. It spends the miner's reward of block 5.
    let mut c = fx.client_at(10);
    let raw = fx.commit.to_bytes();
    let txid = fx.commit.txid();
    let mtp = c.chain().mtp_at(10).unwrap();
    let payouts = c.payouts(5).unwrap();
    let (outpoint, payout) = payouts
        .iter()
        .find(|(o, _)| *o == fx.commit.inputs[0])
        .expect("the spent reward is a payout of block 5");
    let spent = vec![ProvenOutput::from_payout(5, *outpoint, payout)];

    let (tx, effects) = check_pending_tx(&fx.params, 10, mtp, &raw, &txid, &spent).unwrap();
    assert_eq!(tx, fx.commit);
    assert_eq!(effects.fee, FEE);
    assert_eq!(effects.txid, txid);

    let refused = |raw: &[u8], txid: &Hash32, spent: &[ProvenOutput], tip: u64| -> String {
        let e = check_pending_tx(&fx.params, tip, mtp, raw, txid, spent).unwrap_err();
        assert!(e.is_fault(), "{e}");
        e.to_string()
    };
    // A signature that does not verify: either half of the pair.
    for corrupt in [0usize, 1] {
        let mut bad = fx.commit.clone();
        let auth = &mut bad.witnesses[0].auths[0];
        if corrupt == 0 {
            auth.ml_sig[100] ^= 1;
        } else {
            auth.slh_sig[100] ^= 1;
        }
        assert!(refused(&bad.to_bytes(), &txid, &spent, 10).contains("invalid authorization"));
    }
    // No witness at all, or not a transaction.
    let mut bare = fx.commit.clone();
    bare.witnesses.clear();
    assert!(refused(&bare.to_bytes(), &txid, &spent, 10).contains("pending transaction"));
    assert!(refused(&raw[..raw.len() - 1], &txid, &spent, 10).contains("pending transaction"));
    assert!(refused(&[], &txid, &spent, 10).contains("pending transaction"));
    // Another transaction than the one asked about.
    assert!(refused(&fx.register.to_bytes(), &txid, &spent, 10).contains("another transaction"));
    // An output changed after signing (so another txid, and no signature
    // for it).
    let mut richer = fx.commit.clone();
    richer.outputs[1] = TxOut::Pay {
        value: 2 * COIN,
        commitment: fx.bob,
    };
    assert!(refused(&richer.to_bytes(), &richer.txid(), &spent, 10).contains("transaction"));
    // An input that was not proven to exist, or was "proven" with another
    // value or another owner than the chain gives it.
    assert!(refused(&raw, &txid, &[], 10).contains("was not proven"));
    let mut inflated = spent.clone();
    if let TxOut::Pay { value, .. } = &mut inflated[0].output {
        *value += COIN;
    }
    assert!(refused(&raw, &txid, &inflated, 10).contains("invalid authorization"));
    let mut stolen = spent.clone();
    if let TxOut::Pay { commitment, .. } = &mut stolen[0].output {
        *commitment = fx.bob;
    }
    assert!(refused(&raw, &txid, &stolen, 10).contains("does not match the spent output"));
    // A reward that is not mature yet at the next block.
    assert!(refused(&raw, &txid, &spent, 5).contains("not mature"));

    // A transaction signed for another network does not verify there (at a
    // height where testnet's longer reward maturity is not what stops it).
    let testnet = qubiqoin_core::Network::Testnet.params();
    let e = check_pending_tx(&testnet, 100, mtp, &raw, &txid, &spent).unwrap_err();
    assert!(e.to_string().contains("invalid authorization"), "{e}");

    // Outputs of confirmed transactions are proven by inclusion: the
    // registration, as it waited in the mempool at block 13.
    let mut c = fx.client_at(13);
    let commit = c.transaction(&fx.commit.txid()).unwrap();
    let spent = vec![ProvenOutput::from_tx(&commit, 0).unwrap()];
    assert_eq!(ProvenOutput::from_tx(&commit, 9), None);
    let mtp = c.chain().mtp_at(13).unwrap();
    let (_, effects) = check_pending_tx(
        &fx.params,
        13,
        mtp,
        &fx.register.to_bytes(),
        &fx.register.txid(),
        &spent,
    )
    .unwrap();
    assert_eq!(effects.fee, COIN + FEE, "the name fee and the fee");
    assert!(effects.name_change.is_some());
    // One block earlier the commitment is too young for the registration.
    let e = check_pending_tx(
        &fx.params,
        11,
        mtp,
        &fx.register.to_bytes(),
        &fx.register.txid(),
        &spent,
    )
    .unwrap_err();
    assert!(e.to_string().contains("too young"), "{e}");
    // The same check on a confirmed transaction.
    let included = c.transaction(&fx.commit.txid()).unwrap();
    assert!(included.witness_proven);
    let payouts = c.payouts(5).unwrap();
    let proven = ProvenOutput::from_payout(5, payouts[0].0, &payouts[0].1);
    let fx_commit = verify::verify_signatures(
        &fx.params,
        included.height,
        c.chain().mtp_at(included.height - 1).unwrap(),
        &included.tx,
        &[proven],
        &[],
    )
    .unwrap();
    assert_eq!(fx_commit.fee, FEE);
}

// ---------------------------------------------------------------------------
// L-6: malformed answers
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-6: "a malformed note-tree frontier
/// from a node could make the wallet stop with an error at every sync".
/// QUBIQOIN has no frontier; the same must hold for everything a node
/// serves: a malformed answer is an error for that answer, the source is
/// dropped, and the client carries on with the others.
#[test]
fn l6_malformed_answers_do_not_stop_the_client() {
    let fx = fixture();
    // Each liar is asked before the honest source, every time.
    for (trick, reason) in [
        (Trick::GarbageBlocks, "block 11"),
        (Trick::OversizedFilters, "larger than any block's filter"),
        (Trick::ExtraFilters, "more filters than were asked for"),
        (Trick::ExtraHeaders, "more headers than were asked for"),
        (Trick::HugeMmrWork, "MMR"),
        (Trick::CorruptHeaderAt(1), "header 1"),
        (Trick::Payouts(vec![]), "payout_digest"),
        (Trick::ProofOf(fx.register.txid()), "another transaction"),
    ] {
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Evil::boxed(fx.source(), trick));
        c.add_source(Box::new(fx.source()));
        // Every run completes, and ends on the honest chain.
        for round in 0..3 {
            let r = c.sync_with(fx.options());
            assert_eq!(r.tip_height, TIP, "{reason}, round {round}: {r:?}");
            assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
        }
        // Everything a wallet asks for arrives, verified, although the
        // first source answers with rubbish.
        assert_eq!(c.block(COMMIT_HEIGHT).unwrap().txs.len(), 1);
        assert_eq!(c.filters(0, 101).unwrap().len(), 101);
        assert_eq!(c.payouts(5).unwrap().len(), 1);
        assert_eq!(
            c.transaction(&fx.commit.txid()).unwrap().height,
            COMMIT_HEIGHT
        );
        assert_eq!(c.verified_work(), fx.work_at(TIP));
        let status = c.sources();
        let why = status[0].1.as_deref().unwrap_or("the liar was not dropped");
        assert!(why.contains(reason), "{reason}: {why}");
        assert_eq!(status[1].1, None, "the honest source is still in use");
    }

    // Sampled proofs of every wrong shape are errors, never panics.
    let heights = request_heights(&fx.params, TIP, 5);
    let good = fx.source().build_flyclient(&heights).unwrap();
    let check = |p: &FlyProof| {
        verify_flyclient(
            &fx.params,
            &fx.params.genesis_hash(),
            fx.pow(),
            p,
            &heights,
            fx.now,
        )
    };
    assert!(check(&good).is_ok());
    let mut mangled: Vec<FlyProof> = Vec::new();
    for (leaves, leaf_index, peak_index, n) in [
        (0u64, 0u64, 0u32, 0usize),
        (u64::MAX, u64::MAX, u32::MAX, 64),
        (1 << 63, 3, 63, 65),
        (TIP, 3, 0, 1),
        (TIP + 1, 3, 0, 6),
    ] {
        let mut p = good.clone();
        let node = MmrNode {
            hash: [9; 32],
            work: u128::MAX,
        };
        p.samples[1].proof = MmrProof {
            leaves,
            leaf_index,
            siblings: vec![node; n],
            peaks: vec![node; n],
            peak_index,
        };
        mangled.push(p);
    }
    let mut p = good.clone();
    p.recent.clear();
    mangled.push(p);
    let mut p = good.clone();
    p.recent.reverse();
    mangled.push(p);
    let mut p = good.clone();
    p.samples.clear();
    mangled.push(p);
    let mut p = good.clone();
    p.samples.swap(0, 1);
    p.samples[0].header.height = 0;
    mangled.push(p);
    let mut p = good.clone();
    p.tip.height = u64::MAX;
    mangled.push(p);
    let mut p = good.clone();
    p.tip.difficulty = 0;
    mangled.push(p);
    for (i, p) in mangled.iter().enumerate() {
        let e = check(p).unwrap_err();
        assert!(e.is_fault(), "{i}: {e}");
    }
}

// ---------------------------------------------------------------------------
// L-7: bounds
// ---------------------------------------------------------------------------

/// Regression for upstream finding L-7: "a few node responses were read
/// without a size limit, a witness response's shape was not checked, and
/// work sums in proofs could wrap around".
#[test]
fn l7_answers_are_bounded_and_work_sums_do_not_wrap() {
    let fx = fixture();
    // More items than were asked for. (The sample is for a height the seed
    // of the fixture's options does not draw.)
    let asked = request_heights(&fx.params, TIP, 7);
    let unasked = (1..TIP).find(|h| !asked.contains(h)).unwrap();
    for (trick, wanted) in [
        (Trick::ExtraHeaders, "more headers than were asked for"),
        (Trick::ExtraRecent(65), "too many recent headers"),
        (Trick::UnrequestedSample(unasked), "unrequested sample"),
    ] {
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Evil::boxed(fx.source(), trick));
        let r = c.sync_with(fx.options());
        assert!(dropped(&r.sources[0].1).contains(wanted), "{r:?}");
        assert_eq!(c.chain().height(), 0);
    }
    // A few recent headers more than the window needs are allowed (the
    // node's tip may have moved); the bound is 64.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Evil::boxed(fx.source_at(TIP), Trick::ExtraRecent(5)));
    assert_eq!(c.sync_with(fx.options()).tip_height, TIP);

    // The client never asks for more than the API serves in one answer.
    assert_eq!(MAX_HEADERS_PER_REQUEST, 2000);
    assert_eq!(MAX_FILTERS_PER_REQUEST, 500);
    let mut c = fx.client();
    let e = c.filters(0, 10_000).unwrap_err();
    assert_eq!(
        e,
        LightError::Request("height 101 is not on the verified chain".into()),
        "a request for 10,000 filters is one for 500"
    );
    assert_eq!(c.filters(0, 101).unwrap().len(), 101);

    // Sizes: a filter above any block's filter size, a block above the
    // block size limit and an inclusion proof with more siblings than any
    // block's tree are refused by their size alone.
    let header = &fx.headers()[COMMIT_HEIGHT as usize];
    let e = verify_filter(header, &vec![0u8; MAX_FILTER_BYTES + 1]).unwrap_err();
    assert!(
        e.to_string().contains("larger than any block's filter"),
        "{e}"
    );
    let e = verify_block(header, &vec![0u8; (4 << 20) + 1]).unwrap_err();
    assert!(e.to_string().contains("block too large"), "{e}");
    let mut p = fx.source().tx_proof(&fx.commit.txid()).unwrap();
    p.proof.siblings = vec![[0; 32]; 18];
    assert!(verify_tx_inclusion(header, &p, None).is_err());
    p.proof.leaf_count = u64::MAX;
    assert!(verify_tx_inclusion(header, &p, None).is_err());
    let many = vec![
        Payout {
            owner: fx.miner,
            value: 1
        };
        65
    ];
    assert!(verify_payouts(header, &many).is_err());

    // Work sums: a proof whose nodes claim 2^128 - 1 each is rejected, and
    // the sum saturates on the way instead of wrapping to a small number.
    let src = fx.source();
    let tip = &fx.headers()[TIP as usize];
    let h = &fx.headers()[37];
    let mut p = src.mmr_proof(37, TIP).unwrap();
    for n in p.siblings.iter_mut().chain(p.peaks.iter_mut()) {
        n.work = u128::MAX;
    }
    assert!(!header_in_chain(h, tip, &p));
    let big = MmrNode::parent(
        &MmrNode::leaf(&[1; 32], u128::MAX),
        &MmrNode::leaf(&[2; 32], u128::MAX),
    );
    assert_eq!(big.work, u128::MAX);
}

// ---------------------------------------------------------------------------
// Several sources
// ---------------------------------------------------------------------------

#[test]
fn sources_are_cross_checked_and_a_lying_one_is_dropped_locally() {
    let fx = fixture();
    let unworked = fake_chain(
        &fx.params,
        fx.pow(),
        &fx.headers()[..=60],
        80,
        Fake::Unworked,
    );
    let mut lighter = fx.node.fork_at(80);
    lighter.mine_empty(fx.bob, 3);

    let mut c = LightClient::new(fx.params.clone()).unwrap();
    // The liar comes first and claims the most work.
    c.add_source(Box::new(MemorySource::from_headers("liar", &unworked)));
    c.add_source(Box::new(fx.source_at(50)));
    c.add_source(Box::new(lighter.source("lighter")));
    c.add_source(Box::new(fx.source()));
    c.add_source(Box::new(fx.node.source("second honest")));
    let r = c.sync_with(fx.options());
    assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
    assert_eq!(r.verified_work, fx.work_at(TIP));
    let labels: Vec<&str> = r.sources.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        labels,
        ["liar", "honest@50", "lighter", "honest", "second honest"]
    );
    assert!(matches!(r.sources[0].1, SourceOutcome::Dropped(_)));
    assert_eq!(r.sources[1].1, SourceOutcome::Behind);
    assert_eq!(
        r.sources[2].1,
        SourceOutcome::LighterFork {
            work: fx.work_at(83),
            verified: false
        }
    );
    // The two honest sources: one was followed, the other agrees.
    let honest: Vec<&SourceOutcome> = vec![&r.sources[3].1, &r.sources[4].1];
    assert!(
        honest.contains(&&SourceOutcome::Adopted { headers: 100 }),
        "{r:?}"
    );
    assert!(honest.contains(&&SourceOutcome::Agrees), "{r:?}");
    assert_eq!(r.agreeing(), 2);

    // The next run: the liar is not asked again, the others are judged
    // against the verified chain.
    let r = c.sync_with(fx.options());
    assert!(!r.changed);
    assert!(matches!(r.sources[0].1, SourceOutcome::Dropped(_)));
    assert_eq!(r.sources[1].1, SourceOutcome::Behind);
    assert_eq!(r.sources[3].1, SourceOutcome::Agrees);
    assert_eq!(r.sources[4].1, SourceOutcome::Agrees);
    assert_eq!(r.agreeing(), 2);
    let status = c.sources();
    assert!(status[0].1.is_some());
    assert!(status[1..].iter().all(|(_, dropped)| dropped.is_none()));

    // The order of the sources does not change the result.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Box::new(fx.source()));
    c.add_source(Box::new(lighter.source("lighter")));
    c.add_source(Box::new(MemorySource::from_headers("liar", &unworked)));
    for opts in [fx.options().without_precheck(), fx.options()] {
        let r = c.sync_with(opts);
        assert_eq!(r.tip_hash, fx.node.chain.tip().hash());
        assert!(matches!(r.sources[2].1, SourceOutcome::Dropped(_)), "{r:?}");
    }

    // A source of another network is dropped at once.
    let other = qubiqoin_light::memory::MemoryNode::new(qubiqoin_core::Network::Testnet);
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    c.add_source(Box::new(other.source("testnet")));
    let r = c.sync_with(fx.options());
    assert!(
        dropped(&r.sources[0].1).contains("another network"),
        "{r:?}"
    );
    // No source at all is not an error: there is just nothing new.
    let mut c = LightClient::new(fx.params.clone()).unwrap();
    let r = c.sync_with(fx.options());
    assert!(!r.changed && r.sources.is_empty());
    assert!(matches!(c.block(0), Err(LightError::Unavailable(_))));
}

// ---------------------------------------------------------------------------
// Checkpoints
// ---------------------------------------------------------------------------

#[test]
fn there_is_no_checkpoint_at_launch_and_the_rules_hold_when_one_is_set() {
    let fx = fixture();
    let headers = fx.headers();
    for network in qubiqoin_core::Network::ALL {
        assert!(network.params().checkpoint.is_none(), "{network:?}");
    }

    // A release that vouches for block 60 of the honest chain.
    let cp = with_checkpoint(&fx.params, &headers[60], DIFFICULTY, fx.work_at(60));
    // From genesis: the chain must pass through the checkpoint.
    let mut c = LightClient::new(cp.clone()).unwrap();
    c.add_source(Box::new(fx.source()));
    let r = c.sync_with(fx.options());
    assert_eq!(r.tip_height, TIP, "{r:?}");
    // Another chain, however valid, does not: a fork that leaves before the
    // checkpoint is refused at the checkpoint height.
    let mut fork = fx.node.fork_at(40);
    fork.mine_empty(fx.bob, 70);
    for precheck in [true, false] {
        let mut c = LightClient::new(cp.clone()).unwrap();
        c.add_source(Box::new(fork.source("fork")));
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let r = c.sync_with(opts);
        assert!(dropped(&r.sources[0].1).contains("checkpoint"), "{r:?}");
        assert!(c.chain().height() < 60);
    }
    // A chain that ends before the checkpoint proves nothing about it.
    let mut c = LightClient::new(cp.clone()).unwrap();
    c.add_source(Box::new(fx.source_at(60)));
    let r = c.sync_with(fx.options());
    assert!(
        dropped(&r.sources[0].1).contains("ends before this release's checkpoint"),
        "{r:?}"
    );

    // Starting at the checkpoint (port of upstream
    // `earlier_headers_must_link_to_the_last_block`).
    let before = &headers[..60];
    let mut chain = HeaderChain::from_checkpoint(cp.clone(), headers[60].clone(), before).unwrap();
    assert_eq!((chain.start_height(), chain.height()), (60, 60));
    assert_eq!(chain.work(), fx.work_at(60));
    assert!(
        chain.header(59).is_none(),
        "headers before the start are not verified ones"
    );
    for h in &headers[61..] {
        chain.append(h, fx.now).unwrap();
    }
    assert_eq!(chain.work(), fx.work_at(TIP));
    assert_eq!(chain.confirmations(60), Some(41));
    assert_eq!(chain.confirmations(59), None);
    // The difficulty and median-time rules use the seeded history.
    assert_eq!(chain.mtp_at(62), Some(headers[57].timestamp));
    // Its state round-trips, the seeded headers included.
    let bytes = state::encode(&chain);
    let back = state::decode(cp.clone(), &bytes, Some(fx.now)).unwrap();
    assert_eq!(back.headers(), chain.headers());
    assert_eq!((back.start_height(), back.work()), (60, fx.work_at(TIP)));
    // Earlier headers that do not link, too few of them, or a block that is
    // not the checkpoint.
    let mut bad = before.to_vec();
    bad[40].nonce ^= 1;
    for (start, earlier) in [
        (headers[60].clone(), bad.as_slice()),
        (headers[60].clone(), &before[1..]),
        (headers[60].clone(), &[][..]),
        (headers[61].clone(), &headers[..61]),
    ] {
        assert!(HeaderChain::from_checkpoint(cp.clone(), start, earlier).is_err());
    }
    // A client that starts there syncs like any other.
    let start = HeaderChain::from_checkpoint(cp.clone(), headers[60].clone(), before).unwrap();
    let mut c = LightClient::with_chain(start);
    c.add_source(Box::new(fx.source()));
    let r = c.sync_with(fx.options());
    assert_eq!(r.sources[0].1, SourceOutcome::Adopted { headers: 40 });
    assert_eq!(c.verified_work(), fx.work_at(TIP));
    // A fake continuation is rejected there too.
    let fake = fake_chain(&fx.params, fx.pow(), &headers[..=70], 60, Fake::Unworked);
    let start = HeaderChain::from_checkpoint(cp.clone(), headers[60].clone(), before).unwrap();
    let mut c = LightClient::with_chain(start);
    c.add_source(Box::new(MemorySource::from_headers("fake", &fake)));
    let r = c.sync_with(fx.options().without_precheck());
    assert!(dropped(&r.sources[0].1).contains("proof of work"), "{r:?}");

    // The difficulty floor: a release whose checkpoint had 32 times the
    // difficulty refuses headers above it with less than a sixteenth.
    let steep = with_checkpoint(&fx.params, &headers[60], DIFFICULTY * 32, fx.work_at(60));
    assert_eq!(steep.checkpoint.unwrap().min_difficulty(), DIFFICULTY * 2);
    for precheck in [true, false] {
        let mut c = LightClient::new(steep.clone()).unwrap();
        c.add_source(Box::new(fx.source()));
        let opts = if precheck {
            fx.options()
        } else {
            fx.options().without_precheck()
        };
        let r = c.sync_with(opts);
        assert!(
            dropped(&r.sources[0].1).contains("far below the checkpoint"),
            "{r:?}"
        );
    }
    // The sampled proof must contain the checkpoint itself.
    let heights: Vec<u64> = request_heights(&cp, TIP, 3);
    assert!(heights.contains(&60) && heights.contains(&0));
    let mut proof = fx.source().build_flyclient(&heights).unwrap();
    let genesis = cp.genesis_hash();
    assert!(verify_flyclient(&cp, &genesis, fx.pow(), &proof, &heights, fx.now).is_ok());
    proof.samples.retain(|s| s.header.height != 60);
    let e = verify_flyclient(&cp, &genesis, fx.pow(), &proof, &heights, fx.now).unwrap_err();
    assert!(
        e.to_string()
            .contains("did not prove this release's checkpoint"),
        "{e}"
    );
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

fn record_outpoint(tx: &Transaction) -> OutPoint {
    OutPoint {
        txid: tx.txid(),
        index: 0,
    }
}

/// The record of the fixture's name after its registration in block 14.
fn registered_record(fx: &Fixture) -> VerifiedRecord {
    VerifiedRecord {
        outpoint: record_outpoint(&fx.register),
        height: REGISTER_HEIGHT,
        owner: fx.alice,
        target: TARGET_1,
        registered: REGISTER_HEIGHT,
        expiry: EXPIRY,
        expiry_derived: true,
    }
}

/// The record after its transfer to bob in block 20.
fn transferred_record(fx: &Fixture) -> VerifiedRecord {
    VerifiedRecord {
        outpoint: record_outpoint(&fx.transfer),
        height: TRANSFER_HEIGHT,
        owner: fx.bob,
        target: TARGET_2,
        registered: REGISTER_HEIGHT,
        expiry: EXPIRY,
        expiry_derived: true,
    }
}

/// What the name is at height `h`: (state, record, what it resolves to).
fn expected_name(fx: &Fixture, h: u64) -> (NameState, Option<VerifiedRecord>, Option<Hash32>) {
    if h < REGISTER_HEIGHT {
        (NameState::Available, None, None)
    } else if h < TRANSFER_HEIGHT {
        (
            NameState::Active,
            Some(registered_record(fx)),
            Some(TARGET_1),
        )
    } else if h <= EXPIRY {
        (
            NameState::Active,
            Some(transferred_record(fx)),
            Some(TARGET_2),
        )
    } else if h <= LAST_LIVE {
        (NameState::Grace, Some(transferred_record(fx)), None)
    } else {
        (NameState::Available, None, None)
    }
}

/// A name that is registered, then transferred, then expires: the right
/// state at every height, derived from the committed filters alone.
#[test]
fn a_registered_transferred_and_expired_name_resolves_correctly_at_each_height() {
    let fx = fixture();
    let mut c = fx.client();
    for h in 0..=TIP {
        let r = c.resolve_name_at(NAME, h, ResolveMode::Full).unwrap();
        let (state, record, target) = expected_name(fx, h);
        assert_eq!(r.state, state, "height {h}");
        assert_eq!(r.record, record, "height {h}");
        assert_eq!(r.target(), target, "height {h}");
        assert_eq!(r.level, NameLevel::FullScan);
        assert_eq!(r.scanned_from, Some(5), "from the Q-ID open height");
        assert_eq!((r.as_of, r.name.as_slice()), (h, NAME));
    }
    // The boundaries, spelled out.
    assert_eq!(expected_name(fx, 13).0, NameState::Available);
    assert_eq!(expected_name(fx, 14).2, Some(TARGET_1));
    assert_eq!(expected_name(fx, 19).2, Some(TARGET_1));
    assert_eq!(expected_name(fx, 20).2, Some(TARGET_2));
    assert_eq!(expected_name(fx, 74).0, NameState::Active);
    assert_eq!(expected_name(fx, 75).0, NameState::Grace);
    assert_eq!(expected_name(fx, 94).0, NameState::Grace);
    assert_eq!(expected_name(fx, 95).0, NameState::Available);

    // A name nobody registered: only the full scan proves that.
    let r = c.resolve_name(b"nobody", ResolveMode::Full).unwrap();
    assert_eq!(
        (r.state, r.record, r.level),
        (NameState::Available, None, NameLevel::FullScan)
    );
    let r = c.resolve_name(b"nobody", ResolveMode::Current).unwrap();
    assert_eq!(
        (r.state, r.record, r.level, r.scanned_from),
        (NameState::Available, None, NameLevel::AbsenceClaimed, None)
    );
    // Things that are not names, and heights that are not verified.
    for bad in [&b"Alice"[..], b"al", b"a--b", b"alice.q", b""] {
        let e = c.resolve_name(bad, ResolveMode::Full).unwrap_err();
        assert!(matches!(e, LightError::Request(_)), "{e}");
    }
    let e = c
        .resolve_name_at(NAME, TIP + 1, ResolveMode::Full)
        .unwrap_err();
    assert!(matches!(e, LightError::Request(_)), "{e}");
}

/// The same story as a wallet lives it: at each tip it asks its node for
/// the record, proves the record's transaction is in a verified block, and
/// scans the filters since.
#[test]
fn a_served_name_record_is_proven_by_inclusion_and_kept_current_by_filters() {
    let fx = fixture();
    for tip in [10u64, 13, 14, 16, 19, 20, 21, 50, 74, 75, 90, 94, 95, 100] {
        let (state, record, target) = expected_name(fx, tip);
        // The node serves a record while it is live.
        let served = fx.source_at(tip).name(NAME).unwrap();
        assert_eq!(served.is_some(), record.is_some(), "tip {tip}");
        if let (Some(claim), Some(record)) = (served, record) {
            assert_eq!(
                (claim.outpoint, claim.height, claim.registered, claim.expiry),
                (
                    record.outpoint,
                    record.height,
                    record.registered,
                    record.expiry
                )
            );
        }

        let mut c = fx.client_at(tip);
        let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
        assert_eq!(r.state, state, "tip {tip}");
        assert_eq!(r.record, record, "tip {tip}");
        assert_eq!(r.target(), target, "tip {tip}");
        assert_eq!(r.as_of, tip);
        match record {
            Some(rec) => {
                assert_eq!(r.level, NameLevel::CurrentSinceRecord, "tip {tip}");
                assert_eq!(r.scanned_from, Some(rec.height));
            }
            // Without a record the answer is the node's word: it is marked
            // as such, and the full scan is what proves it.
            None => {
                assert_eq!(r.level, NameLevel::AbsenceClaimed, "tip {tip}");
                let full = c.resolve_name(NAME, ResolveMode::Full).unwrap();
                assert_eq!((full.state, full.record), (state, None));
                assert_eq!(full.level, NameLevel::FullScan);
            }
        }
        // The quick mode stops after the inclusion proof and says so.
        let q = c.resolve_name(NAME, ResolveMode::Quick).unwrap();
        assert_eq!((q.state, q.record, q.scanned_from), (state, record, None));
        assert_eq!(
            q.level,
            if record.is_some() {
                NameLevel::RecordIncluded
            } else {
                NameLevel::AbsenceClaimed
            }
        );
        // All three modes agree on a client with an honest node.
        let full = c.resolve_name(NAME, ResolveMode::Full).unwrap();
        assert_eq!((full.state, full.record), (state, record), "tip {tip}");
    }
    // The history of a transferred record is followed back to its
    // registration. Without inclusion proofs that cannot be done, and the
    // expiry would be the node's claim: the answer is then derived from the
    // blocks alone and never rests on the claim (QBQ-W-6).
    for (tip, state) in [(30u64, NameState::Active), (80, NameState::Grace)] {
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Evil::boxed(fx.source_at(tip), Trick::NoProofs));
        c.sync_with(fx.options());
        let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
        assert_eq!(
            (r.state, r.record),
            (state, Some(transferred_record(fx))),
            "tip {tip}"
        );
        assert!(r.record.is_some_and(|x| x.expiry_derived));
        assert_eq!(r.level, NameLevel::FullScan);
        // The quick mode stops at the served record; there the expiry is
        // the node's claim, and the record says so.
        let q = c.resolve_name(NAME, ResolveMode::Quick).unwrap();
        let claimed = VerifiedRecord {
            expiry_derived: false,
            ..transferred_record(fx)
        };
        assert_eq!(
            (q.record, q.level),
            (Some(claimed), NameLevel::RecordIncluded)
        );
        // The full scan gives what the current mode gave.
        let full = c.resolve_name(NAME, ResolveMode::Full).unwrap();
        assert_eq!(full.record, Some(transferred_record(fx)));
    }
}

#[test]
fn stale_and_forged_name_records_do_not_mislead() {
    let fx = fixture();
    let register_claim = NameClaim {
        outpoint: record_outpoint(&fx.register),
        height: REGISTER_HEIGHT,
        registered: REGISTER_HEIGHT,
        expiry: EXPIRY,
    };
    let transfer_claim = NameClaim {
        outpoint: record_outpoint(&fx.transfer),
        height: TRANSFER_HEIGHT,
        registered: REGISTER_HEIGHT,
        expiry: EXPIRY,
    };
    let with_liar = |tip: u64, claim: Option<NameClaim>, honest: bool| {
        let mut c = LightClient::new(fx.params.clone()).unwrap();
        c.add_source(Evil::boxed(fx.source_at(tip), Trick::Name(claim)));
        if honest {
            c.add_source(Box::new(fx.source_at(tip)));
        }
        c.sync_with(fx.options());
        assert_eq!(c.chain().height(), tip);
        c
    };

    // A stale record: the node serves the registration although the name
    // was transferred since. The record is real, so its inclusion proof is
    // good; the filters after it show the transfer.
    let mut c = with_liar(30, Some(register_claim), false);
    let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
    assert_eq!(r.record, Some(transferred_record(fx)));
    assert_eq!(r.target(), Some(TARGET_2));
    assert_eq!(r.level, NameLevel::CurrentSinceRecord);
    assert_eq!(r.scanned_from, Some(REGISTER_HEIGHT));
    // The quick mode cannot know: it reports the level it reached, and at
    // that level the old owner is what was proven.
    let q = c.resolve_name(NAME, ResolveMode::Quick).unwrap();
    assert_eq!(q.level, NameLevel::RecordIncluded);
    assert_eq!(q.record, Some(registered_record(fx)));
    // Long after: the stale record is of a name that has expired.
    let mut c = with_liar(TIP, Some(register_claim), false);
    let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
    assert_eq!((r.state, r.record), (NameState::Available, None));
    assert_eq!(r.level, NameLevel::CurrentSinceRecord);

    // A node that hides the record: the answer is marked as a claim, the
    // full scan finds the name, and a second source is asked.
    let mut c = with_liar(30, None, false);
    let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
    assert_eq!(
        (r.state, r.level),
        (NameState::Available, NameLevel::AbsenceClaimed)
    );
    let full = c.resolve_name(NAME, ResolveMode::Full).unwrap();
    assert_eq!(full.record, Some(transferred_record(fx)));
    let mut c = with_liar(30, None, true);
    let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
    assert_eq!(r.record, Some(transferred_record(fx)));
    assert_eq!(
        c.sources()[0].1,
        None,
        "saying nothing is not provably a lie"
    );

    // Forged records. Each is refused, its source is dropped, and the
    // honest source's record is used; alone, the liar proves nothing.
    let forged: Vec<(NameClaim, &str)> = vec![
        (
            NameClaim {
                outpoint: OutPoint {
                    index: 1,
                    ..transfer_claim.outpoint
                },
                ..transfer_claim
            },
            "not the NAME output",
        ),
        (
            NameClaim {
                outpoint: record_outpoint(&fx.commit),
                height: COMMIT_HEIGHT,
                registered: COMMIT_HEIGHT,
                expiry: COMMIT_HEIGHT + 60,
            },
            "no NAME output for the name",
        ),
        (
            NameClaim {
                height: TRANSFER_HEIGHT + 1,
                ..transfer_claim
            },
            "another block than named",
        ),
        (
            NameClaim {
                outpoint: OutPoint {
                    txid: [0x66; 32],
                    index: 0,
                },
                ..transfer_claim
            },
            "not in the block named",
        ),
        (
            NameClaim {
                expiry: 10_000,
                ..register_claim
            },
            "expiry contradicts",
        ),
        (
            NameClaim {
                registered: REGISTER_HEIGHT - 1,
                ..register_claim
            },
            "expiry contradicts",
        ),
        (
            // A longer life for a transferred record: plausible from its
            // own transaction, refuted by the history behind it.
            NameClaim {
                expiry: EXPIRY + 60,
                ..transfer_claim
            },
            "not what the chain gives",
        ),
    ];
    for (claim, reason) in forged {
        let mut c = with_liar(30, Some(claim), true);
        for mode in [ResolveMode::Quick, ResolveMode::Current] {
            let r = c.resolve_name(NAME, mode).unwrap();
            assert_eq!(r.record, Some(transferred_record(fx)), "{reason}");
            assert_eq!(r.target(), Some(TARGET_2));
        }
        let why = c.sources()[0].1.clone().unwrap_or_default();
        assert!(why.contains(reason), "{reason}: {why:?}");
        assert_eq!(c.sources()[1].1, None);

        let mut c = with_liar(30, Some(claim), false);
        let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
        assert_eq!(
            (r.state, r.record),
            (NameState::Available, None),
            "{reason}"
        );
        assert_eq!(r.level, NameLevel::AbsenceClaimed, "{reason}");
        assert!(c.sources()[0].1.is_some(), "{reason}");
        // The full scan needs no record from anyone. (The liar's headers
        // and filters were honest; with it dropped there is nobody left.)
        let e = c.resolve_name(NAME, ResolveMode::Full).unwrap_err();
        assert!(matches!(e, LightError::Unavailable(_)), "{e}");
    }

    // A record from after the height asked about says nothing about it and
    // is not a lie.
    let mut c = fx.client_at(30);
    let r = c.resolve_name_at(NAME, 16, ResolveMode::Current).unwrap();
    assert_eq!(
        (r.state, r.level),
        (NameState::Available, NameLevel::AbsenceClaimed)
    );
    assert_eq!(c.sources()[0].1, None);
    let r = c.resolve_name_at(NAME, 16, ResolveMode::Full).unwrap();
    assert_eq!(r.record, Some(registered_record(fx)));
}

#[test]
fn options_and_reports() {
    let o = SyncOptions::at(5);
    assert!(o.precheck && o.seed.is_none() && o.now == 5);
    let o = o.without_precheck().with_seed(9);
    assert!(!o.precheck && o.seed == Some(9));
    // Without a fixed seed two runs sample differently and agree anyway.
    let fx = fixture();
    let mut a = LightClient::new(fx.params.clone()).unwrap();
    a.add_source(Box::new(fx.source()));
    let r = a.sync(fx.now);
    assert_eq!(r.tip_height, TIP);
    assert_eq!(a.tip(), fx.node.chain.tip());
}
