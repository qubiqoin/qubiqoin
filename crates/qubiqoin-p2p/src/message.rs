// Derived from Genoryn Krypton (krypton-p2p/src/message.rs); see NOTICE.

//! Peer protocol messages (binary, bounded).
//!
//! Blocks, transactions and shares travel as opaque byte strings with
//! explicit maximum sizes: this crate does not know their structure, the node
//! layer decodes them. Every count and length is checked before allocation,
//! a message must be consumed exactly, and no input makes a decoder panic.
//!
//! Changes from upstream: `Hello` carries a capability set and its user agent
//! is sanitised; `Addr` entries carry capabilities and an hour-rounded
//! last-seen time instead of being bare strings; `FindNode`/`Nodes` and
//! `NameMarket` are new; message types `0x40..=0xFF` are reserved and ignored
//! when unknown, instead of every unknown type being fatal.

use crate::codec::{DecodeError, MIN_ENDPOINT_LEN, Reader, Writer};
use crate::record::{MIN_RECORD_LEN, NodeId, NodeRecord};
use qubiqoin_crypto::Hash32;
use std::net::{IpAddr, SocketAddr};

/// The application protocol version carried in `Hello`.
pub const HELLO_VERSION: u32 = 2;
/// The first `Hello` version whose sender understands `GetHeaders` and
/// `Headers`. They are never sent to a peer below it.
pub const HEADERS_HELLO_VERSION: u32 = 2;
/// The oldest `Hello` version this implementation talks to.
pub const MIN_HELLO_VERSION: u32 = 1;

pub const MAX_CHAIN_ID: usize = 64;
pub const MAX_USER_AGENT: usize = 64;
pub const MAX_HASHES: usize = 2_000;
/// Headers in one `Headers` message.
pub const MAX_HEADERS: usize = 2_000;
pub const MAX_LOCATOR: usize = 128;
pub const MAX_GET_BLOCKS: usize = 256;
pub const MAX_ADDRS: usize = 250;
pub const MAX_SHARES_PER_MESSAGE: usize = 256;
/// Records in one `Nodes` message, not counting the responder's own.
pub const MAX_NODES_PER_MESSAGE: usize = 16;
pub const MAX_NAME_MARKET_PAYLOAD: usize = 8 * 1024;

/// First message type of the reserved range. A message whose type is in
/// `RESERVED_FIRST..=0xFF` and unknown to this implementation is ignored.
pub const RESERVED_FIRST: u8 = 0x40;

pub mod kind {
    pub const HELLO: u8 = 0;
    pub const PING: u8 = 1;
    pub const PONG: u8 = 2;
    pub const GET_HASHES: u8 = 3;
    pub const HASHES: u8 = 4;
    pub const GET_BLOCKS: u8 = 5;
    pub const BLOCK: u8 = 6;
    pub const INV: u8 = 7;
    pub const GET_TXS: u8 = 8;
    pub const TX: u8 = 9;
    pub const GET_ADDR: u8 = 10;
    pub const ADDR: u8 = 11;
    pub const SHARES: u8 = 12;
    pub const FIND_NODE: u8 = 13;
    pub const NODES: u8 = 14;
    pub const NAME_MARKET: u8 = 15;
    pub const GET_HEADERS: u8 = 16;
    pub const HEADERS: u8 = 17;
}

/// What a node offers, as a bit set.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Capabilities(u32);

impl Capabilities {
    pub const NONE: Self = Self(0);
    /// Validates and stores the chain.
    pub const FULL: Self = Self(1);
    /// Keeps every block and serves old ones.
    pub const ARCHIVE: Self = Self(1 << 1);
    /// Validates everything but keeps only recent blocks.
    pub const PRUNED: Self = Self(1 << 2);
    /// A light client: verifies headers, serves nothing.
    pub const LIGHT: Self = Self(1 << 3);
    /// Accepts many inbound peers and relays for them.
    pub const RELAY: Self = Self(1 << 4);
    /// Takes part in mining (relays shares).
    pub const MINING: Self = Self(1 << 5);
    /// The bits this implementation knows.
    pub const KNOWN_MASK: u32 = 0x3f;

    const NAMES: [(Self, &'static str); 6] = [
        (Self::FULL, "FULL"),
        (Self::ARCHIVE, "ARCHIVE"),
        (Self::PRUNED, "PRUNED"),
        (Self::LIGHT, "LIGHT"),
        (Self::RELAY, "RELAY"),
        (Self::MINING, "MINING"),
    ];

    /// Any 32 bits; unknown bits are carried and ignored.
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    /// Only the bits this implementation knows.
    pub const fn known(self) -> Self {
        Self(self.0 & Self::KNOWN_MASK)
    }
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Names of the known bits that are set.
    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES
            .iter()
            .filter(|(c, _)| self.contains(*c))
            .map(|(_, n)| *n)
            .collect()
    }
}

impl std::ops::BitOr for Capabilities {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl std::fmt::Debug for Capabilities {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Capabilities({})", self.names().join("|"))
    }
}

/// Maximum sizes of the opaque payloads, set by the node from its consensus
/// parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayloadLimits {
    pub max_block_bytes: usize,
    pub max_tx_bytes: usize,
    pub max_share_bytes: usize,
}

impl Default for PayloadLimits {
    /// The consensus block size limit (4 MiB) with room for framing, the same
    /// for one transaction, and a 300-byte header with room to spare.
    fn default() -> Self {
        Self {
            max_block_bytes: 4 * 1024 * 1024 + 1024,
            max_tx_bytes: 4 * 1024 * 1024,
            max_share_bytes: 512,
        }
    }
}

impl PayloadLimits {
    /// The largest encoded message these limits allow: the frame limit a
    /// session needs.
    pub fn max_message_len(&self) -> usize {
        let block = 1 + 4 + self.max_block_bytes;
        let tx = 1 + 4 + self.max_tx_bytes;
        let shares = 1 + 4 + MAX_SHARES_PER_MESSAGE * (4 + self.max_share_bytes);
        let nodes = 1 + 17 + 1 + 1 + (MAX_NODES_PER_MESSAGE + 1) * crate::record::MAX_RECORD_LEN;
        let hashes = 1 + 4 + 4 + 2 * MAX_HASHES * 32 + 4;
        // A header is bounded like a share: both are encoded block headers.
        let headers = 1 + 4 + MAX_HEADERS * (4 + self.max_share_bytes);
        block
            .max(tx)
            .max(shares)
            .max(nodes)
            .max(hashes)
            .max(headers)
    }
}

/// Keeps a user agent to printable ASCII a log, a terminal or a web page can
/// show safely: letters, digits and ` /.-_+:()`. Any other byte becomes `?`.
pub fn sanitize_user_agent(raw: &[u8]) -> String {
    raw.iter()
        .take(MAX_USER_AGENT)
        .map(|b| {
            if b.is_ascii_alphanumeric() || b" /.-_+:()".contains(b) {
                *b as char
            } else {
                '?'
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub version: u32,
    pub chain_id: String,
    pub genesis: Hash32,
    pub height: u64,
    pub best: Hash32,
    pub user_agent: String,
    /// The port this node accepts connections on; 0 when it does not listen.
    pub listen_port: u16,
    /// Random per process; a node recognises a connection to itself by it.
    pub nonce: u64,
    pub capabilities: Capabilities,
}

/// One advertised address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddrEntry {
    pub endpoint: SocketAddr,
    pub capabilities: Capabilities,
    /// Unix seconds, rounded down to the hour.
    pub last_seen: u64,
}

/// Rounds a time down to the hour. Exact seconds would let an observer of
/// several nodes match the two ends of a connection.
pub fn round_to_hour(t: u64) -> u64 {
    t - t % 3600
}

/// The answer to `FindNode`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Nodes {
    /// The requester's IP address as the responder sees it.
    pub observed: Option<IpAddr>,
    /// The responder's own record.
    pub responder: Option<NodeRecord>,
    /// The records closest to the target that the responder holds.
    pub nodes: Vec<NodeRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Hello(Hello),
    Ping(u64),
    Pong(u64),
    /// Main-chain hashes after the first locator entry the peer knows.
    GetHashes {
        locator: Vec<Hash32>,
        max: u32,
    },
    Hashes(Vec<Hash32>),
    GetBlocks(Vec<Hash32>),
    /// An encoded block, opaque here.
    Block(Vec<u8>),
    Inv {
        blocks: Vec<Hash32>,
        txs: Vec<Hash32>,
    },
    GetTxs(Vec<Hash32>),
    /// An encoded transaction, opaque here.
    Tx(Vec<u8>),
    GetAddr,
    Addr(Vec<AddrEntry>),
    /// Mining shares (encoded headers, opaque here), pushed as they are found.
    Shares(Vec<Vec<u8>>),
    FindNode {
        target: NodeId,
    },
    Nodes(Box<Nodes>),
    /// A name-market payload (opaque here) and the time it stops being relayed.
    NameMarket {
        expiry: u64,
        payload: Vec<u8>,
    },
    /// Main-chain headers after the first locator entry the peer knows
    /// (`Hello` version 2).
    GetHeaders {
        locator: Vec<Hash32>,
        max: u32,
    },
    /// Encoded block headers in chain order, opaque here (`Hello` version 2).
    Headers(Vec<Vec<u8>>),
}

fn hashes(w: &mut Writer, v: &[Hash32]) {
    w.u32(v.len() as u32);
    for h in v {
        w.raw(h);
    }
}

fn read_hashes(r: &mut Reader, max: usize, what: &'static str) -> Result<Vec<Hash32>, DecodeError> {
    let n = r.count(max, 32, what)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(r.array::<32>()?);
    }
    Ok(out)
}

impl Message {
    /// The message type byte.
    pub fn kind(&self) -> u8 {
        match self {
            Message::Hello(_) => kind::HELLO,
            Message::Ping(_) => kind::PING,
            Message::Pong(_) => kind::PONG,
            Message::GetHashes { .. } => kind::GET_HASHES,
            Message::Hashes(_) => kind::HASHES,
            Message::GetBlocks(_) => kind::GET_BLOCKS,
            Message::Block(_) => kind::BLOCK,
            Message::Inv { .. } => kind::INV,
            Message::GetTxs(_) => kind::GET_TXS,
            Message::Tx(_) => kind::TX,
            Message::GetAddr => kind::GET_ADDR,
            Message::Addr(_) => kind::ADDR,
            Message::Shares(_) => kind::SHARES,
            Message::FindNode { .. } => kind::FIND_NODE,
            Message::Nodes(_) => kind::NODES,
            Message::NameMarket { .. } => kind::NAME_MARKET,
            Message::GetHeaders { .. } => kind::GET_HEADERS,
            Message::Headers(_) => kind::HEADERS,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.u8(self.kind());
        match self {
            Message::Hello(h) => {
                w.u32(h.version)
                    .bytes(h.chain_id.as_bytes())
                    .raw(&h.genesis)
                    .u64(h.height)
                    .raw(&h.best)
                    .bytes(sanitize_user_agent(h.user_agent.as_bytes()).as_bytes())
                    .u16(h.listen_port)
                    .u64(h.nonce)
                    .u32(h.capabilities.bits());
            }
            Message::Ping(n) | Message::Pong(n) => {
                w.u64(*n);
            }
            Message::GetHashes { locator, max } | Message::GetHeaders { locator, max } => {
                hashes(&mut w, locator);
                w.u32(*max);
            }
            Message::Hashes(v) | Message::GetBlocks(v) | Message::GetTxs(v) => hashes(&mut w, v),
            Message::Block(b) | Message::Tx(b) => {
                w.bytes(b);
            }
            Message::Inv { blocks, txs } => {
                hashes(&mut w, blocks);
                hashes(&mut w, txs);
            }
            Message::GetAddr => {}
            Message::Addr(v) => {
                w.u32(v.len() as u32);
                for a in v {
                    w.endpoint(a.endpoint)
                        .u32(a.capabilities.bits())
                        .u64(round_to_hour(a.last_seen));
                }
            }
            Message::Shares(v) | Message::Headers(v) => {
                w.u32(v.len() as u32);
                for s in v {
                    w.bytes(s);
                }
            }
            Message::FindNode { target } => {
                w.raw(target);
            }
            Message::Nodes(n) => {
                match n.observed {
                    Some(ip) => w.ip(ip),
                    None => w.u8(0),
                };
                match &n.responder {
                    Some(rec) => {
                        w.u8(1);
                        rec.encode(&mut w);
                    }
                    None => {
                        w.u8(0);
                    }
                }
                w.u8(n.nodes.len() as u8);
                for rec in &n.nodes {
                    rec.encode(&mut w);
                }
            }
            Message::NameMarket { expiry, payload } => {
                w.u64(*expiry).bytes(payload);
            }
        }
        w.0
    }

    /// Decodes one message.
    ///
    /// `Ok(None)`: the type byte is in the reserved range and unknown here;
    /// the message is to be ignored. An unknown type below the reserved range
    /// is an error, as is any truncated, oversized or over-long encoding.
    pub fn decode(b: &[u8], limits: &PayloadLimits) -> Result<Option<Self>, DecodeError> {
        let mut r = Reader::new(b);
        let m = match r.u8()? {
            kind::HELLO => {
                let version = r.u32()?;
                let chain_id = r.bytes_ref(MAX_CHAIN_ID, "chain id")?;
                if chain_id.is_empty() || !chain_id.iter().all(|c| c.is_ascii_graphic()) {
                    return Err(DecodeError::Invalid("chain id"));
                }
                let chain_id = String::from_utf8_lossy(chain_id).into_owned();
                let genesis = r.array()?;
                let height = r.u64()?;
                let best = r.array()?;
                let user_agent = sanitize_user_agent(r.bytes_ref(MAX_USER_AGENT, "user agent")?);
                Message::Hello(Hello {
                    version,
                    chain_id,
                    genesis,
                    height,
                    best,
                    user_agent,
                    listen_port: r.u16()?,
                    nonce: r.u64()?,
                    capabilities: Capabilities::from_bits(r.u32()?),
                })
            }
            kind::PING => Message::Ping(r.u64()?),
            kind::PONG => Message::Pong(r.u64()?),
            kind::GET_HASHES => Message::GetHashes {
                locator: read_hashes(&mut r, MAX_LOCATOR, "locator")?,
                max: r.u32()?,
            },
            kind::HASHES => Message::Hashes(read_hashes(&mut r, MAX_HASHES, "hashes")?),
            kind::GET_BLOCKS => {
                Message::GetBlocks(read_hashes(&mut r, MAX_GET_BLOCKS, "block request")?)
            }
            kind::BLOCK => Message::Block(r.bytes(limits.max_block_bytes, "block")?),
            kind::INV => Message::Inv {
                blocks: read_hashes(&mut r, MAX_HASHES, "block inventory")?,
                txs: read_hashes(&mut r, MAX_HASHES, "transaction inventory")?,
            },
            kind::GET_TXS => {
                Message::GetTxs(read_hashes(&mut r, MAX_HASHES, "transaction request")?)
            }
            kind::TX => Message::Tx(r.bytes(limits.max_tx_bytes, "transaction")?),
            kind::GET_ADDR => Message::GetAddr,
            kind::ADDR => {
                let n = r.count(MAX_ADDRS, MIN_ENDPOINT_LEN + 4 + 8, "addresses")?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    let endpoint = r.endpoint()?;
                    let capabilities = Capabilities::from_bits(r.u32()?);
                    let last_seen = r.u64()?;
                    if last_seen % 3600 != 0 {
                        return Err(DecodeError::Invalid("address time not rounded to the hour"));
                    }
                    v.push(AddrEntry {
                        endpoint,
                        capabilities,
                        last_seen,
                    });
                }
                Message::Addr(v)
            }
            kind::SHARES => {
                let n = r.count(MAX_SHARES_PER_MESSAGE, 4, "shares")?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(r.bytes(limits.max_share_bytes, "share")?);
                }
                Message::Shares(v)
            }
            kind::FIND_NODE => Message::FindNode { target: r.array()? },
            kind::NODES => {
                let observed = match r.u8()? {
                    0 => None,
                    4 => Some(IpAddr::from(r.array::<4>()?)),
                    6 => {
                        let a = std::net::Ipv6Addr::from(r.array::<16>()?);
                        if a.to_ipv4_mapped().is_some() {
                            return Err(DecodeError::Invalid(
                                "IPv4-mapped address encoded as IPv6",
                            ));
                        }
                        Some(IpAddr::V6(a))
                    }
                    _ => return Err(DecodeError::Invalid("address family")),
                };
                let responder = match r.u8()? {
                    0 => None,
                    1 => Some(NodeRecord::decode(&mut r)?),
                    _ => return Err(DecodeError::Invalid("responder flag")),
                };
                let n = r.u8()? as usize;
                if n > MAX_NODES_PER_MESSAGE {
                    return Err(DecodeError::TooLong("node records"));
                }
                if n * MIN_RECORD_LEN > r.remaining() {
                    return Err(DecodeError::Truncated);
                }
                let mut nodes = Vec::with_capacity(n);
                for _ in 0..n {
                    nodes.push(NodeRecord::decode(&mut r)?);
                }
                Message::Nodes(Box::new(Nodes {
                    observed,
                    responder,
                    nodes,
                }))
            }
            kind::NAME_MARKET => Message::NameMarket {
                expiry: r.u64()?,
                payload: r.bytes(MAX_NAME_MARKET_PAYLOAD, "name-market payload")?,
            },
            kind::GET_HEADERS => Message::GetHeaders {
                locator: read_hashes(&mut r, MAX_LOCATOR, "locator")?,
                max: r.u32()?,
            },
            kind::HEADERS => {
                let n = r.count(MAX_HEADERS, 4, "headers")?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(r.bytes(limits.max_share_bytes, "header")?);
                }
                Message::Headers(v)
            }
            t if t >= RESERVED_FIRST => return Ok(None),
            t => return Err(DecodeError::UnknownType(t)),
        };
        r.finish()?;
        Ok(Some(m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{NetworkBinding, NodeIdentity};
    use proptest::prelude::*;

    fn limits() -> PayloadLimits {
        PayloadLimits {
            max_block_bytes: 1000,
            max_tx_bytes: 500,
            max_share_bytes: 300,
        }
    }

    fn hello() -> Hello {
        Hello {
            version: HELLO_VERSION,
            chain_id: "qubiqoin-devnet-1".into(),
            genesis: [1; 32],
            height: 9,
            best: [2; 32],
            user_agent: "qubiqoind/0.1.0".into(),
            listen_port: 42333,
            nonce: 7,
            capabilities: Capabilities::FULL | Capabilities::RELAY,
        }
    }

    fn record(seed: u8, endpoints: &[&str]) -> NodeRecord {
        let id = NodeIdentity::from_seed(&[seed; 32]);
        let eps: Vec<SocketAddr> = endpoints.iter().map(|e| e.parse().unwrap()).collect();
        id.sign_record(
            &NetworkBinding {
                magic: *b"QBD1",
                genesis: [1; 32],
            },
            &eps,
            Capabilities::FULL,
            3,
            1_800_000_000,
        )
        .unwrap()
    }

    fn samples() -> Vec<Message> {
        vec![
            Message::Hello(hello()),
            Message::Ping(1),
            Message::Pong(u64::MAX),
            Message::GetHashes {
                locator: vec![[3; 32], [4; 32]],
                max: 10,
            },
            Message::Hashes(vec![[5; 32]]),
            Message::Hashes(vec![]),
            Message::GetBlocks(vec![[6; 32]; 3]),
            Message::Block(vec![1, 2, 3]),
            Message::Block(vec![]),
            Message::Inv {
                blocks: vec![[4; 32]],
                txs: vec![],
            },
            Message::Inv {
                blocks: vec![],
                txs: vec![[9; 32], [8; 32]],
            },
            Message::GetTxs(vec![[7; 32]]),
            Message::Tx(vec![9; 500]),
            Message::GetAddr,
            Message::Addr(vec![
                AddrEntry {
                    endpoint: "8.8.4.4:40333".parse().unwrap(),
                    capabilities: Capabilities::FULL,
                    last_seen: 1_800_000_000,
                },
                AddrEntry {
                    endpoint: "[2a01:4f8::1]:40333".parse().unwrap(),
                    capabilities: Capabilities::LIGHT,
                    last_seen: 0,
                },
            ]),
            Message::Addr(vec![]),
            Message::Shares(vec![vec![7; 300], vec![]]),
            Message::FindNode { target: [0xab; 32] },
            Message::Nodes(Box::default()),
            Message::Nodes(Box::new(Nodes {
                observed: Some("8.8.8.8".parse().unwrap()),
                responder: Some(record(1, &["8.8.4.4:40333"])),
                nodes: vec![
                    record(2, &[]),
                    record(3, &["[2a01:4f8::1]:40333", "1.2.3.4:5000"]),
                ],
            })),
            Message::Nodes(Box::new(Nodes {
                observed: Some("2a01:4f8::9".parse().unwrap()),
                responder: None,
                nodes: vec![record(4, &["1.2.3.4:5000"])],
            })),
            Message::NameMarket {
                expiry: 1_800_000_000,
                payload: vec![1; 64],
            },
            Message::GetHeaders {
                locator: vec![[3; 32], [4; 32]],
                max: 2_000,
            },
            Message::Headers(vec![vec![7; 300], vec![8; 300]]),
            Message::Headers(vec![]),
        ]
    }

    #[test]
    fn every_message_round_trips() {
        let mut kinds = std::collections::BTreeSet::new();
        for m in samples() {
            kinds.insert(m.kind());
            let bytes = m.encode();
            assert_eq!(bytes[0], m.kind());
            assert_eq!(Message::decode(&bytes, &limits()).unwrap(), Some(m));
        }
        assert_eq!(kinds.len(), 18, "every message type has a sample");
        assert_eq!(kinds.into_iter().max(), Some(kind::HEADERS));
    }

    #[test]
    fn every_truncation_and_any_trailing_byte_is_rejected() {
        for m in samples() {
            let bytes = m.encode();
            // The Nodes samples are tens of kilobytes; cutting them at every
            // byte would only repeat the same record-internal cases.
            let step = if bytes.len() > 4096 { 97 } else { 1 };
            for cut in (0..bytes.len()).step_by(step) {
                assert!(
                    Message::decode(&bytes[..cut], &limits()).is_err(),
                    "{m:?} cut at {cut} of {}",
                    bytes.len()
                );
            }
            if !bytes.is_empty() {
                assert!(Message::decode(&bytes[..bytes.len() - 1], &limits()).is_err());
            }
            let mut long = bytes.clone();
            long.push(0);
            assert_eq!(
                Message::decode(&long, &limits()),
                Err(DecodeError::Trailing),
                "{m:?}"
            );
        }
        assert_eq!(Message::decode(&[], &limits()), Err(DecodeError::Truncated));
    }

    #[test]
    fn unknown_types_in_the_reserved_range_are_ignored_and_others_are_errors() {
        for t in [RESERVED_FIRST, 0x41, 0x80, 0xfe, 0xff] {
            assert_eq!(Message::decode(&[t], &limits()), Ok(None));
            assert_eq!(Message::decode(&[t, 1, 2, 3, 4, 5], &limits()), Ok(None));
        }
        // 16 and 17 are GetHeaders and Headers since Hello version 2.
        for t in 18u8..RESERVED_FIRST {
            assert_eq!(
                Message::decode(&[t, 0, 0], &limits()),
                Err(DecodeError::UnknownType(t))
            );
        }
    }

    #[test]
    fn opaque_payloads_respect_the_configured_maximum() {
        let l = limits();
        let ok = |m: &Message| Message::decode(&m.encode(), &l).is_ok();
        assert!(ok(&Message::Block(vec![0; 1000])));
        assert!(!ok(&Message::Block(vec![0; 1001])));
        assert!(ok(&Message::Tx(vec![0; 500])));
        assert!(!ok(&Message::Tx(vec![0; 501])));
        assert!(ok(&Message::Shares(vec![
            vec![0; 300];
            MAX_SHARES_PER_MESSAGE
        ])));
        assert!(!ok(&Message::Shares(vec![vec![0; 301]])));
        // A header is bounded like a share, and a message holds 2,000.
        assert!(ok(&Message::Headers(vec![vec![0; 300]; MAX_HEADERS])));
        assert!(!ok(&Message::Headers(vec![vec![0; 301]])));
        assert!(!ok(&Message::Headers(vec![vec![]; MAX_HEADERS + 1])));
        assert!(!ok(&Message::GetHeaders {
            locator: vec![[0; 32]; MAX_LOCATOR + 1],
            max: 1,
        }));
        assert!(!ok(&Message::Shares(vec![
            vec![];
            MAX_SHARES_PER_MESSAGE + 1
        ])));
        assert!(ok(&Message::NameMarket {
            expiry: 1,
            payload: vec![0; MAX_NAME_MARKET_PAYLOAD]
        }));
        assert!(!ok(&Message::NameMarket {
            expiry: 1,
            payload: vec![0; MAX_NAME_MARKET_PAYLOAD + 1]
        }));
        // A length that claims more than is there, or more than a u32 of data.
        let mut b = vec![kind::BLOCK];
        b.extend_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Message::decode(&b, &l), Err(DecodeError::TooLong("block")));
        let mut b = vec![kind::BLOCK];
        b.extend_from_slice(&900u32.to_le_bytes());
        assert_eq!(Message::decode(&b, &l), Err(DecodeError::Truncated));
    }

    #[test]
    fn counts_are_bounded_before_anything_is_reserved() {
        let l = limits();
        let ok = |m: &Message| Message::decode(&m.encode(), &l).is_ok();
        assert!(ok(&Message::Hashes(vec![[0; 32]; MAX_HASHES])));
        assert!(!ok(&Message::Hashes(vec![[0; 32]; MAX_HASHES + 1])));
        assert!(ok(&Message::GetBlocks(vec![[0; 32]; MAX_GET_BLOCKS])));
        assert!(!ok(&Message::GetBlocks(vec![[0; 32]; MAX_GET_BLOCKS + 1])));
        assert!(ok(&Message::GetHashes {
            locator: vec![[0; 32]; MAX_LOCATOR],
            max: 1
        }));
        assert!(!ok(&Message::GetHashes {
            locator: vec![[0; 32]; MAX_LOCATOR + 1],
            max: 1
        }));
        let entry = AddrEntry {
            endpoint: "8.8.4.4:40333".parse().unwrap(),
            capabilities: Capabilities::FULL,
            last_seen: 3600,
        };
        assert!(ok(&Message::Addr(vec![entry; MAX_ADDRS])));
        assert!(!ok(&Message::Addr(vec![entry; MAX_ADDRS + 1])));
        // A count within the maximum but beyond the data that follows.
        let mut b = vec![kind::HASHES];
        b.extend_from_slice(&(MAX_HASHES as u32).to_le_bytes());
        b.extend_from_slice(&[0u8; 64]);
        assert_eq!(Message::decode(&b, &l), Err(DecodeError::Truncated));
        // Seventeen records claimed.
        let mut b = vec![kind::NODES, 0, 0, 17];
        b.extend_from_slice(&[0u8; 64]);
        assert_eq!(
            Message::decode(&b, &l),
            Err(DecodeError::TooLong("node records"))
        );
        let b = vec![kind::NODES, 0, 0, 16];
        assert_eq!(Message::decode(&b, &l), Err(DecodeError::Truncated));
    }

    #[test]
    fn the_hello_is_bounded_and_its_user_agent_sanitised() {
        let l = limits();
        let mut h = hello();
        h.user_agent = "evil<script>\x1b[31m\n\u{202e}agent/1.0".into();
        let Some(Message::Hello(back)) = Message::decode(&Message::Hello(h).encode(), &l).unwrap()
        else {
            panic!("not a hello");
        };
        assert_eq!(back.user_agent, "evil?script???31m????agent/1.0");
        assert!(back.user_agent.bytes().all(|b| b.is_ascii_graphic()));

        // Raw bytes on the wire that are not even UTF-8 are sanitised too.
        let mut w = Writer::default();
        w.u8(kind::HELLO)
            .u32(1)
            .bytes(b"qubiqoin-devnet-1")
            .raw(&[1; 32])
            .u64(0)
            .raw(&[2; 32])
            .bytes(&[0xff, 0xfe, b'a', 0x00, 0x7f])
            .u16(1)
            .u64(2)
            .u32(0xffff_ffff);
        let Some(Message::Hello(back)) = Message::decode(&w.0, &l).unwrap() else {
            panic!("not a hello");
        };
        assert_eq!(back.user_agent, "??a??");
        // Unknown capability bits are carried, and ignored by `known`.
        assert_eq!(back.capabilities.bits(), 0xffff_ffff);
        assert_eq!(back.capabilities.known().bits(), Capabilities::KNOWN_MASK);

        // An over-long user agent or chain id is an error, not a truncation.
        let mut h = hello();
        h.chain_id = "x".repeat(MAX_CHAIN_ID + 1);
        assert!(Message::decode(&Message::Hello(h).encode(), &l).is_err());
        let mut long = Writer::default();
        long.u8(kind::HELLO)
            .u32(1)
            .bytes(b"c")
            .raw(&[1; 32])
            .u64(0)
            .raw(&[2; 32])
            .bytes(&[b'a'; MAX_USER_AGENT + 1])
            .u16(1)
            .u64(2)
            .u32(0);
        assert_eq!(
            Message::decode(&long.0, &l),
            Err(DecodeError::TooLong("user agent"))
        );
        // A chain id with a control character or a space, or an empty one.
        for bad in ["a b", "a\nb", "", "caf\u{e9}"] {
            let mut h = hello();
            h.chain_id = bad.into();
            assert!(
                Message::decode(&Message::Hello(h).encode(), &l).is_err(),
                "{bad:?}"
            );
        }
        // The encoder never emits more than the limit.
        let mut h = hello();
        h.user_agent = "a".repeat(500);
        let Some(Message::Hello(back)) = Message::decode(&Message::Hello(h).encode(), &l).unwrap()
        else {
            panic!("not a hello");
        };
        assert_eq!(back.user_agent.len(), MAX_USER_AGENT);
    }

    #[test]
    fn address_times_must_be_rounded_to_the_hour() {
        let l = limits();
        let entry = AddrEntry {
            endpoint: "8.8.4.4:40333".parse().unwrap(),
            capabilities: Capabilities::FULL,
            last_seen: 1_800_001_234,
        };
        // The encoder rounds.
        let Some(Message::Addr(v)) =
            Message::decode(&Message::Addr(vec![entry]).encode(), &l).unwrap()
        else {
            panic!("not an addr");
        };
        assert_eq!(v[0].last_seen, round_to_hour(1_800_001_234));
        assert_eq!(v[0].last_seen % 3600, 0);
        // A hand-made entry with exact seconds is refused.
        let mut w = Writer::default();
        w.u8(kind::ADDR)
            .u32(1)
            .endpoint(entry.endpoint)
            .u32(1)
            .u64(1_800_001_234);
        assert!(Message::decode(&w.0, &l).is_err());
        assert_eq!(round_to_hour(1_796_085_612), 1_796_083_200);
        assert_eq!(round_to_hour(0), 0);
    }

    #[test]
    fn capability_bits_have_fixed_values() {
        assert_eq!(Capabilities::FULL.bits(), 1);
        assert_eq!(Capabilities::ARCHIVE.bits(), 2);
        assert_eq!(Capabilities::PRUNED.bits(), 4);
        assert_eq!(Capabilities::LIGHT.bits(), 8);
        assert_eq!(Capabilities::RELAY.bits(), 16);
        assert_eq!(Capabilities::MINING.bits(), 32);
        let c = Capabilities::FULL | Capabilities::MINING;
        assert!(c.contains(Capabilities::FULL));
        assert!(!c.contains(Capabilities::RELAY));
        assert_eq!(c.names(), vec!["FULL", "MINING"]);
        assert_eq!(format!("{c:?}"), "Capabilities(FULL|MINING)");
    }

    #[test]
    fn the_frame_limit_covers_every_message() {
        let l = PayloadLimits::default();
        assert!(l.max_message_len() <= crate::session::MAX_FRAME);
        assert!(Message::Block(vec![0; l.max_block_bytes]).encode().len() <= l.max_message_len());
        let full = Message::Nodes(Box::new(Nodes {
            observed: Some("2a01:4f8::9".parse().unwrap()),
            responder: Some(record(1, &["8.8.4.4:40333"])),
            nodes: vec![record(2, &["8.8.4.4:40333"]); MAX_NODES_PER_MESSAGE],
        }));
        assert!(full.encode().len() <= limits().max_message_len());
    }

    fn arb_hashes(max: usize) -> impl Strategy<Value = Vec<Hash32>> {
        proptest::collection::vec(any::<[u8; 32]>(), 0..max)
    }

    fn arb_message() -> impl Strategy<Value = Message> {
        prop_oneof![
            any::<u64>().prop_map(Message::Ping),
            any::<u64>().prop_map(Message::Pong),
            (arb_hashes(8), any::<u32>())
                .prop_map(|(locator, max)| Message::GetHashes { locator, max }),
            arb_hashes(40).prop_map(Message::Hashes),
            arb_hashes(40).prop_map(Message::GetBlocks),
            arb_hashes(40).prop_map(Message::GetTxs),
            (arb_hashes(20), arb_hashes(20)).prop_map(|(blocks, txs)| Message::Inv { blocks, txs }),
            proptest::collection::vec(any::<u8>(), 0..1000).prop_map(Message::Block),
            proptest::collection::vec(any::<u8>(), 0..500).prop_map(Message::Tx),
            proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..300), 0..10)
                .prop_map(Message::Shares),
            any::<[u8; 32]>().prop_map(|target| Message::FindNode { target }),
            (any::<u64>(), proptest::collection::vec(any::<u8>(), 0..200))
                .prop_map(|(expiry, payload)| Message::NameMarket { expiry, payload }),
            proptest::collection::vec(
                (any::<[u8; 4]>(), any::<u16>(), any::<u32>(), any::<u32>()),
                0..20
            )
            .prop_map(|v| Message::Addr(
                v.into_iter()
                    .map(|(ip, port, caps, hours)| AddrEntry {
                        endpoint: SocketAddr::new(IpAddr::from(ip), port),
                        capabilities: Capabilities::from_bits(caps),
                        last_seen: u64::from(hours) * 3600,
                    })
                    .collect()
            )),
            (
                any::<u32>(),
                "[a-z0-9-]{1,64}",
                any::<[u8; 32]>(),
                any::<u64>(),
                any::<[u8; 32]>(),
                "[a-zA-Z0-9/. _-]{0,64}",
                any::<u16>(),
                any::<u64>(),
                any::<u32>()
            )
                .prop_map(
                    |(
                        version,
                        chain_id,
                        genesis,
                        height,
                        best,
                        user_agent,
                        listen_port,
                        nonce,
                        caps,
                    )| {
                        Message::Hello(Hello {
                            version,
                            chain_id,
                            genesis,
                            height,
                            best,
                            user_agent,
                            listen_port,
                            nonce,
                            capabilities: Capabilities::from_bits(caps),
                        })
                    }
                ),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// Arbitrary bytes never make the decoder panic, whatever the limits.
        #[test]
        fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
            let _ = Message::decode(&bytes, &limits());
            let _ = Message::decode(&bytes, &PayloadLimits::default());
            let _ = NodeRecord::from_bytes(&bytes);
        }

        /// The same with a valid type byte in front, so the body parsers are
        /// reached far more often than by chance.
        #[test]
        fn random_bodies_never_panic(
            t in 0u8..16,
            bytes in proptest::collection::vec(any::<u8>(), 0..2048),
        ) {
            let mut b = vec![t];
            b.extend_from_slice(&bytes);
            let _ = Message::decode(&b, &limits());
        }

        /// Whatever decodes, re-encodes to a message that decodes to itself.
        #[test]
        fn decoded_random_bytes_are_stable(
            t in 0u8..16,
            bytes in proptest::collection::vec(any::<u8>(), 0..256),
        ) {
            let mut b = vec![t];
            b.extend_from_slice(&bytes);
            if let Ok(Some(m)) = Message::decode(&b, &limits()) {
                let again = m.encode();
                prop_assert_eq!(Message::decode(&again, &limits()), Ok(Some(m)));
            }
        }

        #[test]
        fn generated_messages_round_trip_and_reject_mutilation(m in arb_message(), cut in any::<prop::sample::Index>()) {
            let bytes = m.encode();
            prop_assert_eq!(Message::decode(&bytes, &limits()), Ok(Some(m)));
            let at = cut.index(bytes.len());
            prop_assert!(Message::decode(&bytes[..at], &limits()).is_err());
            let mut long = bytes;
            long.push(0x5a);
            prop_assert_eq!(Message::decode(&long, &limits()), Err(DecodeError::Trailing));
        }

        /// Flipping bits in a valid record-carrying message never panics.
        #[test]
        fn mutated_valid_messages_never_panic(
            which in 0usize..3,
            flips in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        ) {
            let base = match which {
                0 => Message::Hello(hello()).encode(),
                1 => Message::Addr(vec![AddrEntry {
                    endpoint: "8.8.4.4:40333".parse().unwrap(),
                    capabilities: Capabilities::FULL,
                    last_seen: 3600,
                }; 3]).encode(),
                _ => MUTATION_BASE.with(|b| b.clone()),
            };
            let mut b = base;
            for (i, v) in flips {
                let at = i.index(b.len());
                b[at] ^= v;
            }
            let _ = Message::decode(&b, &limits());
        }
    }

    thread_local! {
        /// A `Nodes` message with real records, built once per test thread
        /// (signing is the slow part).
        static MUTATION_BASE: Vec<u8> = Message::Nodes(Box::new(Nodes {
            observed: Some("8.8.8.8".parse().unwrap()),
            responder: Some(record(1, &["8.8.4.4:40333"])),
            nodes: vec![record(2, &["1.2.3.4:5000"])],
        }))
        .encode();
    }
}
