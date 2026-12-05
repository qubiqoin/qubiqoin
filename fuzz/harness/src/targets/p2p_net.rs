//! `qubiqoin-p2p`: the handshake and the encrypted framing, over real TCP
//! connections on the loopback interface of this process.
//!
//! These targets open a listener on `127.0.0.1` (port chosen by the
//! system). They are run inside the fuzzing container, or where
//! `QBQ_FUZZ_NET=1` says a loopback listener is acceptable.
//!
//! A peer needs no key to open a session: the handshake is unauthenticated
//! by design. So the bytes of the handshake are attacker-controlled
//! (`p2p_handshake`), and after it an attacker in the path controls the
//! ciphertext but not the keys (`p2p_frame`: a proxy between two real
//! sessions changes, cuts, repeats and reorders frames).

use super::common::Gen;
use crate::prop;
use qubiqoin_p2p::session::{
    HandshakeConfig, HandshakeStats, INITIATOR_HELLO_LEN, PREFIX_LEN, PROTOCOL_VERSION,
    RESPONDER_HELLO_LEN, Session, SessionError, TAG_LEN, initiate, respond,
};
use std::net::SocketAddr;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;

const MAGIC: [u8; 4] = *b"QBD1";
/// Frame limit of the sessions under test (small, so the limit is reached).
const MAX_FRAME: usize = 4096;

pub(crate) fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

/// Whether loopback listeners may be opened (`QBQ_FUZZ_NET=1`).
pub fn net_allowed() -> bool {
    std::env::var("QBQ_FUZZ_NET").is_ok_and(|v| v == "1")
}

struct Loopback {
    listener: TcpListener,
    addr: SocketAddr,
}

async fn loopback() -> &'static Loopback {
    static L: tokio::sync::OnceCell<Loopback> = tokio::sync::OnceCell::const_new();
    L.get_or_init(|| async {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("loopback listener");
        let addr = listener.local_addr().expect("local address");
        Loopback { listener, addr }
    })
    .await
}

/// A connected pair: (the side that connected, the side that accepted).
async fn pair() -> (TcpStream, TcpStream) {
    let l = loopback().await;
    let (c, s) = tokio::join!(TcpStream::connect(l.addr), l.listener.accept());
    let c = c.expect("connect on loopback");
    let (s, _) = s.expect("accept on loopback");
    let _ = c.set_nodelay(true);
    let _ = s.set_nodelay(true);
    (c, s)
}

fn config() -> HandshakeConfig {
    HandshakeConfig {
        magic: MAGIC,
        prefix_timeout: Duration::from_secs(5),
        handshake_timeout: Duration::from_secs(5),
        max_frame: MAX_FRAME,
    }
}

fn prefix_ok(data: &[u8]) -> bool {
    data.get(..4) == Some(&MAGIC[..]) && data.get(4..6) == Some(&PROTOCOL_VERSION.to_le_bytes()[..])
}

async fn responder_side(data: &[u8]) {
    let (mut client, server) = pair().await;
    // At most 64 kB: enough for a hello and frames after it, and it fits
    // the socket buffers, so writing never waits for the reader.
    let sent = data.get(..data.len().min(64 * 1024)).unwrap_or(data);
    let _ = client.write_all(sent).await;
    let _ = client.shutdown().await;
    let stats = HandshakeStats::default();
    let res = respond(server, &config(), &stats).await;
    let kem = stats.kem_ops.load(Ordering::Relaxed);
    let rejected = stats.prefix_rejected.load(Ordering::Relaxed);
    let completed = stats.completed.load(Ordering::Relaxed);
    prop!(
        kem <= 1,
        "the responder did {kem} key-encapsulation operations for one handshake"
    );
    match res {
        Ok(mut session) => {
            prop!(
                sent.len() >= INITIATOR_HELLO_LEN && prefix_ok(sent),
                "a handshake completed on {} bytes with prefix {:02x?}",
                sent.len(),
                sent.get(..PREFIX_LEN)
            );
            prop!(
                completed == 1 && kem == 1 && rejected == 0,
                "handshake counters after success"
            );
            prop!(session.version == PROTOCOL_VERSION, "negotiated version");
            // Whatever follows the hello was not encrypted with the session
            // key: it can never be read as a frame.
            let frame = session.recv.recv().await;
            prop!(
                frame.is_err(),
                "bytes after the hello were accepted as an authenticated frame"
            );
            prop!(
                matches!(session.recv.recv().await, Err(SessionError::Closed)),
                "a failed session can be used again"
            );
            drop(session);
            let mut reply = Vec::new();
            let _ = client.read_to_end(&mut reply).await;
            prop!(
                reply.len() == RESPONDER_HELLO_LEN && prefix_ok(&reply),
                "the responder's hello is {} bytes",
                reply.len()
            );
        }
        Err(e) => {
            prop!(completed == 0, "a failed handshake counted as completed");
            if sent.len() >= PREFIX_LEN && !prefix_ok(sent) {
                prop!(
                    matches!(
                        e,
                        SessionError::WrongNetwork | SessionError::UnsupportedVersion(_)
                    ),
                    "a wrong prefix was refused with {e}"
                );
                prop!(
                    kem == 0 && rejected == 1,
                    "a connection refused at its prefix cost key-encapsulation work"
                );
            }
            if sent.len() < INITIATOR_HELLO_LEN {
                prop!(
                    kem == 0,
                    "key-encapsulation work before the hello was complete"
                );
            }
            prop!(
                !matches!(e, SessionError::Timeout(_)),
                "the responder waited for a peer that had closed the connection"
            );
            // Nothing is sent back to a peer that is refused.
            let mut reply = Vec::new();
            let _ = client.read_to_end(&mut reply).await;
            prop!(
                reply.is_empty(),
                "the responder answered a refused handshake with {} bytes",
                reply.len()
            );
        }
    }
}

async fn initiator_side(data: &[u8]) {
    let (client, mut server) = pair().await;
    let stats = HandshakeStats::default();
    let cfg = config();
    let reply = data.get(..data.len().min(64 * 1024)).unwrap_or(data);
    let fake = async {
        let mut hello = vec![0u8; INITIATOR_HELLO_LEN];
        let got = server.read_exact(&mut hello).await.is_ok();
        let _ = server.write_all(reply).await;
        let _ = server.shutdown().await;
        (got, hello, server)
    };
    let (res, (got, hello, _server)) = tokio::join!(initiate(client, &cfg, &stats), fake);
    prop!(
        got && prefix_ok(&hello),
        "the initiator's hello is not {INITIATOR_HELLO_LEN} bytes with the prefix"
    );
    let kem = stats.kem_ops.load(Ordering::Relaxed);
    prop!(
        (1..=2).contains(&kem),
        "the initiator did {kem} key-encapsulation operations"
    );
    match res {
        Ok(mut session) => {
            prop!(
                reply.len() >= RESPONDER_HELLO_LEN && prefix_ok(reply),
                "the initiator completed a handshake on a reply of {} bytes",
                reply.len()
            );
            prop!(session.version == PROTOCOL_VERSION, "negotiated version");
            let frame = session.recv.recv().await;
            prop!(
                frame.is_err(),
                "bytes after the reply were accepted as an authenticated frame"
            );
        }
        Err(e) => {
            if reply.len() >= PREFIX_LEN && !prefix_ok(reply) {
                prop!(
                    matches!(
                        e,
                        SessionError::WrongNetwork | SessionError::UnsupportedVersion(_)
                    ),
                    "a wrong reply prefix was refused with {e}"
                );
                prop!(
                    kem == 1,
                    "the initiator decapsulated for a peer on another network"
                );
            }
            prop!(
                !matches!(e, SessionError::Timeout(_)),
                "the initiator waited for a peer that had closed the connection"
            );
        }
    }
}

/// The handshake with attacker-chosen bytes, as responder and as initiator.
pub fn p2p_handshake(data: &[u8]) {
    runtime().block_on(async {
        responder_side(data).await;
        initiator_side(data).await;
    });
}

// ---- Framing ----

struct Link {
    a: Session,
    b: Session,
    /// The proxy's connection to A and to B.
    pa: TcpStream,
    pb: TcpStream,
}

/// Two real sessions with a proxy in the path.
async fn link() -> Link {
    let (a_stream, mut pa) = pair().await;
    let (mut pb, b_stream) = pair().await;
    let cfg = config();
    let (sa, sb) = (HandshakeStats::default(), HandshakeStats::default());
    let relay = async {
        let mut hello = vec![0u8; INITIATOR_HELLO_LEN];
        pa.read_exact(&mut hello).await.expect("relay hello");
        pb.write_all(&hello).await.expect("relay hello");
        let mut reply = vec![0u8; RESPONDER_HELLO_LEN];
        pb.read_exact(&mut reply).await.expect("relay reply");
        pa.write_all(&reply).await.expect("relay reply");
    };
    let (a, b, ()) = tokio::join!(
        initiate(a_stream, &cfg, &sa),
        respond(b_stream, &cfg, &sb),
        relay
    );
    let a = a.expect("handshake between two honest sides");
    let b = b.expect("handshake between two honest sides");
    prop!(
        a.id == b.id,
        "the two ends of a session disagree about its identifier"
    );
    Link { a, b, pa, pb }
}

/// Reads one sealed frame (`u32 length | ciphertext | tag`) off the wire.
async fn read_frame(s: &mut TcpStream) -> Vec<u8> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len).await.expect("frame length");
    let n = u32::from_le_bytes(len) as usize;
    let mut frame = len.to_vec();
    frame.resize(4 + n, 0);
    s.read_exact(&mut frame[4..]).await.expect("frame body");
    frame
}

async fn frame_ops(data: &[u8]) {
    let mut g = Gen::new(data);
    let Link {
        mut a,
        mut b,
        mut pa,
        mut pb,
    } = link().await;
    for _ in 0..8 {
        if g.is_empty() {
            break;
        }
        let op = g.range(0, 7);
        let payload = match g.range(0, 7) {
            0 => Vec::new(),
            1 => vec![0xab; MAX_FRAME],
            _ => g.bytes(600),
        };
        match op {
            // Too large: refused by the sender before anything is written.
            0 => {
                let big = vec![1u8; MAX_FRAME + 1 + g.range(0, 64)];
                prop!(
                    matches!(
                        a.send.send(&big).await,
                        Err(SessionError::FrameTooLarge { .. })
                    ),
                    "a frame above the limit was sent"
                );
            }
            // B to A, untouched.
            1 => {
                b.send.send(&payload).await.expect("send");
                let frame = read_frame(&mut pb).await;
                prop!(
                    frame.len() == 4 + payload.len() + TAG_LEN,
                    "sealed frame length"
                );
                pa.write_all(&frame).await.expect("forward");
                match a.recv.recv().await {
                    Ok(got) => prop!(got == payload, "a frame arrived changed"),
                    Err(e) => panic!("PROPERTY VIOLATED: an untouched frame was refused: {e}"),
                }
            }
            // One bit changed anywhere in the frame.
            2 => {
                a.send.send(&payload).await.expect("send");
                let mut frame = read_frame(&mut pa).await;
                let bit = g.range(0, frame.len() * 8 - 1);
                if let Some(byte) = frame.get_mut(bit / 8) {
                    *byte ^= 1 << (bit % 8);
                }
                pb.write_all(&frame).await.expect("forward");
                let _ = pb.shutdown().await;
                let res = b.recv.recv().await;
                prop!(res.is_err(), "a frame with bit {bit} flipped was accepted");
                prop!(
                    matches!(b.recv.recv().await, Err(SessionError::Closed)),
                    "a session that saw a bad frame can be used again"
                );
                return;
            }
            // The same frame twice.
            3 => {
                a.send.send(&payload).await.expect("send");
                let frame = read_frame(&mut pa).await;
                pb.write_all(&frame).await.expect("forward");
                pb.write_all(&frame).await.expect("forward");
                let _ = pb.shutdown().await;
                let first = b.recv.recv().await;
                prop!(
                    first.is_ok_and(|p| p == payload),
                    "the first copy of a frame was refused"
                );
                let second = b.recv.recv().await;
                prop!(
                    matches!(second, Err(SessionError::Auth)),
                    "a replayed frame was not refused as unauthenticated"
                );
                return;
            }
            // Two frames in the wrong order.
            4 => {
                let other = g.bytes(300);
                a.send.send(&payload).await.expect("send");
                a.send.send(&other).await.expect("send");
                let first = read_frame(&mut pa).await;
                let second = read_frame(&mut pa).await;
                pb.write_all(&second).await.expect("forward");
                pb.write_all(&first).await.expect("forward");
                let _ = pb.shutdown().await;
                prop!(
                    matches!(b.recv.recv().await, Err(SessionError::Auth)),
                    "a frame delivered out of order was accepted"
                );
                return;
            }
            // A frame cut short, then the connection closed.
            5 => {
                a.send.send(&payload).await.expect("send");
                let frame = read_frame(&mut pa).await;
                let cut = g.range(0, frame.len() - 1);
                pb.write_all(frame.get(..cut).unwrap_or(&[]))
                    .await
                    .expect("forward");
                let _ = pb.shutdown().await;
                let res = b.recv.recv().await;
                prop!(
                    res.is_err(),
                    "a frame cut at {cut} of {} bytes was accepted",
                    frame.len()
                );
                return;
            }
            // Bytes the attacker wrote itself.
            6 => {
                let raw = g.bytes(700);
                pb.write_all(&raw).await.expect("inject");
                let _ = pb.shutdown().await;
                let res = b.recv.recv().await;
                prop!(
                    res.is_err(),
                    "bytes written by a third party were accepted as a frame"
                );
                if let Err(SessionError::FrameTooLarge { len, max }) = res {
                    prop!(
                        len > max && max == MAX_FRAME,
                        "FrameTooLarge for a frame within the limit"
                    );
                }
                return;
            }
            // A to B, untouched.
            _ => {
                a.send.send(&payload).await.expect("send");
                let frame = read_frame(&mut pa).await;
                pb.write_all(&frame).await.expect("forward");
                match b.recv.recv().await {
                    Ok(got) => prop!(got == payload, "a frame arrived changed"),
                    Err(e) => panic!("PROPERTY VIOLATED: an untouched frame was refused: {e}"),
                }
            }
        }
    }
    prop!(
        a.send.epoch() == 0 && b.recv.epoch() == 0,
        "a rekey after a handful of frames"
    );
}

/// The encrypted framing with an attacker in the path.
pub fn p2p_frame(data: &[u8]) {
    runtime().block_on(frame_ops(data));
}
