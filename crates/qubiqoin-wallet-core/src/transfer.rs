//! Text and chunked transfer of binary objects (`docs/spec/psqt.md`,
//! sections "Text form" and "Chunks").
//!
//! * [`base64_encode`] / [`base64_decode`]: standard Base64 with padding,
//!   decoded strictly (one encoding per byte string, no white space).
//! * [`split`] / [`ChunkAssembler`]: cuts an object into numbered chunks for
//!   QR codes or small files. Every chunk names the object it belongs to
//!   (a hash of the whole object), its index, the number of chunks and the
//!   total length, and ends in a checksum, so chunks of two objects cannot
//!   be mixed and a missing or damaged chunk is noticed.

use crate::domains;
use crate::error::{Result, WalletError};
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_crypto::hash::{tagged, tagged_parts};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard Base64 (RFC 4648) with `=` padding.
pub fn base64_encode(data: &[u8]) -> String {
    let symbol = |v: u32| char::from(ALPHABET.get((v & 63) as usize).copied().unwrap_or(b'A'));
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let mut v = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            v |= u32::from(*b) << (16 - 8 * i);
        }
        out.push(symbol(v >> 18));
        out.push(symbol(v >> 12));
        out.push(if chunk.len() > 1 { symbol(v >> 6) } else { '=' });
        out.push(if chunk.len() > 2 { symbol(v) } else { '=' });
    }
    out
}

/// Strict Base64 decoding: the length is a multiple of four, padding appears
/// only at the end, unused bits are zero and nothing else (no white space,
/// no other alphabet) is accepted. Exactly the strings [`base64_encode`]
/// produces decode.
pub fn base64_decode(s: &str) -> core::result::Result<Vec<u8>, &'static str> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(4) {
        return Err("base64 length is not a multiple of four");
    }
    let value = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let groups = b.len() / 4;
    let mut out = Vec::with_capacity(groups * 3);
    for (g, quad) in b.chunks(4).enumerate() {
        let last = g + 1 == groups;
        let pad = quad.iter().rev().take_while(|c| **c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return Err("base64 padding in the wrong place");
        }
        let mut v = 0u32;
        for c in quad.iter().take(4 - pad) {
            v = (v << 6) | value(*c).ok_or("character outside the base64 alphabet")?;
        }
        v <<= 6 * pad as u32;
        let bytes = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        let keep = 3 - pad;
        if bytes.iter().skip(keep).any(|x| *x != 0) {
            return Err("base64 has non-zero unused bits");
        }
        out.extend(bytes.iter().take(keep));
    }
    Ok(out)
}

/// What a chunked object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Psqt,
    WatchOnlyExport,
    RecoveryBundle,
    SignedMessage,
}

impl ObjectKind {
    pub fn code(self) -> u8 {
        match self {
            Self::Psqt => 1,
            Self::WatchOnlyExport => 2,
            Self::RecoveryBundle => 3,
            Self::SignedMessage => 4,
        }
    }
    pub fn from_code(c: u8) -> Option<Self> {
        [
            Self::Psqt,
            Self::WatchOnlyExport,
            Self::RecoveryBundle,
            Self::SignedMessage,
        ]
        .into_iter()
        .find(|k| k.code() == c)
    }
}

/// Magic of a chunk.
pub const CHUNK_MAGIC: &[u8; 4] = b"qbqc";
pub const CHUNK_VERSION: u8 = 1;
/// Largest object that can be chunked.
pub const MAX_OBJECT_BYTES: usize = 16 * 1024 * 1024;
/// Smallest and largest data bytes per chunk.
pub const MIN_CHUNK_DATA: usize = 16;
pub const MAX_CHUNK_DATA: usize = 60_000;
/// Bytes of a chunk around its data.
pub const CHUNK_OVERHEAD: usize = 4 + 1 + 1 + 16 + 2 + 2 + 4 + 2 + 4;

fn chunk_err<T>(m: &str) -> Result<T> {
    Err(WalletError::Invalid(format!("chunk: {m}")))
}

/// First 16 bytes of `HP("Qubiqoin/chunk/v1/object", [kind], object)`.
pub fn object_id(kind: ObjectKind, object: &[u8]) -> [u8; 16] {
    let h = tagged_parts(domains::CHUNK_OBJECT, &[&[kind.code()], object]);
    let mut id = [0u8; 16];
    id.copy_from_slice(&h[..16]);
    id
}

/// Cuts `object` into chunks of at most `max_data` data bytes each
/// (`max_data + CHUNK_OVERHEAD` bytes per chunk).
pub fn split(kind: ObjectKind, object: &[u8], max_data: usize) -> Result<Vec<Vec<u8>>> {
    if object.is_empty() || object.len() > MAX_OBJECT_BYTES {
        return chunk_err("object is empty or too large");
    }
    if !(MIN_CHUNK_DATA..=MAX_CHUNK_DATA).contains(&max_data) {
        return chunk_err("chunk size out of range");
    }
    let count = object.len().div_ceil(max_data);
    let Ok(count16) = u16::try_from(count) else {
        return chunk_err("too many chunks: use a larger chunk size");
    };
    let id = object_id(kind, object);
    Ok(object
        .chunks(max_data)
        .enumerate()
        .map(|(i, data)| {
            let mut w = Writer::with_capacity(CHUNK_OVERHEAD + data.len());
            w.raw(CHUNK_MAGIC)
                .u8(CHUNK_VERSION)
                .u8(kind.code())
                .raw(&id)
                .u16(i as u16)
                .u16(count16)
                .u32(object.len() as u32)
                .u16(data.len() as u16)
                .raw(data);
            let sum = tagged(domains::CHUNK_CHECKSUM, &w.0);
            w.raw(&sum[..4]);
            w.0
        })
        .collect())
}

/// [`split`] with every chunk as Base64 text.
pub fn split_text(kind: ObjectKind, object: &[u8], max_data: usize) -> Result<Vec<String>> {
    Ok(split(kind, object, max_data)?
        .iter()
        .map(|c| base64_encode(c))
        .collect())
}

struct Chunk {
    kind: ObjectKind,
    id: [u8; 16],
    index: u16,
    count: u16,
    total_len: u32,
    data: Vec<u8>,
}

fn parse_chunk(bytes: &[u8]) -> Result<Chunk> {
    let mut r = Reader::new(bytes);
    let bad = |_| WalletError::Invalid("chunk: truncated".into());
    if r.take(4).map_err(bad)? != CHUNK_MAGIC {
        return chunk_err("not a chunk");
    }
    if r.u8().map_err(bad)? != CHUNK_VERSION {
        return chunk_err("unsupported version");
    }
    let Some(kind) = ObjectKind::from_code(r.u8().map_err(bad)?) else {
        return chunk_err("unknown object kind");
    };
    let id: [u8; 16] = r.array().map_err(bad)?;
    let index = r.u16().map_err(bad)?;
    let count = r.u16().map_err(bad)?;
    let total_len = r.u32().map_err(bad)?;
    let data_len = r.u16().map_err(bad)? as usize;
    if data_len == 0 || data_len > MAX_CHUNK_DATA {
        return chunk_err("data length out of range");
    }
    let data = r.take(data_len).map_err(bad)?.to_vec();
    let covered = r.position();
    let sum: [u8; 4] = r.array().map_err(bad)?;
    if r.finish().is_err() {
        return chunk_err("trailing bytes");
    }
    let want = tagged(domains::CHUNK_CHECKSUM, bytes.get(..covered).unwrap_or(&[]));
    if sum != want[..4] {
        return chunk_err("checksum mismatch");
    }
    if count == 0 || index >= count {
        return chunk_err("index out of range");
    }
    if total_len == 0 || total_len as usize > MAX_OBJECT_BYTES {
        return chunk_err("object length out of range");
    }
    Ok(Chunk {
        kind,
        id,
        index,
        count,
        total_len,
        data,
    })
}

/// Collects the chunks of one object, in any order.
#[derive(Default)]
pub struct ChunkAssembler {
    head: Option<(ObjectKind, [u8; 16], u16, u32)>,
    parts: Vec<Option<Vec<u8>>>,
}

impl ChunkAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one chunk. Returns `(chunks held, chunks needed)`. A chunk of
    /// another object, a damaged chunk, or a second, different chunk with
    /// an index already held is refused and changes nothing. The same chunk
    /// seen twice is fine (a QR display repeats its frames).
    pub fn add(&mut self, chunk: &[u8]) -> Result<(usize, usize)> {
        let c = parse_chunk(chunk)?;
        let head = (c.kind, c.id, c.count, c.total_len);
        match self.head {
            None => {
                self.head = Some(head);
                self.parts = vec![None; c.count as usize];
            }
            Some(h) if h == head => {}
            Some(_) => return chunk_err("chunk belongs to another object"),
        }
        let Some(slot) = self.parts.get_mut(c.index as usize) else {
            return chunk_err("index out of range");
        };
        match slot {
            Some(held) if *held != c.data => {
                return chunk_err("two different chunks with the same index");
            }
            Some(_) => {}
            None => *slot = Some(c.data),
        }
        Ok((self.have(), self.parts.len()))
    }

    /// [`ChunkAssembler::add`] for a Base64 chunk.
    pub fn add_text(&mut self, chunk: &str) -> Result<(usize, usize)> {
        let bytes =
            base64_decode(chunk.trim()).map_err(|m| WalletError::Invalid(format!("chunk: {m}")))?;
        self.add(&bytes)
    }

    fn have(&self) -> usize {
        self.parts.iter().filter(|p| p.is_some()).count()
    }

    /// Whether every chunk is held.
    pub fn is_complete(&self) -> bool {
        self.head.is_some() && self.have() == self.parts.len()
    }

    /// The object, once every chunk is held and the whole hashes to the
    /// identifier the chunks carry.
    pub fn finish(self) -> Result<(ObjectKind, Vec<u8>)> {
        let Some((kind, id, _, total_len)) = self.head else {
            return chunk_err("no chunk was added");
        };
        let mut object = Vec::with_capacity(total_len as usize);
        for p in &self.parts {
            match p {
                Some(d) => object.extend_from_slice(d),
                None => return chunk_err("a chunk is missing"),
            }
        }
        if object.len() != total_len as usize || object_id(kind, &object) != id {
            return chunk_err("the chunks do not form the object they name");
        }
        Ok((kind, object))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_known_answers_and_strictness() {
        // RFC 4648 test vectors.
        for (plain, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), enc);
            assert_eq!(base64_decode(enc).unwrap(), plain.as_bytes());
        }
        let all: Vec<u8> = (0..=255u8).collect();
        for len in 0..all.len() {
            let enc = base64_encode(&all[..len]);
            assert_eq!(base64_decode(&enc).unwrap(), &all[..len]);
        }
        assert_eq!(base64_encode(&[0xfb, 0xff]), "+/8=");
        for bad in [
            "Zg=", "Zg", "Z===", "====", "Zg==Zg==", "Zm9v\n", " Zm9v", "Zm9-", "Zm9_", "Zh==",
            "Zm9=", "Zm8=Zm8=", "=m9v",
        ] {
            assert!(base64_decode(bad).is_err(), "{bad:?}");
        }
    }

    fn object(len: usize, salt: u8) -> Vec<u8> {
        (0..len).map(|i| (i * 31 + salt as usize) as u8).collect()
    }

    #[test]
    fn chunk_round_trip_in_any_order() {
        for (len, max) in [
            (1usize, 16usize),
            (16, 16),
            (17, 16),
            (5000, 300),
            (70_000, 60_000),
        ] {
            let obj = object(len, 1);
            let chunks = split(ObjectKind::Psqt, &obj, max).unwrap();
            assert_eq!(chunks.len(), len.div_ceil(max));
            assert!(chunks.iter().all(|c| c.len() <= max + CHUNK_OVERHEAD));
            let mut asm = ChunkAssembler::new();
            // Reversed, and every chunk offered twice.
            for (n, c) in chunks.iter().rev().enumerate() {
                assert!(!asm.is_complete());
                assert_eq!(asm.add(c).unwrap(), (n + 1, chunks.len()));
                assert_eq!(asm.add(c).unwrap(), (n + 1, chunks.len()));
            }
            assert!(asm.is_complete());
            assert_eq!(asm.finish().unwrap(), (ObjectKind::Psqt, obj));
        }
        // The text form.
        let obj = object(1000, 2);
        let texts = split_text(ObjectKind::RecoveryBundle, &obj, 128).unwrap();
        let mut asm = ChunkAssembler::new();
        for t in &texts {
            asm.add_text(t).unwrap();
        }
        assert_eq!(asm.finish().unwrap(), (ObjectKind::RecoveryBundle, obj));
    }

    #[test]
    fn mixed_damaged_and_missing_chunks_are_refused() {
        let a = split(ObjectKind::Psqt, &object(900, 1), 100).unwrap();
        let b = split(ObjectKind::Psqt, &object(900, 2), 100).unwrap();
        // The same bytes as another kind of object are another object.
        let c = split(ObjectKind::WatchOnlyExport, &object(900, 1), 100).unwrap();
        assert_eq!(a.len(), 9);
        let mut asm = ChunkAssembler::new();
        asm.add(&a[0]).unwrap();
        for foreign in [&b[1], &c[1]] {
            assert_eq!(
                asm.add(foreign).unwrap_err(),
                WalletError::Invalid("chunk: chunk belongs to another object".into())
            );
        }
        // A chunk of another object with the header of this one: its
        // checksum is right for its own bytes only.
        let mut spliced = a[1].clone();
        let data_at = CHUNK_OVERHEAD - 4;
        spliced[data_at..data_at + 100].copy_from_slice(&b[1][data_at..data_at + 100]);
        assert_eq!(
            asm.add(&spliced).unwrap_err(),
            WalletError::Invalid("chunk: checksum mismatch".into())
        );
        // Every single-byte change of a chunk is refused.
        for at in 0..a[2].len() {
            let mut d = a[2].clone();
            d[at] ^= 0x10;
            assert!(asm.add(&d).is_err(), "byte {at}");
        }
        assert!(asm.add(&a[2][..a[2].len() - 1]).is_err());
        // Missing chunk.
        for ch in &a[1..8] {
            asm.add(ch).unwrap();
        }
        assert!(!asm.is_complete());
        assert_eq!(
            asm.finish().unwrap_err(),
            WalletError::Invalid("chunk: a chunk is missing".into())
        );
        assert!(ChunkAssembler::new().finish().is_err());
        // Limits.
        assert!(split(ObjectKind::Psqt, &[], 100).is_err());
        assert!(split(ObjectKind::Psqt, &[1], 15).is_err());
        assert!(split(ObjectKind::Psqt, &[1], MAX_CHUNK_DATA + 1).is_err());
        assert!(split(ObjectKind::Psqt, &vec![0u8; 16 * 70_000], 16).is_err());
    }

    #[test]
    fn a_forged_set_with_a_valid_header_fails_the_object_hash() {
        // Chunks whose checksums are recomputed by an attacker but whose
        // data is not the named object.
        let obj = object(300, 3);
        let good = split(ObjectKind::Psqt, &obj, 100).unwrap();
        let mut asm = ChunkAssembler::new();
        asm.add(&good[0]).unwrap();
        asm.add(&good[1]).unwrap();
        let mut forged = good[2][..good[2].len() - 4].to_vec();
        let at = CHUNK_OVERHEAD - 4;
        forged[at] ^= 0xff;
        let sum = tagged(domains::CHUNK_CHECKSUM, &forged);
        forged.extend_from_slice(&sum[..4]);
        asm.add(&forged).unwrap();
        assert!(asm.is_complete());
        assert_eq!(
            asm.finish().unwrap_err(),
            WalletError::Invalid("chunk: the chunks do not form the object they name".into())
        );
    }
}
