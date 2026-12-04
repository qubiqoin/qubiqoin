//! The archive indexes: per-address unspent outputs, history and balance, the
//! rich list, name history and the spent-by index.
//!
//! They are derived data. Every change is made inside the transaction that
//! connects or disconnects the block, and a block's changes are undone
//! exactly from its undo record, without its body.

use crate::error::{Result, StoreError};
use crate::records::ArchiveUndo;
use crate::tables::{
    IDX_BAL, IDX_HIST, IDX_NAME, IDX_REWARD, IDX_RICH, IDX_SPENT, IDX_UTXO, outpoint_key,
};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::reward::{Payout, payout_outpoint};
use qubiqoin_core::{Block, Hash32, OutPoint, TxOut};
use redb::{ReadableTable, Table, WriteTransaction};
use std::collections::{BTreeMap, HashMap};

type Bt<'t> = Table<'t, &'static [u8], &'static [u8]>;

/// Position of payout number `j` in an address history.
pub(crate) const PAYOUT_POSITION_BASE: u32 = 0x8000_0000;

pub(crate) struct Idx<'t> {
    pub utxo: Bt<'t>,
    pub reward: Bt<'t>,
    pub hist: Bt<'t>,
    pub name: Bt<'t>,
    pub bal: Bt<'t>,
    pub rich: Bt<'t>,
    pub spent: Bt<'t>,
}

impl<'t> Idx<'t> {
    pub fn open(w: &'t WriteTransaction) -> Result<Self> {
        Ok(Self {
            utxo: w.open_table(IDX_UTXO)?,
            reward: w.open_table(IDX_REWARD)?,
            hist: w.open_table(IDX_HIST)?,
            name: w.open_table(IDX_NAME)?,
            bal: w.open_table(IDX_BAL)?,
            rich: w.open_table(IDX_RICH)?,
            spent: w.open_table(IDX_SPENT)?,
        })
    }
}

// ---- keys and values -------------------------------------------------------

pub(crate) fn utxo_key(commitment: &Hash32, o: &OutPoint) -> [u8; 68] {
    let mut k = [0u8; 68];
    k[..32].copy_from_slice(commitment);
    k[32..].copy_from_slice(&outpoint_key(o));
    k
}

/// `commitment || height (BE) || position (BE)`: the key of a history row
/// and of an unspent reward output.
pub(crate) fn hist_key(commitment: &Hash32, height: u64, pos: u32) -> [u8; 44] {
    let mut k = [0u8; 44];
    k[..32].copy_from_slice(commitment);
    k[32..40].copy_from_slice(&height.to_be_bytes());
    k[40..].copy_from_slice(&pos.to_be_bytes());
    k
}

pub(crate) fn name_prefix(name: &[u8]) -> Vec<u8> {
    let mut k = Vec::with_capacity(1 + name.len() + 12);
    k.push(name.len() as u8);
    k.extend_from_slice(name);
    k
}

pub(crate) fn name_key(name: &[u8], height: u64, pos: u32) -> Vec<u8> {
    let mut k = name_prefix(name);
    k.extend_from_slice(&height.to_be_bytes());
    k.extend_from_slice(&pos.to_be_bytes());
    k
}

pub(crate) fn rich_key(balance: u64, commitment: &Hash32) -> [u8; 40] {
    let mut k = [0u8; 40];
    k[..8].copy_from_slice(&balance.to_be_bytes());
    k[8..].copy_from_slice(commitment);
    k
}

/// Balance, unspent output count and history count of one commitment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Balance {
    pub total: u64,
    pub utxos: u64,
    pub txs: u64,
}

impl Balance {
    pub fn to_bytes(self) -> [u8; 24] {
        let mut b = [0u8; 24];
        b[..8].copy_from_slice(&self.total.to_le_bytes());
        b[8..16].copy_from_slice(&self.utxos.to_le_bytes());
        b[16..].copy_from_slice(&self.txs.to_le_bytes());
        b
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let e = |_| StoreError::corrupt("balance index", "wrong length");
        let mut r = Reader::new(b);
        let v = Self {
            total: r.u64().map_err(e)?,
            utxos: r.u64().map_err(e)?,
            txs: r.u64().map_err(e)?,
        };
        r.finish().map_err(e)?;
        Ok(v)
    }
}

/// One row of an address history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HistRow {
    pub commitment: Hash32,
    pub pos: u32,
    pub txid: Hash32,
    pub received: u64,
    pub sent: u64,
    pub reward: bool,
}

pub(crate) fn encode_hist(row: &HistRow) -> Vec<u8> {
    let mut w = Writer::with_capacity(49);
    w.raw(&row.txid)
        .u64(row.received)
        .u64(row.sent)
        .u8(row.reward as u8);
    w.0
}

pub(crate) fn decode_hist(b: &[u8]) -> Result<(Hash32, u64, u64, bool)> {
    let e = |_| StoreError::corrupt("history index", "wrong length");
    let mut r = Reader::new(b);
    let v = (
        r.array().map_err(e)?,
        r.u64().map_err(e)?,
        r.u64().map_err(e)?,
        r.u8().map_err(e)? != 0,
    );
    r.finish().map_err(e)?;
    Ok(v)
}

/// One row of a name history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NameRow {
    pub name: Vec<u8>,
    pub pos: u32,
    pub txid: Hash32,
    pub op: u8,
    pub owner: Hash32,
    pub target: Hash32,
    pub index: u32,
}

pub(crate) fn encode_name_row(row: &NameRow) -> Vec<u8> {
    let mut w = Writer::with_capacity(101);
    w.raw(&row.txid)
        .u8(row.op)
        .raw(&row.owner)
        .raw(&row.target)
        .u32(row.index);
    w.0
}

/// (txid, op, owner, target, output index).
pub(crate) fn decode_name_row(b: &[u8]) -> Result<(Hash32, u8, Hash32, Hash32, u32)> {
    let e = |_| StoreError::corrupt("name history index", "wrong length");
    let mut r = Reader::new(b);
    let v = (
        r.array().map_err(e)?,
        r.u8().map_err(e)?,
        r.array().map_err(e)?,
        r.array().map_err(e)?,
        r.u32().map_err(e)?,
    );
    r.finish().map_err(e)?;
    Ok(v)
}

pub(crate) fn encode_spent_by(txid: &Hash32, height: u64, input: u32) -> Vec<u8> {
    let mut w = Writer::with_capacity(44);
    w.raw(txid).u64(height).u32(input);
    w.0
}

pub(crate) fn decode_spent_by(b: &[u8]) -> Result<(Hash32, u64, u32)> {
    let e = |_| StoreError::corrupt("spent-by index", "wrong length");
    let mut r = Reader::new(b);
    let v = (
        r.array().map_err(e)?,
        r.u64().map_err(e)?,
        r.u32().map_err(e)?,
    );
    r.finish().map_err(e)?;
    Ok(v)
}

// ---- rows of one block -----------------------------------------------------

/// The history, name and spent-by rows of one block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlockRows {
    pub hist: Vec<HistRow>,
    pub names: Vec<NameRow>,
    /// (spent outpoint, spending txid, input index).
    pub spent_by: Vec<(OutPoint, Hash32, u32)>,
}

impl BlockRows {
    pub fn undo(&self) -> ArchiveUndo {
        ArchiveUndo {
            hist: self.hist.iter().map(|r| (r.commitment, r.pos)).collect(),
            names: self.names.iter().map(|r| (r.name.clone(), r.pos)).collect(),
            spent_by: self.spent_by.iter().map(|(o, _, _)| *o).collect(),
        }
    }
}

/// Computes the rows of `block` at `height`. `spent` holds the outputs of
/// earlier blocks the block spends (from its effects or its undo record) and
/// `payouts` the reward payouts it makes.
pub(crate) fn block_rows(
    block: &Block,
    txids: &[Hash32],
    spent: &[(OutPoint, Utxo)],
    payouts: &[Payout],
) -> Result<BlockRows> {
    let height = block.header.height;
    let earlier: HashMap<OutPoint, &Utxo> = spent.iter().map(|(o, u)| (*o, u)).collect();
    let mut local: HashMap<OutPoint, &TxOut> = HashMap::new();
    let mut rows = BlockRows::default();
    for (pos, (tx, txid)) in block.txs.iter().zip(txids).enumerate() {
        let pos = u32::try_from(pos)
            .map_err(|_| StoreError::Inconsistent("transaction position out of range".into()))?;
        // commitment -> (received, sent)
        let mut touched: BTreeMap<Hash32, (u64, u64)> = BTreeMap::new();
        for (i, input) in tx.inputs.iter().enumerate() {
            let out: &TxOut = match local.get(input) {
                Some(o) => o,
                None => match earlier.get(input) {
                    Some(u) => &u.output,
                    None => {
                        return Err(StoreError::Inconsistent(
                            "an input's spent output is neither in the block nor in its undo data"
                                .into(),
                        ));
                    }
                },
            };
            if let Some(c) = out.commitment() {
                let e = touched.entry(*c).or_default();
                e.1 = e.1.saturating_add(out.value());
            }
            rows.spent_by.push((*input, *txid, i as u32));
        }
        for (j, out) in tx.outputs.iter().enumerate() {
            let index = j as u32;
            if let Some(c) = out.commitment() {
                let e = touched.entry(*c).or_default();
                e.0 = e.0.saturating_add(out.value());
                local.insert(OutPoint { txid: *txid, index }, out);
            }
            if let TxOut::Name {
                commitment,
                op,
                name,
                target,
                ..
            } = out
            {
                rows.names.push(NameRow {
                    name: name.clone(),
                    pos,
                    txid: *txid,
                    op: op.code(),
                    owner: *commitment,
                    target: *target,
                    index,
                });
            }
        }
        for (commitment, (received, sent)) in touched {
            rows.hist.push(HistRow {
                commitment,
                pos,
                txid: *txid,
                received,
                sent,
                reward: false,
            });
        }
    }
    for (j, p) in payouts.iter().enumerate() {
        let j = j as u32;
        rows.hist.push(HistRow {
            commitment: p.owner,
            pos: PAYOUT_POSITION_BASE + j,
            txid: payout_outpoint(&block.header.prev, height, j).txid,
            received: p.value,
            sent: 0,
            reward: true,
        });
    }
    Ok(rows)
}

// ---- applying and undoing --------------------------------------------------

/// Net change of one commitment's balance record.
#[derive(Default)]
struct Delta {
    value: i128,
    utxos: i64,
    txs: i64,
}

fn apply_deltas(idx: &mut Idx<'_>, deltas: BTreeMap<Hash32, Delta>) -> Result<()> {
    for (c, d) in deltas {
        let old = match idx.bal.get(c.as_slice())? {
            Some(v) => Balance::from_bytes(v.value())?,
            None => Balance::default(),
        };
        let neg = || StoreError::Inconsistent("an address balance would become negative".into());
        let new = Balance {
            total: u64::try_from(old.total as i128 + d.value).map_err(|_| neg())?,
            utxos: u64::try_from(old.utxos as i128 + d.utxos as i128).map_err(|_| neg())?,
            txs: u64::try_from(old.txs as i128 + d.txs as i128).map_err(|_| neg())?,
        };
        if new == old {
            continue;
        }
        if old.total > 0 {
            idx.rich.remove(rich_key(old.total, &c).as_slice())?;
        }
        if new.total > 0 {
            idx.rich
                .insert(rich_key(new.total, &c).as_slice(), [].as_slice())?;
        }
        if new == Balance::default() {
            idx.bal.remove(c.as_slice())?;
        } else {
            idx.bal.insert(c.as_slice(), new.to_bytes().as_slice())?;
        }
    }
    Ok(())
}

fn add_utxo(
    idx: &mut Idx<'_>,
    deltas: &mut BTreeMap<Hash32, Delta>,
    o: &OutPoint,
    u: &Utxo,
) -> Result<()> {
    let Some(c) = u.output.commitment() else {
        return Ok(());
    };
    idx.utxo.insert(utxo_key(c, o).as_slice(), [].as_slice())?;
    if u.reward {
        idx.reward.insert(
            hist_key(c, u.height, o.index).as_slice(),
            u.output.value().to_le_bytes().as_slice(),
        )?;
    }
    let d = deltas.entry(*c).or_default();
    d.value += u.output.value() as i128;
    d.utxos += 1;
    Ok(())
}

fn remove_utxo(
    idx: &mut Idx<'_>,
    deltas: &mut BTreeMap<Hash32, Delta>,
    o: &OutPoint,
    u: &Utxo,
) -> Result<()> {
    let Some(c) = u.output.commitment() else {
        return Ok(());
    };
    if idx.utxo.remove(utxo_key(c, o).as_slice())?.is_none() {
        return Err(StoreError::Inconsistent(
            "the address index lacks an output being removed".into(),
        ));
    }
    if u.reward {
        idx.reward
            .remove(hist_key(c, u.height, o.index).as_slice())?;
    }
    let d = deltas.entry(*c).or_default();
    d.value -= u.output.value() as i128;
    d.utxos -= 1;
    Ok(())
}

/// Adds a connected block to the indexes.
pub(crate) fn apply_block(
    idx: &mut Idx<'_>,
    height: u64,
    rows: &BlockRows,
    spent: &[(OutPoint, Utxo)],
    created: &[(OutPoint, Utxo)],
) -> Result<()> {
    let mut deltas: BTreeMap<Hash32, Delta> = BTreeMap::new();
    for row in &rows.hist {
        idx.hist.insert(
            hist_key(&row.commitment, height, row.pos).as_slice(),
            encode_hist(row).as_slice(),
        )?;
        deltas.entry(row.commitment).or_default().txs += 1;
    }
    for row in &rows.names {
        idx.name.insert(
            name_key(&row.name, height, row.pos).as_slice(),
            encode_name_row(row).as_slice(),
        )?;
    }
    for (o, txid, input) in &rows.spent_by {
        idx.spent.insert(
            outpoint_key(o).as_slice(),
            encode_spent_by(txid, height, *input).as_slice(),
        )?;
    }
    for (o, u) in spent {
        remove_utxo(idx, &mut deltas, o, u)?;
    }
    for (o, u) in created {
        add_utxo(idx, &mut deltas, o, u)?;
    }
    apply_deltas(idx, deltas)
}

/// Removes a disconnected block from the indexes. `created` holds the
/// outputs the block added (read from the unspent set before they are
/// removed) and `spent` the outputs it had spent (from its undo record).
pub(crate) fn undo_block(
    idx: &mut Idx<'_>,
    height: u64,
    undo: &ArchiveUndo,
    spent: &[(OutPoint, Utxo)],
    created: &[(OutPoint, Utxo)],
) -> Result<()> {
    let mut deltas: BTreeMap<Hash32, Delta> = BTreeMap::new();
    let missing = || StoreError::Inconsistent("an index row to remove does not exist".into());
    for (commitment, pos) in &undo.hist {
        if idx
            .hist
            .remove(hist_key(commitment, height, *pos).as_slice())?
            .is_none()
        {
            return Err(missing());
        }
        deltas.entry(*commitment).or_default().txs -= 1;
    }
    for (name, pos) in &undo.names {
        if idx
            .name
            .remove(name_key(name, height, *pos).as_slice())?
            .is_none()
        {
            return Err(missing());
        }
    }
    for o in &undo.spent_by {
        if idx.spent.remove(outpoint_key(o).as_slice())?.is_none() {
            return Err(missing());
        }
    }
    for (o, u) in created {
        remove_utxo(idx, &mut deltas, o, u)?;
    }
    for (o, u) in spent {
        add_utxo(idx, &mut deltas, o, u)?;
    }
    apply_deltas(idx, deltas)
}
