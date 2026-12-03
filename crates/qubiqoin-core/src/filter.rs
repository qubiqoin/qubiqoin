//! Compact block filter (specification section 11).
//!
//! One filter per block, committed by the header's `filter_hash`, so light
//! clients can find their outputs without telling a server which addresses
//! they own. It is a Golomb-coded set as in BIP-158:
//!
//! ```text
//! k      = first 16 bytes of HP("Qubiqoin/filter/key/v1", prev, u64(height))
//! N      = number of elements
//! P = 19,  M = 784,931,  F = N * M
//! value  = ( SipHash-2-4(k, element) * F ) >> 64        (128-bit product)
//! filter = u32(N) || Golomb-Rice coding with parameter P of the ascending
//!          differences of the sorted values, bits written most significant
//!          first, final byte padded with zero bits
//! ```
//!
//! SipHash-2-4 is implemented here and checked against the test vectors of
//! the SipHash reference implementation (which include the vector of the
//! SipHash paper).

use crate::codec::{Reader, Writer};
use crate::tx::TxOut;
use crate::{CoreError, Hash32, Result};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::{tagged, tagged_parts};

/// Golomb-Rice parameter.
pub const FILTER_P: u32 = 19;
/// Inverse false-positive rate.
pub const FILTER_M: u64 = 784_931;

/// SipHash-2-4 of `data` under the 16-byte `key` (k0 = first eight bytes,
/// little-endian; k1 = the other eight).
pub fn siphash24(key: &[u8; 16], data: &[u8]) -> u64 {
    fn word(b: &[u8]) -> u64 {
        let mut w = [0u8; 8];
        for (d, s) in w.iter_mut().zip(b) {
            *d = *s;
        }
        u64::from_le_bytes(w)
    }
    #[inline(always)]
    fn round(v: &mut [u64; 4]) {
        v[0] = v[0].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(13);
        v[1] ^= v[0];
        v[0] = v[0].rotate_left(32);
        v[2] = v[2].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(16);
        v[3] ^= v[2];
        v[0] = v[0].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(21);
        v[3] ^= v[0];
        v[2] = v[2].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(17);
        v[1] ^= v[2];
        v[2] = v[2].rotate_left(32);
    }
    let (k0, k1) = key.split_at(8);
    let (k0, k1) = (word(k0), word(k1));
    let mut v = [
        k0 ^ 0x736f_6d65_7073_6575,
        k1 ^ 0x646f_7261_6e64_6f6d,
        k0 ^ 0x6c79_6765_6e65_7261,
        k1 ^ 0x7465_6462_7974_6573,
    ];
    let (words, rest) = data.as_chunks::<8>();
    for c in words {
        let m = u64::from_le_bytes(*c);
        v[3] ^= m;
        round(&mut v);
        round(&mut v);
        v[0] ^= m;
    }
    // The last word: remaining bytes, zero padding, length in the top byte.
    let m = word(rest) | ((data.len() as u64 & 0xff) << 56);
    v[3] ^= m;
    round(&mut v);
    round(&mut v);
    v[0] ^= m;
    v[2] ^= 0xff;
    for _ in 0..4 {
        round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

/// SipHash key of the filter of the block at `height` on top of `prev`. It
/// depends only on the parent hash and the height, never on the block's own
/// hash.
pub fn filter_key(prev: &Hash32, height: u64) -> [u8; 16] {
    let h = tagged_parts(domains::FILTER_KEY, &[prev, &height.to_le_bytes()]);
    let mut k = [0u8; 16];
    k.copy_from_slice(&h[..16]);
    k
}

/// Filter element of a name: `H("Qubiqoin/qid/name/v1", name)`.
pub fn name_element(name: &[u8]) -> Hash32 {
    tagged(domains::QID_NAME, name)
}

/// `filter_hash = H("Qubiqoin/filter/v1", filter)`.
pub fn filter_hash(filter: &[u8]) -> Hash32 {
    tagged(domains::FILTER, filter)
}

/// The filter elements of a block (before duplicates are removed):
///
/// * the `commitment` of every output spent by the block's transactions
///   (`spent`, including outputs created earlier in the same block);
/// * the `commitment` of every PAY, NAME_COMMIT and NAME output created
///   (`created`; DATA outputs contribute nothing);
/// * for every NAME output created: its `target` and
///   `H("Qubiqoin/qid/name/v1", name)` (a spent NAME output contributes only
///   its commitment);
/// * the `owner` commitment of every payout of the block.
pub fn block_elements<'a>(
    spent: impl IntoIterator<Item = &'a TxOut>,
    created: impl IntoIterator<Item = &'a TxOut>,
    payout_owners: impl IntoIterator<Item = &'a Hash32>,
) -> Vec<Hash32> {
    let mut elements: Vec<Hash32> = Vec::new();
    for o in spent {
        elements.extend(o.commitment().copied());
    }
    for o in created {
        elements.extend(o.commitment().copied());
        if let TxOut::Name { name, target, .. } = o {
            elements.push(*target);
            elements.push(name_element(name));
        }
    }
    elements.extend(payout_owners.into_iter().copied());
    elements
}

/// `( SipHash-2-4(k, element) * F ) >> 64`.
fn hash_to_range(key: &[u8; 16], element: &Hash32, f: u64) -> u64 {
    ((siphash24(key, element) as u128 * f as u128) >> 64) as u64
}

struct BitWriter {
    out: Vec<u8>,
    /// Bits used in the last byte (0 = the next bit starts a new byte).
    used: u32,
}

impl BitWriter {
    fn bit(&mut self, b: bool) {
        if self.used == 0 {
            self.out.push(0);
        }
        if b && let Some(last) = self.out.last_mut() {
            *last |= 0x80 >> self.used;
        }
        self.used = (self.used + 1) % 8;
    }
    /// The low `n` bits of `v`, most significant first.
    fn bits(&mut self, v: u64, n: u32) {
        for i in (0..n).rev() {
            self.bit((v >> i) & 1 == 1);
        }
    }
}

/// Builds the filter over `elements` (duplicates are removed) for the block
/// at `height` on top of `prev`.
pub fn build_filter(prev: &Hash32, height: u64, elements: &[Hash32]) -> Vec<u8> {
    let mut unique: Vec<Hash32> = elements.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let n = unique.len() as u32;
    let mut w = Writer::default();
    w.u32(n);
    if n == 0 {
        return w.0;
    }
    let key = filter_key(prev, height);
    let f = n as u64 * FILTER_M;
    let mut values: Vec<u64> = unique.iter().map(|e| hash_to_range(&key, e, f)).collect();
    values.sort_unstable();
    let mut bw = BitWriter { out: w.0, used: 0 };
    let mut last = 0u64;
    for v in values {
        let delta = v - last;
        last = v;
        let mut q = delta >> FILTER_P;
        while q > 0 {
            bw.bit(true);
            q -= 1;
        }
        bw.bit(false);
        bw.bits(delta, FILTER_P);
    }
    bw.out
}

/// A decoded filter: the sorted hashed values of its elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    n: u32,
    values: Vec<u64>,
}

impl Filter {
    /// Strict decoding of an untrusted filter. Rejects truncation, non-zero
    /// padding bits, trailing bytes and values outside `0..F`.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let bad = |m| Err(CoreError::Decode(m));
        let mut r = Reader::new(bytes);
        let n = r.u32()?;
        let body = r.take(r.remaining())?;
        let f = n as u64 * FILTER_M;
        let total_bits = body.len() as u64 * 8;
        // Every value takes at least P + 1 bits: refuse a count the input
        // cannot hold before allocating for it.
        if (n as u64).saturating_mul(FILTER_P as u64 + 1) > total_bits {
            return bad("unexpected end of input");
        }
        let bit_at = |pos: u64| -> Option<bool> {
            let byte = body.get(usize::try_from(pos / 8).ok()?)?;
            Some((byte >> (7 - (pos % 8))) & 1 == 1)
        };
        let mut pos = 0u64;
        let mut values = Vec::with_capacity(n as usize);
        let mut last = 0u64;
        for _ in 0..n {
            let mut q = 0u64;
            loop {
                match bit_at(pos) {
                    None => return bad("unexpected end of input"),
                    Some(true) => q += 1,
                    Some(false) => {
                        pos += 1;
                        break;
                    }
                }
                pos += 1;
            }
            let mut rem = 0u64;
            for _ in 0..FILTER_P {
                match bit_at(pos) {
                    None => return bad("unexpected end of input"),
                    Some(b) => rem = (rem << 1) | b as u64,
                }
                pos += 1;
            }
            let delta = q
                .checked_mul(1 << FILTER_P)
                .and_then(|x| x.checked_add(rem))
                .ok_or(CoreError::Decode("filter value out of range"))?;
            let v = last
                .checked_add(delta)
                .ok_or(CoreError::Decode("filter value out of range"))?;
            if v >= f {
                return bad("filter value out of range");
            }
            values.push(v);
            last = v;
        }
        // The encoding ends in the byte that holds the last bit, and the
        // rest of that byte is zero.
        if pos.div_ceil(8) != body.len() as u64 {
            return bad("trailing bytes");
        }
        while pos < total_bits {
            if bit_at(pos) != Some(false) {
                return bad("non-zero padding bits");
            }
            pos += 1;
        }
        Ok(Self { n, values })
    }

    /// Number of elements the filter was built from.
    pub fn len(&self) -> u32 {
        self.n
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// The hashed values of the elements, ascending.
    pub fn values(&self) -> &[u64] {
        &self.values
    }

    /// Whether `element` may be in the block at `height` on top of `prev`.
    /// False means it certainly is not; true may be a false positive (about
    /// one in 784,931 per element).
    pub fn matches(&self, prev: &Hash32, height: u64, element: &Hash32) -> bool {
        self.matches_any(prev, height, core::slice::from_ref(element))
    }

    /// Whether any of `elements` may be in the block.
    pub fn matches_any(&self, prev: &Hash32, height: u64, elements: &[Hash32]) -> bool {
        if self.n == 0 {
            return false;
        }
        let key = filter_key(prev, height);
        let f = self.n as u64 * FILTER_M;
        elements.iter().any(|e| {
            self.values
                .binary_search(&hash_to_range(&key, e, f))
                .is_ok()
        })
    }
}

/// Decodes `filter` and tests `element` against it.
pub fn filter_matches(filter: &[u8], prev: &Hash32, height: u64, element: &Hash32) -> Result<bool> {
    Ok(Filter::decode(filter)?.matches(prev, height, element))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 64-bit test vectors of the SipHash reference implementation
    /// (`vectors.h`, `vectors_sip64`): key 00..0f, input 00..(len-1), output
    /// as little-endian bytes. Entry 15 is the worked example of the SipHash
    /// paper (appendix A), `0xa129ca6149be45e5`.
    const VECTORS_SIP64: [[u8; 8]; 64] = [
        [0x31, 0x0e, 0x0e, 0xdd, 0x47, 0xdb, 0x6f, 0x72],
        [0xfd, 0x67, 0xdc, 0x93, 0xc5, 0x39, 0xf8, 0x74],
        [0x5a, 0x4f, 0xa9, 0xd9, 0x09, 0x80, 0x6c, 0x0d],
        [0x2d, 0x7e, 0xfb, 0xd7, 0x96, 0x66, 0x67, 0x85],
        [0xb7, 0x87, 0x71, 0x27, 0xe0, 0x94, 0x27, 0xcf],
        [0x8d, 0xa6, 0x99, 0xcd, 0x64, 0x55, 0x76, 0x18],
        [0xce, 0xe3, 0xfe, 0x58, 0x6e, 0x46, 0xc9, 0xcb],
        [0x37, 0xd1, 0x01, 0x8b, 0xf5, 0x00, 0x02, 0xab],
        [0x62, 0x24, 0x93, 0x9a, 0x79, 0xf5, 0xf5, 0x93],
        [0xb0, 0xe4, 0xa9, 0x0b, 0xdf, 0x82, 0x00, 0x9e],
        [0xf3, 0xb9, 0xdd, 0x94, 0xc5, 0xbb, 0x5d, 0x7a],
        [0xa7, 0xad, 0x6b, 0x22, 0x46, 0x2f, 0xb3, 0xf4],
        [0xfb, 0xe5, 0x0e, 0x86, 0xbc, 0x8f, 0x1e, 0x75],
        [0x90, 0x3d, 0x84, 0xc0, 0x27, 0x56, 0xea, 0x14],
        [0xee, 0xf2, 0x7a, 0x8e, 0x90, 0xca, 0x23, 0xf7],
        [0xe5, 0x45, 0xbe, 0x49, 0x61, 0xca, 0x29, 0xa1],
        [0xdb, 0x9b, 0xc2, 0x57, 0x7f, 0xcc, 0x2a, 0x3f],
        [0x94, 0x47, 0xbe, 0x2c, 0xf5, 0xe9, 0x9a, 0x69],
        [0x9c, 0xd3, 0x8d, 0x96, 0xf0, 0xb3, 0xc1, 0x4b],
        [0xbd, 0x61, 0x79, 0xa7, 0x1d, 0xc9, 0x6d, 0xbb],
        [0x98, 0xee, 0xa2, 0x1a, 0xf2, 0x5c, 0xd6, 0xbe],
        [0xc7, 0x67, 0x3b, 0x2e, 0xb0, 0xcb, 0xf2, 0xd0],
        [0x88, 0x3e, 0xa3, 0xe3, 0x95, 0x67, 0x53, 0x93],
        [0xc8, 0xce, 0x5c, 0xcd, 0x8c, 0x03, 0x0c, 0xa8],
        [0x94, 0xaf, 0x49, 0xf6, 0xc6, 0x50, 0xad, 0xb8],
        [0xea, 0xb8, 0x85, 0x8a, 0xde, 0x92, 0xe1, 0xbc],
        [0xf3, 0x15, 0xbb, 0x5b, 0xb8, 0x35, 0xd8, 0x17],
        [0xad, 0xcf, 0x6b, 0x07, 0x63, 0x61, 0x2e, 0x2f],
        [0xa5, 0xc9, 0x1d, 0xa7, 0xac, 0xaa, 0x4d, 0xde],
        [0x71, 0x65, 0x95, 0x87, 0x66, 0x50, 0xa2, 0xa6],
        [0x28, 0xef, 0x49, 0x5c, 0x53, 0xa3, 0x87, 0xad],
        [0x42, 0xc3, 0x41, 0xd8, 0xfa, 0x92, 0xd8, 0x32],
        [0xce, 0x7c, 0xf2, 0x72, 0x2f, 0x51, 0x27, 0x71],
        [0xe3, 0x78, 0x59, 0xf9, 0x46, 0x23, 0xf3, 0xa7],
        [0x38, 0x12, 0x05, 0xbb, 0x1a, 0xb0, 0xe0, 0x12],
        [0xae, 0x97, 0xa1, 0x0f, 0xd4, 0x34, 0xe0, 0x15],
        [0xb4, 0xa3, 0x15, 0x08, 0xbe, 0xff, 0x4d, 0x31],
        [0x81, 0x39, 0x62, 0x29, 0xf0, 0x90, 0x79, 0x02],
        [0x4d, 0x0c, 0xf4, 0x9e, 0xe5, 0xd4, 0xdc, 0xca],
        [0x5c, 0x73, 0x33, 0x6a, 0x76, 0xd8, 0xbf, 0x9a],
        [0xd0, 0xa7, 0x04, 0x53, 0x6b, 0xa9, 0x3e, 0x0e],
        [0x92, 0x59, 0x58, 0xfc, 0xd6, 0x42, 0x0c, 0xad],
        [0xa9, 0x15, 0xc2, 0x9b, 0xc8, 0x06, 0x73, 0x18],
        [0x95, 0x2b, 0x79, 0xf3, 0xbc, 0x0a, 0xa6, 0xd4],
        [0xf2, 0x1d, 0xf2, 0xe4, 0x1d, 0x45, 0x35, 0xf9],
        [0x87, 0x57, 0x75, 0x19, 0x04, 0x8f, 0x53, 0xa9],
        [0x10, 0xa5, 0x6c, 0xf5, 0xdf, 0xcd, 0x9a, 0xdb],
        [0xeb, 0x75, 0x09, 0x5c, 0xcd, 0x98, 0x6c, 0xd0],
        [0x51, 0xa9, 0xcb, 0x9e, 0xcb, 0xa3, 0x12, 0xe6],
        [0x96, 0xaf, 0xad, 0xfc, 0x2c, 0xe6, 0x66, 0xc7],
        [0x72, 0xfe, 0x52, 0x97, 0x5a, 0x43, 0x64, 0xee],
        [0x5a, 0x16, 0x45, 0xb2, 0x76, 0xd5, 0x92, 0xa1],
        [0xb2, 0x74, 0xcb, 0x8e, 0xbf, 0x87, 0x87, 0x0a],
        [0x6f, 0x9b, 0xb4, 0x20, 0x3d, 0xe7, 0xb3, 0x81],
        [0xea, 0xec, 0xb2, 0xa3, 0x0b, 0x22, 0xa8, 0x7f],
        [0x99, 0x24, 0xa4, 0x3c, 0xc1, 0x31, 0x57, 0x24],
        [0xbd, 0x83, 0x8d, 0x3a, 0xaf, 0xbf, 0x8d, 0xb7],
        [0x0b, 0x1a, 0x2a, 0x32, 0x65, 0xd5, 0x1a, 0xea],
        [0x13, 0x50, 0x79, 0xa3, 0x23, 0x1c, 0xe6, 0x60],
        [0x93, 0x2b, 0x28, 0x46, 0xe4, 0xd7, 0x06, 0x66],
        [0xe1, 0x91, 0x5f, 0x5c, 0xb1, 0xec, 0xa4, 0x6c],
        [0xf3, 0x25, 0x96, 0x5c, 0xa1, 0x6d, 0x62, 0x9f],
        [0x57, 0x5f, 0xf2, 0x8e, 0x60, 0x38, 0x1b, 0xe5],
        [0x72, 0x45, 0x06, 0xeb, 0x4c, 0x32, 0x8a, 0x95],
    ];

    #[test]
    fn siphash_reference_vectors() {
        let mut key = [0u8; 16];
        for (i, k) in key.iter_mut().enumerate() {
            *k = i as u8;
        }
        let input: Vec<u8> = (0..64u8).collect();
        for (len, want) in VECTORS_SIP64.iter().enumerate() {
            assert_eq!(
                siphash24(&key, &input[..len]).to_le_bytes(),
                *want,
                "input of {len} bytes"
            );
        }
        // The worked example of the SipHash paper.
        assert_eq!(siphash24(&key, &input[..15]), 0xa129_ca61_49be_45e5);
    }

    fn elements(n: u32, salt: u8) -> Vec<Hash32> {
        (0..n)
            .map(|i| {
                tagged(
                    "test/filter/element",
                    &[&i.to_le_bytes()[..], &[salt]].concat(),
                )
            })
            .collect()
    }

    /// The construction written out again with plain arithmetic on a bit
    /// string, independently of the encoder under test.
    fn spec_filter(prev: &Hash32, height: u64, elements: &[Hash32]) -> Vec<u8> {
        let mut unique = elements.to_vec();
        unique.sort();
        unique.dedup();
        let n = unique.len() as u64;
        let mut out = (n as u32).to_le_bytes().to_vec();
        if n == 0 {
            return out;
        }
        let hp = tagged_parts("Qubiqoin/filter/key/v1", &[prev, &height.to_le_bytes()]);
        let key: [u8; 16] = hp[..16].try_into().unwrap();
        let f = (n * 784_931) as u128;
        let mut values: Vec<u64> = unique
            .iter()
            .map(|e| ((siphash24(&key, e) as u128 * f) >> 64) as u64)
            .collect();
        values.sort();
        let mut bits = String::new();
        let mut last = 0;
        for v in values {
            let d = v - last;
            last = v;
            bits.push_str(&"1".repeat((d >> 19) as usize));
            bits.push('0');
            bits.push_str(&format!("{:019b}", d & ((1 << 19) - 1)));
        }
        while !bits.len().is_multiple_of(8) {
            bits.push('0');
        }
        for chunk in bits.as_bytes().chunks(8) {
            out.push(u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 2).unwrap());
        }
        out
    }

    #[test]
    fn empty_filter() {
        let f = build_filter(&[1; 32], 5, &[]);
        assert_eq!(f, vec![0, 0, 0, 0]);
        let d = Filter::decode(&f).unwrap();
        assert!(d.is_empty());
        assert!(!d.matches(&[1; 32], 5, &[9; 32]));
        assert_eq!(filter_hash(&f), tagged("Qubiqoin/filter/v1", &[0, 0, 0, 0]));
        // N = 0 with anything after it is not a filter.
        assert_eq!(
            Filter::decode(&[0, 0, 0, 0, 0]),
            Err(CoreError::Decode("trailing bytes"))
        );
    }

    #[test]
    fn construction_matches_the_specification() {
        let prev = [0x42; 32];
        for n in [1u32, 2, 3, 7, 8, 9, 50, 400] {
            for height in [1u64, 77] {
                let els = elements(n, 0);
                let f = build_filter(&prev, height, &els);
                assert_eq!(f, spec_filter(&prev, height, &els), "{n} elements");
                assert_eq!(&f[..4], &n.to_le_bytes());
                // Order and duplicates of the input do not matter.
                let mut shuffled = els.clone();
                shuffled.reverse();
                shuffled.extend_from_slice(&els[..(n as usize).min(3)]);
                assert_eq!(build_filter(&prev, height, &shuffled), f);
            }
        }
        // The key depends on the parent hash and on the height.
        let els = elements(20, 0);
        let f = build_filter(&prev, 1, &els);
        assert_ne!(f, build_filter(&prev, 2, &els));
        assert_ne!(f, build_filter(&[0x43; 32], 1, &els));
        assert_eq!(
            filter_key(&prev, 1),
            tagged_parts("Qubiqoin/filter/key/v1", &[&prev, &1u64.to_le_bytes()])[..16]
        );
        assert_eq!(
            name_element(b"alice"),
            tagged("Qubiqoin/qid/name/v1", b"alice")
        );
    }

    #[test]
    fn membership() {
        let prev = [7; 32];
        let height = 1234;
        let inside = elements(300, 1);
        let outside = elements(5000, 2);
        let bytes = build_filter(&prev, height, &inside);
        let f = Filter::decode(&bytes).unwrap();
        assert_eq!(f.len(), 300);
        // No false negatives, ever.
        for e in &inside {
            assert!(f.matches(&prev, height, e));
            assert!(filter_matches(&bytes, &prev, height, e).unwrap());
        }
        assert!(f.matches_any(&prev, height, &inside));
        assert!(f.matches_any(&prev, height, &[outside[0], inside[17]]));
        // False positives are about 1 in 784,931: none among 5,000 here
        // (deterministic inputs).
        let fp = outside
            .iter()
            .filter(|e| f.matches(&prev, height, e))
            .count();
        assert_eq!(fp, 0);
        assert!(!f.matches_any(&prev, height, &[]));
        // With another key (height or parent) the elements are not found.
        assert!(!f.matches_any(&prev, height + 1, &inside[..50]));
        assert!(!f.matches_any(&[8; 32], height, &inside[..50]));
    }

    #[test]
    fn decoder_is_strict() {
        let prev = [7; 32];
        let good = build_filter(&prev, 9, &elements(40, 3));
        assert!(Filter::decode(&good).is_ok());
        // Truncation at every length.
        for cut in 0..good.len() {
            assert!(Filter::decode(&good[..cut]).is_err(), "cut at {cut}");
        }
        // Trailing bytes.
        let mut long = good.clone();
        long.push(0);
        assert_eq!(
            Filter::decode(&long),
            Err(CoreError::Decode("trailing bytes"))
        );
        // A count larger or smaller than the data.
        let mut more = good.clone();
        more[0] += 1;
        assert!(Filter::decode(&more).is_err());
        let mut fewer = good.clone();
        fewer[0] -= 1;
        assert!(Filter::decode(&fewer).is_err());
        let mut huge = good.clone();
        huge[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            Filter::decode(&huge),
            Err(CoreError::Decode("unexpected end of input"))
        );
        // Non-zero padding: one value, delta 0 -> 20 zero bits, 4 padding bits.
        let one = [1u8, 0, 0, 0, 0, 0, 0];
        assert!(Filter::decode(&one).is_ok());
        for bit in 0..4 {
            let mut b = one;
            b[6] |= 1 << bit;
            assert_eq!(
                Filter::decode(&b),
                Err(CoreError::Decode("non-zero padding bits")),
                "padding bit {bit}"
            );
        }
        // A value outside 0..F: N = 1, so F = 784,931; delta 784,931.
        let v = 784_931u64;
        let mut bw = BitWriter {
            out: vec![1, 0, 0, 0],
            used: 0,
        };
        for _ in 0..(v >> 19) {
            bw.bit(true);
        }
        bw.bit(false);
        bw.bits(v, 19);
        assert_eq!(
            Filter::decode(&bw.out),
            Err(CoreError::Decode("filter value out of range"))
        );
        // The largest value in range decodes.
        let v = 784_930u64;
        let mut bw = BitWriter {
            out: vec![1, 0, 0, 0],
            used: 0,
        };
        for _ in 0..(v >> 19) {
            bw.bit(true);
        }
        bw.bit(false);
        bw.bits(v, 19);
        assert_eq!(Filter::decode(&bw.out).unwrap().values, vec![v]);
        // An endless run of ones is an error, not a hang or a panic.
        let mut ones = vec![1u8, 0, 0, 0];
        ones.extend_from_slice(&[0xff; 64]);
        assert!(Filter::decode(&ones).is_err());
        // Flipping any single bit never panics, and never yields the same filter.
        let reference = Filter::decode(&good).unwrap();
        for i in 0..good.len() * 8 {
            let mut b = good.clone();
            b[i / 8] ^= 1 << (i % 8);
            if let Ok(f) = Filter::decode(&b) {
                assert_ne!(f, reference);
            }
        }
    }

    #[test]
    fn decode_then_encode_is_the_identity_on_valid_filters() {
        // A decoded filter has sorted values below F; re-coding them gives
        // the same bytes (the encoding is canonical).
        for n in [1u32, 5, 64, 333] {
            let bytes = build_filter(&[3; 32], 11, &elements(n, 9));
            let f = Filter::decode(&bytes).unwrap();
            assert!(f.values.windows(2).all(|w| w[0] <= w[1]));
            let mut bw = BitWriter {
                out: n.to_le_bytes().to_vec(),
                used: 0,
            };
            let mut last = 0;
            for v in &f.values {
                let d = v - last;
                last = *v;
                for _ in 0..(d >> FILTER_P) {
                    bw.bit(true);
                }
                bw.bit(false);
                bw.bits(d, FILTER_P);
            }
            assert_eq!(bw.out, bytes);
        }
    }
}
