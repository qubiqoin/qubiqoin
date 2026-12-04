// Derived from Genoryn Krypton (krypton-store/src/lib.rs, `repair`); see NOTICE.

//! Consistency checks at open and recovery from damaged records.
//!
//! What can be repaired from the database's own contents is repaired and
//! reported. What cannot is answered with [`StoreError::ResyncRequired`]; the
//! store never deletes a database.

use crate::chain::{Chain, State, Tables};
use crate::error::{Result, StoreError};
use crate::records::{
    SideCounters, SideEntry, Totals, decode_header_record, encode_block, encode_header_record,
};
use crate::tables::*;
use crate::types::*;
use crate::view::{get_header, get_main};
use qubiqoin_core::emission::issued_through;
use qubiqoin_core::mmr;
use redb::ReadableTable;

fn resync(detail: impl Into<String>) -> StoreError {
    StoreError::ResyncRequired(detail.into())
}

/// Damaged content found by the consistency check means the database cannot
/// be trusted; an engine or I/O error is passed on as it is.
fn fatal(e: StoreError) -> StoreError {
    match e {
        StoreError::Corrupt { .. } | StoreError::Inconsistent(_) => resync(e.to_string()),
        e => e,
    }
}

/// Checks that the tip pointer, the main-chain index, the MMR size and the
/// supply totals agree with each other, and returns the state they describe.
///
/// A tip pointer that does not verify is restored from the main-chain index
/// when everything else is consistent with it (connect and disconnect write
/// both in one transaction, so in an undamaged database they always agree);
/// the second value is then the restored tip, to be written back. Any other
/// disagreement is [`StoreError::ResyncRequired`].
pub(crate) fn check_consistency(t: &Tables<'_>) -> Result<(State, Option<BlockRef>)> {
    let top = t
        .main
        .last_key()?
        .ok_or_else(|| resync("the main-chain index is empty"))?;
    let top_hash = get_main(&t.main, top)
        .map_err(fatal)?
        .ok_or_else(|| resync("the main-chain index has no entry at its last height"))?;

    // The tip pointer verifies when it names the valid block at the top of
    // the main-chain index.
    let pointer = t.meta.get_vec(META_TIP)?;
    let pointer_ok = match pointer.as_deref().map(h32) {
        Some(Ok(hash)) => hash == top_hash,
        _ => false,
    };
    let rec = get_header(&t.headers, &top_hash)
        .map_err(fatal)?
        .ok_or_else(|| resync(format!("the header of main-chain block {top} is missing")))?;
    if rec.header.height != top {
        return Err(resync(format!(
            "the main-chain index names a block of height {} at height {top}",
            rec.header.height
        )));
    }
    if rec.status != STATUS_VALID {
        return Err(resync(format!(
            "main-chain block {top} is not recorded as valid"
        )));
    }
    if top > 0 && get_main(&t.main, top - 1).map_err(fatal)? != Some(rec.header.prev) {
        return Err(resync(format!(
            "main-chain block {top} does not build on the block below it"
        )));
    }

    // MMR size: one leaf per main-chain block.
    let nodes = mmr::node_count(top.saturating_add(1));
    if t.mmr.last_key()? != nodes.checked_sub(1) {
        return Err(resync(format!(
            "the MMR does not hold exactly the {} blocks of the main chain",
            top.saturating_add(1)
        )));
    }

    // Supply totals.
    let pool = match t.meta.get_vec(META_POOL)? {
        Some(v) => u64_le(&v, "reward pool").map_err(fatal)?,
        None => return Err(resync("the reward pool is not recorded")),
    };
    let totals = match t.meta.get_vec(META_TOTALS)? {
        Some(v) => Totals::from_bytes(&v).map_err(fatal)?,
        None => return Err(resync("the supply totals are not recorded")),
    };
    let bodies_from = match t.meta.get_vec(META_BODIES_FROM)? {
        Some(v) => u64_le(&v, "pruning marker").map_err(fatal)?,
        None => return Err(resync("the pruning marker is not recorded")),
    };
    // The side-branch counters are bookkeeping: counted from the table
    // (which is bounded), not trusted from the stored copy.
    let mut side = SideCounters::default();
    t.side
        .for_each(&mut |_, v| {
            let e = SideEntry::from_bytes(v)?;
            side.count += 1;
            side.bytes = side.bytes.saturating_add(e.bytes);
            side.seq = side.seq.max(e.seq.saturating_add(1));
            Ok(())
        })
        .map_err(fatal)?;
    let state = State {
        tip: Tip {
            header: rec.header,
            hash: top_hash,
            work: rec.work,
        },
        pool,
        totals,
        bodies_from,
        side,
    };
    let issued = issued_through(top);
    if !state.supply().is_balanced() {
        return Err(resync(format!(
            "the supply totals do not match the main chain: issued {issued} at height {top}, pool {pool} + unpaid {} + outputs {}",
            totals.unpaid, totals.utxo
        )));
    }
    let repaired = (!pointer_ok).then_some(BlockRef {
        height: top,
        hash: top_hash,
    });
    Ok((state, repaired))
}

impl Chain {
    /// Disconnects main-chain blocks until the tip is at `height`, using the
    /// undo records (each verified by its checksum), in one transaction.
    ///
    /// The disconnected blocks stay known and their bodies stay stored, so
    /// they are connected again when they are offered again. A body that
    /// does not verify is removed and reported in `missing_bodies`.
    ///
    /// When an undo record on the way is damaged or missing nothing is
    /// changed and [`StoreError::ResyncRequired`] is returned: the state
    /// below that block cannot be rebuilt from this database.
    pub fn rollback_to(&self, height: u64) -> Result<RecoveryReport> {
        let _g = self.write.lock();
        self.rollback_locked(height)
    }

    fn rollback_locked(&self, height: u64) -> Result<RecoveryReport> {
        let from_height = self.tip().height();
        if height > from_height {
            return Err(StoreError::Config(format!(
                "cannot roll back to height {height}: the tip is at {from_height}"
            )));
        }
        let report = self.write(|cx| -> Result<RecoveryReport> {
            let mut disconnected = Vec::new();
            let mut missing_bodies = Vec::new();
            while cx.st.tip.height() > height {
                let d = self.cx_disconnect(cx, false).map_err(|e| match e {
                    StoreError::Corrupt { .. } | StoreError::Inconsistent(_) => {
                        resync(format!("cannot roll back below the tip: {e}"))
                    }
                    e => e,
                })?;
                if d.body_missing {
                    missing_bodies.push(d.block);
                }
                disconnected.push(d.block);
            }
            self.cx_after_change(cx)?;
            Ok(RecoveryReport {
                from_height,
                to_height: height,
                disconnected,
                missing_bodies,
                notes: Vec::new(),
            })
        })?;
        if !report.disconnected.is_empty() {
            tracing::warn!(
                from = report.from_height,
                to = report.to_height,
                missing = report.missing_bodies.len(),
                "rolled the main chain back"
            );
        }
        Ok(report)
    }

    /// Recovers from damage found at main-chain height `height` (for example
    /// a block body that does not verify, see [`Chain::verify_integrity`]):
    /// rolls the main chain back to the last height below it, removes the
    /// bodies that do not verify so that the node downloads them again, and
    /// reports what was done.
    ///
    /// Returns [`StoreError::ResyncRequired`], with nothing changed, when an
    /// undo record needed for the rollback is itself damaged.
    pub fn recover(&self, height: u64) -> Result<RecoveryReport> {
        let _g = self.write.lock();
        let tip = self.tip().height();
        if height > tip {
            return Err(StoreError::Config(format!(
                "nothing to recover at height {height}: the tip is at {tip}"
            )));
        }
        if height == 0 {
            // The genesis block is known to the software: write it again.
            let genesis = self.genesis.clone();
            let hash = self.genesis_hash;
            self.write(|cx| -> Result<()> {
                let rec = HeaderRecord {
                    header: genesis.header.clone(),
                    work: genesis.header.difficulty,
                    status: STATUS_VALID,
                };
                cx.t.headers
                    .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
                cx.t.blocks
                    .insert(hash.as_slice(), encode_block(&genesis).as_slice())?;
                cx.t.filters
                    .insert(hash.as_slice(), 0u32.to_le_bytes().as_slice())?;
                Ok(())
            })?;
            return Ok(RecoveryReport {
                from_height: tip,
                to_height: tip,
                disconnected: Vec::new(),
                missing_bodies: Vec::new(),
                notes: vec!["the genesis block was written again".into()],
            });
        }
        let mut report = self.rollback_locked(height - 1)?;
        report.notes.push(format!(
            "rolled back from height {} to {} because of damage at height {height}; {} block bodies have to be downloaded again",
            report.from_height,
            report.to_height,
            report.missing_bodies.len()
        ));
        Ok(report)
    }

    /// Makes every header marked invalid unverified again and returns how
    /// many there were. Their bodies were dropped when they were marked, so
    /// they are fetched and fully validated again when peers offer them.
    ///
    /// Upstream ran this once at startup to repair marks an early release
    /// could set wrongly. No QUBIQOIN release has that fault, so it is not
    /// automatic here: it is a tool for an operator who has reason to
    /// distrust the marks (for example after a consensus bug was fixed).
    pub fn reset_invalid_marks(&self) -> Result<usize> {
        let _g = self.write.lock();
        self.write(|cx| -> Result<usize> {
            let mut invalid = Vec::new();
            for e in cx.t.headers.iter()? {
                let (k, v) = e?;
                let rec = decode_header_record(v.value())?;
                if rec.status == STATUS_INVALID {
                    invalid.push((h32(k.value())?, rec));
                }
            }
            let reset = invalid.len();
            for (hash, mut rec) in invalid {
                rec.status = STATUS_UNVERIFIED;
                cx.t.headers
                    .insert(hash.as_slice(), encode_header_record(&rec).as_slice())?;
            }
            Ok(reset)
        })
    }
}
