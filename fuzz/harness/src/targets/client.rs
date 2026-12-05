//! `qubiqoin-client`: decimal amounts, and the answers of a remote node.

use super::common::{Gen, text};
use crate::alloc::{self, Bound};
use crate::prop;
use qubiqoin_client::amount::{AmountError, format_qbq, format_qbq_signed, parse_qbq};
use qubiqoin_client::http::{ClientOptions, NodeClient, outpoint_from_text, outpoint_to_text};
use qubiqoin_client::{ClientError, PrivacyReducing};
use qubiqoin_core::address::Address;
use qubiqoin_core::emission::{COIN, MAX_SUPPLY, format_amount, parse_amount};
use qubiqoin_core::tx::OutPoint;
use qubiqoin_core::types::BlockHeader;
use qubiqoin_core::{Hash32, Network};
use qubiqoin_walletd::json::amount_from_raw;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The amount a decimal text states, by the definition: digits, at most one
/// point, at most eight digits after it, nothing else.
fn amount_by_definition(s: &str) -> Option<u128> {
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, f),
        None => (s, ""),
    };
    if s.is_empty()
        || (int.is_empty() && frac.is_empty())
        || (s.contains('.') && frac.is_empty())
        || frac.len() > 8
        || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut v: u128 = 0;
    for b in int.bytes() {
        v = v.checked_mul(10)?.checked_add(u128::from(b - b'0'))?;
        if v > u128::from(u64::MAX) {
            return None;
        }
    }
    let mut f: u128 = 0;
    for b in frac.bytes() {
        f = f * 10 + u128::from(b - b'0');
    }
    for _ in frac.len()..8 {
        f *= 10;
    }
    Some(v * u128::from(COIN) + f)
}

/// Decimal amounts: the client's parser, the wallet daemon's JSON reader
/// and the core's formatter must agree, to the qubit.
pub fn amount_parse(data: &[u8]) {
    let s = text(data);
    let (res, used) = alloc::measured(|| parse_qbq(&s));
    alloc::check("parse_qbq", s.len(), used, Bound::new(0, 64));
    let defined = amount_by_definition(&s);
    match res {
        Ok(q) => {
            prop!(q <= MAX_SUPPLY, "an amount above the supply parsed: {s:?}");
            prop!(
                defined == Some(u128::from(q)),
                "parse_qbq({s:?}) = {q} qubit, the text states {defined:?}"
            );
            prop!(
                parse_qbq(&format_qbq(q)) == Ok(q),
                "format_qbq does not round-trip"
            );
        }
        Err(e) => match defined {
            Some(v) => prop!(
                v > u128::from(MAX_SUPPLY) && e == AmountError::AboveSupply,
                "parse_qbq refused {s:?} ({e}), which states {v} qubit"
            ),
            None => prop!(
                e != AmountError::AboveSupply || s.bytes().all(|b| b.is_ascii_digit() || b == b'.'),
                "AboveSupply for text that is not a number: {s:?}"
            ),
        },
    }
    // The wallet daemon reads an amount from the characters of a JSON
    // value: a number or a string. A JSON number that is a plain decimal
    // is the same amount.
    let raw = amount_from_raw(&s);
    if let Ok(q) = raw {
        let inner = s.trim();
        let expect = if inner.starts_with('"') {
            serde_json::from_str::<String>(inner)
                .ok()
                .and_then(|t| parse_qbq(&t).ok())
        } else {
            parse_qbq(inner).ok()
        };
        prop!(
            expect == Some(q),
            "amount_from_raw({s:?}) = {q}, parse_qbq says {expect:?}"
        );
    }
    if res.is_ok() {
        prop!(
            raw == res,
            "the wallet daemon and the client read {s:?} differently"
        );
        prop!(
            amount_from_raw(&format!("\"{s}\"")) == res,
            "an amount as a JSON string is read differently"
        );
    }
    // The core's older helper: where both accept a text, they agree.
    if let (Ok(q), Some(c)) = (&res, parse_amount(&s)) {
        prop!(
            *q == c,
            "parse_qbq and emission::parse_amount disagree about {s:?}"
        );
    }

    // Every amount has one text.
    let mut g = Gen::new(data);
    let q = match g.range(0, 7) {
        0 => MAX_SUPPLY,
        1 => 0,
        2 => 1,
        _ => g.u64() % (MAX_SUPPLY + 1),
    };
    let shown = format_qbq(q);
    prop!(parse_qbq(&shown) == Ok(q), "parse(format({q})) != {q}");
    prop!(
        shown == format_amount(q),
        "the client and the core print {q} differently"
    );
    prop!(
        parse_amount(&shown) == Some(q),
        "emission::parse_amount(format({q}))"
    );
    prop!(
        format_qbq_signed(i128::from(q)) == shown,
        "format_qbq_signed of a credit"
    );
    prop!(
        format_qbq_signed(-i128::from(q)).trim_start_matches('-') == shown,
        "format_qbq_signed of a debit"
    );
    prop!(
        parse_qbq(&format!("-{shown}")) == Err(AmountError::Negative),
        "a negative amount"
    );
    if q < MAX_SUPPLY {
        prop!(parse_qbq(&format_qbq(q + 1)) == Ok(q + 1), "the next qubit");
    } else {
        prop!(
            parse_qbq(&format_qbq(q + 1)) == Err(AmountError::AboveSupply),
            "one qubit above the supply"
        );
    }

    // Outpoints as text.
    if let Ok(o) = outpoint_from_text(&s) {
        prop!(
            outpoint_to_text(&o) == s
                || s.contains(":0")
                || s.chars().any(|c| c.is_ascii_uppercase()),
            "outpoint_from_text({s:?}) prints as {}",
            outpoint_to_text(&o)
        );
    }
    let o = OutPoint {
        txid: g.hash(),
        index: g.u32(),
    };
    prop!(
        outpoint_from_text(&outpoint_to_text(&o)) == Ok(o),
        "an outpoint does not round-trip as text"
    );
}

// ---- The answers of a node ----

struct Mock {
    addr: SocketAddr,
    /// (status, body) of the next answers.
    answer: Arc<Mutex<(u16, Vec<u8>)>>,
    client: NodeClient,
}

fn status_line(status: u16) -> &'static str {
    match status {
        200 => "200 OK",
        302 => "302 Found",
        400 => "400 Bad Request",
        404 => "404 Not Found",
        429 => "429 Too Many Requests",
        500 => "500 Internal Server Error",
        501 => "501 Not Implemented",
        _ => "503 Service Unavailable",
    }
}

/// A node that answers every request with the same status and body. It
/// listens on a loopback port of this process.
fn mock() -> &'static Mock {
    static M: OnceLock<Mock> = OnceLock::new();
    M.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let addr = listener.local_addr().expect("local address");
        let answer = Arc::new(Mutex::new((200u16, Vec::new())));
        let shared = answer.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                // Read the request head (and whatever body came with it).
                let mut head = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            head.extend_from_slice(buf.get(..n).unwrap_or(&[]));
                            if head.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let (status, body) = shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let head = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    status_line(status),
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        let options = ClientOptions {
            connect_timeout: Duration::from_secs(5),
            timeout: Duration::from_secs(10),
            ..ClientOptions::default()
        };
        let client = NodeClient::with_options(&format!("http://{addr}"), &options).expect("client");
        Mock { addr, answer, client }
    })
}

fn settled<T>(what: &str, r: Result<T, ClientError>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(ClientError::Unavailable(m))
            if m.contains("cannot connect") || m.contains("timed out") =>
        {
            panic!("PROPERTY VIOLATED: {what}: the mock node was not reached: {m}")
        }
        Err(_) => None,
    }
}

/// Every reader of a node's answer in `NodeClient`, with the answer taken
/// from the input: the first byte chooses the request, the second the HTTP
/// status, the rest is the body.
pub fn client_json(data: &[u8]) {
    let m = mock();
    let which = data.first().copied().unwrap_or(0) % 23;
    let status = match data.get(1).copied().unwrap_or(0) % 16 {
        0 => 404,
        1 => 500,
        2 => 302,
        3 => 501,
        4 => 429,
        5 => 400,
        _ => 200,
    };
    let body = data.get(2..).unwrap_or(&[]).to_vec();
    *m.answer.lock().unwrap_or_else(|e| e.into_inner()) = (status, body.clone());
    let c = &m.client;
    prop!(
        c.is_loopback() && c.url() == format!("http://{}", m.addr),
        "client URL"
    );
    let hash: Hash32 = [0x11; 32];
    let address = Address::new(Network::Devnet, [0x22; 32]).encode();
    match which {
        0 => {
            if let Some(info) = settled("info", c.info()) {
                prop!(
                    info.chain_id.chars().count() <= 303
                        && !info.chain_id.chars().any(char::is_control),
                    "node text was not cleaned"
                );
                prop!(info.capabilities.len() <= 32, "capabilities");
            }
        }
        1 => {
            if let Some(headers) = settled("headers", c.headers(3, 5)) {
                prop!(
                    headers.len() <= 5,
                    "more headers than asked for were returned"
                );
                for (i, h) in headers.iter().enumerate() {
                    prop!(
                        h.height == 3 + i as u64 && h.version_is_valid(),
                        "a header of another height was returned"
                    );
                    prop!(
                        BlockHeader::from_bytes(&h.to_bytes()).as_ref() == Ok(h),
                        "a header that does not decode was returned"
                    );
                }
            }
        }
        2 => {
            if let Some(Some(r)) = settled("header_at", c.header_at(7)) {
                prop!(
                    r.header.height == 7
                        && r.header.hash() == r.hash
                        && r.header.version_is_valid(),
                    "header record"
                );
            }
        }
        3 => {
            if let Some(Some(r)) = settled("header_by_hash", c.header_by_hash(&hash)) {
                prop!(
                    r.hash == hash && r.header.hash() == hash,
                    "another header than asked for was returned"
                );
            }
        }
        4 => {
            if let Some(filters) = settled("filters", c.filters(2, 4)) {
                prop!(
                    filters.len() <= 4,
                    "more filters than asked for were returned"
                );
            }
        }
        5 => {
            let _ = settled("filter", c.filter(2));
        }
        6 => {
            if let Some(Some(b)) = settled("block_at", c.block_at(5)) {
                let _ = b.payout_list();
            }
        }
        7 => {
            let _ = settled("block_by_hash", c.block_by_hash(&hash));
        }
        8 => {
            let _ = settled("payouts", c.payouts(5));
        }
        9 => {
            if let Some(Some(raw)) = settled("raw_block", c.raw_block(5)) {
                prop!(
                    raw.len() <= 4 * 1024 * 1024 + 4096,
                    "a raw block above the limit was returned"
                );
            }
        }
        10 => {
            let _ = settled("raw_block_by_hash", c.raw_block_by_hash(&hash));
        }
        11 => {
            let _ = settled("tx", c.tx(&hash));
        }
        12 => {
            let _ = settled("raw_tx", c.raw_tx(&hash));
        }
        13 => {
            let o = OutPoint {
                txid: hash,
                index: 1,
            };
            let _ = settled("utxo", c.utxo(&o));
        }
        14 => {
            let _ = settled("fee", c.fee());
        }
        15 => {
            let _ = settled("mempool", c.mempool());
        }
        16 => {
            let _ = settled("flyclient", c.flyclient(&[0, 1, 2]));
        }
        17 => {
            let _ = settled("mmr_proof", c.mmr_proof(1, 5));
        }
        18 => {
            let _ = settled("name", c.name(b"alice"));
        }
        19 => {
            let _ = settled("name_history", c.name_history(b"alice"));
        }
        20 => {
            let _ = settled("miner", c.miner(&address));
        }
        21 => {
            if let Some(s) = settled(
                "address_summary",
                c.address_summary(PrivacyReducing, &address),
            ) {
                prop!(
                    s.commitment == [0x22; 32],
                    "a summary of another address was returned"
                );
            }
            let _ = settled(
                "address_utxos",
                c.address_utxos(PrivacyReducing, &address, None),
            );
            let _ = settled(
                "address_txs",
                c.address_txs(PrivacyReducing, &address, Some("10")),
            );
        }
        _ => {
            let _ = settled("submit_tx", c.submit_tx(&[1, 2, 3]));
        }
    }
}
