//! Independent audit of the light client, 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`).
//!
//! Tests marked `#[ignore = "QBQ-W-n: ..."]` demonstrate a defect: they FAIL
//! on the audited commit and are written to PASS once the defect is fixed.
//! Run them with `-- --ignored`. The other tests confirm a property that was
//! checked and found to hold.
//!
//! The chain is the fixture of the crate's own tests (`tests/common`): the
//! name `alice` is registered at height 14 (expiry 74), handed to bob with
//! an UPDATE at height 20, never renewed, and the tip is at height 100. At
//! the tip the name has expired and is past its grace period.

mod common;

use common::{NAME, REGISTER_HEIGHT, TARGET_1, TARGET_2, TIP, TRANSFER_HEIGHT, fixture};
use qubiqoin_core::Hash32;
use qubiqoin_core::mmr::MmrProof;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::BlockHeader;
use qubiqoin_light::memory::MemorySource;
use qubiqoin_light::{
    FlyProof, LightClient, LightError, NameClaim, NameLevel, NameState, ResolveMode, Result,
    Source, TipClaim, TxProof,
};

/// A server that serves the honest chain and answers a question about the
/// name with a record of its own choosing.
struct Liar {
    inner: MemorySource,
    claim: NameClaim,
    /// Whether it serves inclusion proofs. The HTTP source of
    /// `qubiqoin-client` (the only source a wallet or the daemon has) does
    /// not: the node API has no such route.
    proofs: bool,
}

impl Source for Liar {
    fn label(&self) -> String {
        "liar".into()
    }
    fn tip(&self) -> Result<TipClaim> {
        self.inner.tip()
    }
    fn headers(&self, from: u64, count: u32) -> Result<Vec<BlockHeader>> {
        self.inner.headers(from, count)
    }
    fn flyclient(&self, heights: &[u64]) -> Result<FlyProof> {
        self.inner.flyclient(heights)
    }
    fn mmr_proof(&self, height: u64, tip: u64) -> Result<MmrProof> {
        self.inner.mmr_proof(height, tip)
    }
    fn filters(&self, from: u64, count: u32) -> Result<Vec<Vec<u8>>> {
        self.inner.filters(from, count)
    }
    fn block(&self, height: u64) -> Result<Vec<u8>> {
        self.inner.block(height)
    }
    fn tx_proof(&self, txid: &Hash32) -> Result<TxProof> {
        if self.proofs {
            self.inner.tx_proof(txid)
        } else {
            Err(LightError::Unavailable(
                "this source does not serve inclusion proofs".into(),
            ))
        }
    }
    fn payouts(&self, height: u64) -> Result<Vec<Payout>> {
        self.inner.payouts(height)
    }
    fn name(&self, _name: &[u8]) -> Result<Option<NameClaim>> {
        Ok(Some(self.claim))
    }
}

fn client_over(source: Liar) -> LightClient {
    let f = fixture();
    let tip = source.inner.tip_height();
    let mut c = LightClient::new(f.params.clone()).unwrap();
    c.add_source(Box::new(source));
    let r = c.sync_with(f.options());
    assert_eq!(r.tip_height, tip, "{r:?}");
    c
}

/// The record the UPDATE of height 20 made, with the expiry a server
/// chooses.
fn transfer_record(expiry: u64) -> NameClaim {
    NameClaim {
        outpoint: OutPoint {
            txid: fixture().transfer.txid(),
            index: 0,
        },
        height: TRANSFER_HEIGHT,
        registered: REGISTER_HEIGHT,
        expiry,
    }
}

/// `proven_record` (names.rs) proves that the served record's transaction
/// is in a verified block and then takes `registered` and `expiry` from the
/// server whenever the record's last operation is an UPDATE or a RENEW and
/// no source serves inclusion proofs (`derive_lifetime` then gives up). For
/// an UPDATE the only check is `expiry >= height`. The answer is reported
/// at the level `CurrentSinceRecord`.
///
/// Here the true expiry is 74 and the tip is 100: the name resolves to
/// nothing. The server says 139, which no bound on a plausible expiry could
/// refuse (it is within two periods of the UPDATE).
#[test]
fn an_expired_name_does_not_resolve_because_a_server_says_so() {
    let f = fixture();
    let mut c = client_over(Liar {
        inner: f.source(),
        claim: transfer_record(139),
        proofs: false,
    });
    // A client that cannot establish the expiry may also refuse to answer.
    let Ok(r) = c.resolve_name(NAME, ResolveMode::Current) else {
        return;
    };
    assert!(
        r.target().is_none(),
        "at height {TIP} the name (expiry 74, grace until 94) resolves to {:?} with state {:?} at level {:?}; the record's expiry {} was {}",
        r.target().map(hex::encode),
        r.state,
        r.level,
        r.record.map_or(0, |x| x.expiry),
        if r.record.is_some_and(|x| x.expiry_derived) {
            "derived from the chain"
        } else {
            "the server's claim"
        }
    );
}

/// With a source that serves inclusion proofs the same lie is caught: the
/// lifetime is derived from the chain and the liar is dropped.
#[test]
fn a_claimed_expiry_is_checked_when_inclusion_proofs_are_served() {
    let f = fixture();
    let mut c = client_over(Liar {
        inner: f.source(),
        claim: transfer_record(139),
        proofs: true,
    });
    let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
    assert_eq!(r.state, NameState::Available);
    assert!(r.target().is_none() && r.record.is_none());
    let (_, dropped) = c.sources().into_iter().next().unwrap();
    assert!(dropped.is_some(), "the liar was dropped");
}

/// A server that answers with the record as it was before the name was
/// handed over (the registration of height 14) cannot make the client pay
/// the old target: the committed filters after the record's block show the
/// UPDATE of height 20, and the answer is the record after it.
#[test]
fn a_stale_record_is_superseded_by_the_filter_scan() {
    let f = fixture();
    let stale = NameClaim {
        outpoint: OutPoint {
            txid: f.register.txid(),
            index: 0,
        },
        height: REGISTER_HEIGHT,
        registered: REGISTER_HEIGHT,
        expiry: REGISTER_HEIGHT + 60,
    };
    for proofs in [false, true] {
        let mut c = client_over(Liar {
            inner: f.source_at(30),
            claim: stale,
            proofs,
        });
        let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
        assert_eq!(r.level, NameLevel::CurrentSinceRecord);
        assert_eq!(r.state, NameState::Active);
        assert_eq!(r.target(), Some(TARGET_2), "proofs: {proofs}");
        assert_ne!(r.target(), Some(TARGET_1));
        let rec = r.record.unwrap();
        assert_eq!((rec.height, rec.owner), (TRANSFER_HEIGHT, f.bob));
        // The quick mode stops at the served record and says so.
        let mut c = client_over(Liar {
            inner: f.source_at(30),
            claim: stale,
            proofs,
        });
        let r = c.resolve_name(NAME, ResolveMode::Quick).unwrap();
        assert_eq!(r.level, NameLevel::RecordIncluded);
    }
}

/// A record that is not in the block the server names, or whose outpoint is
/// not the NAME output of the name, drops the server; nothing resolves.
#[test]
fn a_made_up_record_drops_the_server() {
    let f = fixture();
    let cases = [
        // The UPDATE's transaction, said to be in another block.
        NameClaim {
            height: TRANSFER_HEIGHT + 1,
            ..transfer_record(74)
        },
        // The commitment transaction: no NAME output.
        NameClaim {
            outpoint: OutPoint {
                txid: f.commit.txid(),
                index: 0,
            },
            height: common::COMMIT_HEIGHT,
            registered: common::COMMIT_HEIGHT,
            expiry: common::COMMIT_HEIGHT + 60,
        },
        // A registration with an expiry the registration does not give.
        NameClaim {
            outpoint: OutPoint {
                txid: f.register.txid(),
                index: 0,
            },
            height: REGISTER_HEIGHT,
            registered: REGISTER_HEIGHT,
            expiry: REGISTER_HEIGHT + 61,
        },
    ];
    for claim in cases {
        let mut c = client_over(Liar {
            inner: f.source_at(30),
            claim,
            proofs: false,
        });
        let r = c.resolve_name(NAME, ResolveMode::Current).unwrap();
        assert_eq!(r.level, NameLevel::AbsenceClaimed, "{claim:?}");
        assert!(r.target().is_none());
        let (_, dropped) = c.sources().into_iter().next().unwrap();
        assert!(dropped.is_some(), "{claim:?}");
    }
}
