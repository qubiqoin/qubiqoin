//! Independent audit of the node client, 2026-12-04
//! (`docs/audit/2026-12-04-wallet-stack.md`).
//!
//! Every test here confirms a property that was checked and found to hold:
//! how the HTTP client treats a hostile or broken server (redirects,
//! oversized, slow and malformed answers), which node addresses and modes
//! it accepts, and that amounts are exact. The servers are threads of this
//! test on `127.0.0.1`, ports 42730 to 42735.
//!
//! The defects found in this crate are demonstrated through the daemon
//! (`apps/qubiqoin-walletd/tests/audit_walletd.rs`, QBQ-W-1 and QBQ-W-4).

use qubiqoin_client::amount::{AmountError, format_qbq, parse_qbq};
use qubiqoin_client::{
    Answer, ClientError, ClientOptions, Mode, NodeClient, NodeSource, NodeSourceOptions,
    Verification,
};
use qubiqoin_core::Network;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The port `p` of this file's range, moved to start at
/// `QUBIQOIN_TEST_PORT_BASE` when that variable is set.
fn moved(p: u16) -> u16 {
    match std::env::var("QUBIQOIN_TEST_PORT_BASE")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
    {
        Some(base) => base + (p - 42730),
        None => p,
    }
}

/// A server on `127.0.0.1:{port}` that hands every request's path to
/// `respond`. Returns the number of requests it has seen.
fn server(
    port: u16,
    respond: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static,
) -> Arc<AtomicUsize> {
    let listener = TcpListener::bind(("127.0.0.1", moved(port))).expect("test port");
    let hits = Arc::new(AtomicUsize::new(0));
    let (h, respond) = (hits.clone(), Arc::new(respond));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (h, respond) = (h.clone(), respond.clone());
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                h.fetch_add(1, Ordering::SeqCst);
                let head = String::from_utf8_lossy(&request).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("/").to_string();
                respond(&path, &mut stream);
            });
        }
    });
    hits
}

fn ok_json(stream: &mut TcpStream, body: &[u8]) {
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .as_bytes(),
    );
    let _ = stream.write_all(body);
}

fn client(port: u16, timeout: Duration) -> NodeClient {
    NodeClient::with_options(
        &format!("http://127.0.0.1:{}", moved(port)),
        &ClientOptions {
            connect_timeout: Duration::from_secs(2),
            timeout,
            ..ClientOptions::default()
        },
    )
    .expect("client")
}

#[test]
fn a_redirect_is_not_followed() {
    let elsewhere = server(42731, |_, s| ok_json(s, b"{}"));
    let first = server(42730, |_, s| {
        let _ = s.write_all(
            format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{}/v1/info\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", moved(42731)).as_bytes(),
        );
    });
    let c = client(42730, Duration::from_secs(5));
    let err = c.info().unwrap_err();
    assert!(matches!(err, ClientError::Invalid(_)), "{err}");
    let err = c.fee().unwrap_err();
    assert!(matches!(err, ClientError::Invalid(_)), "{err}");
    let err = c.submit_tx(&[1, 2, 3]).unwrap_err();
    assert!(matches!(err, ClientError::Invalid(_)), "{err}");
    assert!(first.load(Ordering::SeqCst) >= 3);
    assert_eq!(
        elsewhere.load(Ordering::SeqCst),
        0,
        "the redirect was followed"
    );
}

#[test]
fn an_oversized_answer_is_refused_without_being_read_to_its_end() {
    // A length that says ten gigabytes.
    server(42732, |path, s| {
        if path.starts_with("/v1/info") {
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 10000000000\r\nConnection: close\r\n\r\n{",
            );
            std::thread::sleep(Duration::from_secs(3));
        } else {
            // No length: bytes for as long as the client reads (at most
            // 64 MiB, then the server gives up).
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"min_relay\":\"");
            let chunk = [b'1'; 65536];
            for _ in 0..1024 {
                if s.write_all(&chunk).is_err() {
                    return;
                }
            }
        }
    });
    let c = client(42732, Duration::from_secs(20));
    let started = Instant::now();
    let err = c.info().unwrap_err();
    assert!(matches!(err, ClientError::TooLarge { .. }), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "declared length"
    );
    let started = Instant::now();
    let err = c.fee().unwrap_err();
    assert!(
        matches!(err, ClientError::TooLarge { limit } if limit <= 1024 * 1024),
        "{err}"
    );
    assert!(started.elapsed() < Duration::from_secs(10), "endless body");
    assert!(err.is_fault());
}

#[test]
fn a_server_that_does_not_answer_costs_the_timeout_and_no_more() {
    server(42733, |_, s| {
        std::thread::sleep(Duration::from_secs(20));
        ok_json(s, b"{}");
    });
    let c = client(42733, Duration::from_secs(1));
    let started = Instant::now();
    let err = c.info().unwrap_err();
    assert!(matches!(err, ClientError::Unavailable(_)), "{err}");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert!(!err.is_fault(), "a slow node is not a lying node");
    // The defaults are finite as well.
    let d = ClientOptions::default();
    assert!(d.timeout <= Duration::from_secs(60) && d.connect_timeout <= Duration::from_secs(10));
}

#[test]
fn malformed_answers_are_errors_and_never_panics() {
    let deep = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
    let bodies: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"{}".to_vec(),
        b"[]".to_vec(),
        b"null".to_vec(),
        b"{\"network\":\"devnet\"}".to_vec(),
        b"{\"min_relay\":-1,\"estimates\":{\"next\":1,\"six\":1,\"day\":1}}".to_vec(),
        b"{\"min_relay\":1e400,\"estimates\":{\"next\":1,\"six\":1,\"day\":1}}".to_vec(),
        b"{\"min_relay\":18446744073709551616,\"estimates\":{\"next\":1,\"six\":1,\"day\":1}}"
            .to_vec(),
        b"{\"min_relay\":1.5,\"estimates\":{\"next\":1,\"six\":1,\"day\":1}}".to_vec(),
        b"{\"min_relay\":\"1\",\"estimates\":{\"next\":1,\"six\":1,\"day\":1}}".to_vec(),
        b"{\"headers\":[\"zz\"]}".to_vec(),
        b"{\"headers\":[\"00\"]}".to_vec(),
        b"{\"txid\":\"00\"}".to_vec(),
        b"{\"hex\":\"00\"}".to_vec(),
        vec![0xff, 0xfe, 0x00, 0x01],
        b"{\"min_relay\":1,\"estimates\":{\"next\":1,\"six\":1,\"day\":1}".to_vec(),
        deep.into_bytes(),
    ];
    let n = bodies.len();
    let bodies = Arc::new(bodies);
    let next = Arc::new(AtomicUsize::new(0));
    let (b, i) = (bodies.clone(), next.clone());
    server(42734, move |_, s| {
        let k = i.load(Ordering::SeqCst) % b.len();
        ok_json(s, &b[k]);
    });
    let c = client(42734, Duration::from_secs(10));
    let id = [7u8; 32];
    for k in 0..n {
        next.store(k, Ordering::SeqCst);
        let results = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            vec![
                c.info().is_err(),
                c.fee().is_err(),
                c.headers(0, 10).is_err(),
                c.filters(0, 10).is_err(),
                c.header_at(5).is_err(),
                c.block_at(5).is_err(),
                c.tx(&id).is_err(),
                c.raw_tx(&id)
                    .map(|t| t.is_none_or(|b| b.len() <= 1))
                    .unwrap_or(true),
                c.name(b"alice").is_err(),
                c.submit_tx(&[0]).is_err(),
                c.mempool().is_err(),
            ]
        }));
        let Ok(results) = results else {
            panic!("the client panicked on body {k}");
        };
        assert!(results.iter().all(|e| *e), "body {k}: {results:?}");
    }
}

#[test]
fn node_addresses_and_modes_are_checked() {
    for bad in [
        "ftp://127.0.0.1:1",
        "file:///etc/passwd",
        "http://user:secret@127.0.0.1:1",
        "http://127.0.0.1:1/?a=b",
        "http://127.0.0.1:1/#x",
        "127.0.0.1:1",
        "",
        "http://",
    ] {
        assert!(
            matches!(NodeClient::new(bad), Err(ClientError::Config(_))),
            "{bad}"
        );
    }
    for (url, local) in [
        ("http://127.0.0.1:1", true),
        ("http://127.9.9.9:1", true),
        ("http://localhost:1", true),
        ("http://[::1]:1", true),
        ("http://127.0.0.1.example.org:1", false),
        ("http://localhost.example.org:1", false),
        ("http://0.0.0.0:1", false),
        ("http://192.168.1.1:1", false),
        ("https://node.example.org", false),
    ] {
        assert_eq!(NodeClient::new(url).unwrap().is_loopback(), local, "{url}");
    }
    // The mode that trusts a node's state is for one node on this computer.
    let options = NodeSourceOptions::default;
    for urls in [
        vec!["http://192.168.1.1:1".to_string()],
        vec!["https://node.example.org".to_string()],
        vec![
            "http://127.0.0.1:1".to_string(),
            "http://127.0.0.1:2".to_string(),
        ],
    ] {
        let r = NodeSource::new(Network::Devnet, &urls, Mode::LocalFullNode, options());
        assert!(matches!(r, Err(ClientError::Config(_))), "{urls:?}");
    }
    // What the remote mode says about itself: state is a claim or proven
    // inclusion, never "own node".
    let remote = NodeSource::remote(Network::Devnet, &["http://127.0.0.1:1".to_string()]).unwrap();
    assert_eq!(
        remote.verification_of(Answer::FeeEstimate),
        Verification::Claim
    );
    assert_eq!(
        remote.verification_of(Answer::NodeState),
        Verification::Claim
    );
    assert_eq!(
        remote.verification_of(Answer::Utxo),
        Verification::InclusionProven
    );
    assert_ne!(
        remote.verification_of(Answer::NameRecord),
        Verification::OwnNode
    );
    // An unlaunched network is refused.
    assert!(
        NodeSource::remote(Network::Mainnet, &["http://127.0.0.1:1".to_string()]).is_err()
            || Network::Mainnet.params().is_launched()
    );
}

#[test]
fn amounts_are_exact_in_both_directions() {
    // Every power of ten, its neighbours, and a spread of other values.
    let mut values: Vec<u64> = vec![0, 1, 2, 9, 99_999_999, 100_000_000, 100_000_001];
    let mut p = 1u64;
    for _ in 0..15 {
        values.extend([p - 1, p, p + 1]);
        p *= 10;
    }
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        values.push(x % qubiqoin_core::emission::MAX_SUPPLY);
    }
    values.push(qubiqoin_core::emission::MAX_SUPPLY);
    for v in values {
        let text = format_qbq(v);
        assert_eq!(text.split('.').nth(1).map(str::len), Some(8), "{text}");
        assert_eq!(parse_qbq(&text), Ok(v), "{text}");
    }
    assert_eq!(parse_qbq("0.1"), Ok(10_000_000));
    assert_eq!(parse_qbq("0.00000001"), Ok(1));
    assert_eq!(parse_qbq(".5"), Ok(50_000_000));
    assert_eq!(parse_qbq("0000001"), Ok(100_000_000));
    for (bad, want) in [
        ("", AmountError::Empty),
        ("-1", AmountError::Negative),
        ("-0", AmountError::Negative),
        ("1e8", AmountError::Malformed),
        ("1E-8", AmountError::Malformed),
        ("0x10", AmountError::Malformed),
        ("1.", AmountError::Malformed),
        (".", AmountError::Malformed),
        ("1.2.3", AmountError::Malformed),
        ("+1", AmountError::Malformed),
        (" 1", AmountError::Malformed),
        ("1 ", AmountError::Malformed),
        ("1,0", AmountError::Malformed),
        ("1_000", AmountError::Malformed),
        ("\u{0661}", AmountError::Malformed),
        ("NaN", AmountError::Malformed),
        ("inf", AmountError::Malformed),
        ("0.000000001", AmountError::TooPrecise),
        ("1.000000000", AmountError::TooPrecise),
        ("21000000.00000001", AmountError::AboveSupply),
        ("99999999999999999999999999", AmountError::AboveSupply),
        ("184467440737.09551616", AmountError::AboveSupply),
    ] {
        assert_eq!(parse_qbq(bad), Err(want), "{bad:?}");
    }
}
