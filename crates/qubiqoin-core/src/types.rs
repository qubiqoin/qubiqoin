// Derived from Genoryn Krypton (krypton-core/src/types.rs); see NOTICE.

//! Block headers and blocks with canonical encodings (specification
//! section 8). Transactions are in [`crate::tx`].

use crate::codec::{Reader, Writer};
use crate::params::{ChainParams, MAX_BLOCK_BYTES, MAX_SHARES_PER_BLOCK, MAX_TX_BYTES};
use crate::tx::{MIN_TX_LEN, Transaction};
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};

/// The header version this software produces. Validation looks only at the
/// low 16 bits; the upper 16 are signal bits (specification section 12).
pub const HEADER_VERSION: u32 = 1;
/// Mask of the version number inside `header.version`.
pub const HEADER_VERSION_MASK: u32 = 0xffff;
/// A header is exactly 300 bytes.
pub const HEADER_LEN: usize = 4 + 8 + 32 * 8 + 8 + 16 + 8;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlockHeader {
    pub version: u32,
    pub height: u64,
    #[serde(with = "hex::serde")]
    pub prev: Hash32,
    /// MMR root over all previous blocks (FlyClient commitment).
    #[serde(with = "hex::serde")]
    pub mmr_root: Hash32,
    /// Merkle root of the transactions' `txid`s.
    #[serde(with = "hex::serde")]
    pub tx_root: Hash32,
    /// Merkle root of the transactions' `wtxid`s.
    #[serde(with = "hex::serde")]
    pub witness_root: Hash32,
    /// Commitment to the shares included in this block.
    #[serde(with = "hex::serde")]
    pub share_root: Hash32,
    /// Hash of the block's compact filter.
    #[serde(with = "hex::serde")]
    pub filter_hash: Hash32,
    /// Commitment to the reward payouts this block makes.
    #[serde(with = "hex::serde")]
    pub payout_digest: Hash32,
    /// Policy commitment that receives this header's reward credit (as a
    /// block or as a share). Any 32 bytes are accepted.
    #[serde(with = "hex::serde")]
    pub miner: Hash32,
    pub timestamp: u64,
    #[serde(with = "u128_str")]
    pub difficulty: u128,
    pub nonce: u64,
}

impl BlockHeader {
    fn encode_without_nonce(&self, w: &mut Writer) {
        w.u32(self.version)
            .u64(self.height)
            .raw(&self.prev)
            .raw(&self.mmr_root)
            .raw(&self.tx_root)
            .raw(&self.witness_root)
            .raw(&self.share_root)
            .raw(&self.filter_hash)
            .raw(&self.payout_digest)
            .raw(&self.miner)
            .u64(self.timestamp)
            .u128(self.difficulty);
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(HEADER_LEN);
        self.encode_without_nonce(&mut w);
        w.u64(self.nonce);
        w.0
    }
    /// Strict decoding of the 300 bytes. A header whose version does not
    /// satisfy `version & 0xFFFF == 1` does not decode.
    pub fn from_reader(r: &mut Reader) -> Result<Self> {
        let h = Self {
            version: r.u32()?,
            height: r.u64()?,
            prev: r.array()?,
            mmr_root: r.array()?,
            tx_root: r.array()?,
            witness_root: r.array()?,
            share_root: r.array()?,
            filter_hash: r.array()?,
            payout_digest: r.array()?,
            miner: r.array()?,
            timestamp: r.u64()?,
            difficulty: r.u128()?,
            nonce: r.u64()?,
        };
        if !h.version_is_valid() {
            return Err(CoreError::Decode("unsupported header version"));
        }
        Ok(h)
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        let h = Self::from_reader(&mut r)?;
        r.finish()?;
        Ok(h)
    }
    /// `version & 0xFFFF == 1`. The upper 16 bits are signal bits and are
    /// otherwise unconstrained.
    pub fn version_is_valid(&self) -> bool {
        self.version & HEADER_VERSION_MASK == HEADER_VERSION
    }
    /// Input to KryptoHash (everything except the nonce).
    pub fn pow_hash(&self) -> Hash32 {
        let mut w = Writer::with_capacity(HEADER_LEN);
        self.encode_without_nonce(&mut w);
        tagged(domains::HEADER_POW, &w.0)
    }
    pub fn hash(&self) -> Hash32 {
        tagged(domains::BLOCK, &self.to_bytes())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub header: BlockHeader,
    /// Shares (headers meeting the share target) credited by this block, ascending by hash.
    pub shares: Vec<BlockHeader>,
    pub txs: Vec<Transaction>,
}

impl Block {
    /// `Header || u32 n_shares || Header[n_shares] || u32 n_txs || ( u32 len || Tx )[n_txs]`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(self.encoded_len());
        w.raw(&self.header.to_bytes());
        w.u32(self.shares.len() as u32);
        for s in &self.shares {
            w.raw(&s.to_bytes());
        }
        w.u32(self.txs.len() as u32);
        for t in &self.txs {
            w.bytes(&t.to_bytes());
        }
        w.0
    }
    /// Serialized size in bytes, without serializing.
    pub fn encoded_len(&self) -> usize {
        block_len(
            self.shares.len(),
            self.txs.iter().map(Transaction::encoded_len),
        )
    }
    /// Strict decoding: rejects blocks above the size limit, more than 256
    /// shares, shares that are not strictly ascending by block hash, headers
    /// (the block's or a share's) with an unsupported version, truncation,
    /// trailing bytes, a transaction length prefix that is not exactly the
    /// length of the transaction, and any transaction that
    /// [`Transaction::from_bytes`] rejects.
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        if b.len() > MAX_BLOCK_BYTES {
            return Err(CoreError::Decode("block too large"));
        }
        let mut r = Reader::new(b);
        let header = BlockHeader::from_reader(&mut r)?;
        let n = r.u32()? as usize;
        if n > MAX_SHARES_PER_BLOCK {
            return Err(CoreError::Decode("too many shares"));
        }
        if r.remaining() / HEADER_LEN < n {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut shares = Vec::with_capacity(n);
        let mut last: Option<Hash32> = None;
        for _ in 0..n {
            let s = BlockHeader::from_reader(&mut r)?;
            let hash = s.hash();
            if last.is_some_and(|l| l >= hash) {
                return Err(CoreError::Decode("shares must be strictly ordered by hash"));
            }
            last = Some(hash);
            shares.push(s);
        }
        let n = r.u32()? as usize;
        // Refuse a count the input cannot hold before allocating for it.
        if r.remaining() / (4 + MIN_TX_LEN) < n {
            return Err(CoreError::Decode("unexpected end of input"));
        }
        let mut txs = Vec::with_capacity(n);
        for _ in 0..n {
            let raw = r.slice(MAX_TX_BYTES)?;
            txs.push(Transaction::from_bytes(raw)?);
        }
        r.finish()?;
        Ok(Self {
            header,
            shares,
            txs,
        })
    }
    pub fn hash(&self) -> Hash32 {
        self.header.hash()
    }
}

/// Serialized size of a block with `n_shares` shares and transactions of the
/// given serialized sizes (saturating, so it cannot wrap below the limit).
pub fn block_len(n_shares: usize, tx_lens: impl Iterator<Item = usize>) -> usize {
    let mut len = HEADER_LEN
        .saturating_add(4)
        .saturating_add(HEADER_LEN.saturating_mul(n_shares))
        .saturating_add(4);
    for l in tx_lens {
        len = len.saturating_add(4).saturating_add(l);
    }
    len
}

/// Merkle root of section 8.5 over `leaves` with base tag `T`:
/// no leaves: `H(T + "/empty", "")`; otherwise pairs are combined left to
/// right with `HP(T + "/node", l, r)`, an unpaired last node is promoted
/// unchanged (never duplicated), and the root is `HP(T, r, u64(leaf count))`.
fn merkle_root(root_tag: &str, empty_tag: &str, node_tag: &str, leaves: &[Hash32]) -> Hash32 {
    let mut level: Vec<Hash32> = leaves.to_vec();
    if level.is_empty() {
        return tagged(empty_tag, &[]);
    }
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|c| match c {
                [l, r] => tagged_parts(node_tag, &[l, r]),
                [single] => *single,
                _ => [0; 32],
            })
            .collect();
    }
    let top = level.first().copied().unwrap_or([0; 32]);
    tagged_parts(root_tag, &[&top, &(leaves.len() as u64).to_le_bytes()])
}

/// `tx_root` over transaction ids.
pub fn tx_root_from_ids(txids: &[Hash32]) -> Hash32 {
    merkle_root(
        domains::TX_ROOT,
        domains::TX_ROOT_EMPTY,
        domains::TX_ROOT_NODE,
        txids,
    )
}

/// `witness_root` over witness transaction ids.
pub fn witness_root_from_ids(wtxids: &[Hash32]) -> Hash32 {
    merkle_root(
        domains::WITNESS_ROOT,
        domains::WITNESS_ROOT_EMPTY,
        domains::WITNESS_ROOT_NODE,
        wtxids,
    )
}

/// Binary Merkle root of transaction ids (odd nodes are promoted, never duplicated).
pub fn tx_root(txs: &[Transaction]) -> Hash32 {
    let ids: Vec<Hash32> = txs.iter().map(|t| t.txid()).collect();
    tx_root_from_ids(&ids)
}

/// Binary Merkle root of witness transaction ids.
pub fn witness_root(txs: &[Transaction]) -> Hash32 {
    let ids: Vec<Hash32> = txs.iter().map(|t| t.wtxid()).collect();
    witness_root_from_ids(&ids)
}

/// The genesis block of a network (specification section 13): `version = 1`,
/// `height = 0`, the roots of an empty block, the root of the empty MMR,
/// `miner = 0^32`, `nonce = 0`, the network's genesis time and initial
/// difficulty. No shares, no transactions; its proof of work is not checked
/// and it creates no coins.
pub fn genesis_block(p: &ChainParams) -> Block {
    let header = BlockHeader {
        version: HEADER_VERSION,
        height: 0,
        prev: p.genesis_prev(),
        mmr_root: crate::mmr::root_from_peaks(&[], 0),
        tx_root: tx_root_from_ids(&[]),
        witness_root: witness_root_from_ids(&[]),
        share_root: crate::reward::share_root(&[]),
        filter_hash: crate::filter::filter_hash(&crate::filter::build_filter(&[0; 32], 0, &[])),
        payout_digest: crate::reward::payout_digest(&[]),
        miner: [0; 32],
        timestamp: p.genesis_time,
        difficulty: p.initial_difficulty,
        nonce: 0,
    };
    Block {
        header,
        shares: vec![],
        txs: vec![],
    }
}

mod u128_str {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &u128, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u128, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::Network;

    fn sample_header() -> BlockHeader {
        BlockHeader {
            version: 0x0304_0001,
            height: 0x0102_0304_0506_0708,
            prev: [0x11; 32],
            mmr_root: [0x22; 32],
            tx_root: [0x33; 32],
            witness_root: [0x44; 32],
            share_root: [0x55; 32],
            filter_hash: [0x66; 32],
            payout_digest: [0x77; 32],
            miner: [0x88; 32],
            timestamp: 0x1112_1314_1516_1718,
            difficulty: 0x2122_2324_2526_2728_292a_2b2c_2d2e_2f30,
            nonce: 0x3132_3334_3536_3738,
        }
    }

    #[test]
    fn header_layout_is_exactly_300_bytes() {
        assert_eq!(HEADER_LEN, 300);
        let h = sample_header();
        let b = h.to_bytes();
        assert_eq!(b.len(), 300);
        // Field by field, in the order of specification section 8.1.
        let mut want = Vec::new();
        want.extend_from_slice(&[0x01, 0x00, 0x04, 0x03]);
        want.extend_from_slice(&[8, 7, 6, 5, 4, 3, 2, 1]);
        for fill in [0x11u8, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88] {
            want.extend_from_slice(&[fill; 32]);
        }
        want.extend_from_slice(&[0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11]);
        want.extend_from_slice(&[
            0x30, 0x2f, 0x2e, 0x2d, 0x2c, 0x2b, 0x2a, 0x29, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23,
            0x22, 0x21,
        ]);
        want.extend_from_slice(&[0x38, 0x37, 0x36, 0x35, 0x34, 0x33, 0x32, 0x31]);
        assert_eq!(b, want);
        assert_eq!(BlockHeader::from_bytes(&b).unwrap(), h);
        // The two hashes.
        assert_eq!(h.hash(), tagged("Qubiqoin/block", &b));
        assert_eq!(h.pow_hash(), tagged("Qubiqoin/header/pow", &b[..292]));
        // The nonce changes the block hash and not the proof-of-work input.
        let mut other = h.clone();
        other.nonce += 1;
        assert_ne!(other.hash(), h.hash());
        assert_eq!(other.pow_hash(), h.pow_hash());
        // The miner is inside the proof-of-work input.
        let mut other = h.clone();
        other.miner[0] ^= 1;
        assert_ne!(other.pow_hash(), h.pow_hash());
        // Wrong lengths.
        assert!(BlockHeader::from_bytes(&b[..299]).is_err());
        let mut long = b.clone();
        long.push(0);
        assert_eq!(
            BlockHeader::from_bytes(&long),
            Err(CoreError::Decode("trailing bytes"))
        );
    }

    #[test]
    fn version_rule() {
        let mut h = sample_header();
        for (v, ok) in [
            (1u32, true),
            (0x0001_0001, true),
            (0xffff_0001, true),
            (0x8000_0001, true),
            (0, false),
            (2, false),
            (0x0001_0000, false),
            (0xffff_0002, false),
            (0xffff_ffff, false),
            (0x0000_0101, false),
        ] {
            h.version = v;
            assert_eq!(h.version_is_valid(), ok, "{v:#010x}");
        }
    }

    #[test]
    fn header_json_roundtrip() {
        let h = sample_header();
        let json = serde_json::to_string(&h).unwrap();
        // u128 does not fit a JSON number: the difficulty is a decimal string.
        assert!(json.contains(&format!("\"difficulty\":\"{}\"", h.difficulty)));
        assert!(json.contains(&format!("\"prev\":\"{}\"", "11".repeat(32))));
        assert_eq!(serde_json::from_str::<BlockHeader>(&json).unwrap(), h);
    }

    #[test]
    fn merkle_roots_by_hand() {
        let ids: Vec<Hash32> = (1..=5u8).map(|i| [i; 32]).collect();
        for (root, t) in [
            (
                tx_root_from_ids as fn(&[Hash32]) -> Hash32,
                "Qubiqoin/txroot",
            ),
            (witness_root_from_ids, "Qubiqoin/witnessroot"),
        ] {
            let node = |l: &Hash32, r: &Hash32| tagged_parts(&format!("{t}/node"), &[l, r]);
            let fin = |r: &Hash32, n: u64| tagged_parts(t, &[r, &n.to_le_bytes()]);
            assert_eq!(root(&[]), tagged(&format!("{t}/empty"), b""));
            assert_eq!(root(&ids[..1]), fin(&ids[0], 1));
            assert_eq!(root(&ids[..2]), fin(&node(&ids[0], &ids[1]), 2));
            // Three leaves: the third is promoted, not duplicated.
            let ab = node(&ids[0], &ids[1]);
            assert_eq!(root(&ids[..3]), fin(&node(&ab, &ids[2]), 3));
            let cd = node(&ids[2], &ids[3]);
            assert_eq!(root(&ids[..4]), fin(&node(&ab, &cd), 4));
            // Five leaves: the fifth is promoted twice.
            assert_eq!(root(&ids[..5]), fin(&node(&node(&ab, &cd), &ids[4]), 5));
            // Duplicating the last leaf gives another root (no CVE-2012-2459 ambiguity).
            let mut dup = ids[..3].to_vec();
            dup.push(ids[2]);
            assert_ne!(root(&dup), root(&ids[..3]));
            // Order matters.
            let mut swapped = ids.clone();
            swapped.swap(0, 1);
            assert_ne!(root(&swapped), root(&ids));
        }
        assert_ne!(tx_root_from_ids(&ids), witness_root_from_ids(&ids));
        assert_ne!(tx_root_from_ids(&[]), witness_root_from_ids(&[]));
    }

    #[test]
    fn genesis_blocks() {
        for net in Network::ALL {
            let p = net.params();
            let g = genesis_block(&p);
            let h = &g.header;
            assert_eq!(h.version, 1);
            assert_eq!(h.height, 0);
            assert_eq!(h.prev, p.genesis_prev());
            assert_eq!(h.mmr_root, crate::mmr::MemMmr::default().root());
            assert_eq!(h.tx_root, tagged("Qubiqoin/txroot/empty", b""));
            assert_eq!(h.witness_root, tagged("Qubiqoin/witnessroot/empty", b""));
            assert_eq!(h.share_root, tagged("Qubiqoin/shares", &[0, 0, 0, 0]));
            assert_eq!(h.filter_hash, tagged("Qubiqoin/filter/v1", &[0, 0, 0, 0]));
            assert_eq!(h.payout_digest, tagged("Qubiqoin/payouts", &[0, 0, 0, 0]));
            assert_eq!(h.miner, [0; 32]);
            assert_eq!(h.nonce, 0);
            assert_eq!(h.timestamp, p.genesis_time);
            assert_eq!(h.difficulty, p.initial_difficulty);
            assert!(g.shares.is_empty() && g.txs.is_empty());
            assert_eq!(g.to_bytes().len(), 308);
            assert_eq!(g.encoded_len(), 308);
            assert_eq!(Block::from_bytes(&g.to_bytes()).unwrap(), g);
            assert_eq!(p.genesis_hash(), g.hash());
        }
        // Ported from upstream `block_and_tx_encoding_roundtrip`.
        let p = Network::Devnet.params();
        let g = genesis_block(&p);
        assert_eq!(Block::from_bytes(&g.to_bytes()).unwrap(), g);
        assert_eq!(
            BlockHeader::from_bytes(&g.header.to_bytes())
                .unwrap()
                .hash(),
            g.hash()
        );
        assert_eq!(g.header.to_bytes().len(), HEADER_LEN);
        let mut extra = g.to_bytes();
        extra.push(0);
        assert!(Block::from_bytes(&extra).is_err());
        // Networks have distinct genesis blocks.
        assert_ne!(genesis_block(&Network::Testnet.params()).hash(), g.hash());
        assert_ne!(genesis_block(&Network::Mainnet.params()).hash(), g.hash());
    }

    #[test]
    fn block_decoder_bounds() {
        let p = Network::Devnet.params();
        let g = genesis_block(&p);
        let header = g.header.to_bytes();
        // 257 distinct share headers in ascending order of block hash.
        let mut share_headers: Vec<BlockHeader> = (0..257u64)
            .map(|i| {
                let mut s = g.header.clone();
                s.nonce = i;
                s
            })
            .collect();
        share_headers.sort_by_key(|s| s.hash());
        let block = |n_shares: u32, shares: usize, n_txs: u32, tail: &[u8]| {
            let mut b = header.clone();
            b.extend_from_slice(&n_shares.to_le_bytes());
            for s in &share_headers[..shares] {
                b.extend_from_slice(&s.to_bytes());
            }
            b.extend_from_slice(&n_txs.to_le_bytes());
            b.extend_from_slice(tail);
            b
        };
        // Shares out of order, or twice: not a block.
        let unordered = |a: usize, b: usize| {
            let mut v = header.clone();
            v.extend_from_slice(&2u32.to_le_bytes());
            v.extend_from_slice(&share_headers[a].to_bytes());
            v.extend_from_slice(&share_headers[b].to_bytes());
            v.extend_from_slice(&0u32.to_le_bytes());
            v
        };
        assert!(Block::from_bytes(&unordered(0, 1)).is_ok());
        assert_eq!(
            Block::from_bytes(&unordered(1, 0)),
            Err(CoreError::Decode("shares must be strictly ordered by hash"))
        );
        assert_eq!(
            Block::from_bytes(&unordered(1, 1)),
            Err(CoreError::Decode("shares must be strictly ordered by hash"))
        );
        // A share or a block header with an unsupported version: not a block.
        let mut bad_share = share_headers[0].clone();
        bad_share.version = 2;
        let mut v = header.clone();
        v.extend_from_slice(&1u32.to_le_bytes());
        v.extend_from_slice(&bad_share.to_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            Block::from_bytes(&v),
            Err(CoreError::Decode("unsupported header version"))
        );
        let mut bad_block = g.clone();
        bad_block.header.version = 0x0001_0000;
        assert_eq!(
            Block::from_bytes(&bad_block.to_bytes()),
            Err(CoreError::Decode("unsupported header version"))
        );
        // 256 shares decode; 257 do not.
        assert_eq!(
            Block::from_bytes(&block(256, 256, 0, &[]))
                .unwrap()
                .shares
                .len(),
            256
        );
        assert_eq!(
            Block::from_bytes(&block(257, 257, 0, &[])),
            Err(CoreError::Decode("too many shares"))
        );
        // Counts larger than the data.
        assert_eq!(
            Block::from_bytes(&block(3, 2, 0, &[])),
            Err(CoreError::Decode("unexpected end of input"))
        );
        assert_eq!(
            Block::from_bytes(&block(0, 0, 1, &[])),
            Err(CoreError::Decode("unexpected end of input"))
        );
        assert_eq!(
            Block::from_bytes(&block(0, 0, u32::MAX, &[0; 64])),
            Err(CoreError::Decode("unexpected end of input"))
        );
        assert_eq!(
            Block::from_bytes(&block(u32::MAX, 0, 0, &[])),
            Err(CoreError::Decode("too many shares"))
        );
        // Truncation at every length of a block with one share.
        let one = block(1, 1, 0, &[]);
        assert!(Block::from_bytes(&one).is_ok());
        for cut in 0..one.len() {
            assert!(Block::from_bytes(&one[..cut]).is_err(), "cut at {cut}");
        }
        // Above the size limit, whatever the content.
        assert_eq!(
            Block::from_bytes(&vec![0u8; MAX_BLOCK_BYTES + 1]),
            Err(CoreError::Decode("block too large"))
        );
        assert_eq!(block_len(0, core::iter::empty()), 308);
        assert_eq!(block_len(2, [10usize, 20].into_iter()), 308 + 600 + 8 + 30);
        assert_eq!(block_len(usize::MAX, core::iter::empty()), usize::MAX);
    }
}
