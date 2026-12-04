// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! Table definitions, key encodings and the checksum frame.
//!
//! Every table maps bytes (or a `u64` height or position) to bytes. Upstream's
//! shielded tables (nullifiers, note tree, roots, leaf starts, frontiers,
//! assets) are gone; `utxos`, `names`, `filters`, `side`, `info` and the
//! archive indexes are new.

use crate::error::{Result, StoreError};
use qubiqoin_core::{Hash32, OutPoint};
use qubiqoin_crypto::hash::blake3;
use redb::{ReadableTable, TableDefinition};

pub(crate) type BytesDef = TableDefinition<'static, &'static [u8], &'static [u8]>;
pub(crate) type U64Def = TableDefinition<'static, u64, &'static [u8]>;

/// Block hash -> header record (header, cumulative work, status), framed.
pub(crate) const HEADERS: BytesDef = TableDefinition::new("headers");
/// Block hash -> block body, framed. Main chain and side branches.
pub(crate) const BLOCKS: BytesDef = TableDefinition::new("blocks");
/// Height -> hash of the main-chain block.
pub(crate) const MAIN: U64Def = TableDefinition::new("main");
/// Block hash -> undo record of a main-chain block, framed.
pub(crate) const UNDO: BytesDef = TableDefinition::new("undo");
/// MMR position -> node.
pub(crate) const MMR: U64Def = TableDefinition::new("mmr");
pub(crate) const META: BytesDef = TableDefinition::new("meta");
/// Transaction id -> height (u64) and position (u32) on the main chain.
pub(crate) const TXINDEX: BytesDef = TableDefinition::new("txindex");
/// Share hash -> height (u64) of the main-chain block that credited it.
pub(crate) const SHARES: BytesDef = TableDefinition::new("shares");
/// Miner owner -> unpaid reward account.
pub(crate) const ACCOUNTS: BytesDef = TableDefinition::new("accounts");
/// (since, big-endian) ++ owner -> empty: accounts ordered by payout due time.
pub(crate) const DUE: BytesDef = TableDefinition::new("due");
/// Height -> payouts made by that main-chain block.
pub(crate) const PAYOUTS: U64Def = TableDefinition::new("payouts");
/// Outpoint key -> unspent output.
pub(crate) const UTXOS: BytesDef = TableDefinition::new("utxos");
/// Name bytes -> name record.
pub(crate) const NAMES: BytesDef = TableDefinition::new("names");
/// Block hash -> compact filter of a main-chain block.
pub(crate) const FILTERS: BytesDef = TableDefinition::new("filters");
/// Block hash -> (work, height, bytes, sequence) of a stored body that is
/// not on the main chain.
pub(crate) const SIDE: BytesDef = TableDefinition::new("side");
/// Height -> size, counts and reward figures of the main-chain block.
pub(crate) const INFO: U64Def = TableDefinition::new("info");

// Archive indexes (present only in archive mode).
/// commitment ++ outpoint key -> empty.
pub(crate) const IDX_UTXO: BytesDef = TableDefinition::new("idx_utxo");
/// commitment ++ height (BE) ++ payout index (BE) -> value: unspent reward outputs.
pub(crate) const IDX_REWARD: BytesDef = TableDefinition::new("idx_reward");
/// commitment ++ height (BE) ++ position (BE) -> txid, received, sent, reward flag.
pub(crate) const IDX_HIST: BytesDef = TableDefinition::new("idx_hist");
/// name length ++ name ++ height (BE) ++ position (BE) -> name operation.
pub(crate) const IDX_NAME: BytesDef = TableDefinition::new("idx_name");
/// commitment -> balance, unspent output count, history count.
pub(crate) const IDX_BAL: BytesDef = TableDefinition::new("idx_bal");
/// balance (BE) ++ commitment -> empty: the rich list.
pub(crate) const IDX_RICH: BytesDef = TableDefinition::new("idx_rich");
/// Outpoint key -> spending txid, height, input index.
pub(crate) const IDX_SPENT: BytesDef = TableDefinition::new("idx_spent");

pub(crate) const INDEX_TABLES: [BytesDef; 7] = [
    IDX_UTXO, IDX_REWARD, IDX_HIST, IDX_NAME, IDX_BAL, IDX_RICH, IDX_SPENT,
];

pub(crate) const META_GENESIS: &[u8] = b"genesis";
pub(crate) const META_TIP: &[u8] = b"tip";
pub(crate) const META_POOL: &[u8] = b"pool";
/// Running totals: unspent output value, immature rewards, unpaid credits.
pub(crate) const META_TOTALS: &[u8] = b"totals";
pub(crate) const META_MODE: &[u8] = b"mode";
/// Lowest main-chain height whose body, undo record and filter are kept.
pub(crate) const META_BODIES_FROM: &[u8] = b"bodies_from";
pub(crate) const META_SCHEMA: &[u8] = b"schema";
/// Height up to which an interrupted archive index build got.
pub(crate) const META_INDEX_BUILD: &[u8] = b"index_build";

pub(crate) const SCHEMA_VERSION: u32 = 1;

/// Length of the checksum appended to framed records.
pub(crate) const CHECKSUM_LEN: usize = 32;

/// `payload || BLAKE3(payload)`.
pub(crate) fn frame(payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(payload.len() + CHECKSUM_LEN);
    v.extend_from_slice(payload);
    v.extend_from_slice(&blake3(payload));
    v
}

/// The payload of a framed record, or `None` when the checksum does not match.
pub(crate) fn unframe(bytes: &[u8]) -> Option<&[u8]> {
    let split = bytes.len().checked_sub(CHECKSUM_LEN)?;
    let (payload, sum) = bytes.split_at(split);
    (blake3(payload).as_slice() == sum).then_some(payload)
}

/// `txid || index (big-endian)`: sorts like [`OutPoint`]'s ordering.
pub(crate) fn outpoint_key(o: &OutPoint) -> [u8; 36] {
    let mut k = [0u8; 36];
    k[..32].copy_from_slice(&o.txid);
    k[32..].copy_from_slice(&o.index.to_be_bytes());
    k
}

pub(crate) fn outpoint_from_key(k: &[u8]) -> Option<OutPoint> {
    let k: &[u8; 36] = k.try_into().ok()?;
    Some(OutPoint {
        txid: k[..32].try_into().ok()?,
        index: u32::from_be_bytes(k[32..].try_into().ok()?),
    })
}

pub(crate) fn due_key(since: u64, owner: &Hash32) -> [u8; 40] {
    let mut k = [0u8; 40];
    k[..8].copy_from_slice(&since.to_be_bytes());
    k[8..].copy_from_slice(owner);
    k
}

pub(crate) fn h32(v: &[u8]) -> Result<Hash32> {
    v.try_into()
        .map_err(|_| StoreError::corrupt("hash", format!("length {}", v.len())))
}

pub(crate) fn u64_le(v: &[u8], what: &'static str) -> Result<u64> {
    Ok(u64::from_le_bytes(v.try_into().map_err(|_| {
        StoreError::corrupt(what, format!("length {}", v.len()))
    })?))
}

/// Called with every (key, value) of a scan.
pub(crate) type Each<'a> = dyn FnMut(&[u8], &[u8]) -> Result<()> + 'a;
/// Called with every (key, value) of a scan; returns whether to go on.
pub(crate) type EachWhile<'a> = dyn FnMut(&[u8], &[u8]) -> Result<bool> + 'a;

/// Read access to a bytes-to-bytes table, whether it belongs to a read
/// snapshot or to the write transaction in progress.
pub(crate) trait Kv {
    fn get_vec(&self, key: &[u8]) -> Result<Option<Vec<u8>>>;
    /// Keys `<= hi` in ascending order, at most `limit`.
    fn keys_upto(&self, hi: &[u8], limit: usize) -> Result<Vec<Vec<u8>>>;
    /// Every entry in key order.
    fn for_each(&self, f: &mut Each<'_>) -> Result<()>;
    /// Entries whose key starts with `prefix`, in key order.
    fn for_prefix(&self, prefix: &[u8], f: &mut EachWhile<'_>) -> Result<()>;
    fn count(&self) -> Result<u64>;
}

impl<T: ReadableTable<&'static [u8], &'static [u8]>> Kv for T {
    fn get_vec(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self.get(key)?.map(|g| g.value().to_vec()))
    }
    fn keys_upto(&self, hi: &[u8], limit: usize) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for e in self.range::<&[u8]>(..=hi)? {
            if out.len() >= limit {
                break;
            }
            let (k, _) = e?;
            out.push(k.value().to_vec());
        }
        Ok(out)
    }
    fn for_each(&self, f: &mut Each<'_>) -> Result<()> {
        for e in self.iter()? {
            let (k, v) = e?;
            f(k.value(), v.value())?;
        }
        Ok(())
    }
    fn for_prefix(&self, prefix: &[u8], f: &mut EachWhile<'_>) -> Result<()> {
        for e in self.range::<&[u8]>(prefix..)? {
            let (k, v) = e?;
            if !k.value().starts_with(prefix) || !f(k.value(), v.value())? {
                break;
            }
        }
        Ok(())
    }
    fn count(&self) -> Result<u64> {
        Ok(self.len()?)
    }
}

/// Read access to a `u64`-keyed table.
pub(crate) trait KvU64 {
    fn get_at(&self, key: u64) -> Result<Option<Vec<u8>>>;
    fn last_key(&self) -> Result<Option<u64>>;
}

impl<T: ReadableTable<u64, &'static [u8]>> KvU64 for T {
    fn get_at(&self, key: u64) -> Result<Option<Vec<u8>>> {
        Ok(self.get(key)?.map(|g| g.value().to_vec()))
    }
    fn last_key(&self) -> Result<Option<u64>> {
        Ok(self.last()?.map(|(k, _)| k.value()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_detect_any_flipped_byte() {
        let framed = frame(b"some payload");
        assert_eq!(unframe(&framed), Some(&b"some payload"[..]));
        for i in 0..framed.len() {
            let mut bad = framed.clone();
            bad[i] ^= 0x40;
            assert_eq!(unframe(&bad), None, "byte {i}");
        }
        assert_eq!(unframe(&framed[..framed.len() - 1]), None);
        assert_eq!(unframe(&[]), None);
        assert_eq!(unframe(&frame(b"")), Some(&b""[..]));
    }

    #[test]
    fn outpoint_keys_sort_like_outpoints() {
        let mut points = Vec::new();
        for t in [0u8, 1, 200] {
            for index in [0u32, 1, 255, 256, 65_536, u32::MAX] {
                points.push(OutPoint {
                    txid: [t; 32],
                    index,
                });
            }
        }
        let mut by_key = points.clone();
        by_key.sort_by_key(outpoint_key);
        points.sort();
        assert_eq!(by_key, points);
        for p in &points {
            assert_eq!(outpoint_from_key(&outpoint_key(p)), Some(*p));
        }
        assert_eq!(outpoint_from_key(&[0; 35]), None);
    }
}
