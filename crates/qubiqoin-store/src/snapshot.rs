// Derived from Genoryn Krypton (krypton-store/src/lib.rs, the query methods); see NOTICE.

//! Read-only queries.
//!
//! A [`Snapshot`] is one database read transaction: everything it returns
//! describes the same committed state, whatever is connected or reorganized
//! meanwhile. The query methods of [`Chain`] each take a fresh snapshot; a
//! caller that needs several answers about one state takes a snapshot itself.

use crate::chain::Chain;
use crate::error::{Result, StoreError};
use crate::index::{
    self, Balance, PAYOUT_POSITION_BASE, decode_hist, decode_name_row, decode_spent_by, hist_key,
    name_prefix,
};
use crate::records::{
    Totals, UndoRecord, decode_account, decode_block, decode_info, decode_name, decode_payouts,
    decode_tx_location, decode_utxo,
};
use crate::tables::*;
use crate::types::*;
use crate::view::{
    MmrReader, RewardState, RoBytes, RoU64, View, branch_history, get_account, get_header,
    get_main, get_name, get_utxo, load_due, load_peaks,
};
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::filter::filter_hash;
use qubiqoin_core::mmr::{self, MmrProof};
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::reward::{Account, Payout};
use qubiqoin_core::{Block, BlockHeader, Hash32, OutPoint, TxOut};
use redb::{ReadTransaction, ReadableTable, ReadableTableMetadata};
use sha3::{Digest, Sha3_256};
use std::cell::Cell;

/// Tag of the state digest. It is the tag of the reference in-memory state
/// in `qubiqoin_core::testutil`, so the two digests can be compared.
pub(crate) const STATE_DIGEST_TAG: &str = "Qubiqoin/test/state-digest/v1";

/// A stored body with its encoded size, verified (checksum, decoding, hash).
pub(crate) fn load_block(blocks: &dyn Kv, hash: &Hash32) -> Result<Option<(Block, usize)>> {
    match blocks.get_vec(hash)? {
        Some(v) => Ok(Some(decode_block(&v, hash)?)),
        None => Ok(None),
    }
}

fn usize_of(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// A read-only, snapshot-consistent view of the database for queries.
pub struct Snapshot {
    r: ReadTransaction,
    mode: NodeMode,
    maturity: u64,
    grace: u64,
    payout_interval: u64,
    fail_utxo: bool,
}

impl Snapshot {
    pub(crate) fn new(chain: &Chain) -> Result<Self> {
        Ok(Self {
            r: chain.db.begin_read()?,
            mode: chain.mode,
            maturity: chain.params.reward_maturity,
            grace: chain.params.qid_grace,
            payout_interval: chain.params.payout_interval,
            fail_utxo: chain.hooks.utxo_reads_fail(),
        })
    }

    fn bytes(&self, def: BytesDef) -> Result<RoBytes> {
        Ok(self.r.open_table(def)?)
    }
    fn u64s(&self, def: U64Def) -> Result<RoU64> {
        Ok(self.r.open_table(def)?)
    }
    /// An archive index table, or the error that says this mode has none.
    fn index(&self, def: BytesDef, what: &'static str) -> Result<RoBytes> {
        if !self.mode.is_archive() {
            return Err(StoreError::NotAvailableInThisMode {
                what,
                mode: self.mode,
            });
        }
        Ok(self.r.open_table(def)?)
    }
    fn meta(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.bytes(META)?.get_vec(key)
    }

    pub fn mode(&self) -> NodeMode {
        self.mode
    }

    /// The tip of this snapshot.
    pub fn tip(&self) -> Result<Tip> {
        let v = self
            .meta(META_TIP)?
            .ok_or_else(|| StoreError::corrupt("tip pointer", "missing"))?;
        let hash = h32(&v)?;
        let rec = self.header_record(&hash)?.ok_or_else(|| {
            StoreError::corrupt_at("tip pointer", None, Some(hash), "names an unknown block")
        })?;
        // The tip is the last entry of the main-chain index (both are
        // written by the same transaction).
        let main = self.u64s(MAIN)?;
        if main.last_key()? != Some(rec.header.height)
            || get_main(&main, rec.header.height)? != Some(hash)
        {
            return Err(StoreError::corrupt_at(
                "tip pointer",
                Some(rec.header.height),
                Some(hash),
                "is not the top of the main-chain index",
            ));
        }
        Ok(Tip {
            header: rec.header,
            hash,
            work: rec.work,
        })
    }

    /// Lowest main-chain height whose body, undo record and filter are kept.
    pub fn bodies_from(&self) -> Result<u64> {
        match self.meta(META_BODIES_FROM)? {
            Some(v) => u64_le(&v, "pruning marker"),
            None => Ok(0),
        }
    }

    /// Height an interrupted archive index build got to, if one was left.
    pub(crate) fn index_build_marker(&self) -> Result<Option<u64>> {
        match self.meta(META_INDEX_BUILD)? {
            Some(v) => Ok(Some(u64_le(&v, "index build marker")?)),
            None => Ok(None),
        }
    }

    fn pruned(&self, height: u64) -> Result<Option<StoreError>> {
        let from = self.bodies_from()?;
        Ok((height > 0 && height < from).then_some(StoreError::Pruned {
            height,
            available_from: from,
        }))
    }

    // ---- headers and blocks ------------------------------------------------

    pub fn header_record(&self, hash: &Hash32) -> Result<Option<HeaderRecord>> {
        get_header(&self.bytes(HEADERS)?, hash)
    }

    /// Hash of the main-chain block at `height`.
    pub fn main_hash(&self, height: u64) -> Result<Option<Hash32>> {
        get_main(&self.u64s(MAIN)?, height)
    }

    pub fn header_at(&self, height: u64) -> Result<Option<BlockHeader>> {
        match self.main_hash(height)? {
            Some(h) => Ok(self.header_record(&h)?.map(|r| r.header)),
            None => Ok(None),
        }
    }

    /// Up to `count` main-chain headers from height `from` upwards.
    pub fn headers_range(&self, from: u64, count: usize) -> Result<Vec<BlockHeader>> {
        let main = self.u64s(MAIN)?;
        let headers = self.bytes(HEADERS)?;
        let mut out = Vec::new();
        for e in main.range(from..)?.take(count) {
            let (h, hash) = e?;
            let hash = h32(hash.value())?;
            let rec = get_header(&headers, &hash)?.ok_or_else(|| {
                StoreError::corrupt_at(
                    "header record",
                    Some(h.value()),
                    Some(hash),
                    "main-chain header missing",
                )
            })?;
            out.push(rec.header);
        }
        Ok(out)
    }

    /// (timestamp, difficulty) of up to `n` main-chain blocks ending at the
    /// tip, oldest first.
    pub fn recent_history(&self, n: usize) -> Result<Vec<(u64, u128)>> {
        let tip = self.tip()?.height();
        let from = tip.saturating_add(1).saturating_sub(n as u64);
        Ok(self
            .headers_range(from, n)?
            .iter()
            .map(|h| (h.timestamp, h.difficulty))
            .collect())
    }

    pub(crate) fn branch_history(&self, hash: &Hash32) -> Result<Vec<(u64, u128)>> {
        branch_history(&self.bytes(HEADERS)?, hash)
    }

    /// MMR root over the first `leaves` blocks.
    pub(crate) fn mmr_root(&self, leaves: u64) -> Result<Hash32> {
        let peaks = load_peaks(&self.u64s(MMR)?, leaves)?;
        Ok(mmr::root(&peaks, leaves))
    }

    pub fn is_main(&self, hash: &Hash32) -> Result<bool> {
        let Some(rec) = self.header_record(hash)? else {
            return Ok(false);
        };
        Ok(self.main_hash(rec.header.height)? == Some(*hash))
    }

    /// Whether the body of this block is stored.
    pub fn has_block(&self, hash: &Hash32) -> Result<bool> {
        Ok(self.bytes(BLOCKS)?.get(hash.as_slice())?.is_some())
    }

    /// A stored block (main chain or side branch) with its encoded size.
    /// `Err(Corrupt)` when the stored body does not verify, `Err(Pruned)`
    /// when it is a main-chain block below the pruning window.
    pub fn block_and_size(&self, hash: &Hash32) -> Result<Option<(Block, usize)>> {
        if let Some(b) = load_block(&self.bytes(BLOCKS)?, hash)? {
            return Ok(Some(b));
        }
        if let Some(rec) = self.header_record(hash)?
            && self.main_hash(rec.header.height)? == Some(*hash)
            && let Some(e) = self.pruned(rec.header.height)?
        {
            return Err(e);
        }
        Ok(None)
    }

    pub fn block(&self, hash: &Hash32) -> Result<Option<Block>> {
        Ok(self.block_and_size(hash)?.map(|(b, _)| b))
    }

    /// A main-chain block and its encoded size.
    pub fn block_and_size_at(&self, height: u64) -> Result<Option<(Block, usize)>> {
        match self.main_hash(height)? {
            Some(h) => self.block_and_size(&h).map_err(|e| at_height(e, height)),
            None => Ok(None),
        }
    }

    pub fn block_at(&self, height: u64) -> Result<Option<Block>> {
        Ok(self.block_and_size_at(height)?.map(|(b, _)| b))
    }

    /// Size, counts, reward figures and spent outputs of a main-chain block.
    pub fn block_info(&self, hash: &Hash32) -> Result<Option<BlockInfo>> {
        let Some(rec) = self.header_record(hash)? else {
            return Ok(None);
        };
        let height = rec.header.height;
        if self.main_hash(height)? != Some(*hash) {
            return Ok(None);
        }
        let Some(v) = self.u64s(INFO)?.get_at(height)? else {
            return Ok(None);
        };
        let mut info = decode_info(&v)?;
        if height > 0 {
            match self.bytes(UNDO)?.get_vec(hash)? {
                Some(raw) => {
                    info.spent = UndoRecord::decode(&raw)
                        .map_err(|e| at_height(e, height))?
                        .spent;
                }
                None => {
                    return Err(self.pruned(height)?.unwrap_or_else(|| {
                        StoreError::corrupt_at("undo record", Some(height), Some(*hash), "missing")
                    }));
                }
            }
        }
        Ok(Some(info))
    }

    /// Up to `count` main-chain blocks from height `from` upwards, without
    /// their bodies (available at every height in every mode).
    pub fn block_summaries(&self, from: u64, count: usize) -> Result<Vec<BlockSummary>> {
        let main = self.u64s(MAIN)?;
        let headers = self.bytes(HEADERS)?;
        let infos = self.u64s(INFO)?;
        let mut out = Vec::new();
        for e in main.range(from..)?.take(count) {
            let (h, hash) = e?;
            let height = h.value();
            let hash = h32(hash.value())?;
            let missing = |what| StoreError::corrupt_at(what, Some(height), Some(hash), "missing");
            let rec = get_header(&headers, &hash)?.ok_or_else(|| missing("header record"))?;
            let info = infos.get_at(height)?.ok_or_else(|| missing("block info"))?;
            out.push(BlockSummary {
                height,
                hash,
                header: rec.header,
                info: decode_info(&info)?,
            });
        }
        Ok(out)
    }

    // ---- transactions, outputs, names, filters -----------------------------

    /// Where a main-chain transaction is.
    pub fn tx_location(&self, txid: &Hash32) -> Result<Option<TxLocation>> {
        let Some(v) = self.bytes(TXINDEX)?.get_vec(txid)? else {
            return Ok(None);
        };
        let (height, index) = decode_tx_location(&v)?;
        let block = self.main_hash(height)?.ok_or_else(|| {
            StoreError::corrupt_at(
                "transaction index entry",
                Some(height),
                None,
                "names a height that is not on the main chain",
            )
        })?;
        Ok(Some(TxLocation {
            height,
            block,
            index,
        }))
    }

    pub fn tx_height(&self, txid: &Hash32) -> Result<Option<u64>> {
        Ok(self.tx_location(txid)?.map(|l| l.height))
    }

    /// A main-chain transaction with its place. `Err(Pruned)` when its block
    /// body is no longer kept.
    pub fn tx(&self, txid: &Hash32) -> Result<Option<TxRecord>> {
        let Some(location) = self.tx_location(txid)? else {
            return Ok(None);
        };
        let wrong = |detail: &str| {
            StoreError::corrupt_at(
                "transaction index entry",
                Some(location.height),
                Some(location.block),
                detail,
            )
        };
        let block = self
            .block(&location.block)?
            .ok_or_else(|| wrong("block body missing"))?;
        let tx = block
            .txs
            .into_iter()
            .nth(location.index as usize)
            .ok_or_else(|| wrong("position beyond the block"))?;
        if tx.txid() != *txid {
            return Err(wrong("names another transaction"));
        }
        Ok(Some(TxRecord { location, tx }))
    }

    /// The unspent output at `outpoint`.
    pub fn utxo(&self, outpoint: &OutPoint) -> Result<Option<Utxo>> {
        get_utxo(&self.bytes(UTXOS)?, outpoint)
    }

    /// The record of `name`, if it was ever registered (it may have expired).
    pub fn name(&self, name: &[u8]) -> Result<Option<NameRecord>> {
        get_name(&self.bytes(NAMES)?, name)
    }

    fn name_info_of(&self, name: &[u8], record: NameRecord, tip: u64) -> Result<NameInfo> {
        let (owner, target) = match self.utxo(&record.outpoint)? {
            Some(Utxo {
                output: TxOut::Name {
                    commitment, target, ..
                },
                ..
            }) => (Some(commitment), Some(target)),
            _ => (None, None),
        };
        Ok(NameInfo {
            name: name.to_vec(),
            record,
            owner,
            target,
            active: record.is_active(tip),
            live: record.is_live(tip, self.grace),
        })
    }

    /// The record of `name` with the owner and target of the output that
    /// holds it, and whether it is active and live at the tip.
    pub fn name_info(&self, name: &[u8]) -> Result<Option<NameInfo>> {
        let Some(record) = self.name(name)? else {
            return Ok(None);
        };
        let tip = self.tip()?.height();
        Ok(Some(self.name_info_of(name, record, tip)?))
    }

    /// All name records in name order (expired ones included).
    pub fn names(&self, offset: u64, limit: usize) -> Result<Page<NameInfo>> {
        let tip = self.tip()?.height();
        let table = self.bytes(NAMES)?;
        let mut items = Vec::new();
        let mut more = false;
        for e in table.iter()?.skip(usize_of(offset)) {
            let (k, v) = e?;
            if items.len() >= limit {
                more = true;
                break;
            }
            items.push(self.name_info_of(k.value(), decode_name(v.value())?, tip)?);
        }
        let next = more.then(|| offset.saturating_add(items.len() as u64));
        Ok(Page { items, next })
    }

    /// The compact filter of a main-chain block, verified against the
    /// header's `filter_hash`.
    pub fn filter(&self, hash: &Hash32) -> Result<Option<Vec<u8>>> {
        let Some(rec) = self.header_record(hash)? else {
            return Ok(None);
        };
        let height = rec.header.height;
        if self.main_hash(height)? != Some(*hash) {
            return Ok(None);
        }
        match self.bytes(FILTERS)?.get_vec(hash)? {
            Some(f) => {
                if filter_hash(&f) != rec.header.filter_hash {
                    return Err(StoreError::corrupt_at(
                        "filter",
                        Some(height),
                        Some(*hash),
                        "does not match the header's filter hash",
                    ));
                }
                Ok(Some(f))
            }
            None => Err(self.pruned(height)?.unwrap_or_else(|| {
                StoreError::corrupt_at("filter", Some(height), Some(*hash), "missing")
            })),
        }
    }

    pub fn filter_at(&self, height: u64) -> Result<Option<Vec<u8>>> {
        match self.main_hash(height)? {
            Some(h) => self.filter(&h),
            None => Ok(None),
        }
    }

    /// MMR inclusion proof of block `leaf` in the MMR committed by the header
    /// at `at_height` (the MMR over the blocks `0..at_height`). `None` when
    /// `leaf >= at_height` or the chain is shorter.
    pub fn mmr_proof(&self, leaf: u64, at_height: u64) -> Result<Option<MmrProof>> {
        if at_height > self.tip()?.mmr_leaves() {
            return Ok(None);
        }
        let table = self.u64s(MMR)?;
        let reader = MmrReader {
            table: &table,
            error: Cell::new(None),
        };
        let proof = mmr::prove(&reader, at_height, leaf);
        if let Some(e) = reader.error.take() {
            return Err(e);
        }
        Ok(proof)
    }

    // ---- rewards -----------------------------------------------------------

    /// Unpaid reward account of a miner.
    pub fn account(&self, owner: &Hash32) -> Result<Option<Account>> {
        get_account(&self.bytes(ACCOUNTS)?, owner)
    }

    /// Reward pool balance (minted but not yet credited to shares).
    pub fn pool(&self) -> Result<u64> {
        match self.meta(META_POOL)? {
            Some(v) => u64_le(&v, "reward pool"),
            None => Err(StoreError::corrupt("reward pool", "missing")),
        }
    }

    /// Height at which a share was credited on the main chain.
    pub fn share_height(&self, hash: &Hash32) -> Result<Option<u64>> {
        match self.bytes(SHARES)?.get_vec(hash)? {
            Some(v) => Ok(Some(u64_le(&v, "share index entry")?)),
            None => Ok(None),
        }
    }

    /// Payouts made by the main-chain block at `height`.
    pub fn payouts_at(&self, height: u64) -> Result<Vec<Payout>> {
        match self.u64s(PAYOUTS)?.get_at(height)? {
            Some(v) => decode_payouts(&v),
            None => Ok(vec![]),
        }
    }

    /// The first `limit` accounts of the payout queue, in payout order
    /// (first credit, then owner).
    pub fn due_accounts(&self, limit: usize) -> Result<Vec<(Hash32, Account)>> {
        load_due(&self.bytes(DUE)?, &self.bytes(ACCOUNTS)?, u64::MAX, limit)
    }

    /// The unpaid account of `owner`, when it becomes eligible and how many
    /// accounts are ahead of it.
    pub fn payout_info(&self, owner: &Hash32) -> Result<Option<PayoutInfo>> {
        let Some(account) = self.account(owner)? else {
            return Ok(None);
        };
        let key = due_key(account.since, owner);
        let mut ahead = 0u64;
        for e in self.bytes(DUE)?.range::<&[u8]>(..key.as_slice())? {
            e?;
            ahead += 1;
        }
        Ok(Some(PayoutInfo {
            owner: *owner,
            account,
            due_height: account.due_height(self.payout_interval),
            queue_position: ahead,
        }))
    }

    // ---- supply and digest -------------------------------------------------

    fn totals(&self) -> Result<Totals> {
        match self.meta(META_TOTALS)? {
            Some(v) => Totals::from_bytes(&v),
            None => Err(StoreError::corrupt("supply totals", "missing")),
        }
    }

    /// The running supply totals at the tip (specification section 10.2).
    pub fn supply(&self) -> Result<Supply> {
        let height = self.tip()?.height();
        let totals = self.totals()?;
        Ok(Supply {
            height,
            issued: qubiqoin_core::emission::issued_through(height),
            pool: self.pool()?,
            unpaid_credits: totals.unpaid,
            utxo_total: totals.utxo,
            immature_rewards: totals.immature,
        })
    }

    /// Recomputes the totals from the tables (every unspent output, every
    /// account) and checks them against the running totals and against
    /// `issued == pool + unpaid + utxo_total`. Reads the whole unspent set.
    pub fn verify_supply(&self) -> Result<Supply> {
        let running = self.supply()?;
        let height = running.height;
        let (mut utxo, mut immature, mut unpaid) = (0u128, 0u128, 0u128);
        let maturity = self.maturity;
        self.bytes(UTXOS)?.for_each(&mut |k, v| {
            outpoint_from_key(k)
                .ok_or_else(|| StoreError::corrupt("unspent output", "key has a wrong length"))?;
            let u = decode_utxo(v)?;
            utxo += u.output.value() as u128;
            if u.reward && u.height.saturating_add(maturity) > height.saturating_add(1) {
                immature += u.output.value() as u128;
            }
            Ok(())
        })?;
        let due = self.bytes(DUE)?;
        let mut n_accounts = 0u64;
        self.bytes(ACCOUNTS)?.for_each(&mut |k, v| {
            let owner = h32(k)?;
            let a = decode_account(v)?;
            if due.get(due_key(a.since, &owner).as_slice())?.is_none() {
                return Err(StoreError::Inconsistent(
                    "an account is missing from the payout queue".into(),
                ));
            }
            unpaid += a.amount as u128;
            n_accounts += 1;
            Ok(())
        })?;
        if due.len()? != n_accounts {
            return Err(StoreError::Inconsistent(
                "the payout queue has entries without an account".into(),
            ));
        }
        if utxo != running.utxo_total as u128
            || immature != running.immature_rewards as u128
            || unpaid != running.unpaid_credits as u128
        {
            return Err(StoreError::Inconsistent(format!(
                "running totals differ from the tables at height {height}: outputs {} vs {utxo}, immature {} vs {immature}, unpaid {} vs {unpaid}",
                running.utxo_total, running.immature_rewards, running.unpaid_credits
            )));
        }
        if !running.is_balanced() {
            return Err(StoreError::SupplyInvariant {
                height,
                issued: running.issued,
                pool: running.pool,
                unpaid: running.unpaid_credits,
                utxo_total: running.utxo_total,
            });
        }
        Ok(running)
    }

    /// A digest of the complete consensus state at the tip: every unspent
    /// output in outpoint order with its height and reward flag, every name
    /// record, the pool, every account (which fixes the payout order), every
    /// credited share, the hash of every main-chain block and the MMR root.
    ///
    /// Byte for byte the digest of `qubiqoin_core::testutil::MemChain` for
    /// the same chain. Reads the whole state.
    pub fn state_digest(&self) -> Result<Hash32> {
        let tip = self.tip()?;
        let mut h = Sha3_256::new();
        h.update((STATE_DIGEST_TAG.len() as u16).to_le_bytes());
        h.update(STATE_DIGEST_TAG.as_bytes());
        let utxos = self.bytes(UTXOS)?;
        h.update(utxos.len()?.to_le_bytes());
        utxos.for_each(&mut |k, v| {
            let o = outpoint_from_key(k)
                .ok_or_else(|| StoreError::corrupt("unspent output", "key has a wrong length"))?;
            let u = decode_utxo(v)?;
            let out = u.output.to_bytes();
            h.update(o.txid);
            h.update(o.index.to_le_bytes());
            h.update((out.len() as u32).to_le_bytes());
            h.update(&out);
            h.update(u.height.to_le_bytes());
            h.update([u.reward as u8]);
            Ok(())
        })?;
        let names = self.bytes(NAMES)?;
        h.update(names.len()?.to_le_bytes());
        names.for_each(&mut |k, v| {
            let rec = decode_name(v)?;
            h.update((k.len() as u32).to_le_bytes());
            h.update(k);
            h.update(rec.to_bytes());
            Ok(())
        })?;
        h.update(self.pool()?.to_le_bytes());
        let accounts = self.bytes(ACCOUNTS)?;
        h.update(accounts.len()?.to_le_bytes());
        accounts.for_each(&mut |k, v| {
            let a = decode_account(v)?;
            h.update(h32(k)?);
            h.update(a.to_bytes());
            Ok(())
        })?;
        let shares = self.bytes(SHARES)?;
        h.update(shares.len()?.to_le_bytes());
        shares.for_each(&mut |k, _| {
            h.update(h32(k)?);
            Ok(())
        })?;
        let main = self.u64s(MAIN)?;
        let n = tip.mmr_leaves();
        h.update(n.to_le_bytes());
        let mut seen = 0u64;
        for e in main.range(0..n)? {
            let (height, hash) = e?;
            if height.value() != seen {
                return Err(StoreError::corrupt_at(
                    "main-chain index",
                    Some(seen),
                    None,
                    "height missing",
                ));
            }
            h.update(h32(hash.value())?);
            seen += 1;
        }
        if seen != n {
            return Err(StoreError::corrupt_at(
                "main-chain index",
                Some(seen),
                None,
                "height missing",
            ));
        }
        h.update(self.mmr_root(n)?);
        Ok(h.finalize().into())
    }

    /// Checks the stored records of the main-chain blocks at heights
    /// `from..=to`: header record, body, undo record and filter. Returns
    /// what is damaged or missing; an empty list means all of it verifies.
    pub fn verify_integrity(&self, from: u64, to: u64) -> Result<Vec<IntegrityIssue>> {
        let tip = self.tip()?.height();
        let bodies_from = self.bodies_from()?;
        let main = self.u64s(MAIN)?;
        let headers = self.bytes(HEADERS)?;
        let blocks = self.bytes(BLOCKS)?;
        let undo = self.bytes(UNDO)?;
        let filters = self.bytes(FILTERS)?;
        let mut issues = Vec::new();
        for height in from..=to.min(tip) {
            let Some(hash) = get_main(&main, height)? else {
                issues.push(IntegrityIssue {
                    height,
                    hash: [0; 32],
                    kind: IssueKind::HeaderMissing,
                });
                continue;
            };
            let mut issue = |kind| {
                issues.push(IntegrityIssue { height, hash, kind });
            };
            let header = match get_header(&headers, &hash) {
                Ok(Some(rec)) => Some(rec.header),
                Ok(None) => {
                    issue(IssueKind::HeaderMissing);
                    None
                }
                Err(StoreError::Corrupt { .. }) => {
                    issue(IssueKind::HeaderCorrupt);
                    None
                }
                Err(e) => return Err(e),
            };
            if height > 0 && height < bodies_from {
                continue;
            }
            match blocks.get_vec(&hash)? {
                None => issue(IssueKind::BodyMissing),
                Some(v) => {
                    if decode_block(&v, &hash).is_err() {
                        issue(IssueKind::BodyCorrupt);
                    }
                }
            }
            if height > 0 {
                match undo.get_vec(&hash)? {
                    None => issue(IssueKind::UndoMissing),
                    Some(v) => match UndoRecord::decode(&v) {
                        Ok(u) if u.height == height => {}
                        _ => issue(IssueKind::UndoCorrupt),
                    },
                }
            }
            match filters.get_vec(&hash)? {
                None => issue(IssueKind::FilterMissing),
                Some(f) => {
                    if header.is_some_and(|h| filter_hash(&f) != h.filter_hash) {
                        issue(IssueKind::FilterCorrupt);
                    }
                }
            }
        }
        Ok(issues)
    }

    // ---- validation view ---------------------------------------------------

    /// A validation view at `tip` with the reward state of the next block
    /// read in advance for `owners`.
    pub(crate) fn view_for(
        &self,
        tip: &Tip,
        owners: impl IntoIterator<Item = Hash32>,
        strict: bool,
    ) -> Result<View> {
        let accounts = self.bytes(ACCOUNTS)?;
        let due = self.bytes(DUE)?;
        let reward = RewardState::load(
            &accounts,
            &due,
            self.pool()?,
            owners,
            tip.height().saturating_add(1),
            self.payout_interval,
        )?;
        Ok(View {
            utxos: self.bytes(UTXOS)?,
            names: self.bytes(NAMES)?,
            shares: self.bytes(SHARES)?,
            accounts,
            due,
            main: self.u64s(MAIN)?,
            tip_height: tip.height(),
            tip_hash: tip.hash,
            reward,
            strict,
            failed: Cell::new(false),
            fail_utxo: self.fail_utxo,
        })
    }

    // ---- archive queries ---------------------------------------------------

    /// Balance and counts of one address (archive).
    pub fn address_summary(&self, commitment: &Hash32) -> Result<AddressSummary> {
        let bal = match self
            .index(IDX_BAL, "address balance")?
            .get_vec(commitment)?
        {
            Some(v) => Balance::from_bytes(&v)?,
            None => Balance::default(),
        };
        let tip = self.tip()?.height();
        // Reward outputs created at height c are immature while
        // c + maturity > tip + 1.
        let first_immature = tip.saturating_add(2).saturating_sub(self.maturity);
        let lo = hist_key(commitment, first_immature, 0);
        let hi = hist_key(commitment, u64::MAX, u32::MAX);
        let mut immature = 0u64;
        for e in self
            .index(IDX_REWARD, "address balance")?
            .range::<&[u8]>(lo.as_slice()..=hi.as_slice())?
        {
            let (_, v) = e?;
            immature = immature.saturating_add(u64_le(v.value(), "reward index")?);
        }
        let lo = hist_key(commitment, 0, 0);
        let first_seen_height = match self
            .index(IDX_HIST, "address history")?
            .range::<&[u8]>(lo.as_slice()..=hi.as_slice())?
            .next()
        {
            Some(e) => {
                let (k, _) = e?;
                Some(hist_height(k.value())?.0)
            }
            None => None,
        };
        Ok(AddressSummary {
            confirmed: bal.total.saturating_sub(immature),
            immature,
            utxo_count: bal.utxos,
            tx_count: bal.txs,
            first_seen_height,
        })
    }

    /// The unspent outputs of one address in outpoint order (archive).
    pub fn address_utxos(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> Result<Page<UtxoEntry>> {
        let idx = self.index(IDX_UTXO, "address outputs")?;
        let utxos = self.bytes(UTXOS)?;
        let lo = index::utxo_key(
            commitment,
            &OutPoint {
                txid: [0; 32],
                index: 0,
            },
        );
        let hi = index::utxo_key(
            commitment,
            &OutPoint {
                txid: [0xff; 32],
                index: u32::MAX,
            },
        );
        let mut items = Vec::new();
        let mut more = false;
        for e in idx
            .range::<&[u8]>(lo.as_slice()..=hi.as_slice())?
            .skip(usize_of(offset))
        {
            let (k, _) = e?;
            if items.len() >= limit {
                more = true;
                break;
            }
            let outpoint = k
                .value()
                .get(32..)
                .and_then(outpoint_from_key)
                .ok_or_else(|| StoreError::corrupt("address index", "key has a wrong length"))?;
            let utxo = get_utxo(&utxos, &outpoint)?.ok_or_else(|| {
                StoreError::Inconsistent(
                    "the address index names an output that is not unspent".into(),
                )
            })?;
            items.push(UtxoEntry { outpoint, utxo });
        }
        let next = more.then(|| offset.saturating_add(items.len() as u64));
        Ok(Page { items, next })
    }

    /// The history of one address, newest first (archive): every transaction
    /// that spent from it or paid to it, and every reward payout to it.
    pub fn address_txs(
        &self,
        commitment: &Hash32,
        offset: u64,
        limit: usize,
    ) -> Result<Page<AddressTx>> {
        let idx = self.index(IDX_HIST, "address history")?;
        let lo = hist_key(commitment, 0, 0);
        let hi = hist_key(commitment, u64::MAX, u32::MAX);
        let mut items = Vec::new();
        let mut more = false;
        for e in idx
            .range::<&[u8]>(lo.as_slice()..=hi.as_slice())?
            .rev()
            .skip(usize_of(offset))
        {
            let (k, v) = e?;
            if items.len() >= limit {
                more = true;
                break;
            }
            let (height, position) = hist_height(k.value())?;
            let (txid, received, sent, reward) = decode_hist(v.value())?;
            items.push(AddressTx {
                height,
                position,
                txid,
                received,
                sent,
                reward,
            });
        }
        let next = more.then(|| offset.saturating_add(items.len() as u64));
        Ok(Page { items, next })
    }

    /// Every operation on a name, newest first (archive).
    pub fn name_history(&self, name: &[u8]) -> Result<Vec<NameEvent>> {
        let idx = self.index(IDX_NAME, "name history")?;
        let prefix = name_prefix(name);
        let mut out = Vec::new();
        idx.for_prefix(&prefix, &mut |k, v| {
            let tail = k.get(prefix.len()..).unwrap_or_default();
            let bad = || StoreError::corrupt("name history index", "key has a wrong length");
            let height = u64::from_be_bytes(
                tail.get(..8)
                    .and_then(|b| b.try_into().ok())
                    .ok_or_else(bad)?,
            );
            let position = u32::from_be_bytes(
                tail.get(8..)
                    .and_then(|b| b.try_into().ok())
                    .ok_or_else(bad)?,
            );
            let (txid, op, owner, target, index) = decode_name_row(v)?;
            out.push(NameEvent {
                height,
                position,
                txid,
                op,
                owner,
                target,
                outpoint: OutPoint { txid, index },
            });
            Ok(true)
        })?;
        out.reverse();
        Ok(out)
    }

    /// Addresses by balance, largest first (archive). The balance counts
    /// every unspent output of the address, immature rewards included.
    pub fn rich_list(&self, offset: u64, limit: usize) -> Result<Page<RichEntry>> {
        let idx = self.index(IDX_RICH, "rich list")?;
        let mut items = Vec::new();
        let mut more = false;
        for e in idx.iter()?.rev().skip(usize_of(offset)) {
            let (k, _) = e?;
            if items.len() >= limit {
                more = true;
                break;
            }
            items.push(rich_entry(k.value())?);
        }
        let next = more.then(|| offset.saturating_add(items.len() as u64));
        Ok(Page { items, next })
    }

    /// Every non-zero address balance, largest first (archive).
    pub fn balances(&self) -> Result<Vec<u64>> {
        let idx = self.index(IDX_RICH, "balances")?;
        let mut out = Vec::new();
        for e in idx.iter()?.rev() {
            let (k, _) = e?;
            out.push(rich_entry(k.value())?.balance);
        }
        Ok(out)
    }

    /// Number of addresses and total balance per band (archive). `bounds`
    /// are the band limits in qubit; the bands are `[0, b0)`, `[b0, b1)`,
    /// .., `[b_last, infinity)`. Addresses with a zero balance are not
    /// counted.
    pub fn distribution(&self, bounds: &[u64]) -> Result<Vec<DistributionBand>> {
        let idx = self.index(IDX_RICH, "distribution")?;
        let mut limits: Vec<u64> = bounds.iter().copied().filter(|b| *b > 0).collect();
        limits.sort_unstable();
        limits.dedup();
        let mut bands: Vec<DistributionBand> = (0..=limits.len())
            .map(|i| DistributionBand {
                min: if i == 0 {
                    0
                } else {
                    limits.get(i - 1).copied().unwrap_or(0)
                },
                max: limits.get(i).copied(),
                addresses: 0,
                total: 0,
            })
            .collect();
        for e in idx.iter()? {
            let (k, _) = e?;
            let balance = rich_entry(k.value())?.balance;
            let i = limits.partition_point(|b| *b <= balance);
            if let Some(band) = bands.get_mut(i) {
                band.addresses += 1;
                band.total = band.total.saturating_add(balance);
            }
        }
        Ok(bands)
    }

    /// The transaction input that spent `outpoint` on the main chain (archive).
    pub fn spent_by(&self, outpoint: &OutPoint) -> Result<Option<SpentBy>> {
        match self
            .index(IDX_SPENT, "spent-by index")?
            .get_vec(&outpoint_key(outpoint))?
        {
            Some(v) => {
                let (txid, height, input) = decode_spent_by(&v)?;
                Ok(Some(SpentBy {
                    txid,
                    height,
                    input,
                }))
            }
            None => Ok(None),
        }
    }
}

fn at_height(e: StoreError, height: u64) -> StoreError {
    match e {
        StoreError::Corrupt {
            what, hash, detail, ..
        } => StoreError::corrupt_at(what, Some(height), hash, detail),
        e => e,
    }
}

/// (height, position) of a history key.
fn hist_height(key: &[u8]) -> Result<(u64, u32)> {
    let bad = || StoreError::corrupt("history index", "key has a wrong length");
    let height = u64::from_be_bytes(
        key.get(32..40)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(bad)?,
    );
    let pos = u32::from_be_bytes(
        key.get(40..44)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(bad)?,
    );
    Ok((height, pos))
}

fn rich_entry(key: &[u8]) -> Result<RichEntry> {
    let bad = || StoreError::corrupt("rich list index", "key has a wrong length");
    Ok(RichEntry {
        balance: u64::from_be_bytes(
            key.get(..8)
                .and_then(|b| b.try_into().ok())
                .ok_or_else(bad)?,
        ),
        commitment: key
            .get(8..)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(bad)?,
    })
}

/// Whether `position` in an address history is a reward payout.
pub fn is_payout_position(position: u32) -> bool {
    position >= PAYOUT_POSITION_BASE
}

macro_rules! delegate {
    ($($name:ident($($a:ident : $t:ty),*) -> $r:ty;)*) => {
        impl Chain {
            $(
                #[doc = concat!("[`Snapshot::", stringify!($name), "`] on a fresh snapshot.")]
                pub fn $name(&self $(, $a: $t)*) -> Result<$r> {
                    self.snapshot()?.$name($($a),*)
                }
            )*
        }
    };
}

delegate! {
    header_record(hash: &Hash32) -> Option<HeaderRecord>;
    header_at(height: u64) -> Option<BlockHeader>;
    headers_range(from: u64, count: usize) -> Vec<BlockHeader>;
    recent_history(n: usize) -> Vec<(u64, u128)>;
    main_hash(height: u64) -> Option<Hash32>;
    is_main(hash: &Hash32) -> bool;
    has_block(hash: &Hash32) -> bool;
    block(hash: &Hash32) -> Option<Block>;
    block_at(height: u64) -> Option<Block>;
    block_and_size_at(height: u64) -> Option<(Block, usize)>;
    block_info(hash: &Hash32) -> Option<BlockInfo>;
    block_summaries(from: u64, count: usize) -> Vec<BlockSummary>;
    tx_location(txid: &Hash32) -> Option<TxLocation>;
    tx_height(txid: &Hash32) -> Option<u64>;
    tx(txid: &Hash32) -> Option<TxRecord>;
    utxo(outpoint: &OutPoint) -> Option<Utxo>;
    name(name: &[u8]) -> Option<NameRecord>;
    name_info(name: &[u8]) -> Option<NameInfo>;
    names(offset: u64, limit: usize) -> Page<NameInfo>;
    filter(hash: &Hash32) -> Option<Vec<u8>>;
    filter_at(height: u64) -> Option<Vec<u8>>;
    mmr_proof(leaf: u64, at_height: u64) -> Option<MmrProof>;
    account(owner: &Hash32) -> Option<Account>;
    pool() -> u64;
    share_height(hash: &Hash32) -> Option<u64>;
    payouts_at(height: u64) -> Vec<Payout>;
    due_accounts(limit: usize) -> Vec<(Hash32, Account)>;
    payout_info(owner: &Hash32) -> Option<PayoutInfo>;
    verify_supply() -> Supply;
    state_digest() -> Hash32;
    verify_integrity(from: u64, to: u64) -> Vec<IntegrityIssue>;
    address_summary(commitment: &Hash32) -> AddressSummary;
    address_utxos(commitment: &Hash32, offset: u64, limit: usize) -> Page<UtxoEntry>;
    address_txs(commitment: &Hash32, offset: u64, limit: usize) -> Page<AddressTx>;
    name_history(name: &[u8]) -> Vec<NameEvent>;
    rich_list(offset: u64, limit: usize) -> Page<RichEntry>;
    balances() -> Vec<u64>;
    distribution(bounds: &[u64]) -> Vec<DistributionBand>;
    spent_by(outpoint: &OutPoint) -> Option<SpentBy>;
}
