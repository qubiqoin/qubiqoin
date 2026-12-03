// Derived from Genoryn Krypton (krypton-core/src/codec.rs); see NOTICE.

//! Canonical, bounded binary encoding for consensus objects.
//!
//! All integers are unsigned, fixed width and little-endian (specification
//! section 1). The reader never panics: every shortfall is an error.

use crate::{CoreError, Result};

#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn with_capacity(n: usize) -> Self {
        Self(Vec::with_capacity(n))
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u128(&mut self, v: u128) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend_from_slice(b);
        self
    }
    /// u32 length prefix followed by the bytes.
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.u32(b.len() as u32);
        self.raw(b)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    /// The next `n` bytes, borrowed from the input.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(CoreError::Decode("unexpected end of input"))?;
        let s = self
            .buf
            .get(self.pos..end)
            .ok_or(CoreError::Decode("unexpected end of input"))?;
        self.pos = end;
        Ok(s)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(u8::from_le_bytes(self.array()?))
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    pub fn u128(&mut self) -> Result<u128> {
        Ok(u128::from_le_bytes(self.array()?))
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?
            .try_into()
            .map_err(|_| CoreError::Decode("unexpected end of input"))
    }
    /// `N` bytes on the heap (for the large fixed-size fields of a witness).
    pub fn boxed<const N: usize>(&mut self) -> Result<Box<[u8; N]>> {
        Box::<[u8]>::from(self.take(N)?)
            .try_into()
            .map_err(|_| CoreError::Decode("unexpected end of input"))
    }
    /// u32 length prefix (at most `max`) followed by the bytes, borrowed.
    pub fn slice(&mut self, max: usize) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        if n > max {
            return Err(CoreError::Decode("length exceeds limit"));
        }
        self.take(n)
    }
    /// u32 length prefix (at most `max`) followed by the bytes.
    pub fn bytes(&mut self, max: usize) -> Result<Vec<u8>> {
        Ok(self.slice(max)?.to_vec())
    }
    pub fn finish(&self) -> Result<()> {
        if self.pos != self.buf.len() {
            return Err(CoreError::Decode("trailing bytes"));
        }
        Ok(())
    }
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
    /// Bytes consumed so far.
    pub fn position(&self) -> usize {
        self.pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_are_little_endian_and_roundtrip() {
        let mut w = Writer::default();
        w.u8(0x01)
            .u16(0x0203)
            .u32(0x0405_0607)
            .u64(0x0809_0a0b_0c0d_0e0f)
            .u128(0x1011_1213_1415_1617_1819_1a1b_1c1d_1e1f)
            .raw(&[0xaa, 0xbb])
            .bytes(&[0xcc]);
        assert_eq!(
            hex::encode(&w.0),
            "01\
             0302\
             07060504\
             0f0e0d0c0b0a0908\
             1f1e1d1c1b1a19181716151413121110\
             aabb\
             01000000cc"
        );
        assert_eq!(w.len(), w.0.len());
        let mut r = Reader::new(&w.0);
        assert_eq!(r.u8().unwrap(), 0x01);
        assert_eq!(r.u16().unwrap(), 0x0203);
        assert_eq!(r.u32().unwrap(), 0x0405_0607);
        assert_eq!(r.u64().unwrap(), 0x0809_0a0b_0c0d_0e0f);
        assert_eq!(r.u128().unwrap(), 0x1011_1213_1415_1617_1819_1a1b_1c1d_1e1f);
        assert_eq!(r.array::<2>().unwrap(), [0xaa, 0xbb]);
        assert!(r.finish().is_err());
        assert_eq!(r.remaining(), 5);
        assert_eq!(r.bytes(1).unwrap(), vec![0xcc]);
        assert_eq!(r.remaining(), 0);
        r.finish().unwrap();
    }

    #[test]
    fn truncation_and_limits_are_errors() {
        for n in 0..16 {
            let buf = vec![0u8; n];
            assert_eq!(Reader::new(&buf).u8().is_ok(), n >= 1);
            assert_eq!(Reader::new(&buf).u16().is_ok(), n >= 2);
            assert_eq!(Reader::new(&buf).u32().is_ok(), n >= 4);
            assert_eq!(Reader::new(&buf).u64().is_ok(), n >= 8);
            assert!(Reader::new(&buf).u128().is_err());
            assert_eq!(Reader::new(&buf).array::<5>().is_ok(), n >= 5);
            assert_eq!(Reader::new(&buf).boxed::<5>().is_ok(), n >= 5);
        }
        // A length prefix larger than the limit or than the input.
        let mut w = Writer::default();
        w.bytes(&[1, 2, 3]);
        assert_eq!(
            Reader::new(&w.0).bytes(2),
            Err(CoreError::Decode("length exceeds limit"))
        );
        assert_eq!(
            Reader::new(&w.0[..6]).bytes(3),
            Err(CoreError::Decode("unexpected end of input"))
        );
        assert_eq!(
            Reader::new(&[0xff, 0xff, 0xff, 0xff]).bytes(usize::MAX),
            Err(CoreError::Decode("unexpected end of input"))
        );
        // A failed read consumes nothing.
        let mut r = Reader::new(&[1, 2, 3]);
        assert!(r.u32().is_err());
        assert_eq!(r.position(), 0);
        assert_eq!(
            r.take(usize::MAX),
            Err(CoreError::Decode("unexpected end of input"))
        );
        assert_eq!(r.u8().unwrap(), 1);
    }
}
