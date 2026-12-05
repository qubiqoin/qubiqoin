//! `qubiqoin-p2p`: message bodies, node records and the peer-book file.
//! (The handshake and the encrypted framing are in `p2p_net`.)

use super::common::Gen;
use crate::alloc::{self, Bound};
use crate::rng::Rng;
use crate::{prop, prop_eq};
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::pqdual::{ML_PK_LEN, ML_SIG_LEN};
use qubiqoin_p2p::backoff::BackoffPolicy;
use qubiqoin_p2p::book::{BookError, BookLimits, PeerBook};
use qubiqoin_p2p::codec::{DecodeError, Reader, Writer};
use qubiqoin_p2p::message::{
    self, AddrEntry, Capabilities, Hello, Message, Nodes, PayloadLimits, kind, round_to_hour,
    sanitize_user_agent,
};
use qubiqoin_p2p::netaddr::AddrPolicy;
use qubiqoin_p2p::record::{
    MAX_RECORD_ENDPOINTS, MAX_RECORD_LEN, MIN_RECORD_LEN, NetworkBinding, NodeRecord, node_id_of,
};
use qubiqoin_p2p::tags;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// A decoded message holds at most: a share of 4 wire bytes as a `Vec`
/// (24 bytes), an address of 19 wire bytes as an `AddrEntry`, a hash as
/// itself. 8 bytes per wire byte covers them; node records copy their key
/// and signature.
pub const MESSAGE_ALLOC: Bound = Bound::new(8, 16 * 1024);

fn small_limits() -> PayloadLimits {
    PayloadLimits {
        max_block_bytes: 1000,
        max_tx_bytes: 500,
        max_share_bytes: 300,
    }
}

/// The limits a node sets (`apps/qubiqoind/src/service.rs`).
fn node_limits() -> PayloadLimits {
    PayloadLimits {
        max_block_bytes: qubiqoin_core::params::MAX_BLOCK_BYTES + 1024,
        max_tx_bytes: qubiqoin_core::params::MAX_TX_BYTES + 1024,
        max_share_bytes: 512,
    }
}

/// Everything that must hold for a message the decoder returned for `bytes`.
pub fn check_decoded_message(m: &Message, bytes: &[u8], limits: &PayloadLimits) {
    let enc = m.encode();
    prop!(
        enc.first() == Some(&m.kind()),
        "the first byte is not the message type"
    );
    prop!(
        bytes.first() == Some(&m.kind()),
        "decoded as another message type"
    );
    prop!(
        m.kind() < message::RESERVED_FIRST,
        "a known message in the reserved range"
    );
    prop!(
        bytes.len() <= limits.max_message_len(),
        "a message of {} bytes decoded; max_message_len() says {} (a frame limit set from it would cut this message off)",
        bytes.len(),
        limits.max_message_len()
    );
    match m {
        Message::Hello(h) => {
            // The user agent is sanitised on both sides: the encoding of
            // the decoded message is the input with that one field cleaned.
            prop!(
                h.user_agent == sanitize_user_agent(h.user_agent.as_bytes()),
                "a decoded user agent is not sanitised"
            );
            prop!(
                !h.chain_id.is_empty() && h.chain_id.bytes().all(|c| c.is_ascii_graphic()),
                "a malformed chain id decoded"
            );
            prop!(
                enc.len() == bytes.len(),
                "re-encoding a Hello changes its length"
            );
        }
        _ => {
            prop_eq!(
                enc.as_slice(),
                bytes,
                "Message::decode accepted a non-canonical encoding of message type {}",
                m.kind()
            );
        }
    }
    match Message::decode(&enc, limits) {
        Ok(Some(again)) => prop_eq!(
            &again,
            m,
            "decode(encode(m)) != m for message type {}",
            m.kind()
        ),
        other => panic!(
            "PROPERTY VIOLATED: the encoding of a decoded message does not decode: {:?}",
            other.err()
        ),
    }
    match m {
        Message::GetHashes { locator, .. } | Message::GetHeaders { locator, .. } => {
            prop!(locator.len() <= message::MAX_LOCATOR, "locator");
        }
        Message::Headers(v) => {
            prop!(v.len() <= message::MAX_HEADERS, "headers");
            prop!(
                v.iter().all(|h| h.len() <= limits.max_share_bytes),
                "header above the limit"
            );
        }
        Message::Hashes(v) | Message::GetTxs(v) => prop!(v.len() <= message::MAX_HASHES, "hashes"),
        Message::GetBlocks(v) => prop!(v.len() <= message::MAX_GET_BLOCKS, "block request"),
        Message::Block(b) => prop!(b.len() <= limits.max_block_bytes, "block above the limit"),
        Message::Tx(b) => prop!(
            b.len() <= limits.max_tx_bytes,
            "transaction above the limit"
        ),
        Message::Inv { blocks, txs } => {
            prop!(
                blocks.len() <= message::MAX_HASHES && txs.len() <= message::MAX_HASHES,
                "inventory"
            );
        }
        Message::Addr(v) => {
            prop!(v.len() <= message::MAX_ADDRS, "addresses");
            for a in v {
                prop!(
                    a.last_seen % 3600 == 0,
                    "an address time that is not on the hour decoded"
                );
                prop!(
                    a.endpoint.ip() == a.endpoint.ip().to_canonical(),
                    "an IPv4-mapped address decoded"
                );
            }
        }
        Message::Shares(v) => {
            prop!(v.len() <= message::MAX_SHARES_PER_MESSAGE, "shares");
            prop!(
                v.iter().all(|s| s.len() <= limits.max_share_bytes),
                "share above the limit"
            );
        }
        Message::Nodes(n) => {
            prop!(
                n.nodes.len() <= message::MAX_NODES_PER_MESSAGE,
                "node records"
            );
            for r in n.nodes.iter().chain(n.responder.iter()) {
                check_decoded_record(r, &r.to_bytes());
            }
        }
        Message::NameMarket { payload, .. } => {
            prop!(
                payload.len() <= message::MAX_NAME_MARKET_PAYLOAD,
                "name-market payload"
            );
        }
        _ => {}
    }
    let _ = format!("{m:?}");
}

/// `Message::decode` on raw bytes, under the node's limits and small ones.
pub fn p2p_message(data: &[u8]) {
    for limits in [node_limits(), small_limits(), PayloadLimits::default()] {
        let (res, used) = alloc::measured(|| Message::decode(data, &limits));
        alloc::check("Message::decode", data.len(), used, MESSAGE_ALLOC);
        match res {
            Ok(Some(m)) => check_decoded_message(&m, data, &limits),
            Ok(None) => {
                prop!(
                    data.first().is_some_and(|t| *t >= message::RESERVED_FIRST),
                    "a message below the reserved range was ignored"
                );
            }
            Err(DecodeError::UnknownType(t)) => {
                prop!(
                    data.first() == Some(&t) && t > kind::HEADERS && t < message::RESERVED_FIRST,
                    "UnknownType({t}) for a known or reserved type"
                );
            }
            Err(_) => {}
        }
    }
}

// ---- Structured messages ----

pub fn gen_ip(g: &mut Gen) -> IpAddr {
    match g.range(0, 5) {
        0 => IpAddr::V6(Ipv6Addr::from(g.u128())),
        1 => IpAddr::V6(Ipv4Addr::from(g.u32()).to_ipv6_mapped()),
        2 => IpAddr::V4(Ipv4Addr::new(8, 8, g.u8(), g.u8())),
        3 => IpAddr::V6(Ipv6Addr::new(0x2a01, 0x4f8, 0, 0, 0, 0, g.u16(), g.u16())),
        _ => IpAddr::V4(Ipv4Addr::from(g.u32())),
    }
}

pub fn gen_endpoint(g: &mut Gen) -> SocketAddr {
    SocketAddr::new(gen_ip(g), g.u16())
}

pub fn gen_record(g: &mut Gen, rng: &mut Rng) -> NodeRecord {
    let n = g.range(0, MAX_RECORD_ENDPOINTS);
    let mut endpoints: Vec<SocketAddr> = Vec::new();
    for _ in 0..n {
        let e = qubiqoin_p2p::netaddr::canonical(gen_endpoint(g));
        if !endpoints.contains(&e) {
            endpoints.push(e);
        }
    }
    let public_key = rng.bytes(ML_PK_LEN);
    NodeRecord {
        node_id: if g.bool() {
            node_id_of(&public_key)
        } else {
            g.hash()
        },
        public_key,
        endpoints,
        capabilities: Capabilities::from_bits(g.u32()),
        seq: g.u64(),
        expiry: g.u64(),
        signature: rng.bytes(ML_SIG_LEN),
    }
}

fn gen_hashes(g: &mut Gen, max: usize) -> Vec<[u8; 32]> {
    let n = match g.range(0, 15) {
        0 => max,
        1 => max + 1,
        _ => g.range(0, 6),
    };
    let first = g.hash();
    (0..n)
        .map(|i| {
            let mut h = first;
            h[..4].copy_from_slice(&(i as u32).to_le_bytes());
            h
        })
        .collect()
}

fn gen_text(g: &mut Gen, max: usize) -> String {
    let bytes = g.bytes(max);
    if g.chance(3, 4) {
        bytes.iter().map(|b| char::from(b'!' + (b % 94))).collect()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

pub fn gen_message(g: &mut Gen) -> Message {
    let mut rng = g.rng();
    match g.range(0, 17) {
        0 => Message::Hello(Hello {
            version: g.u32(),
            chain_id: gen_text(g, 70),
            genesis: g.hash(),
            height: g.u64(),
            best: g.hash(),
            user_agent: gen_text(g, 70),
            listen_port: g.u16(),
            nonce: g.u64(),
            capabilities: Capabilities::from_bits(g.u32()),
        }),
        1 => Message::Ping(g.u64()),
        2 => Message::Pong(g.u64()),
        3 => Message::GetHashes {
            locator: gen_hashes(g, message::MAX_LOCATOR),
            max: g.u32(),
        },
        4 => Message::Hashes(gen_hashes(g, message::MAX_HASHES)),
        5 => Message::GetBlocks(gen_hashes(g, message::MAX_GET_BLOCKS)),
        6 => Message::Block(g.bytes(1100)),
        7 => Message::Inv {
            blocks: gen_hashes(g, message::MAX_HASHES),
            txs: gen_hashes(g, message::MAX_HASHES),
        },
        8 => Message::GetTxs(gen_hashes(g, message::MAX_HASHES)),
        9 => Message::Tx(g.bytes(600)),
        10 => Message::GetAddr,
        11 => {
            let n = match g.range(0, 15) {
                0 => message::MAX_ADDRS,
                1 => message::MAX_ADDRS + 1,
                _ => g.range(0, 5),
            };
            Message::Addr(
                (0..n)
                    .map(|_| AddrEntry {
                        endpoint: gen_endpoint(g),
                        capabilities: Capabilities::from_bits(g.u32()),
                        last_seen: g.u64(),
                    })
                    .collect(),
            )
        }
        12 => {
            let n = match g.range(0, 15) {
                0 => message::MAX_SHARES_PER_MESSAGE,
                1 => message::MAX_SHARES_PER_MESSAGE + 1,
                _ => g.range(0, 4),
            };
            Message::Shares((0..n).map(|_| g.bytes(310)).collect())
        }
        13 => Message::FindNode { target: g.hash() },
        14 => {
            let n = match g.range(0, 15) {
                0 => message::MAX_NODES_PER_MESSAGE + 1,
                _ => g.range(0, 3),
            };
            Message::Nodes(Box::new(Nodes {
                observed: if g.bool() { Some(gen_ip(g)) } else { None },
                responder: if g.bool() {
                    Some(gen_record(g, &mut rng))
                } else {
                    None
                },
                nodes: (0..n).map(|_| gen_record(g, &mut rng)).collect(),
            }))
        }
        15 => Message::NameMarket {
            expiry: g.u64(),
            payload: g.bytes(message::MAX_NAME_MARKET_PAYLOAD + 8),
        },
        16 => Message::GetHeaders {
            locator: gen_hashes(g, message::MAX_LOCATOR),
            max: g.u32(),
        },
        _ => {
            let n = match g.range(0, 15) {
                0 => message::MAX_HEADERS,
                1 => message::MAX_HEADERS + 1,
                _ => g.range(0, 4),
            };
            let filler = g.bytes(310);
            Message::Headers(
                (0..n)
                    .map(|i| if i < 4 { g.bytes(310) } else { filler.clone() })
                    .collect(),
            )
        }
    }
}

/// What the decoder returns for the encoding of `m`, when it accepts it:
/// the fields the encoder normalises are normalised.
fn normalised(m: &Message) -> Message {
    match m {
        Message::Hello(h) => Message::Hello(Hello {
            user_agent: sanitize_user_agent(h.user_agent.as_bytes()),
            ..h.clone()
        }),
        Message::Addr(v) => Message::Addr(
            v.iter()
                .map(|a| AddrEntry {
                    endpoint: qubiqoin_p2p::netaddr::canonical(a.endpoint),
                    capabilities: a.capabilities,
                    last_seen: round_to_hour(a.last_seen),
                })
                .collect(),
        ),
        Message::Nodes(n) => Message::Nodes(Box::new(Nodes {
            observed: n.observed.map(|ip| ip.to_canonical()),
            ..(**n).clone()
        })),
        other => other.clone(),
    }
}

/// Whether the decoder must accept the encoding of `m` under `limits`.
fn within_limits(m: &Message, limits: &PayloadLimits) -> bool {
    match m {
        Message::Hello(h) => {
            !h.chain_id.is_empty()
                && h.chain_id.len() <= message::MAX_CHAIN_ID
                && h.chain_id.bytes().all(|c| c.is_ascii_graphic())
        }
        Message::GetHashes { locator, .. } | Message::GetHeaders { locator, .. } => {
            locator.len() <= message::MAX_LOCATOR
        }
        Message::Headers(v) => {
            v.len() <= message::MAX_HEADERS && v.iter().all(|h| h.len() <= limits.max_share_bytes)
        }
        Message::Hashes(v) | Message::GetTxs(v) => v.len() <= message::MAX_HASHES,
        Message::GetBlocks(v) => v.len() <= message::MAX_GET_BLOCKS,
        Message::Block(b) => b.len() <= limits.max_block_bytes,
        Message::Tx(b) => b.len() <= limits.max_tx_bytes,
        Message::Inv { blocks, txs } => {
            blocks.len() <= message::MAX_HASHES && txs.len() <= message::MAX_HASHES
        }
        Message::Addr(v) => v.len() <= message::MAX_ADDRS,
        Message::Shares(v) => {
            v.len() <= message::MAX_SHARES_PER_MESSAGE
                && v.iter().all(|s| s.len() <= limits.max_share_bytes)
        }
        Message::Nodes(n) => n.nodes.len() <= message::MAX_NODES_PER_MESSAGE,
        Message::NameMarket { payload, .. } => payload.len() <= message::MAX_NAME_MARKET_PAYLOAD,
        _ => true,
    }
}

/// A message built in memory: its encoding decodes to it exactly when it is
/// within the limits.
pub fn p2p_message_structured(data: &[u8]) {
    let mut g = Gen::new(data);
    let m = gen_message(&mut g);
    let limits = if g.bool() {
        small_limits()
    } else {
        node_limits()
    };
    let bytes = m.encode();
    let (res, used) = alloc::measured(|| Message::decode(&bytes, &limits));
    alloc::check("Message::decode", bytes.len(), used, MESSAGE_ALLOC);
    let expect_ok = within_limits(&m, &limits);
    match res {
        Ok(Some(d)) => {
            prop!(
                expect_ok,
                "Message::decode accepted a message outside the limits (type {})",
                m.kind()
            );
            prop_eq!(
                d,
                normalised(&m),
                "decode(encode(m)) != m for message type {}",
                m.kind()
            );
            check_decoded_message(&d, &bytes, &limits);
        }
        Ok(None) => panic!("PROPERTY VIOLATED: a known message type was ignored"),
        Err(e) => prop!(
            !expect_ok,
            "Message::decode refused a message within the limits (type {}): {e}",
            m.kind()
        ),
    }
    // One more byte is never accepted; one byte less never decodes to the
    // same message.
    let mut long = bytes.clone();
    long.push(g.u8());
    prop!(
        !matches!(Message::decode(&long, &limits), Ok(Some(_))),
        "a message with a trailing byte decoded"
    );
    if let Some(short) = bytes.get(..bytes.len().saturating_sub(1))
        && !bytes.is_empty()
    {
        prop!(
            !matches!(Message::decode(short, &limits), Ok(Some(_))),
            "a message cut by one byte decoded"
        );
    }
}

// ---- Node records ----

pub fn check_decoded_record(rec: &NodeRecord, bytes: &[u8]) {
    prop_eq!(
        rec.to_bytes().as_slice(),
        bytes,
        "NodeRecord::decode accepted a non-canonical encoding"
    );
    prop!(
        (MIN_RECORD_LEN..=MAX_RECORD_LEN).contains(&bytes.len()),
        "a node record of {} bytes decoded",
        bytes.len()
    );
    prop!(
        rec.endpoints.len() <= MAX_RECORD_ENDPOINTS,
        "too many endpoints decoded"
    );
    prop!(
        rec.public_key.len() == ML_PK_LEN && rec.signature.len() == ML_SIG_LEN,
        "key or signature of the wrong length"
    );
    for (i, e) in rec.endpoints.iter().enumerate() {
        prop!(
            e.ip() == e.ip().to_canonical(),
            "an IPv4-mapped endpoint decoded"
        );
        prop!(
            !rec.endpoints[..i].contains(e),
            "a duplicate endpoint decoded"
        );
    }
    let _ = format!("{rec:?}");
}

/// `NodeRecord::from_bytes`, the cheap checks and the signature check.
pub fn p2p_record(data: &[u8]) {
    let (res, used) = alloc::measured(|| NodeRecord::from_bytes(data));
    alloc::check(
        "NodeRecord::from_bytes",
        data.len(),
        used,
        Bound::new(2, 1024),
    );
    let Ok(rec) = res else {
        return;
    };
    check_decoded_record(&rec, data);
    let mut r = Reader::new(data);
    prop!(
        NodeRecord::decode(&mut r).as_ref() == Ok(&rec),
        "decode and from_bytes disagree"
    );
    let mut w = Writer::default();
    rec.encode(&mut w);
    prop_eq!(w.0.as_slice(), data, "encode and to_bytes disagree");

    let now = rec.expiry.saturating_sub(3600);
    for allow_private in [false, true] {
        let policy = AddrPolicy { allow_private };
        let cheap = rec.check(now, &policy);
        if cheap.is_ok() {
            prop!(
                node_id_of(&rec.public_key) == rec.node_id,
                "check() accepted a node id that is not the hash of the key"
            );
            prop!(
                rec.endpoints.iter().all(|e| policy.accepts_advertised(*e)),
                "check() accepted an endpoint the address policy refuses"
            );
        }
        prop!(
            rec.check(rec.expiry, &policy).is_err(),
            "check() accepted a record at its expiry time"
        );
        prop!(
            rec.check(u64::MAX, &policy).is_err()
                && (rec.expiry <= 48 * 3600 + 1 || rec.check(0, &policy).is_err()),
            "check() accepted an expired record or one that lives too long"
        );
    }
    // The signature: the devnet binding and one from the input.
    for binding in [
        NetworkBinding {
            magic: *b"QBD1",
            genesis: [1; 32],
        },
        NetworkBinding {
            magic: *b"QBQ1",
            genesis: rec.node_id,
        },
    ] {
        let ok = rec.verify_signature(&binding);
        let full = rec.clone().verify(
            &binding,
            now,
            &AddrPolicy {
                allow_private: true,
            },
        );
        if let Ok(v) = &full {
            prop!(
                ok,
                "verify() accepted a record whose signature does not verify"
            );
            prop!(**v.record() == rec, "a verified record is another record");
        }
        if ok {
            // A valid signature covers every field.
            let mut other = rec.clone();
            other.seq = other.seq.wrapping_add(1);
            prop!(
                !other.verify_signature(&binding),
                "a node record signature does not cover the sequence number"
            );
            let other_net = NetworkBinding {
                magic: *b"QBT1",
                genesis: binding.genesis,
            };
            prop!(
                !rec.verify_signature(&other_net),
                "a node record signature is valid on another network"
            );
        }
    }
}

// ---- Peer-book file ----

/// The peer book holds one entry per 40 wire bytes at least.
pub const BOOK_ALLOC: Bound = Bound::new(16, 256 * 1024);

fn book_decode(bytes: &[u8], magic: &[u8; 4], now: u64) -> Result<PeerBook, BookError> {
    PeerBook::decode(
        bytes,
        magic,
        AddrPolicy {
            allow_private: false,
        },
        BookLimits::default(),
        BackoffPolicy::default(),
        now,
    )
}

/// `PeerBook::decode`: the input as a file image, and the input with the
/// checksum of the file format appended (so the body is reached).
pub fn p2p_peerbook(data: &[u8]) {
    let magic = *b"QBD1";
    let now = 1_800_000_000u64;
    let mut with_sum = data.to_vec();
    with_sum.extend_from_slice(&tagged(tags::PEER_BOOK, data));
    for image in [data, with_sum.as_slice()] {
        let (res, used) = alloc::measured(|| book_decode(image, &magic, now));
        alloc::check("PeerBook::decode", image.len(), used, BOOK_ALLOC);
        let Ok(book) = res else {
            continue;
        };
        let limits = BookLimits::default();
        prop!(
            book.tried_len() <= limits.tried_max && book.new_len() <= limits.new_max,
            "a file made the peer book exceed its limits"
        );
        for e in book.tried().chain(book.new_entries()) {
            prop!(
                e.last_seen <= now && e.first_seen <= now,
                "an entry dated in the future was loaded"
            );
            prop!(
                AddrPolicy {
                    allow_private: false
                }
                .accepts_advertised(e.endpoint),
                "an address the policy refuses was loaded from the file"
            );
        }
        // What was loaded is saved and loaded again without change.
        let saved = book.encode(&magic, now);
        match book_decode(&saved, &magic, now) {
            Ok(again) => {
                prop_eq!(
                    again.encode(&magic, now),
                    saved,
                    "a saved peer book does not load to the same book"
                );
                prop!(
                    again.tried_len() == book.tried_len()
                        && again.new_len() == book.new_len()
                        && again.fixed_len() == book.fixed_len(),
                    "saving and loading the peer book lost or added entries"
                );
            }
            Err(e) => panic!("PROPERTY VIOLATED: a saved peer book does not load: {e}"),
        }
        // Another network's file is refused.
        prop!(
            book_decode(&saved, b"QBQ1", now).is_err(),
            "a peer book of another network loaded"
        );
    }
}
