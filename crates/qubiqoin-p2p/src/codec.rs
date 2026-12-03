//! Bounded little-endian binary encoding for untrusted input.
//!
//! This crate does not depend on `qubiqoin-core`, so it carries its own small
//! reader and writer. They were written for this crate; the method names
//! follow the way Genoryn Krypton's `krypton-p2p/src/message.rs` uses its
//! codec, and the wire conventions (little-endian integers, `u32` length
//! prefixes) are the same. Every length is checked against an explicit maximum and
//! against the bytes that are actually left **before** anything is allocated.
//! No function here panics on any input.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Why a byte string is not a valid encoding.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("input ends before the value does")]
    Truncated,
    #[error("{0} is longer than allowed")]
    TooLong(&'static str),
    #[error("bytes left over after the value")]
    Trailing,
    #[error("invalid {0}")]
    Invalid(&'static str),
    #[error("unknown message type {0}")]
    UnknownType(u8),
}

#[derive(Default, Debug)]
pub struct Writer(pub Vec<u8>);

impl Writer {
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
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    /// Raw bytes, no length prefix.
    pub fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.0.extend_from_slice(b);
        self
    }
    /// `u32` length, then the bytes.
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.u32(b.len() as u32);
        self.raw(b)
    }
    /// An IP address: `4 | 4 bytes` or `6 | 16 bytes`. An IPv4-mapped IPv6
    /// address is written as IPv4, so an address has one encoding.
    pub fn ip(&mut self, ip: IpAddr) -> &mut Self {
        match ip.to_canonical() {
            IpAddr::V4(a) => self.u8(4).raw(&a.octets()),
            IpAddr::V6(a) => self.u8(6).raw(&a.octets()),
        }
    }
    /// An endpoint: an IP address followed by a `u16` port.
    pub fn endpoint(&mut self, a: SocketAddr) -> &mut Self {
        self.ip(a.ip()).u16(a.port())
    }
}

pub struct Reader<'a> {
    b: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b }
    }

    pub fn remaining(&self) -> usize {
        self.b.len()
    }

    /// The next `n` bytes, borrowed.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if n > self.b.len() {
            return Err(DecodeError::Truncated);
        }
        let (head, tail) = self.b.split_at(n);
        self.b = tail;
        Ok(head)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let s = self.take(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(s);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }
    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    pub fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    /// A `u32` length and that many bytes, at most `max`. The length is
    /// checked against `max` and against the remaining input before the copy.
    pub fn bytes(&mut self, max: usize, what: &'static str) -> Result<Vec<u8>, DecodeError> {
        Ok(self.bytes_ref(max, what)?.to_vec())
    }

    /// As [`Reader::bytes`], borrowed.
    pub fn bytes_ref(&mut self, max: usize, what: &'static str) -> Result<&'a [u8], DecodeError> {
        let n = self.u32()? as usize;
        if n > max {
            return Err(DecodeError::TooLong(what));
        }
        self.take(n)
    }

    /// A `u32` element count, at most `max`, where every element takes at
    /// least `min_item` bytes: a count that the remaining input cannot hold is
    /// rejected before any vector is reserved.
    pub fn count(
        &mut self,
        max: usize,
        min_item: usize,
        what: &'static str,
    ) -> Result<usize, DecodeError> {
        let n = self.u32()? as usize;
        if n > max {
            return Err(DecodeError::TooLong(what));
        }
        if n.saturating_mul(min_item.max(1)) > self.b.len() {
            return Err(DecodeError::Truncated);
        }
        Ok(n)
    }

    /// An IP address in its one canonical encoding.
    pub fn ip(&mut self) -> Result<IpAddr, DecodeError> {
        match self.u8()? {
            4 => Ok(IpAddr::V4(Ipv4Addr::from(self.array::<4>()?))),
            6 => {
                let a = Ipv6Addr::from(self.array::<16>()?);
                if a.to_ipv4_mapped().is_some() {
                    return Err(DecodeError::Invalid("IPv4-mapped address encoded as IPv6"));
                }
                Ok(IpAddr::V6(a))
            }
            _ => Err(DecodeError::Invalid("address family")),
        }
    }

    pub fn endpoint(&mut self) -> Result<SocketAddr, DecodeError> {
        let ip = self.ip()?;
        let port = self.u16()?;
        Ok(SocketAddr::new(ip, port))
    }

    /// Fails when bytes are left over.
    pub fn finish(self) -> Result<(), DecodeError> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(DecodeError::Trailing)
        }
    }
}

/// The smallest encoding of an endpoint (IPv4).
pub const MIN_ENDPOINT_LEN: usize = 1 + 4 + 2;
/// The largest encoding of an endpoint (IPv6).
pub const MAX_ENDPOINT_LEN: usize = 1 + 16 + 2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_and_bytes_round_trip() {
        let mut w = Writer::default();
        w.u8(7)
            .u16(0x1234)
            .u32(0xdead_beef)
            .u64(u64::MAX - 1)
            .i32(-5);
        w.bytes(b"abc").raw(&[9, 9]);
        let mut r = Reader::new(&w.0);
        assert_eq!(r.u8().unwrap(), 7);
        assert_eq!(r.u16().unwrap(), 0x1234);
        assert_eq!(r.u32().unwrap(), 0xdead_beef);
        assert_eq!(r.u64().unwrap(), u64::MAX - 1);
        assert_eq!(r.i32().unwrap(), -5);
        assert_eq!(r.bytes(3, "x").unwrap(), b"abc");
        assert_eq!(r.array::<2>().unwrap(), [9, 9]);
        r.finish().unwrap();
    }

    #[test]
    fn lengths_are_checked_before_allocation() {
        // A length of 4 GiB with nothing behind it.
        let b = u32::MAX.to_le_bytes();
        assert_eq!(
            Reader::new(&b).bytes(1 << 20, "x"),
            Err(DecodeError::TooLong("x"))
        );
        assert_eq!(
            Reader::new(&b).bytes(usize::MAX, "x"),
            Err(DecodeError::Truncated)
        );
        assert_eq!(
            Reader::new(&b).count(usize::MAX, 32, "x"),
            Err(DecodeError::Truncated)
        );
        assert_eq!(
            Reader::new(&b).count(10, 32, "x"),
            Err(DecodeError::TooLong("x"))
        );
        let mut r = Reader::new(&[1, 2]);
        assert_eq!(r.u32(), Err(DecodeError::Truncated));
        assert_eq!(Reader::new(&[1]).finish(), Err(DecodeError::Trailing));
    }

    #[test]
    fn endpoints_have_one_encoding() {
        let v4: SocketAddr = "8.8.4.4:40333".parse().unwrap();
        let mapped: SocketAddr = "[::ffff:8.8.4.4]:40333".parse().unwrap();
        let v6: SocketAddr = "[2a01:4f8::1]:40333".parse().unwrap();
        let mut a = Writer::default();
        a.endpoint(v4);
        let mut b = Writer::default();
        b.endpoint(mapped);
        assert_eq!(a.0, b.0);
        assert_eq!(a.0.len(), MIN_ENDPOINT_LEN);
        assert_eq!(Reader::new(&a.0).endpoint().unwrap(), v4);
        let mut c = Writer::default();
        c.endpoint(v6);
        assert_eq!(c.0.len(), MAX_ENDPOINT_LEN);
        assert_eq!(Reader::new(&c.0).endpoint().unwrap(), v6);
        // A mapped address written as IPv6 by hand is refused.
        let mut bad = vec![6u8];
        bad.extend_from_slice(&"::ffff:8.8.4.4".parse::<Ipv6Addr>().unwrap().octets());
        bad.extend_from_slice(&40333u16.to_le_bytes());
        assert!(Reader::new(&bad).endpoint().is_err());
        assert!(Reader::new(&[5, 1, 2, 3, 4, 0, 0]).endpoint().is_err());
    }
}
