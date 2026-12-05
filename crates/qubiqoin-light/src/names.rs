//! Q-ID name resolution for a light wallet (specification section 9).
//!
//! A full node resolves a name by looking it up in its chain state. A light
//! client has no chain state, so it works from what the verified headers
//! commit to:
//!
//! * A NAME output exists only inside a transaction, and a transaction can
//!   be proven to be in a verified block (`tx_root`).
//! * Every block that **creates** a NAME output for a name has
//!   `H("Qubiqoin/qid/name/v1", name)` in its compact filter, and every
//!   block that **spends** an output has that output's `commitment` in its
//!   filter (specification section 11). Registration, update, transfer and
//!   renewal all create a NAME output; while a record is live, spending its
//!   outpoint without creating one is invalid. So the filters after a
//!   record's block show every block that could have changed the name.
//!
//! [`LightClient::resolve_name_at`] combines the two, and reports how far it
//! got as a [`NameLevel`]:
//!
//! | Level | What was verified |
//! |---|---|
//! | [`NameLevel::AbsenceClaimed`] | Nothing. No source served a record and the filters were not scanned. |
//! | [`NameLevel::RecordIncluded`] | The record's transaction is in a verified block. Later blocks were not examined: the record may have been superseded. |
//! | [`NameLevel::CurrentSinceRecord`] | As above, and the committed filter of every block from the record's block through the answer's height was examined, with every matching block fetched and checked: no later operation on the name, no spend of the record. |
//! | [`NameLevel::FullScan`] | The committed filter of every block from the scan start through the answer's height was examined. The state is derived from the blocks alone, without relying on any served record; this is the only level that proves a name is **not** registered. |
//!
//! What no level proves:
//!
//! * That the transactions involved are valid (signatures, the registration
//!   pre-commitment, fees). A block containing an invalid name operation is
//!   an invalid block; the client relies on the proof of work on and after
//!   it, as for every included transaction.
//! * That the committed filters are correctly built. A filter that omitted
//!   an element would hide an operation from the scan; `filter_hash` is a
//!   consensus rule that full nodes check when they validate the block.
//! * Anything about blocks after the verified tip.
//!
//! No upstream counterpart: upstream has no names.

use crate::client::LightClient;
use crate::error::{LightError, Result};
use crate::source::{MAX_FILTERS_PER_REQUEST, NameClaim};
use qubiqoin_core::filter::name_element;
use qubiqoin_core::names::is_valid_name;
use qubiqoin_core::tx::{NameOp, OutPoint, Transaction, TxOut};
use qubiqoin_core::types::Block;
use qubiqoin_core::{ChainParams, Hash32};

/// The most operations the history of one record is followed back through.
pub const MAX_NAME_HISTORY: usize = 4096;

/// How much work a resolution does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveMode {
    /// Prove the served record's transaction is in a verified block and
    /// stop: [`NameLevel::RecordIncluded`], or
    /// [`NameLevel::AbsenceClaimed`] when no source serves a record.
    ///
    /// Not for paying: the record may have been superseded, and the expiry
    /// of an updated or renewed record may be what the source claimed
    /// ([`VerifiedRecord::expiry_derived`] says which).
    Quick,
    /// As `Quick`, then examine every filter from the record's block to the
    /// answer's height: [`NameLevel::CurrentSinceRecord`]. The default for
    /// paying to a name.
    ///
    /// The answer never rests on an expiry a source merely claimed. The
    /// expiry of an updated or renewed record is derived by following its
    /// history back to the registration (which needs sources that prove the
    /// inclusion of a transaction); where that cannot be done the answer is
    /// derived as in `Full` and is reported as [`NameLevel::FullScan`].
    Current,
    /// Ignore served records and derive the state from every filter since
    /// the Q-ID open height: [`NameLevel::FullScan`].
    Full,
}

/// How far a resolution was verified. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameLevel {
    AbsenceClaimed,
    RecordIncluded,
    CurrentSinceRecord,
    FullScan,
}

/// The state of a name at a height (specification section 9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameState {
    /// No live record: the name can be registered (from the Q-ID open
    /// height on).
    Available,
    /// `height <= expiry`: the name resolves to its target.
    Active,
    /// `expiry < height <= expiry + GRACE`: only the owner can renew it. It
    /// does not resolve.
    Grace,
}

/// A name record proven to be on the verified chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifiedRecord {
    /// The NAME output that holds the name.
    pub outpoint: OutPoint,
    /// Height of the block that contains it.
    pub height: u64,
    /// The policy commitment that owns the name.
    pub owner: Hash32,
    /// The policy commitment the name resolves to.
    pub target: Hash32,
    /// Height of the registration.
    pub registered: u64,
    /// Last height at which the record is active.
    pub expiry: u64,
    /// Whether `registered` and `expiry` were derived from the verified
    /// chain (every operation back to the registration proven included), or
    /// are what a source claimed, checked only for plausibility.
    pub expiry_derived: bool,
}

/// The answer of a resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameResolution {
    pub name: Vec<u8>,
    /// Height of the verified header the answer is for.
    pub as_of: u64,
    pub state: NameState,
    /// The record, while the name is active or in grace.
    pub record: Option<VerifiedRecord>,
    pub level: NameLevel,
    /// First height whose filter was examined, at the scanning levels.
    pub scanned_from: Option<u64>,
}

impl NameResolution {
    /// The commitment a payment to `name.q` goes to: the target of an
    /// active record. `None` in every other state.
    pub fn target(&self) -> Option<Hash32> {
        match (self.state, &self.record) {
            (NameState::Active, Some(r)) => Some(r.target),
            _ => None,
        }
    }
}

fn state_at(record: Option<&VerifiedRecord>, height: u64, grace: u64) -> NameState {
    match record {
        Some(r) if height <= r.expiry => NameState::Active,
        Some(r) if height <= r.expiry.saturating_add(grace) => NameState::Grace,
        _ => NameState::Available,
    }
}

/// The NAME output of `tx` for `name`, if it has one: (output index, owner,
/// operation, target).
fn name_output<'a>(tx: &'a Transaction, name: &[u8]) -> Option<(u32, Hash32, &'a NameOp, Hash32)> {
    tx.outputs.iter().enumerate().find_map(|(i, o)| match o {
        TxOut::Name {
            commitment,
            op,
            name: n,
            target,
            ..
        } if n.as_slice() == name => Some((u32::try_from(i).ok()?, *commitment, op, *target)),
        _ => None,
    })
}

/// Applies the transactions `txs` of the verified block at `height`, in
/// block order, to the record of `name`.
///
/// The block was not validated here; the rules below are what a valid block
/// obeys. A block that breaks them contradicts the record the scan started
/// from, and is reported as invalid data.
fn apply_block(
    params: &ChainParams,
    name: &[u8],
    height: u64,
    txs: &[Transaction],
    record: &mut Option<VerifiedRecord>,
) -> Result<()> {
    let bad = |m: &str| LightError::Invalid(format!("name history at block {height}: {m}"));
    for tx in txs {
        let spends_record = record
            .as_ref()
            .is_some_and(|r| tx.inputs.contains(&r.outpoint));
        let live = state_at(record.as_ref(), height, params.qid_grace) != NameState::Available;
        let Some((index, owner, op, target)) = name_output(tx, name) else {
            // Spending the outpoint of a live record without a NAME output
            // for the name is invalid; a record that is no longer live is an
            // ordinary coin.
            if spends_record && live {
                return Err(bad("a live record is spent without a NAME output"));
            }
            continue;
        };
        let outpoint = OutPoint {
            txid: tx.txid(),
            index,
        };
        match (op, record.as_mut()) {
            (NameOp::Register { .. }, _) => {
                if live {
                    return Err(bad("the name is registered while a record is live"));
                }
                let expiry = height
                    .checked_add(params.qid_period)
                    .ok_or_else(|| bad("expiry overflow"))?;
                *record = Some(VerifiedRecord {
                    outpoint,
                    height,
                    owner,
                    target,
                    registered: height,
                    expiry,
                    expiry_derived: true,
                });
            }
            (NameOp::Update, Some(r)) if spends_record && height <= r.expiry => {
                r.outpoint = outpoint;
                r.height = height;
                r.owner = owner;
                r.target = target;
            }
            (NameOp::Renew, Some(r)) if spends_record && live => {
                r.expiry = r
                    .expiry
                    .max(height)
                    .checked_add(params.qid_period)
                    .ok_or_else(|| bad("expiry overflow"))?;
                r.outpoint = outpoint;
                r.height = height;
                r.owner = owner;
                r.target = target;
            }
            _ => return Err(bad("an update or renewal does not spend the name's record")),
        }
    }
    Ok(())
}

impl LightClient {
    /// Resolves `name` at the verified tip. See [`Self::resolve_name_at`].
    pub fn resolve_name(&mut self, name: &[u8], mode: ResolveMode) -> Result<NameResolution> {
        let tip = self.chain().height();
        self.resolve_name_at(name, tip, mode)
    }

    /// Resolves `name` as of the verified block at height `as_of`, as far as
    /// `mode` asks, and reports the level reached. See the module
    /// documentation for what each level proves.
    pub fn resolve_name_at(
        &mut self,
        name: &[u8],
        as_of: u64,
        mode: ResolveMode,
    ) -> Result<NameResolution> {
        if !is_valid_name(name) {
            return Err(LightError::Request("malformed name".into()));
        }
        if self.chain().header(as_of).is_none() {
            return Err(LightError::Request(format!(
                "height {as_of} is not on the verified chain"
            )));
        }
        let params = self.chain().params().clone();
        let answer = |record: Option<VerifiedRecord>, level, scanned_from| {
            let state = state_at(record.as_ref(), as_of, params.qid_grace);
            NameResolution {
                name: name.to_vec(),
                as_of,
                state,
                record: record.filter(|_| state != NameState::Available),
                level,
                scanned_from,
            }
        };

        if mode == ResolveMode::Full {
            let from = params.qid_open_height.max(self.chain().start_height());
            let mut record = None;
            self.scan_name(&params, name, from, as_of, &mut record)?;
            return Ok(answer(record, NameLevel::FullScan, Some(from)));
        }

        // The record a source serves, proven to be in a verified block. A
        // source whose record does not verify is dropped and the next one
        // is asked.
        let Some((record, position)) = self.proven_record(&params, name, as_of)? else {
            return Ok(answer(None, NameLevel::AbsenceClaimed, None));
        };
        if mode == ResolveMode::Quick {
            return Ok(answer(Some(record), NameLevel::RecordIncluded, None));
        }
        // The expiry of an updated or renewed record follows from the
        // operations before it. Where it could not be derived from the
        // chain (no source proves the inclusion of those transactions) it
        // is only what a source said, and a source that says "not expired"
        // about a name that has expired would make the name resolve. A
        // payment must not rest on that: the state is then derived from
        // the blocks alone, as in the full mode, and the served record is
        // not used at all.
        if !record.expiry_derived {
            let from = params.qid_open_height.max(self.chain().start_height());
            let mut record = None;
            self.scan_name(&params, name, from, as_of, &mut record)?;
            return Ok(answer(record, NameLevel::FullScan, Some(from)));
        }

        // Everything after the record: first the rest of its own block (a
        // later transaction of the same block may already have moved the
        // name on), then every later block whose filter matches.
        let start = record.height;
        let mut current = Some(record);
        let block = self.block(start)?;
        let rest = block.txs.get(position + 1..).unwrap_or(&[]);
        apply_block(&params, name, start, rest, &mut current)?;
        if start < as_of {
            self.scan_name(&params, name, start + 1, as_of, &mut current)?;
        }
        Ok(answer(current, NameLevel::CurrentSinceRecord, Some(start)))
    }

    /// Examines the committed filter of every block in `from..=to` for the
    /// name's hash and the commitment that owns the current record, fetches
    /// and checks every block that matches, and applies it to `record`.
    fn scan_name(
        &mut self,
        params: &ChainParams,
        name: &[u8],
        from: u64,
        to: u64,
        record: &mut Option<VerifiedRecord>,
    ) -> Result<()> {
        let name_hash = name_element(name);
        let mut next = from;
        while next <= to {
            let count = (to - next + 1).min(MAX_FILTERS_PER_REQUEST as u64) as u32;
            let filters = self.filters(next, count)?;
            for (filter, height) in filters.iter().zip(next..) {
                let Some(header) = self.chain().header(height) else {
                    return Err(LightError::Request(format!(
                        "height {height} is not on the verified chain"
                    )));
                };
                // The name hash shows every block that creates a NAME output
                // for the name; the owner's commitment shows every block
                // that spends the record's output.
                let mut watched = vec![name_hash];
                watched.extend(record.as_ref().map(|r| r.owner));
                let matched = filter.matches_any(&header.prev, height, &watched);
                if matched {
                    let block: Block = self.block(height)?;
                    apply_block(params, name, height, &block.txs, record)?;
                }
            }
            next += count as u64;
        }
        Ok(())
    }

    /// Asks the sources for the record of `name`, and proves the first one
    /// served to be in a verified block at or below `as_of`. Returns the
    /// record and the position of its transaction in its block.
    fn proven_record(
        &mut self,
        params: &ChainParams,
        name: &[u8],
        as_of: u64,
    ) -> Result<Option<(VerifiedRecord, usize)>> {
        // Every source is asked in turn; a source that serves a record which
        // fails verification is dropped, and the next one is tried.
        loop {
            let ((claim, mut record, position), from) =
                match self.fetch_from("name record", |chain, source| {
                    // A source that knows no record may be withholding one: the
                    // next source is asked.
                    let Some(claim) = source.name(name)? else {
                        return Err(LightError::unavailable("the source knows no record"));
                    };
                    let bad = |m: &str| LightError::Invalid(format!("name record: {m}"));
                    // A record created after the height asked about says nothing
                    // about that height; the source is not wrong, only later.
                    let Some(header) = chain.header(claim.height).filter(|_| claim.height <= as_of)
                    else {
                        return Err(LightError::unavailable(
                            "the served record is above the height asked about",
                        ));
                    };
                    // The record's transaction, proven to be in that block: by
                    // its Merkle proof against the verified header's `tx_root`,
                    // or, from a source that serves no proofs, by the whole
                    // block checked against the header.
                    let (position, tx) = match source.tx_proof(&claim.outpoint.txid) {
                        Ok(proof) => {
                            if proof.height != claim.height {
                                return Err(bad("its transaction is in another block than named"));
                            }
                            let included = crate::verify::verify_tx_inclusion(
                                header,
                                &proof,
                                Some(&claim.outpoint.txid),
                            )?;
                            (included.index as usize, included.tx)
                        }
                        Err(e) if e.is_fault() => return Err(e),
                        Err(_) => {
                            let block =
                                crate::verify::verify_block(header, &source.block(claim.height)?)?;
                            let Some(found) = block
                                .txs
                                .into_iter()
                                .enumerate()
                                .find(|(_, tx)| tx.txid() == claim.outpoint.txid)
                            else {
                                return Err(bad("its transaction is not in the block named"));
                            };
                            found
                        }
                    };
                    let Some((index, owner, op, target)) = name_output(&tx, name) else {
                        return Err(bad("its transaction has no NAME output for the name"));
                    };
                    if index != claim.outpoint.index {
                        return Err(bad("its outpoint is not the NAME output"));
                    }
                    // What the transaction itself fixes about the lifetime.
                    let period = params.qid_period;
                    let plausible = match op {
                        NameOp::Register { .. } => {
                            claim.registered == claim.height
                                && Some(claim.expiry) == claim.height.checked_add(period)
                        }
                        // An update needs an active record; a renewal leaves the
                        // record active for at least one more period and at most
                        // two.
                        NameOp::Update => {
                            claim.registered <= claim.height && claim.expiry >= claim.height
                        }
                        NameOp::Renew => {
                            claim.registered <= claim.height
                                && claim.expiry >= claim.height.saturating_add(period)
                                && claim.expiry
                                    <= claim.height.saturating_add(period.saturating_mul(2))
                        }
                    };
                    if !plausible {
                        return Err(bad("its expiry contradicts its transaction"));
                    }
                    Ok((
                        claim,
                        VerifiedRecord {
                            outpoint: claim.outpoint,
                            height: claim.height,
                            owner,
                            target,
                            registered: claim.registered,
                            expiry: claim.expiry,
                            expiry_derived: matches!(op, NameOp::Register { .. }),
                        },
                        position,
                    ))
                }) {
                    Ok(v) => v,
                    // No source could serve a record: nothing is known.
                    Err(LightError::Unavailable(_)) => return Ok(None),
                    Err(e) => return Err(e),
                };
            // The lifetime of an updated or renewed record depends on the
            // operations before it: follow them back to the registration
            // where the sources serve inclusion proofs.
            if !record.expiry_derived
                && let Some((registered, expiry)) = self.derive_lifetime(params, name, &claim)?
            {
                if registered != claim.registered || expiry != claim.expiry {
                    // The source that served this record lied about its
                    // lifetime: it is dropped and the others are asked.
                    self.drop_source(
                        from,
                        "name record: the served expiry is not what the chain gives".into(),
                    );
                    continue;
                }
                record.expiry_derived = true;
            }
            return Ok(Some((record, position)));
        }
    }

    /// Follows the operations of a record back to its registration, each
    /// proven to be in a verified block, and replays them: (registration
    /// height, expiry). `None` when a step cannot be served.
    fn derive_lifetime(
        &mut self,
        params: &ChainParams,
        name: &[u8],
        claim: &NameClaim,
    ) -> Result<Option<(u64, u64)>> {
        // Newest first: (height, whether the operation is a renewal).
        let mut later: Vec<(u64, bool)> = Vec::new();
        let mut below = claim.height;
        let Ok(mut included) = self.transaction(&claim.outpoint.txid) else {
            return Ok(None);
        };
        for _ in 0..MAX_NAME_HISTORY {
            if included.height > below {
                return Err(LightError::invalid(
                    "name history: an earlier operation is in a later block",
                ));
            }
            below = included.height;
            let Some((_, _, op, _)) = name_output(&included.tx, name) else {
                return Err(LightError::invalid(
                    "name history: a spent output is not a record of the name",
                ));
            };
            match op {
                NameOp::Register { .. } => {
                    let registered = included.height;
                    let mut expiry = registered.saturating_add(params.qid_period);
                    for (height, renew) in later.iter().rev() {
                        if *renew {
                            expiry = expiry.max(*height).saturating_add(params.qid_period);
                        }
                    }
                    return Ok(Some((registered, expiry)));
                }
                NameOp::Update => later.push((included.height, false)),
                NameOp::Renew => later.push((included.height, true)),
            }
            // The input that spends the record before this one: the one
            // whose transaction has a NAME output for the name at that
            // index.
            let mut previous = None;
            for input in &included.tx.inputs {
                let Ok(prev) = self.transaction(&input.txid) else {
                    continue;
                };
                if name_output(&prev.tx, name).is_some_and(|(i, ..)| i == input.index) {
                    previous = Some(prev);
                    break;
                }
            }
            let Some(previous) = previous else {
                return Ok(None);
            };
            included = previous;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::Network;
    use qubiqoin_core::tx::TX_VERSION;

    const NAME: &[u8] = b"alice";

    fn name_tx(input: OutPoint, op: NameOp, owner: Hash32, target: Hash32) -> Transaction {
        Transaction {
            version: TX_VERSION,
            inputs: vec![input],
            outputs: vec![TxOut::Name {
                value: 1,
                commitment: owner,
                op,
                name: NAME.to_vec(),
                target,
            }],
            witnesses: vec![],
        }
    }

    fn spend_tx(input: OutPoint) -> Transaction {
        Transaction {
            version: TX_VERSION,
            inputs: vec![input],
            outputs: vec![TxOut::Pay {
                value: 1,
                commitment: [9; 32],
            }],
            witnesses: vec![],
        }
    }

    fn outpoint(tx: &Transaction) -> OutPoint {
        OutPoint {
            txid: tx.txid(),
            index: 0,
        }
    }

    /// The state machine a light client replays, against the rules of
    /// specification section 9.3 on devnet (period 60, grace 20).
    #[test]
    fn replaying_operations_follows_the_consensus_rules() {
        let p = Network::Devnet.params();
        let (period, grace) = (p.qid_period, p.qid_grace);
        let funding = OutPoint {
            txid: [1; 32],
            index: 0,
        };
        let reg = name_tx(
            funding,
            NameOp::Register { salt: [0; 32] },
            [0xa; 32],
            [1; 32],
        );
        let mut rec = None;
        apply_block(&p, NAME, 10, std::slice::from_ref(&reg), &mut rec).unwrap();
        let r = rec.unwrap();
        assert_eq!((r.registered, r.expiry, r.height), (10, 10 + period, 10));
        assert_eq!((r.owner, r.target), ([0xa; 32], [1; 32]));
        assert_eq!(r.outpoint, outpoint(&reg));

        // Transfer: owner and target change, the expiry does not.
        let upd = name_tx(outpoint(&reg), NameOp::Update, [0xb; 32], [2; 32]);
        apply_block(&p, NAME, 20, std::slice::from_ref(&upd), &mut rec).unwrap();
        let r = rec.unwrap();
        assert_eq!((r.registered, r.expiry, r.height), (10, 10 + period, 20));
        assert_eq!((r.owner, r.target), ([0xb; 32], [2; 32]));

        // Renewal while active: one more period from the old expiry.
        let renew = name_tx(outpoint(&upd), NameOp::Renew, [0xb; 32], [2; 32]);
        let mut renewed = rec;
        apply_block(&p, NAME, 30, std::slice::from_ref(&renew), &mut renewed).unwrap();
        assert_eq!(renewed.unwrap().expiry, 10 + 2 * period);
        // Renewal in grace: one period from the renewal height.
        let mut late = rec;
        let h = 10 + period + 5;
        apply_block(&p, NAME, h, std::slice::from_ref(&renew), &mut late).unwrap();
        assert_eq!(late.unwrap().expiry, h + period);

        // States by height.
        let r = rec.unwrap();
        assert_eq!(state_at(Some(&r), r.expiry, grace), NameState::Active);
        assert_eq!(state_at(Some(&r), r.expiry + 1, grace), NameState::Grace);
        assert_eq!(
            state_at(Some(&r), r.expiry + grace, grace),
            NameState::Grace
        );
        assert_eq!(
            state_at(Some(&r), r.expiry + grace + 1, grace),
            NameState::Available
        );
        assert_eq!(state_at(None, 0, grace), NameState::Available);

        // What a valid block cannot contain is reported as invalid data.
        let fails = |height: u64, tx: &Transaction, mut rec: Option<VerifiedRecord>| {
            apply_block(&p, NAME, height, std::slice::from_ref(tx), &mut rec)
                .unwrap_err()
                .is_fault()
        };
        // A second registration while the record is live (also in grace).
        assert!(fails(25, &reg, rec));
        assert!(fails(r.expiry + grace, &reg, rec));
        // An update after expiry; an update or renewal that does not spend
        // the record; a renewal after the grace period.
        let upd2 = name_tx(outpoint(&upd), NameOp::Update, [0xc; 32], [3; 32]);
        assert!(fails(r.expiry + 1, &upd2, rec));
        let stray = name_tx(funding, NameOp::Update, [0xc; 32], [3; 32]);
        assert!(fails(25, &stray, rec));
        assert!(fails(
            25,
            &name_tx(funding, NameOp::Renew, [0xc; 32], [3; 32]),
            rec
        ));
        assert!(fails(r.expiry + grace + 1, &renew, rec));
        assert!(fails(25, &upd2, None));
        // A live record spent without a NAME output.
        assert!(fails(25, &spend_tx(outpoint(&upd)), rec));

        // Once the record is no longer live: spending it is an ordinary
        // spend, and the name can be registered again.
        let dead = r.expiry + grace + 1;
        let mut after = rec;
        apply_block(&p, NAME, dead, &[spend_tx(outpoint(&upd))], &mut after).unwrap();
        assert_eq!(after, rec);
        let again = name_tx(
            funding,
            NameOp::Register { salt: [1; 32] },
            [0xd; 32],
            [4; 32],
        );
        apply_block(&p, NAME, dead, std::slice::from_ref(&again), &mut after).unwrap();
        let a = after.unwrap();
        assert_eq!(
            (a.registered, a.expiry, a.owner),
            (dead, dead + period, [0xd; 32])
        );

        // Two operations in one block apply in block order.
        let mut both = None;
        apply_block(&p, NAME, 10, &[reg.clone(), upd.clone()], &mut both).unwrap();
        assert_eq!(both.unwrap().outpoint, outpoint(&upd));
        // Transactions about other names change nothing.
        let other = Transaction {
            outputs: vec![TxOut::Name {
                value: 1,
                commitment: [0xa; 32],
                op: NameOp::Register { salt: [0; 32] },
                name: b"bob".to_vec(),
                target: [1; 32],
            }],
            ..reg.clone()
        };
        let mut none = None;
        apply_block(&p, NAME, 10, &[other], &mut none).unwrap();
        assert!(none.is_none());
    }
}
