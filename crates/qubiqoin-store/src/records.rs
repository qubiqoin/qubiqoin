// Derived from Genoryn Krypton (krypton-store/src/lib.rs); see NOTICE.

//! Encodings of the stored records. Every decoder returns an error on bytes
//! it does not accept; none panics.

use crate::error::{Result, StoreError};
use crate::tables::{frame, unframe};
use crate::types::{BlockInfo, HeaderRecord, NodeMode};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::names::NameRecord;
use qubiqoin_core::params::{MAX_BLOCK_BYTES, MAX_PAYOUTS_PER_BLOCK};
use qubiqoin_core::reward::{Account, Payout};
use qubiqoin_core::{Block, BlockHeader, CoreError, Hash32, OutPoint, TxOut};

fn bad(what: &'static str) -> impl Fn(CoreError) -> StoreError {
    move |e| StoreError::corrupt(what, e.to_string())
}

// ---- headers ---------------------------------------------------------------

pub(crate) fn encode_header_record(rec: &HeaderRecord) -> Vec<u8> {
    let mut w = Writer(rec.header.to_bytes());
    w.u128(rec.work).u8(rec.status);
    frame(&w.0)
}

pub(crate) fn decode_header_record(bytes: &[u8]) -> Result<HeaderRecord> {
    const WHAT: &str = "header record";
    let payload =
        unframe(bytes).ok_or_else(|| StoreError::corrupt(WHAT, "checksum does not match"))?;
    let mut r = Reader::new(payload);
    let header = BlockHeader::from_reader(&mut r).map_err(bad(WHAT))?;
    let work = r.u128().map_err(bad(WHAT))?;
    let status = r.u8().map_err(bad(WHAT))?;
    r.finish().map_err(bad(WHAT))?;
    if !(1..=3).contains(&status) {
        return Err(StoreError::corrupt(WHAT, "unknown status"));
    }
    Ok(HeaderRecord {
        header,
        work,
        status,
    })
}

// ---- block bodies ----------------------------------------------------------

pub(crate) fn encode_block(block: &Block) -> Vec<u8> {
    frame(&block.to_bytes())
}

/// Decodes a stored body: the checksum must match, the bytes must decode and
/// the header must hash to the key the body is stored under.
pub(crate) fn decode_block(bytes: &[u8], hash: &Hash32) -> Result<(Block, usize)> {
    const WHAT: &str = "block body";
    let err = |d: String| StoreError::corrupt_at(WHAT, None, Some(*hash), d);
    let payload = unframe(bytes).ok_or_else(|| err("checksum does not match".into()))?;
    let block = Block::from_bytes(payload).map_err(|e| err(e.to_string()))?;
    if block.hash() != *hash {
        return Err(err("stored under another block's hash".into()));
    }
    Ok((block, payload.len()))
}

// ---- unspent outputs -------------------------------------------------------

/// `TxOut || height u64 || reward u8`.
pub(crate) fn encode_utxo(u: &Utxo) -> Vec<u8> {
    let mut w = Writer::with_capacity(u.output.encoded_len() + 9);
    u.output.encode(&mut w);
    w.u64(u.height).u8(u.reward as u8);
    w.0
}

fn read_utxo(r: &mut Reader, what: &'static str) -> Result<Utxo> {
    let output = TxOut::decode(r).map_err(bad(what))?;
    let height = r.u64().map_err(bad(what))?;
    let reward = match r.u8().map_err(bad(what))? {
        0 => false,
        1 => true,
        _ => return Err(StoreError::corrupt(what, "reward flag is not 0 or 1")),
    };
    Ok(Utxo {
        output,
        height,
        reward,
    })
}

pub(crate) fn decode_utxo(bytes: &[u8]) -> Result<Utxo> {
    const WHAT: &str = "unspent output";
    let mut r = Reader::new(bytes);
    let u = read_utxo(&mut r, WHAT)?;
    r.finish().map_err(bad(WHAT))?;
    Ok(u)
}

// ---- small fixed records ---------------------------------------------------

pub(crate) fn decode_account(bytes: &[u8]) -> Result<Account> {
    Account::from_bytes(bytes)
        .ok_or_else(|| StoreError::corrupt("account", format!("length {}", bytes.len())))
}

pub(crate) fn decode_name(bytes: &[u8]) -> Result<NameRecord> {
    NameRecord::from_bytes(bytes)
        .ok_or_else(|| StoreError::corrupt("name record", format!("length {}", bytes.len())))
}

pub(crate) fn encode_payouts(v: &[Payout]) -> Vec<u8> {
    let mut w = Writer::default();
    w.u32(v.len() as u32);
    for p in v {
        w.raw(&p.owner).u64(p.value);
    }
    w.0
}

pub(crate) fn decode_payouts(b: &[u8]) -> Result<Vec<Payout>> {
    const WHAT: &str = "payouts";
    let mut r = Reader::new(b);
    let n = r.u32().map_err(bad(WHAT))? as usize;
    if n > MAX_PAYOUTS_PER_BLOCK {
        return Err(StoreError::corrupt(WHAT, "too many payouts"));
    }
    let mut v = Vec::with_capacity(n);
    for _ in 0..n {
        v.push(Payout {
            owner: r.array().map_err(bad(WHAT))?,
            value: r.u64().map_err(bad(WHAT))?,
        });
    }
    r.finish().map_err(bad(WHAT))?;
    Ok(v)
}

pub(crate) fn encode_tx_location(height: u64, index: u32) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[..8].copy_from_slice(&height.to_le_bytes());
    b[8..].copy_from_slice(&index.to_le_bytes());
    b
}

pub(crate) fn decode_tx_location(b: &[u8]) -> Result<(u64, u32)> {
    let b: &[u8; 12] = b
        .try_into()
        .map_err(|_| StoreError::corrupt("transaction index entry", "wrong length"))?;
    let (h, i) = b.split_at(8);
    Ok((
        u64::from_le_bytes(h.try_into().unwrap_or_default()),
        u32::from_le_bytes(i.try_into().unwrap_or_default()),
    ))
}

/// The running totals of the supply invariant besides the pool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Totals {
    /// Sum of the values of all unspent outputs.
    pub utxo: u64,
    /// Part of `utxo`: reward outputs the next block cannot spend yet.
    pub immature: u64,
    /// Sum of all unpaid account balances.
    pub unpaid: u64,
}

impl Totals {
    pub fn to_bytes(self) -> [u8; 24] {
        let mut b = [0u8; 24];
        b[..8].copy_from_slice(&self.utxo.to_le_bytes());
        b[8..16].copy_from_slice(&self.immature.to_le_bytes());
        b[16..].copy_from_slice(&self.unpaid.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        const WHAT: &str = "supply totals";
        let mut r = Reader::new(b);
        let t = Self {
            utxo: r.u64().map_err(bad(WHAT))?,
            immature: r.u64().map_err(bad(WHAT))?,
            unpaid: r.u64().map_err(bad(WHAT))?,
        };
        r.finish().map_err(bad(WHAT))?;
        Ok(t)
    }
}

/// A stored body that is not on the main chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SideEntry {
    pub work: u128,
    pub height: u64,
    pub bytes: u64,
    /// Order of arrival.
    pub seq: u64,
}

impl SideEntry {
    pub fn to_bytes(self) -> Vec<u8> {
        let mut w = Writer::with_capacity(40);
        w.u128(self.work)
            .u64(self.height)
            .u64(self.bytes)
            .u64(self.seq);
        w.0
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        const WHAT: &str = "side-branch entry";
        let mut r = Reader::new(b);
        let e = Self {
            work: r.u128().map_err(bad(WHAT))?,
            height: r.u64().map_err(bad(WHAT))?,
            bytes: r.u64().map_err(bad(WHAT))?,
            seq: r.u64().map_err(bad(WHAT))?,
        };
        r.finish().map_err(bad(WHAT))?;
        Ok(e)
    }
}

/// Count, bytes and next sequence number of the side-branch bodies. Kept in
/// memory and counted from the `side` table at open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SideCounters {
    pub count: u64,
    pub bytes: u64,
    pub seq: u64,
}

/// The node mode record carries a checksum: a damaged record must not be
/// read as another mode (a wrong mode could prune or drop indexes).
pub(crate) fn encode_mode(m: NodeMode) -> Vec<u8> {
    let mut w = Writer::default();
    match m {
        NodeMode::Full => w.u8(0).u64(0),
        NodeMode::Archive => w.u8(1).u64(0),
        NodeMode::Pruned { keep } => w.u8(2).u64(keep),
    };
    frame(&w.0)
}

pub(crate) fn decode_mode(b: &[u8]) -> Result<NodeMode> {
    const WHAT: &str = "node mode";
    let b = unframe(b).ok_or_else(|| StoreError::corrupt(WHAT, "checksum does not match"))?;
    let mut r = Reader::new(b);
    let kind = r.u8().map_err(bad(WHAT))?;
    let keep = r.u64().map_err(bad(WHAT))?;
    r.finish().map_err(bad(WHAT))?;
    match kind {
        0 => Ok(NodeMode::Full),
        1 => Ok(NodeMode::Archive),
        2 => Ok(NodeMode::Pruned { keep }),
        _ => Err(StoreError::corrupt(WHAT, "unknown mode")),
    }
}

/// The stored part of [`BlockInfo`] (everything but `spent`).
pub(crate) fn encode_info(i: &BlockInfo) -> Vec<u8> {
    let mut w = Writer::with_capacity(64);
    w.u64(i.size as u64)
        .u32(i.n_txs)
        .u32(i.n_shares)
        .u64(i.fees)
        .u64(i.subsidy)
        .u64(i.credited)
        .u64(i.pool_after)
        .u32(i.n_payouts)
        .u64(i.payout_total);
    w.0
}

pub(crate) fn decode_info(b: &[u8]) -> Result<BlockInfo> {
    const WHAT: &str = "block info";
    let mut r = Reader::new(b);
    let i = BlockInfo {
        size: usize::try_from(r.u64().map_err(bad(WHAT))?)
            .map_err(|_| StoreError::corrupt(WHAT, "size out of range"))?,
        n_txs: r.u32().map_err(bad(WHAT))?,
        n_shares: r.u32().map_err(bad(WHAT))?,
        fees: r.u64().map_err(bad(WHAT))?,
        subsidy: r.u64().map_err(bad(WHAT))?,
        credited: r.u64().map_err(bad(WHAT))?,
        pool_after: r.u64().map_err(bad(WHAT))?,
        n_payouts: r.u32().map_err(bad(WHAT))?,
        payout_total: r.u64().map_err(bad(WHAT))?,
        spent: Vec::new(),
    };
    r.finish().map_err(bad(WHAT))?;
    Ok(i)
}

// ---- undo ------------------------------------------------------------------

/// What the archive indexes need to forget a block without its body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ArchiveUndo {
    /// History rows the block added: (commitment, position).
    pub hist: Vec<(Hash32, u32)>,
    /// Name-history rows the block added: (name, position).
    pub names: Vec<(Vec<u8>, u32)>,
    /// Every outpoint the block's transactions spent (also outputs created
    /// earlier in the same block).
    pub spent_by: Vec<OutPoint>,
}

/// Everything needed to undo one main-chain block exactly, without its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UndoRecord {
    pub height: u64,
    /// Pool and running totals before the block.
    pub prev_pool: u64,
    pub prev_totals: Totals,
    /// Outputs of earlier blocks the block spent, exactly as they were.
    pub spent: Vec<(OutPoint, Utxo)>,
    /// Outputs the block added to the unspent set.
    pub created: Vec<OutPoint>,
    /// For every name the block touched: the record before it.
    pub names: Vec<(Vec<u8>, Option<NameRecord>)>,
    /// For every account the block touched: the account before it.
    pub accounts: Vec<(Hash32, Option<Account>)>,
    /// Shares the block credited.
    pub shares: Vec<Hash32>,
    /// Ids of the block's transactions, in block order.
    pub txids: Vec<Hash32>,
    pub archive: Option<ArchiveUndo>,
}

const UNDO_VERSION: u8 = 1;
/// No list in an undo record can have more entries than a block has bytes.
const MAX_UNDO_ITEMS: usize = MAX_BLOCK_BYTES;

impl UndoRecord {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.u8(UNDO_VERSION)
            .u64(self.height)
            .u64(self.prev_pool)
            .raw(&self.prev_totals.to_bytes());
        w.u32(self.spent.len() as u32);
        for (o, u) in &self.spent {
            o.encode(&mut w);
            u.output.encode(&mut w);
            w.u64(u.height).u8(u.reward as u8);
        }
        w.u32(self.created.len() as u32);
        for o in &self.created {
            o.encode(&mut w);
        }
        w.u32(self.names.len() as u32);
        for (name, old) in &self.names {
            w.u8(name.len() as u8).raw(name);
            match old {
                Some(r) => w.u8(1).raw(&r.to_bytes()),
                None => w.u8(0),
            };
        }
        w.u32(self.accounts.len() as u32);
        for (owner, old) in &self.accounts {
            w.raw(owner);
            match old {
                Some(a) => w.u8(1).raw(&a.to_bytes()),
                None => w.u8(0),
            };
        }
        w.u32(self.shares.len() as u32);
        for s in &self.shares {
            w.raw(s);
        }
        w.u32(self.txids.len() as u32);
        for t in &self.txids {
            w.raw(t);
        }
        match &self.archive {
            None => {
                w.u8(0);
            }
            Some(a) => {
                w.u8(1).u32(a.hist.len() as u32);
                for (c, pos) in &a.hist {
                    w.raw(c).u32(*pos);
                }
                w.u32(a.names.len() as u32);
                for (name, pos) in &a.names {
                    w.u8(name.len() as u8).raw(name).u32(*pos);
                }
                w.u32(a.spent_by.len() as u32);
                for o in &a.spent_by {
                    o.encode(&mut w);
                }
            }
        }
        frame(&w.0)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        const WHAT: &str = "undo record";
        let payload =
            unframe(bytes).ok_or_else(|| StoreError::corrupt(WHAT, "checksum does not match"))?;
        let mut r = Reader::new(payload);
        let e = bad(WHAT);
        let count = |r: &mut Reader| -> Result<usize> {
            let n = r.u32().map_err(bad(WHAT))? as usize;
            if n > MAX_UNDO_ITEMS || n > r.remaining() {
                return Err(StoreError::corrupt(WHAT, "count exceeds the record"));
            }
            Ok(n)
        };
        let flag = |r: &mut Reader| -> Result<bool> {
            match r.u8().map_err(bad(WHAT))? {
                0 => Ok(false),
                1 => Ok(true),
                _ => Err(StoreError::corrupt(WHAT, "flag is not 0 or 1")),
            }
        };
        let name = |r: &mut Reader| -> Result<Vec<u8>> {
            let n = r.u8().map_err(bad(WHAT))? as usize;
            Ok(r.take(n).map_err(bad(WHAT))?.to_vec())
        };
        if r.u8().map_err(&e)? != UNDO_VERSION {
            return Err(StoreError::corrupt(WHAT, "unknown version"));
        }
        let height = r.u64().map_err(&e)?;
        let prev_pool = r.u64().map_err(&e)?;
        let prev_totals = Totals::from_bytes(r.take(24).map_err(&e)?)?;
        let n = count(&mut r)?;
        let mut spent = Vec::with_capacity(n);
        for _ in 0..n {
            let o = OutPoint::decode(&mut r).map_err(&e)?;
            spent.push((o, read_utxo(&mut r, WHAT)?));
        }
        let n = count(&mut r)?;
        let mut created = Vec::with_capacity(n);
        for _ in 0..n {
            created.push(OutPoint::decode(&mut r).map_err(&e)?);
        }
        let n = count(&mut r)?;
        let mut names = Vec::with_capacity(n);
        for _ in 0..n {
            let nm = name(&mut r)?;
            let old = if flag(&mut r)? {
                Some(decode_name(r.take(52).map_err(&e)?)?)
            } else {
                None
            };
            names.push((nm, old));
        }
        let n = count(&mut r)?;
        let mut accounts = Vec::with_capacity(n);
        for _ in 0..n {
            let owner: Hash32 = r.array().map_err(&e)?;
            let old = if flag(&mut r)? {
                Some(decode_account(r.take(16).map_err(&e)?)?)
            } else {
                None
            };
            accounts.push((owner, old));
        }
        let n = count(&mut r)?;
        let mut shares = Vec::with_capacity(n);
        for _ in 0..n {
            shares.push(r.array().map_err(&e)?);
        }
        let n = count(&mut r)?;
        let mut txids = Vec::with_capacity(n);
        for _ in 0..n {
            txids.push(r.array().map_err(&e)?);
        }
        let archive = if flag(&mut r)? {
            let n = count(&mut r)?;
            let mut hist = Vec::with_capacity(n);
            for _ in 0..n {
                hist.push((r.array().map_err(&e)?, r.u32().map_err(&e)?));
            }
            let n = count(&mut r)?;
            let mut nms = Vec::with_capacity(n);
            for _ in 0..n {
                let nm = name(&mut r)?;
                nms.push((nm, r.u32().map_err(&e)?));
            }
            let n = count(&mut r)?;
            let mut spent_by = Vec::with_capacity(n);
            for _ in 0..n {
                spent_by.push(OutPoint::decode(&mut r).map_err(&e)?);
            }
            Some(ArchiveUndo {
                hist,
                names: nms,
                spent_by,
            })
        } else {
            None
        };
        r.finish().map_err(&e)?;
        Ok(Self {
            height,
            prev_pool,
            prev_totals,
            spent,
            created,
            names,
            accounts,
            shares,
            txids,
            archive,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::tx::NameOp;

    fn sample_undo() -> UndoRecord {
        let name_out = TxOut::Name {
            value: 7,
            commitment: [3; 32],
            op: NameOp::Register { salt: [9; 32] },
            name: b"qubiq".to_vec(),
            target: [4; 32],
        };
        UndoRecord {
            height: 77,
            prev_pool: 123_456,
            prev_totals: Totals {
                utxo: 10,
                immature: 3,
                unpaid: 5,
            },
            spent: vec![
                (
                    OutPoint {
                        txid: [1; 32],
                        index: 2,
                    },
                    Utxo {
                        output: TxOut::Pay {
                            value: 99,
                            commitment: [2; 32],
                        },
                        height: 5,
                        reward: true,
                    },
                ),
                (
                    OutPoint {
                        txid: [5; 32],
                        index: 0,
                    },
                    Utxo {
                        output: name_out,
                        height: 9,
                        reward: false,
                    },
                ),
            ],
            created: vec![OutPoint {
                txid: [6; 32],
                index: 1,
            }],
            names: vec![
                (b"qubiq".to_vec(), None),
                (
                    b"abc".to_vec(),
                    Some(NameRecord {
                        outpoint: OutPoint {
                            txid: [7; 32],
                            index: 3,
                        },
                        expiry: 100,
                        registered: 40,
                    }),
                ),
            ],
            accounts: vec![
                ([8; 32], None),
                (
                    [9; 32],
                    Some(Account {
                        amount: 55,
                        since: 70,
                    }),
                ),
            ],
            shares: vec![[10; 32], [11; 32]],
            txids: vec![[12; 32]],
            archive: Some(ArchiveUndo {
                hist: vec![([2; 32], 0), ([3; 32], 0x8000_0001)],
                names: vec![(b"qubiq".to_vec(), 0)],
                spent_by: vec![OutPoint {
                    txid: [1; 32],
                    index: 2,
                }],
            }),
        }
    }

    #[test]
    fn undo_roundtrip_and_no_panic_on_damage() {
        let u = sample_undo();
        let bytes = u.encode();
        assert_eq!(UndoRecord::decode(&bytes).unwrap(), u);
        let mut plain = u.clone();
        plain.archive = None;
        assert_eq!(UndoRecord::decode(&plain.encode()).unwrap(), plain);
        // Any flipped byte is caught by the checksum.
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 1;
            assert!(UndoRecord::decode(&b).is_err(), "byte {i}");
        }
        // Damaged payloads with a matching checksum: an error, never a panic.
        let payload = unframe(&bytes).unwrap().to_vec();
        for cut in 0..payload.len() {
            assert!(UndoRecord::decode(&frame(&payload[..cut])).is_err());
        }
        for i in 0..payload.len() {
            let mut p = payload.clone();
            p[i] = p[i].wrapping_add(0x55);
            let _ = UndoRecord::decode(&frame(&p));
        }
        let mut long = payload.clone();
        long.push(0);
        assert!(UndoRecord::decode(&frame(&long)).is_err());
    }

    #[test]
    fn small_records_roundtrip() {
        let u = sample_undo();
        for (_, utxo) in &u.spent {
            assert_eq!(decode_utxo(&encode_utxo(utxo)).unwrap(), *utxo);
        }
        assert!(decode_utxo(&[]).is_err());
        assert!(decode_utxo(&[0; 5]).is_err());
        for m in [
            NodeMode::Full,
            NodeMode::Archive,
            NodeMode::Pruned { keep: 2_880 },
        ] {
            assert_eq!(decode_mode(&encode_mode(m)).unwrap(), m);
        }
        assert!(decode_mode(&[9; 9]).is_err());
        assert!(decode_mode(&frame(&[9; 9])).is_err());
        // One flipped bit never reads as another mode.
        let good = encode_mode(NodeMode::Full);
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 2;
            assert!(decode_mode(&bad).is_err());
        }
        let p = vec![
            Payout {
                owner: [1; 32],
                value: 5,
            },
            Payout {
                owner: [2; 32],
                value: 6,
            },
        ];
        assert_eq!(decode_payouts(&encode_payouts(&p)).unwrap(), p);
        assert!(decode_payouts(&[255, 255, 255, 255]).is_err());
        assert_eq!(
            decode_tx_location(&encode_tx_location(9, 4)).unwrap(),
            (9, 4)
        );
        let t = Totals {
            utxo: 1,
            immature: 2,
            unpaid: 3,
        };
        assert_eq!(Totals::from_bytes(&t.to_bytes()).unwrap(), t);
        let s = SideEntry {
            work: 1 << 100,
            height: 4,
            bytes: 308,
            seq: 9,
        };
        assert_eq!(SideEntry::from_bytes(&s.to_bytes()).unwrap(), s);
    }
}
